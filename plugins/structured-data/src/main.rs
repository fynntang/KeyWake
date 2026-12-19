#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
mod analysis;
mod view;

fn main() {
    keywake_sdk::run_with_content(
        || view::t("title"),
        view::Editor::new,
        view::Editor::focus,
        view::Editor::changed,
        view::Editor::receive,
    );
}
