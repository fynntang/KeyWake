mod draft;
mod examples;
mod history;
mod panel;
mod results;
#[cfg(all(test, windows, feature = "window-tests"))]
mod window_tests;
use results::display;

use gpui_kit::{
    ClipboardItem, Context, Entity, FocusHandle, FontWeight, KeyDownEvent, MouseButton, Role,
    Window, canvas,
    component::{
        input::{InputEditsEvent, Textarea, TextareaState},
        tooltip::Tooltip,
    },
    div,
    prelude::*,
    px, relative,
};
use keywake_ui::{rgb, rgba};
use scratchpad_calc::{Calculation, Units, evaluate_with_units};
use scratchpad_history::History;

pub fn t(key: &str) -> &'static str {
    keywake_sdk::messages().text(key)
}

fn calculate(text: &str) -> Vec<Option<Calculation>> {
    evaluate_with_units(
        text,
        &Units {
            year: t("unit_year"),
            month: t("unit_month"),
            week: t("unit_week"),
            day: t("unit_day"),
            hour: t("unit_hour"),
            minute: t("unit_minute"),
            second: t("unit_second"),
            millisecond: t("unit_ms"),
        },
    )
}

const MONO: &str = if cfg!(windows) {
    "Consolas"
} else {
    "monospace"
};
const DEFAULT_WIDTH: f32 = 196.;

enum Page {
    Sheet,
    Examples,
    Detail(String),
    History { records: History, confirming: bool },
}

pub struct Editor {
    input: Entity<TextareaState>,
    draft: draft::Session,
    answers: Vec<Option<Calculation>>,
    panel: panel::Panel,
    drag_width: Option<f32>,
    page: Page,
    page_focus: FocusHandle,
    status: Option<&'static str>,
}

