#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod report;
mod timer;
mod view;

fn main() {
    keywake_sdk::run_searchable(
        || view::t("title"),
        view::Todo::new,
        view::Todo::focus,
        view::Todo::changed,
        view::Todo::search,
    );
}
