#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod view;

fn main() {
    keywake_sdk::run_searchable(
        || view::t("title"),
        view::Notes::new,
        view::Notes::focus,
        view::Notes::changed,
        view::Notes::header_search,
    );
}
