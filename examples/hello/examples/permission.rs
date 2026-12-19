//! Optional, local-only feature. See docs/permissions.md for installation.
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use gpui_kit::{prelude::*, *};
use keywake_sdk::permissions::{self, PermissionState};

const ID: &str = "demo.annotate";
const SCOPE: &str = "local";

fn t(key: &str) -> &'static str {
    keywake_sdk::messages().text(key)
}

struct Demo(usize);

impl Render for Demo {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let current = permissions::state(ID, SCOPE);
        let label = match current {
            PermissionState::Unknown => "unknown",
            PermissionState::Allowed => "allowed",
            PermissionState::Denied => "denied",
            PermissionState::Unavailable => "unavailable",
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_3()
            .child(
                div()
                    .id("count")
                    .cursor_pointer()
                    .rounded_md()
                    .p_3()
                    .bg(rgb(0x087d70))
                    .text_color(rgb(0xffffff))
                    .child(t("count").replace("{n}", &self.0.to_string()))
                    .when(current == PermissionState::Allowed, |row| {
                        row.child(t("note"))
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.0 += 1;
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .id("request-permission")
                    .cursor_pointer()
                    .rounded_md()
                    .p_3()
                    .bg(rgb(0x385977))
                    .text_color(rgb(0xffffff))
                    .child(t("request"))
                    .on_click(|_, _, _| permissions::request(ID, SCOPE)),
            )
            .child(t(label))
    }
}

fn main() {
    keywake_sdk::run_localized(
        || t("title"),
        |_, cx| {
            let updates = permissions::subscribe(ID, SCOPE);
            cx.spawn(async move |view, cx| {
                while updates.recv().await.is_some() {
                    if view.update(cx, |_, cx| cx.notify()).is_err() {
                        break;
                    }
                }
            })
            .detach();
            Demo(0)
        },
        |_, _, _| {},
        |_, _, cx| cx.notify(),
    );
}
