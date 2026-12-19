use gpui_kit::{
    component::{
        Disableable, Icon, IconName, Sizable,
        button::{Button, ButtonCustomVariant, ButtonVariants},
        input::{Input, InputEvent, InputState},
        scroll::{ScrollableElement, ScrollbarAxis},
    },
    prelude::*,
    *,
};
use keywake_clipboard_core::{
    Backend, Clip, Content, Error, Filter, History, Preferences, Result as ClipResult,
};
use keywake_ui::rgb;
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    rc::Rc,
    sync::Arc,
    time::Duration,
};

mod panel;
mod privacy;
#[cfg(all(test, windows, feature = "window-tests"))]
mod tests;

pub(crate) fn t(key: &str) -> &'static str {
    #[cfg(not(test))]
    let words = keywake_sdk::messages();
    #[cfg(test)]
    let words = {
        use keywake_sdk::Messages;
        static TEXT: std::sync::LazyLock<Messages> = std::sync::LazyLock::new(|| {
            Messages::from_json(
                include_str!("../locales/zh.json"),
                include_str!("../locales/en.json"),
            )
            .unwrap()
        });
        &*TEXT
    };
    words.text(key)
}

fn error(err: Error) -> &'static str {
    match err {
        Error::Busy => "busy",
        Error::InUse => "in_use",
        Error::Invalid => "invalid",
        Error::TooLarge => "limit",
        Error::Incompatible => "incompatible",
        Error::Storage => "storage",
        Error::Damaged => "damaged",
        Error::Unavailable => "unsupported",
    }
}

const FILTERS: [Filter; 5] = [
    Filter::All,
    Filter::Text,
    Filter::Images,
    Filter::Files,
    Filter::Favorites,
];

#[derive(Default, PartialEq, Eq)]
enum Panel {
    #[default]
    None,
    Confirm,
    Actions,
}

pub(crate) struct Board {
    // Dropping the entire editor also drops composition and undo state.
    query: Option<Entity<InputState>>,
    privacy: privacy::Privacy,
    data: Option<PathBuf>,
    legacy: bool,
    focus: FocusHandle,
    backend: Option<Rc<dyn Backend>>,
    authorized: bool,
    history: ClipResult<History>,
    config: Option<PathBuf>,
    _tick: Task<()>,
    selected: Vec<u64>,
    multi: bool,
    expanded: HashSet<u64>,
    pictures: HashMap<u64, Arc<Image>>,
    cursor: usize,
    filter: Filter,
    scroll: ScrollHandle,
    panel: Panel,
    notice: Option<&'static str>,
}

