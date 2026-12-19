use gpui_kit::{
    component::{
        Icon, IconName, Sizable,
        button::{Button, ButtonVariants},
        input::{Input, InputEvent, InputState, Textarea, TextareaState},
        scroll::ScrollableElement,
    },
    prelude::*,
    *,
};
use keywake_ui::{self as ui, rgb};
use std::path::PathBuf;
use todo_core::{Bucket, Error, Group, Item, List, Split, parse};

mod dialog;
mod list;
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

fn message(err: Error) -> &'static str {
    t(match err {
        Error::Empty => "empty",
        Error::Limit => "limit",
        Error::Group => "group_error",
        Error::Conflict => "conflict",
        Error::Damaged => "damaged",
        Error::Storage => "storage",
    })
}

// The main view and every desktop note observe the same entity. UI state
// (selected group, search and in-progress edits) stays local to each window.
struct Shared {
    dir: Option<PathBuf>,
    list: Result<List, Error>,
}

impl Shared {
    fn load(dir: Option<PathBuf>) -> Self {
        let list = dir.as_deref().ok_or(Error::Storage).and_then(List::load);
        Self { dir, list }
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.list = self
            .dir
            .as_deref()
            .ok_or(Error::Storage)
            .and_then(List::load);
        cx.notify();
    }
}

pub(crate) struct Todo {
    shared: Entity<Shared>,
    body_focus: FocusHandle,
    first_focus: std::cell::Cell<bool>,
    query: Entity<InputState>,
    bucket: Bucket,
    board: bool,
    #[cfg(test)]
    simulate_header: bool,
    sticky: bool,
    dialog: Option<dialog::Dialog>,
    error: Option<Error>,
}

