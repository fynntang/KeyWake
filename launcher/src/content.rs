use super::*;
use gpui_kit::{
    component::input::{Textarea, TextareaState},
    prelude::*,
};
use keywake_platform::copy_text;
#[derive(Default)]
pub(super) struct Payload {
    pub text: Option<String>,
    pub editor: Option<Entity<TextareaState>>,
    sequence: u32,
}
fn classify(raw: &str) -> Option<&'static str> {
    if raw.len() > 8192 {
        return None;
    }
    let s = raw.trim();
    if s.starts_with(['{', '[']) {
        serde_json::from_str::<serde_json::Value>(s).ok()?;
        return Some("json");
    }
    if s.len() >= 2
        && (!s.contains('.') || s.ends_with('.') || s.contains(char::is_whitespace))
        && s.bytes().any(|c| c.is_ascii_alphabetic())
        && s.chars()
            .all(|c| c.is_ascii_alphabetic() || c.is_whitespace() || ",.!?'’-;()".contains(c))
    {
        return Some("english");
    }
    None
}
fn snippet(raw: &str) -> String {
    let s = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let len = s.chars().count();
    if len <= 19 {
        s
    } else {
        format!(
            "{}…{}",
            s.chars().take(10).collect::<String>(),
            s.chars().skip(len - 7).collect::<String>()
        )
    }
}
fn sensitive(raw: &str) -> bool {
    let lower = raw.to_ascii_lowercase();
    [
        "password",
        "passphrase",
        "secret",
        "token",
        "authorization",
        "private key",
        "api_key",
        "apikey",
        "密码",
    ]
    .iter()
    .any(|w| lower.contains(w))
        || raw
            .split_whitespace()
            .any(|s| s.len() > 28 && s.bytes().all(|b| b.is_ascii_alphanumeric()))
}
impl Launcher {
    pub(super) fn terminal(&self, cx: &App) -> Option<String> {
        if !cfg!(any(windows, target_os = "macos"))
            || self.content.text.is_some()
            || self.active.is_some()
        {
            return None;
        }
        self.search
            .read(cx)
            .value()
            .strip_prefix('>')
            .map(|s| s.trim_start_matches(' ').to_owned())
    }

