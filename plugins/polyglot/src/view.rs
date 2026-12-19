use crate::{
    browser::{Area, Browser, Event as PageEvent},
    sites::{Settings, Site},
};
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::{prelude::*, *};
use keywake_sdk::PluginPaths;
use keywake_ui::{self as ui, rgb};
use std::{cell::Cell, collections::BTreeMap, rc::Rc, time::Duration};

mod panel;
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Status {
    Loading,
    Ready,
    Failed,
    Unavailable,
}

#[derive(Clone, Copy)]
struct Tab {
    token: u64,
    status: Status,
}

pub(crate) struct Panel {
    local: Option<Entity<TextareaState>>,
    paths: Option<PluginPaths>,
    prefs: Settings,
    settings_error: bool,
    settings: bool,
    opened: bool,
    selected: Option<Site>,
    tabs: BTreeMap<Site, Tab>,
    serial: u64,
    area: Rc<Cell<Area>>,
    events: async_channel::Sender<PageEvent>,
}

impl Drop for Panel {
    fn drop(&mut self) {
        self.events.close();
    }
}

impl Panel {
    pub(crate) fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::start(keywake_sdk::paths(), w, cx)
    }

    fn start(paths: Option<PluginPaths>, w: &mut Window, cx: &mut Context<Self>) -> Self {
        let prefs = paths.as_ref().and_then(|p| Settings::load(&p.config));
        let (events, rx) = async_channel::unbounded();
        let tx = events.clone();
        let cache = paths.as_ref().map(|p| p.cache.clone());
        // WebView2 creation pumps messages. Own the native children on the
        // foreground task and never build, navigate or move one in an update.
        cx.spawn_in(w, async move |panel, cx| {
            let mut pages = BTreeMap::<Site, (u64, Browser)>::new();
            while let Ok(event) = rx.recv().await {
                let Ok((hwnd, active, tabs, area)) = panel.update_in(cx, |this, w, cx| {
                    match event {
                        PageEvent::FirstOpen if !this.opened => {
                            this.opened = true;
                            this.open_first(cx);
                        }
                        PageEvent::Loaded(site, token, ok) => {
                            this.status(
                                site,
                                token,
                                if ok { Status::Ready } else { Status::Failed },
                                cx,
                            );
                        }
                        PageEvent::Timeout(site, token) if this.loading(site, token) => {
                            this.status(site, token, Status::Failed, cx);
                        }
                        _ => {}
                    }
                    (
                        ui::native_id(w),
                        this.active(),
                        this.tabs.clone(),
                        this.area.get(),
                    )
                }) else {
                    break;
                };
                pages.retain(|site, (token, browser)| {
                    let Some(tab) = tabs.get(site) else {
                        return false;
                    };
                    if tab.token != *token
                        || matches!(tab.status, Status::Failed | Status::Unavailable)
                    {
                        return false;
                    }
                    // Show progressive page paint before NavigationCompleted.
                    let show = active == Some(*site) && area.width > 0 && area.height > 0;
                    if browser.show(show.then_some(area)) {
                        true
                    } else {
                        let _ = tx.try_send(PageEvent::Loaded(*site, *token, false));
                        false
                    }
                });
                let PageEvent::Open(site, token) = event else {
                    continue;
                };
                if active != Some(site)
                    || !tabs
                        .get(&site)
                        .is_some_and(|tab| tab.token == token && tab.status == Status::Loading)
                {
                    continue;
                }
                let browser = cache
                    .as_deref()
                    .and_then(|cache| Browser::new(hwnd, cache, site, token, tx.clone()));
                // A user can close this window or change tabs while WebView2
                // starts. An obsolete request must not cause a navigation.
                let Ok(still_selected) = panel.update_in(cx, |this, _, _| {
                    this.active() == Some(site) && this.loading(site, token)
                }) else {
                    break;
                };
                if !still_selected {
                    continue;
                }
                if let Some(browser) = browser
                    && browser.load()
                {
                    pages.insert(site, (token, browser));
                    let _ = tx.try_send(PageEvent::Sync);
                } else {
                    _ = panel.update_in(cx, |this, _, cx| {
                        this.status(site, token, Status::Unavailable, cx)
                    });
                }
            }
        })
        .detach();
        let mut panel = Self {
            opened: std::env::var_os("KEYWAKE_BACKGROUND_START").as_deref()
                != Some(std::ffi::OsStr::new("1")),
            local: None,
            paths,
            settings_error: prefs.is_none(),
            prefs: prefs.unwrap_or(Settings { enabled: vec![] }),
            settings: false,
            selected: None,
            tabs: BTreeMap::new(),
            serial: 0,
            area: Rc::default(),
            events,
        };
        if panel.opened {
            panel.open_first(cx);
        }
        panel
    }

    pub(crate) fn receive(&mut self, content: String, w: &mut Window, cx: &mut Context<Self>) {
        self.settings = false;
        self.open_first(cx);
        let local = cx.new(|cx| TextareaState::new(w, cx).default_value(content));
        local.update(cx, |s, cx| s.focus(w, cx));
        self.local = Some(local);
        self.sync(cx);
    }

    pub(crate) fn focus(&self, _: &mut Window, cx: &mut Context<Self>) {
        if !self.opened {
            let _ = self.events.try_send(PageEvent::FirstOpen);
        }
        self.sync(cx);
    }

    fn open_first(&mut self, cx: &mut Context<Self>) {
        if !self.settings
            && self.selected.is_none()
            && let Some(&site) = self.prefs.enabled.first()
        {
            self.select(site, cx);
        }
    }

    pub(crate) fn changed(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.sync(cx);
    }

    fn active(&self) -> Option<Site> {
        self.selected.filter(|_| !self.settings)
    }

    fn loading(&self, site: Site, token: u64) -> bool {
        self.tabs
            .get(&site)
            .is_some_and(|tab| tab.token == token && tab.status == Status::Loading)
    }

    fn status(&mut self, site: Site, token: u64, status: Status, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.get_mut(&site)
            && tab.token == token
            && matches!(tab.status, Status::Loading | Status::Ready)
        {
            tab.status = status;
            cx.notify();
        }
    }

    fn sync(&self, cx: &mut Context<Self>) {
        let _ = self.events.try_send(PageEvent::Sync);
        cx.notify();
    }

    fn cancel_pending(&mut self) {
        if let Some(site) = self.selected
            && self
                .tabs
                .get(&site)
                .is_some_and(|tab| tab.status == Status::Loading)
        {
            self.tabs.remove(&site);
            self.selected = None;
        }
    }

    fn gear(&mut self, cx: &mut Context<Self>) {
        self.cancel_pending();
        self.settings = !self.settings;
        self.open_first(cx);
        self.sync(cx);
    }

    fn toggle(&mut self, site: Site, cx: &mut Context<Self>) {
        self.settings_error = self
            .paths
            .as_ref()
            .and_then(|p| self.prefs.toggle(&p.config, site))
            .is_none();
        self.tabs.retain(|s, _| self.prefs.enabled.contains(s));
        self.selected = self.selected.filter(|s| self.prefs.enabled.contains(s));
        self.sync(cx);
    }

    fn select(&mut self, site: Site, cx: &mut Context<Self>) {
        if !self.prefs.enabled.contains(&site) {
            return;
        }
        if self.active() == Some(site)
            && matches!(self.tabs[&site].status, Status::Loading | Status::Ready)
        {
            return;
        }
        self.cancel_pending();
        self.settings = false;
        self.selected = Some(site);
        if self
            .tabs
            .get(&site)
            .is_some_and(|tab| tab.status == Status::Ready)
        {
            self.sync(cx);
            return;
        }
        self.serial += 1;
        let token = self.serial;
        self.tabs.insert(
            site,
            Tab {
                token,
                status: Status::Loading,
            },
        );
        let _ = self.events.try_send(PageEvent::Open(site, token));
        let tx = self.events.clone();
        cx.spawn(async move |_, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(25))
                .await;
            let _ = tx.try_send(PageEvent::Timeout(site, token));
        })
        .detach();
        cx.notify();
    }
}
