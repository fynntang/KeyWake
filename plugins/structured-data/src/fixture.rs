#![cfg_attr(windows, windows_subsystem = "windows")]
#[cfg(not(test))]
mod analysis;
#[cfg(not(test))]
mod view;
#[cfg(not(test))]
fn main() {
    assert!(
        std::env::var("KEYWAKE_PRIVATE_DESKTOP")
            .unwrap()
            .starts_with("KeyWake-Tests-")
    );
    keywake_sdk::run_with_content(
        || view::t("title"),
        view::Editor::probe,
        view::Editor::focus,
        view::Editor::changed,
        view::Editor::receive,
    );
}
#[cfg(test)]
fn main() {}