impl Editor {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let draft = draft::Session::load();
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(t("placeholder"))
                .default_value(draft.text.clone())
        });
        keywake_sdk::set_has_draft(!draft.text.is_empty());
        cx.observe(&input, |this, input, cx| {
            // Protect a draft even while an IME composition is still pending.
            let state = input.read(cx);
            let len = state.text().len();
            keywake_sdk::set_has_draft(len != 0);
            if state.is_composing() {
                this.draft.composing = true;
            } else if !this.draft.composing {
                this.draft.selected_all = len != 0 && state.selected_range() == (0..len);
            }
            cx.notify();
        })
        .detach();
        cx.subscribe_in(
            &input,
            window,
            |this, input, event: &InputEditsEvent, w, cx| {
                // A committed IME edit can report a whole-buffer change even for
                // one character. Only split that case after an actual selection.
                if !input.read(cx).is_composing() {
                    let all = event.edits().first().is_some_and(|(edit, _)| {
                        edit.start_byte == 0 && edit.old_end_byte == this.draft.text.len()
                    });
                    let replace = all && (!this.draft.composing || this.draft.selected_all);
                    this.draft.composing = false;
                    this.draft.selected_all = false;
                    let text = event
                        .edits()
                        .last()
                        .map(|(_, rope)| rope.to_string())
                        .unwrap_or_else(|| input.read(cx).value().to_string());
                    this.edited(text, replace, w, cx);
                }
            },
        )
        .detach();
        cx.on_release(|this, _| this.finish()).detach();
        cx.on_app_quit(|this, _| {
            this.finish();
            std::future::ready(())
        })
        .detach();
        let editor = Self {
            input,
            answers: calculate(&draft.text),
            draft,
            panel: panel::Panel::load(),
            drag_width: None,
            page: Page::Sheet,
            page_focus: cx.focus_handle(),
            status: None,
        };
        editor.input.update(cx, |state, cx| {
            let end = state.text().len();
            state.set_selected_range(end..end, cx);
            state.focus(window, cx)
        });
        editor
    }

    pub fn append_expression(&mut self, text: String, w: &mut Window, cx: &mut Context<Self>) {
        if !keywake_sdk::preview::accepts(&text) {
            return;
        }
        self.show(Page::Sheet, w, cx);
        self.input.update(cx, |s, cx| {
            let old = s.value();
            let end = s.text().len();
            s.set_selected_range(end..end, cx);
            s.insert(
                format!(
                    "{}{text}",
                    if old.is_empty() || old.ends_with('\n') {
                        ""
                    } else {
                        "\n"
                    }
                ),
                w,
                cx,
            );
        });
    }
    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.page, Page::Sheet) {
            if !self.draft.edited {
                cx.defer_in(window, Self::refresh_if_idle);
            }
            self.input.update(cx, |state, cx| state.focus(window, cx));
        } else {
            window.focus(&self.page_focus, cx);
        }
    }

    pub fn changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |state, cx| {
            state.set_placeholder(t("placeholder"), window, cx)
        });
        if self.draft.language != keywake_sdk::Lang::current() {
            self.draft.language = keywake_sdk::Lang::current();
            self.answers = calculate(&self.draft.text);
        }
        cx.notify();
    }

    fn show(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.page = page;
        self.status = None;
        self.drag_width = None;
        self.focus(window, cx);
        cx.notify();
    }

    fn button(
        key: &'static str,
        cx: &Context<Self>,
        action: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> impl IntoElement {
        div()
            .id(key)
            .role(Role::Button)
            .aria_label(t(key))
            .rounded_md()
            .cursor_pointer()
            .px(px(9.))
            .py(px(4.))
            .text_size(px(13.))
            .text_color(rgb(if key == "confirm" { 0xa63230 } else { 0x087d70 }))
            .hover(|s| s.bg(rgb(0xd7ede7)))
            .child(t(key))
            .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
            .on_click(cx.listener(move |this, _, w, cx| action(this, w, cx)))
    }

    fn width(&self) -> f32 {
        self.drag_width.unwrap_or(self.panel.visible_width())
    }

    fn sheet(&self, w: &Window, cx: &Context<Self>) -> impl IntoElement {
        let width = self
            .width()
            .min((f32::from(w.viewport_size().width) - 176.).max(0.));
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .child(
                div().flex_1().min_w_0().pl(px(8.)).child(
                    Textarea::new(&self.input)
                        .appearance(false)
                        .aria_label(t("title"))
                        .h(relative(1.))
                        .font_family(MONO)
                        .text_color(rgb(0x253345))
                        .text_size(px(16.))
                        .line_height(px(28.)),
                ),
            )
            .child(self.divider(cx))
            .when(width > 0., |d| d.child(self.results(width, cx)))
    }

    fn footer(&self, cx: &Context<Self>) -> impl IntoElement {
        let line = self.input.read(cx).cursor_position().line + 1;
        let bar = div()
            .flex()
            .items_center()
            .h(px(36.))
            .flex_none()
            .gap(px(4.))
            .px(px(10.))
            .border_t_1()
            .border_color(rgb(0xdae4e7))
            .text_size(px(12.))
            .text_color(rgb(0x536677));
        let message = |key| {
            let warning = self
                .draft
                .warning
                .filter(|_| matches!(self.page, Page::Sheet));
            let label = t(warning.or(self.status).unwrap_or(key));
            div()
                .id("sheet-message")
                .flex_1()
                .min_w_0()
                .truncate()
                .when(warning.is_some(), |d| d.text_color(rgb(0xa63230)))
                .tooltip(move |w, cx| Tooltip::new(label).build(w, cx))
                .child(label)
        };
        let back = || Self::button("back", cx, |this, w, cx| this.show(Page::Sheet, w, cx));
        match &self.page {
            Page::Sheet => bar
                .child(
                    div()
                        .px(px(6.))
                        .child(t("line").replace("{line}", &line.to_string())),
                )
                .child(message(self.draft.state()))
                .child(Self::button("examples", cx, Self::open_examples))
                .child(Self::button("new", cx, Self::new_sheet))
                .child(Self::button("save", cx, Self::save))
                .child(Self::button("history", cx, Self::open_history)),
            Page::Examples => bar.child(message("try_hint")).child(back()),
            Page::Detail(_) => bar
                .child(message("full"))
                .child(Self::button("copy", cx, Self::copy_detail))
                .child(back()),
            Page::History {
                confirming: true, ..
            } => bar
                .child(message("warning"))
                .child(Self::button("cancel", cx, |this, _, cx| {
                    this.confirm(false, cx)
                }))
                .child(Self::button("confirm", cx, Self::clear)),
            Page::History { records, .. } => bar
                .child(message("history"))
                .when(!records.entries().is_empty(), |bar| {
                    bar.child(Self::button("clear", cx, |this, _, cx| {
                        this.confirm(true, cx)
                    }))
                })
                .child(back()),
        }
    }
}

impl Render for Editor {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .w_full()
            .track_focus(&self.page_focus)
            .capture_key_down(cx.listener(|this, e: &KeyDownEvent, w, cx| {
                if e.keystroke.key == "escape" && !matches!(this.page, Page::Sheet) {
                    this.show(Page::Sheet, w, cx);
                    cx.stop_propagation();
                }
            }))
            .child(match &self.page {
                Page::Sheet => self.sheet(w, cx).into_any_element(),
                Page::Examples => Self::examples(cx).into_any_element(),
                Page::Detail(text) => Self::detail(text, w).into_any_element(),
                Page::History {
                    records,
                    confirming,
                } => self
                    .history_list(records, *confirming, cx)
                    .into_any_element(),
            })
            .child(self.footer(cx))
    }
}
