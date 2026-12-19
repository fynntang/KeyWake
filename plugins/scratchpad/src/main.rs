#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod editor;

fn main() {
    if keywake_sdk::preview::serve(|query| {
        use scratchpad_calc::Calculation::*;
        scratchpad_calc::evaluate(query).map(|result| match result {
            Value(number) => number,
            DivisionByZero => editor::t("division_by_zero").into(),
            Domain => editor::t("domain").into(),
            Overflow => editor::t("overflow").into(),
        })
    }) {
        return;
    }
    keywake_sdk::run_with_content(
        || editor::t("title"),
        editor::Editor::new,
        editor::Editor::focus,
        editor::Editor::changed,
        editor::Editor::append_expression,
    );
}
