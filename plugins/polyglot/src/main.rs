#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod browser;
mod sites;
mod view;

fn main() {
    keywake_sdk::run_with_titlebar(
        || view::t("title"),
        view::Panel::new,
        view::Panel::focus,
        view::Panel::changed,
        view::Panel::receive,
        view::Panel::titlebar,
    );
}