impl Todo {
    pub(crate) fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::start(keywake_sdk::paths().map(|p| p.data), w, cx)
    }

    fn start(dir: Option<PathBuf>, w: &mut Window, cx: &mut Context<Self>) -> Self {
        let shared = cx.new(|_| Shared::load(dir));
        let main = w.window_handle().window_id();
        cx.on_window_closed(move |cx, id| {
            if id == main {
                cx.defer(|cx| {
                    for handle in cx.windows() {
                        let _ = handle.update(cx, |_, w, _| w.remove_window());
                    }
                });
            }
        })
        .detach();
        Self::with_model(shared, Bucket::Pending, false, w, cx)
    }

    fn with_model(
        shared: Entity<Shared>,
        bucket: Bucket,
        sticky: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let hint = if sticky { "quick" } else { "search" };
        let query = cx.new(|cx| InputState::new(w, cx).placeholder(t(hint)));
        cx.subscribe_in(
            &query,
            w,
            |this, _, event: &InputEvent, w, cx| match event {
                InputEvent::PressEnter { .. } if this.dialog.is_none() => this.quick(w, cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            },
        )
        .detach();
        cx.observe_in(&shared, w, |this, shared, w, cx| {
            if let Bucket::Group(id) = this.bucket
                && let Ok(list) = &shared.read(cx).list
                && !list.groups().iter().any(|g| g.id == id)
            {
                if this.sticky {
                    w.remove_window();
                    return;
                }
                this.bucket = Bucket::Pending;
            }
            cx.notify();
        })
        .detach();
        cx.observe_window_activation(w, |this, w, cx| {
            if w.is_window_active() {
                this.shared.update(cx, Shared::refresh);
            }
        })
        .detach();
        let body_focus = cx.focus_handle();
        if !sticky && keywake_sdk::header_active() {
            w.focus(&body_focus, cx);
        } else {
            query.update(cx, |s, cx| s.focus(w, cx));
        }
        Self {
            shared,
            body_focus,
            first_focus: std::cell::Cell::new(true),
            query,
            bucket,
            board: false,
            #[cfg(test)]
            simulate_header: false,
            sticky,
            dialog: None,
            error: None,
        }
    }

    pub(crate) fn focus(&self, w: &mut Window, cx: &mut Context<Self>) {
        self.shared.update(cx, Shared::refresh);
        let opening = self.first_focus.replace(false);
        if let Some(dialog) = &self.dialog {
            dialog.focus(w, cx);
        } else if opening && self.header_search() {
            keywake_sdk::focus_header();
        } else {
            self.focus_body(w, cx);
        }
    }

    fn header_search(&self) -> bool {
        #[cfg(test)]
        if self.simulate_header {
            return !self.sticky;
        }
        !self.sticky && keywake_sdk::header_active()
    }

    fn focus_body(&self, w: &mut Window, cx: &mut Context<Self>) {
        if self.header_search() {
            w.focus(&self.body_focus, cx);
        } else {
            self.query.update(cx, |s, cx| s.focus(w, cx));
        }
    }

    pub(crate) fn search(
        &mut self,
        event: keywake_sdk::SearchEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use keywake_sdk::SearchEvent;
        // The same field is rendered locally after detaching. Never focus it
        // while mirroring the host: an in-progress task edit must stay intact.
        match event {
            SearchEvent::Set(text) => self.query.update(cx, |s, cx| s.set_value(text, w, cx)),
            SearchEvent::Submit if self.dialog.is_none() => self.quick(w, cx),
            SearchEvent::Submit | SearchEvent::Detached => {}
        }
        cx.notify();
    }

    pub(crate) fn changed(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.query
            .update(cx, |s, cx| s.set_placeholder(t("search"), w, cx));
        self.shared.update(cx, Shared::refresh);
        cx.refresh_windows();
        cx.notify();
    }

    fn change(
        &mut self,
        cx: &mut Context<Self>,
        update: impl FnOnce(&mut List) -> Result<(), Error>,
    ) -> bool {
        self.error = self.shared.update(cx, |data, cx| {
            let result = data.list.as_mut().map_err(|e| *e).and_then(update);
            cx.notify();
            result.err()
        });
        cx.notify();
        self.error.is_none()
    }

    fn quick(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let field = self.query.read(cx);
        if field.is_composing() || field.value().trim().is_empty() {
            return;
        }
        let text = field.value();
        let target = self.bucket;
        if self.change(cx, |list| list.add(&text, target, Split::Lines)) {
            self.clear_query(w, cx);
        }
    }

    fn clear_query(&self, w: &mut Window, cx: &mut Context<Self>) {
        self.query.update(cx, |s, cx| s.set_value("", w, cx));
        if self.header_search() {
            keywake_sdk::set_header_text("");
        }
        self.focus_body(w, cx);
    }

    fn key(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let ctrl = event.keystroke.modifiers == Modifiers::secondary_key(cx);
        if self.query.read(cx).is_composing()
            || self.dialog.as_ref().is_some_and(|d| d.composing(cx))
        {
            return;
        }
        match (key, ctrl, self.dialog.is_some()) {
            ("escape", _, true) => self.cancel(w, cx),
            ("enter", true, true) if !event.is_held => self.submit(w, cx),
            ("n", true, false) => self.create(self.bucket, w, cx),
            ("f", true, false) if self.header_search() => keywake_sdk::focus_header(),
            ("f", true, false) => self.focus_body(w, cx),
            ("b", true, false) if !self.sticky && !event.is_held => self.board = !self.board,
            ("1" | "2", true, false) if !self.sticky => {
                self.bucket = if key == "1" {
                    Bucket::Pending
                } else {
                    Bucket::Done
                };
            }
            ("escape", _, false) => self.clear_query(w, cx),
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }
}

fn row() -> Div {
    div().flex().items_center().gap(px(7.))
}

fn text_button(id: impl Into<ElementId>, key: &str) -> Button {
    Button::new(id)
        .small()
        .label(t(key))
        .accessibility_label(t(key))
}

fn icon_button(id: impl Into<ElementId>, icon: IconName, key: &str) -> Button {
    Button::new(id)
        .small()
        .ghost()
        .icon(icon)
        .accessibility_label(t(key))
        .tooltip(t(key))
}

fn error_label(error: Error) -> Div {
    div()
        .text_size(px(12.))
        .text_color(rgb(0xaa3935))
        .child(message(error))
}

impl Render for Todo {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.sticky {
            keywake_sdk::set_has_draft(
                self.dialog.is_some()
                    || !self.query.read(cx).value().is_empty()
                    || cx.windows().len() > 1,
            );
        }
        let root = ui::frame()
            .track_focus(&self.body_focus)
            .relative()
            .flex_1()
            .min_h_0()
            .capture_key_down(cx.listener(Self::key));
        let list = match &self.shared.read(cx).list {
            Ok(list) => list,
            Err(err) => {
                return root.child(div().m_auto().child(error_label(*err)).child(
                    text_button("reload", "reload").on_click(cx.listener(|this, _, _, cx| {
                        this.shared.update(cx, Shared::refresh);
                    })),
                ));
            }
        };
        root.child(self.content(list, w, cx))
            .when_some(self.error.filter(|_| self.dialog.is_none()), |d, err| {
                d.child(div().px(px(14.)).py(px(5.)).child(error_label(err)))
            })
            .when_some(self.dialog.as_ref(), |d, editor| {
                d.child(self.overlay(editor, list, w, cx))
            })
    }
}