    pub(super) fn terminal_warning(&self, command: &str, w: &Window) -> Option<&'static str> {
        if self.status == Some("terminal_invalid")
            || !keywake_location_platform::terminal::valid(command)
        {
            return Some("terminal_invalid");
        }
        if command.is_empty() {
            return None;
        }
        // Reserve space for the icon, localized action and padding. Never run a hidden suffix.
        let line = w.text_system().shape_line(
            command.to_owned().into(),
            px(15.),
            &[w.text_style().to_run(command.len())],
            None,
        );
        (line.width + px(224.) > w.viewport_size().width).then_some("terminal_long")
    }

    pub(super) fn run_terminal(&mut self, command: String, w: &Window, cx: &mut Context<Self>) {
        if self.hidden
            || self.search.read(cx).is_composing()
            || self.terminal(cx).as_ref() != Some(&command)
            || self.terminal_warning(&command, w).is_some()
            || self.terminal_pending
        {
            return;
        }
        self.terminal_pending = true;
        cx.spawn_in(w, async move |view, cx| {
            let copy = command.clone();
            let ok = cx
                .background_executor()
                .spawn(
                    async move { cfg!(test) || keywake_location_platform::terminal::open(&copy) },
                )
                .await;
            let _ = view.update_in(cx, |a, w, cx| {
                a.terminal_pending = false;
                if a.terminal(cx).as_ref() == Some(&command) {
                    if ok {
                        a.reset_query(w, cx);
                        if !a.hidden {
                            a.hide_search(w);
                        }
                    } else {
                        a.status = Some("terminal_failed");
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    pub(super) fn url(&self, cx: &App) -> Option<(String, String)> {
        let q = self.search.read(cx).value();
        let raw = self.content.text.as_deref().unwrap_or(&q);
        web::parse(raw).map(|domain| (raw.to_owned(), domain))
    }
    pub(super) fn open_url(&mut self, url: String, w: &Window, cx: &Context<Self>) {
        if cfg!(test) {
            return;
        }
        cx.spawn_in(w, async move |view, cx| {
            let copy = url.clone();
            let ok = cx
                .background_executor()
                .spawn(async move { web::open(&copy) })
                .await;
            let _ = view.update_in(cx, |a, w, cx| {
                if a.url(cx).is_some_and(|(current, _)| current == url) {
                    a.reset_query(w, cx);
                    if ok {
                        a.hide_search(w)
                    } else {
                        a.status = Some("local_error");
                        a.present(w, cx)
                    }
                }
            });
        })
        .detach();
    }
    pub(super) fn init_copy(&mut self) {
        self.match_copy = std::fs::read(self.data_root.join("match-copy"))
            .map(|v| v == b"1")
            .unwrap_or(true);
        if !cfg!(test) {
            self.content.sequence = copy_text::sequence();
        }
    }
    pub(super) fn set_match_copy(&mut self, on: bool, cx: &mut Context<Self>) -> bool {
        if !super::local::save(
            &self.data_root.join("match-copy"),
            if on { b"1" } else { b"0" },
        ) {
            return false;
        }
        self.match_copy = on;
        if !cfg!(test) {
            self.content.sequence = copy_text::sequence();
        }
        cx.notify();
        true
    }
    pub(super) fn match_fresh_copy(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if cfg!(test) || !self.match_copy || self.active.is_some() {
            return;
        }
        let seq = copy_text::sequence();
        if seq == 0 || seq == self.content.sequence {
            return;
        }
        self.content.sequence = seq;
        cx.spawn_in(w, async move |view, cx| {
            let raw = cx
                .background_executor()
                .spawn(async move { copy_text::read(seq) })
                .await;
            if let Some(text) = raw.filter(|s| !sensitive(s)) {
                let _ = view.update_in(cx, |a, w, cx| {
                    if a.match_copy
                        && a.content.sequence == seq
                        && !a.hidden
                        && w.is_window_active()
                        && a.active.is_none()
                        && a.home_visible(cx)
                        && !a.search.read(cx).is_composing()
                    {
                        a.accept_text(text, true, w, cx);
                    }
                });
            }
        })
        .detach();
    }
    pub(super) fn clear_content(&mut self) {
        self.content.text = None;
        self.content.editor = None;
    }
    pub(super) fn accept_text(
        &mut self,
        text: String,
        auto: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !auto && !cfg!(test) {
            self.content.sequence = copy_text::sequence();
        }
        if text.len() > 8192 {
            if !auto {
                self.status = Some("too_long");
                cx.notify();
            }
            return true;
        }
        if web::parse(&text).is_some() {
            self.reset_query(w, cx);
            self.content.text = Some(text);
            self.present(w, cx);
            return true;
        }
        let Some(kind) = classify(&text) else {
            return false;
        };
        if !self
            .plugins
            .iter()
            .any(|p| p.unavailable.is_none() && p.content.iter().any(|k| k == kind))
        {
            return false;
        }
        if kind == "english"
            && (self
                .local
                .apps
                .iter()
                .any(|a| a.name.eq_ignore_ascii_case(text.trim()))
                || keywake_locations::Query::parse(
                    text.trim(),
                    keywake_locations::Flavor::current(),
                )
                .is_some())
        {
            return false;
        }
        self.reset_query(w, cx);
        self.content.text = Some(text);
        self.present(w, cx);
        true
    }
    pub(super) fn home_visible(&self, cx: &App) -> bool {
        self.content.text.is_none() && self.search.read(cx).value().is_empty()
    }
    pub(super) fn handlers(&self, cx: &App) -> Vec<&Plugin> {
        let query = self.search.read(cx).value();
        let Some(kind) = classify(self.content.text.as_deref().unwrap_or(&query)) else {
            return vec![];
        };
        self.plugins
            .iter()
            .filter(|p| {
                p.unavailable.is_none()
                    && p.content.iter().any(|k| k == kind)
                    && if self.content.text.is_some() {
                        query.is_empty() || p.matches(&query)
                    } else {
                        !p.matches(&query) && self.locations.count() == 0
                    }
            })
            .collect()
    }
    pub(super) fn send_content(&mut self, p: Plugin, w: &mut Window, cx: &mut Context<Self>) {
        let text = self
            .content
            .text
            .clone()
            .unwrap_or_else(|| self.search.read(cx).value().to_string());
        let id = p.id.clone();
        if let Some(session) = self.detached.iter().rev().find(|s| s.plugin.id == id) {
            session.session.send(Command::Activate);
            session.session.send(Command::Content(text));
            self.reset_query(w, cx);
            self.hide_search(w);
            return;
        }
        self.open(p, w, cx);
        if let Some(session) = self
            .active
            .as_ref()
            .filter(|s| s.plugin.id == id)
            .or_else(|| self.detached.iter().rev().find(|s| s.plugin.id == id))
        {
            session.session.send(Command::Content(text));
        }
    }
    pub(super) fn open_preview(&mut self, p: Plugin, w: &mut Window, cx: &mut Context<Self>) {
        if p.content.iter().any(|s| s == "arithmetic") {
            self.send_content(p, w, cx)
        } else {
            self.open(p, w, cx)
        }
    }
    pub(super) fn chip(&self, cx: &Context<Self>) -> AnyElement {
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded_md()
            .bg(ui::rgb(0xe1f1ed))
            .text_color(ui::rgb(0x087d70))
            .px(px(9.))
            .py(px(5.))
            .max_w(relative(0.46))
            .text_size(px(14.))
            .child(
                div()
                    .id("edit-source")
                    .min_w_0()
                    .truncate()
                    .cursor_pointer()
                    .child(snippet(self.content.text.as_deref().unwrap_or_default()))
                    .on_click(cx.listener(|a, _, w, cx| {
                        let text = a.content.text.clone().unwrap_or_default();
                        a.content.editor = Some(cx.new(|cx| {
                            let s = TextareaState::new(w, cx).default_value(text);
                            s.focus(w, cx);
                            s
                        }));
                        w.resize(size(w.viewport_size().width, px(360.)));
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .id("remove-source")
                    .cursor_pointer()
                    .child("×")
                    .on_click(cx.listener(|a, _, w, cx| {
                        a.reset_query(w, cx);
                        a.present(w, cx)
                    })),
            )
            .into_any_element()
    }
    pub(super) fn edit_source(&self, cx: &Context<Self>) -> AnyElement {
        div()
            .flex_1()
            .flex()
            .flex_col()
            .p_3()
            .gap_2()
            .child(Textarea::new(self.content.editor.as_ref().unwrap()).h(px(196.)))
            .child(
                div()
                    .id("apply-source")
                    .cursor_pointer()
                    .text_color(ui::rgb(0x087d70))
                    .child(self.lang.text("use_source"))
                    .on_click(cx.listener(|a, _, w, cx| {
                        let text = a
                            .content
                            .editor
                            .as_ref()
                            .unwrap()
                            .read(cx)
                            .value()
                            .to_string();
                        if !a.accept_text(text, false, w, cx) {
                            a.status = Some("no_match");
                            cx.notify();
                        }
                    })),
            )
            .into_any_element()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[core::prelude::v1::test]
    fn content_types() {
        let raw = "{\r\n  \"中文\": [9007199254740993,\"Hi\\nthere\"]\r\n}";
        assert_eq!(classify(raw), Some("json"));
        assert_eq!(classify("Markdown"), Some("english"));
        assert_eq!(classify("C:/Zed"), None);
        assert_eq!(classify("11+22"), None);
        assert_eq!(classify("> echo test"), None);
        assert_eq!(classify(&"a".repeat(8193)), None);
        let mut bytes = vec![];
        keywake_protocol::send(&mut bytes, Command::Content(raw.into())).unwrap();
        assert_eq!(
            keywake_protocol::receive::<Command>(&mut &bytes[..]).unwrap(),
            Command::Content(raw.into())
        );
        assert!(sensitive("{\"password\":\"example\"}"));
        assert!(snippet(raw).contains('…'));
    }
}