impl Board {
    pub(crate) fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        #[cfg(all(windows, not(test)))]
        let backend: Option<Rc<dyn Backend>> =
            Some(Rc::new(crate::native::Windows(keywake_ui::native_id(w))));
        #[cfg(any(not(windows), test))]
        let backend = None;
        #[cfg(not(test))]
        let path = keywake_sdk::paths().map(|p| (p.data, p.config));
        #[cfg(test)]
        let path = None;
        Self::start(path, backend, w, cx)
    }

    fn start(
        path: Option<(PathBuf, PathBuf)>,
        backend: Option<Rc<dyn Backend>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe_window_activation(w, |this, w, cx| {
            if w.is_window_active() {
                this.check_lock(cx);
                if this.query.is_some() {
                    this.refresh(cx);
                }
            }
        })
        .detach();
        let config = path.as_ref().map(|(_, config)| config.clone());
        let prefs = Self::preferences(config.as_deref(), None);
        let data = path.map(|(data, _)| data);
        let legacy = data
            .as_deref()
            .ok_or(Error::Storage)
            .and_then(keywake_clipboard_core::legacy);
        let history = legacy.and_then(|old| {
            if old {
                return Err(Error::Damaged);
            }
            History::with_days(data.as_deref().ok_or(Error::Storage)?, prefs?.0.days)
        });
        #[cfg(not(test))]
        {
            let changes =
                keywake_sdk::permissions::subscribe("clipboard.history", "local.encrypted");
            cx.spawn(async move |view, cx| {
                while changes.recv().await.is_some() {
                    if view.update(cx, |a, cx| a.update_options(None, cx)).is_err() {
                        break;
                    }
                }
            })
            .detach();
        }
        let tick = cx.spawn(async move |view, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(350))
                    .await;
                if view
                    .update(cx, |this, cx| {
                        if keywake_sdk::options::take_reload() {
                            this.update_options(None, cx);
                        }
                        this.poll(cx);
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
        let mut view = Self {
            authorized: false,
            history,
            backend,
            query: None,
            privacy: privacy::Privacy::new(w),
            data,
            legacy: legacy == Ok(true),
            config,
            focus: cx.focus_handle(),
            _tick: tick,
            selected: vec![],
            multi: false,
            expanded: HashSet::new(),
            pictures: HashMap::new(),
            cursor: 0,
            filter: Filter::All,
            scroll: ScrollHandle::new(),
            panel: Panel::None,
            notice: None,
        };
        view.apply_options(prefs, cx);
        view.focus(w, cx);
        view
    }

    pub(crate) fn focus(&self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(query) = &self.query {
            query.update(cx, |q, cx| q.focus(w, cx));
        } else {
            w.focus(&self.focus, cx);
        }
    }

    pub(crate) fn changed(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(query) = &self.query {
            query.update(cx, |q, cx| q.set_placeholder(t("short_search"), w, cx));
        }
        cx.notify();
    }

    fn items(&self) -> &[Clip] {
        if self.query.is_none() {
            return &[];
        }
        self.history
            .as_ref()
            .map(History::items)
            .unwrap_or_default()
    }

    fn visible(&self, cx: &App) -> Vec<u64> {
        let Some(query) = &self.query else {
            return vec![];
        };
        let q = query.read(cx).value();
        self.items()
            .iter()
            .filter(|c| c.matches(self.filter, &q))
            .map(|c| c.id)
            .collect()
    }

    fn targets(&self, cx: &App) -> Vec<u64> {
        if self.query.is_none() {
            return vec![];
        }
        if !self.selected.is_empty() {
            return self.selected.clone();
        }
        self.visible(cx)
            .get(self.cursor)
            .copied()
            .into_iter()
            .collect()
    }

    fn reset(&mut self, cx: &mut Context<Self>) {
        self.selected.clear();
        self.multi = false;
        self.cursor = 0;
        self.notice = None;
        self.panel = Panel::None;
        self.scroll.scroll_to_item(0);
        cx.notify();
    }

    fn sync(&mut self, cx: &mut Context<Self>) {
        let ids = self.visible(cx);
        self.selected.retain(|id| ids.contains(id));
        self.cursor = self.cursor.min(ids.len().saturating_sub(1));
        let keys: HashSet<_> = self.items().iter().map(|c| c.id).collect();
        self.expanded.retain(|id| keys.contains(id));
        self.pictures.retain(|id, _| keys.contains(id));
        cx.notify();
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        if let Ok(history) = &mut self.history
            && let Err(e) = history.refresh()
        {
            self.storage_failure(e, cx);
        }
        self.sync(cx);
    }

    pub(crate) fn recording(&self) -> bool {
        self.history.as_ref().is_ok_and(History::recording)
    }

    fn preferences(
        config: Option<&std::path::Path>,
        fields: Option<serde_json::Value>,
    ) -> ClipResult<(Preferences, bool)> {
        let dir = config.ok_or(Error::Storage)?;
        let value = match fields {
            Some(fields) => keywake_sdk::options::patch(dir, fields),
            None => keywake_sdk::options::read(dir),
        }
        .map_err(|_| Error::Storage)?;
        let (enabled, days) = keywake_sdk::options::panel(&value).map_err(|_| Error::Damaged)?;
        #[cfg(test)]
        let authorized =
            keywake_sdk::options::consent(&value).map_err(|_| Error::Damaged)? == Some(true);
        #[cfg(not(test))]
        let authorized = Self::has_grant();
        Ok((
            Preferences {
                enabled: enabled && authorized,
                days,
            },
            authorized,
        ))
    }

    #[cfg(not(test))]
    fn has_grant() -> bool {
        use keywake_sdk::permissions::{PermissionState, state};
        state("clipboard.history", "local.encrypted") == PermissionState::Allowed
    }
    fn authorized(&self) -> bool {
        self.authorized
    }

    fn apply_options(&mut self, prefs: ClipResult<(Preferences, bool)>, cx: &mut Context<Self>) {
        let prefs = if self.privacy.available() {
            prefs
        } else {
            Err(Error::Unavailable)
        };
        if prefs.is_err() || (self.authorized && !prefs.is_ok_and(|(_, grant)| grant)) {
            self.lock(cx);
        }
        self.authorized = prefs.is_ok_and(|(_, grant)| grant);
        if let Ok(history) = &mut self.history {
            if let Err(e) = prefs.and_then(|(p, _)| history.apply(p, self.backend.as_deref())) {
                history.pause();
                self.storage_failure(e, cx);
            } else {
                self.notice = None;
            }
        }
        keywake_sdk::set_has_draft(false);
        keywake_sdk::report_recording(self.recording());
        self.sync(cx);
    }

    fn update_options(&mut self, fields: Option<serde_json::Value>, cx: &mut Context<Self>) {
        let prefs = Self::preferences(self.config.as_deref(), fields);
        self.apply_options(prefs, cx);
    }

    pub(crate) fn toggle(&mut self, cx: &mut Context<Self>) {
        if !self.authorized() {
            return;
        }
        self.panel = Panel::None;
        self.update_options(Some(serde_json::json!({"enabled": !self.recording()})), cx);
    }

    fn poll(&mut self, cx: &mut Context<Self>) {
        self.check_lock(cx);
        let (Ok(history), Some(backend)) = (&mut self.history, &self.backend) else {
            return;
        };
        let expired = match history.expire() {
            Ok(changed) => changed,
            Err(e) => {
                self.storage_failure(e, cx);
                cx.notify();
                return;
            }
        };
        #[cfg(not(test))]
        if !Self::has_grant() {
            history.pause();
            return;
        }
        // Retention and lock checks continue while paused, clipboard polling does not.
        if !history.recording() {
            if expired {
                self.sync(cx);
            }
            return;
        }
        match history.poll(backend.as_ref()) {
            Ok(false) if !expired => return,
            Ok(false) => {}
            Err(e) => self.storage_failure(e, cx),
            Ok(true) => self.notice = None,
        }
        self.sync(cx);
    }

    fn choose(&mut self, id: u64, multi: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(i) = self.visible(cx).iter().position(|v| *v == id) else {
            return;
        };
        self.cursor = i;
        self.multi = multi;
        self.panel = Panel::None;
        self.notice = None;
        if !multi {
            self.selected.clear();
        }
        if let Some(i) = self.selected.iter().position(|v| *v == id) {
            self.selected.remove(i);
        } else {
            self.selected.push(id);
        }
        w.focus(&self.focus, cx);
        cx.notify();
    }

    fn copy(&mut self, paste: bool, cx: &mut Context<Self>) {
        self.check_lock(cx);
        let ids = self.targets(cx);
        if ids.is_empty() {
            return;
        }
        let (Ok(history), Some(backend)) = (&mut self.history, &self.backend) else {
            return;
        };
        // The SDK has no trustworthy previous input target. Never inject keys.
        self.notice = Some(match history.copy(&ids, backend.as_ref()) {
            Err(e) => error(e),
            Ok(()) if paste => "manual",
            Ok(()) => "copied",
        });
        self.panel = Panel::None;
        cx.notify();
    }

    fn change(&mut self, cx: &mut Context<Self>, op: impl FnOnce(&mut History) -> ClipResult<()>) {
        self.check_lock(cx);
        if self.query.is_none() {
            return;
        }
        if let Ok(history) = &mut self.history {
            self.notice = None;
            if let Err(e) = op(history) {
                self.storage_failure(e, cx);
            }
            self.panel = Panel::None;
            self.sync(cx);
        }
    }

    fn delete(&mut self, cx: &mut Context<Self>) {
        let ids = self.targets(cx);
        if !ids.is_empty() {
            self.change(cx, |h| h.delete(&ids));
        }
    }

    fn key(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        self.check_lock(cx);
        let Some(query) = self.query.clone() else {
            return;
        };
        let field = query.read(cx);
        if field.is_composing() {
            return;
        }
        let editing = field.focus_handle(cx).is_focused(w);
        let key = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;
        let ctrl = mods == Modifiers::secondary_key(cx);
        if ctrl && key == "c" && (!editing || field.selected_range().is_empty()) {
            self.copy(false, cx);
        } else if ctrl && key == "f" {
            self.focus(w, cx);
        } else if mods.control || mods.platform || mods.alt {
            return;
        } else {
            match key {
                "escape" if self.panel != Panel::None => self.panel = Panel::None,
                "escape" if !field.value().is_empty() => {
                    query.update(cx, |q, cx| q.set_value("", w, cx))
                }
                "escape" if !self.selected.is_empty() => self.selected.clear(),
                "enter" if !event.is_held && self.panel != Panel::Confirm => self.copy(true, cx),
                "delete" if !editing && !event.is_held && self.panel != Panel::Confirm => {
                    self.delete(cx)
                }
                "space" if !editing && !event.is_held => {
                    if let Some(id) = self.visible(cx).get(self.cursor) {
                        self.choose(*id, true, w, cx);
                    }
                }
                "up" | "down" | "tab" => {
                    let len = self.visible(cx).len();
                    if len > 0 {
                        if !editing {
                            let back = key == "up" || (key == "tab" && mods.shift);
                            self.cursor = (self.cursor + if back { len - 1 } else { 1 }) % len;
                        }
                        if !mods.shift && !self.multi {
                            self.selected.clear();
                        }
                        self.scroll.scroll_to_item(self.cursor);
                        w.focus(&self.focus, cx);
                    }
                }
                "left" | "right" if !editing || field.value().is_empty() => {
                    let i = FILTERS
                        .iter()
                        .position(|&v| v == self.filter)
                        .unwrap_or_default();
                    self.filter = FILTERS[(i + if key == "left" { 4 } else { 1 }) % 5];
                    self.reset(cx);
                }
                "/" if !editing || field.value().is_empty() => self.focus(w, cx),
                k if !editing && k.len() == 1 && k.as_bytes()[0].is_ascii_alphanumeric() => {
                    self.focus(w, cx);
                    query.update(cx, |q, cx| q.insert(k.to_owned(), w, cx));
                }
                _ => return,
            }
        }
        cx.stop_propagation();
        cx.notify();
    }
}
