#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use gpui_kit::{prelude::*, *};

fn t(key: &str) -> &'static str {
    keywake_sdk::messages().text(key)
}

struct Hello(usize);

impl Render for Hello {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .id("count")
                    .cursor_pointer()
                    .rounded_md()
                    .p_4()
                    .bg(rgb(0x087d70))
                    .text_color(rgb(0xffffff))
                    .child(t("count").replace("{n}", &self.0.to_string()))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.0 += 1;
                        cx.notify();
                    })),
            )
    }
}

fn main() {
    keywake_sdk::run_localized(
        || t("title"),
        |_, _| Hello(0),
        |_, _, _| {},
        |_, _, cx| cx.notify(),
    );
}
