#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

#[cfg(all(windows, not(test)))]
mod native;
mod view;

fn main() {
    keywake_sdk::run_localized(
        || view::t("title"),
        view::Board::new,
        view::Board::focus,
        view::Board::changed,
    );
}
