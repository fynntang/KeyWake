use super::*;
use keywake_catalog::metadata::Release;

pub(super) fn provided(lang: Lang, s: &str) -> &str {
    if s.trim().is_empty() {
        text(lang, "unknown")
    } else {
        s
    }
}
pub(super) fn version(lang: Lang, s: &str) -> String {
    if s.is_empty() {
        text(lang, "unknown").into()
    } else {
        format!("v{s}")
    }
}
pub(super) fn size_label(lang: Lang, size: Option<u64>) -> String {
    match size {
        None => text(lang, "unknown").into(),
        Some(n @ 0..1024) => format!("{n} B"),
        Some(n @ 1024..1048576) => format!("{:.1} KiB", n as f64 / 1024.),
        Some(n) => format!("{:.1} MiB", n as f64 / 1048576.),
    }
}

pub(super) fn history(lang: Lang, items: &[Release]) -> Div {
    let mut body = div().mt(px(19.)).child(section(text(lang, "notes")));
    if items.is_empty() {
        return body.child(muted().mt(px(8.)).child(text(lang, "unknown")));
    }
    for entry in items {
        body = body
            .child(
                row()
                    .mt(px(12.))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(version(lang, &entry.version)),
                    )
                    .when_some(entry.date.clone(), |d, date| d.child(muted().child(date))),
            )
            .child(
                div()
                    .mt(px(4.))
                    .text_size(px(13.))
                    .line_height(px(21.))
                    .child(provided(lang, entry.notes(lang)).to_owned()),
            );
    }
    body
}
