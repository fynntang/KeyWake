use gpui_kit::{prelude::*, *};
use keywake_ui::rgb;
use std::ops::Range;

// Measure the actual text runs, including the bold match. GPUI's automatic
// wrapping can let an unbroken word extend outside a clamped StyledText.
fn fit(w: &Window, text: &str, limit: f32, hit: Option<Range<usize>>) -> usize {
    let style = w.text_style();
    let mut runs = Vec::with_capacity(3);
    if let Some(r) = hit {
        if r.start > 0 {
            runs.push(style.to_run(r.start));
        }
        let mut bold = style.to_run(r.len());
        bold.font.weight = FontWeight::BOLD;
        runs.push(bold);
        if r.end < text.len() {
            runs.push(style.to_run(text.len() - r.end));
        }
    } else {
        runs.push(style.to_run(text.len()));
    }
    let line = w
        .text_system()
        .shape_line(text.to_owned().into(), px(12.), &runs, None);
    line.index_for_x(px(limit.max(0.))).unwrap_or(text.len())
}

fn overlap(hit: &Option<Range<usize>>, offset: usize, len: usize) -> Option<Range<usize>> {
    let hit = hit.as_ref()?;
    let start = hit.start.saturating_sub(offset);
    let end = hit.end.saturating_sub(offset).min(len);
    (start < end).then_some(start..end)
}

pub(super) fn caption(w: &Window, name: &str, query: &str, width: f32) -> Div {
    let name = name.replace(['\n', '\r', '\t'], " ");
    let hit = (!query.is_empty())
        .then(|| name.to_ascii_lowercase().find(query))
        .flatten()
        .map(|at| at..at + query.len());
    let mut lines = div()
        .w_full()
        .overflow_hidden()
        .text_center()
        .text_size(px(12.))
        .line_height(px(16.));
    let mut offset = 0;
    for last in [false, true] {
        let rest = &name[offset..];
        if rest.is_empty() {
            break;
        }
        let matched = overlap(&hit, offset, rest.len());
        let mut n = fit(w, rest, width, matched.clone());
        let truncated = n < rest.len() && last;
        if truncated {
            n = fit(w, rest, width - 13., matched);
        } else if n < rest.len()
            && !rest[n..].starts_with(char::is_whitespace)
            && let Some(boundary) = rest[..n].rfind(char::is_whitespace)
            && boundary > 0
        {
            n = boundary;
        }
        let part = rest[..n].trim_end();
        let highlight = overlap(&hit, offset, part.len()).map(|range| {
            (
                range,
                HighlightStyle {
                    color: Some(rgb(0x087d70).into()),
                    font_weight: Some(FontWeight::BOLD),
                    ..Default::default()
                },
            )
        });
        let label = format!("{part}{}", if truncated { "…" } else { "" });
        lines = lines.child(
            div()
                .w_full()
                .h(px(16.))
                .whitespace_nowrap()
                .overflow_hidden()
                .child(StyledText::new(label).with_highlights(highlight)),
        );
        offset = name.len() - rest[n..].trim_start().len();
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    #[core::prelude::v1::test]
    fn highlight_crosses_a_line_but_not_the_ellipsis() {
        let matched = Some(5..11);
        assert_eq!(overlap(&matched, 0, 7), Some(5..7));
        assert_eq!(overlap(&matched, 7, 3), Some(0..3));
        assert_eq!(overlap(&matched, 11, 2), None);
    }
}
