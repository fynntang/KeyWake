use super::*;
use keywake_sdk::{Lang, Messages};

pub(super) fn load() -> Option<History> {
    let (history, failed) = History::load(&draft::directory()?);
    (!failed).then_some(history)
}

fn append_text(current: &str, saved: &str) -> String {
    if current.is_empty() {
        saved.to_owned()
    } else {
        format!("\n\n{saved}")
    }
}

// Saved sheets contain the result as shown at save time. Localize only the
// known error labels, without recalculating or rewriting a saved sheet.
fn preview_result<'a>(value: &'a str, lang: Lang, messages: &'a Messages) -> &'a str {
    let other = if lang == Lang::Zh { Lang::En } else { Lang::Zh };
    for key in ["division_by_zero", "overflow", "domain"] {
        if value == messages.get(other, key) {
            return messages.get(lang, key);
        }
    }
    value
}

impl Editor {
    pub(super) fn save(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value();
        self.status = Some(if text.is_empty() {
            "empty"
        } else if self.input.read(cx).is_composing() {
            "composing"
        } else if self.flush()
            && let Some(dir) = draft::directory()
        {
            if History::writer(&dir).save(&text, self.snapshot_results()) {
                "saved"
            } else {
                "save_error"
            }
        } else {
            "read_error"
        });
        cx.notify();
    }

    pub(super) fn open_history(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.input.read(cx).is_composing() {
            self.status = Some("composing");
        } else if self.flush()
            && let Some(records) = load()
        {
            self.show(
                Page::History {
                    records,
                    confirming: false,
                },
                w,
                cx,
            );
            return;
        } else {
            self.status = Some("read_error");
        }
        cx.notify();
    }

    pub(super) fn confirm(&mut self, flag: bool, cx: &mut Context<Self>) {
        if let Page::History { confirming, .. } = &mut self.page {
            *confirming = flag;
            self.status = None;
            cx.notify();
        }
    }

    pub(super) fn clear(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if let Page::History {
            records,
            confirming: true,
        } = &mut self.page
        {
            let success = records.clear();
            self.confirm(false, cx);
            self.status = Some(if success { "cleared" } else { "clear_error" });
        }
    }

    pub(super) fn restore(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Page::History {
            records,
            confirming: false,
        } = &self.page
        else {
            return;
        };
        let Some(entry) = records.entries().get(index) else {
            return;
        };
        let text = entry.text.clone();
        self.append_block(&text, w, cx);
    }

    pub(super) fn append_block(&mut self, text: &str, w: &mut Window, cx: &mut Context<Self>) {
        // A single undoable edit at the end, independent of the previous selection.
        self.input.update(cx, |input, cx| {
            let suffix = append_text(&input.value(), text);
            let end = input.text().len();
            input.set_selected_range(end..end, cx);
            input.insert(suffix, w, cx);
        });
        self.show(Page::Sheet, w, cx);
    }

    pub(super) fn history_list(
        &self,
        history: &History,
        confirming: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let action = if self.input.read(cx).value().is_empty() {
            "restore"
        } else {
            "append"
        };
        let mut list = div()
            .id("saved-pages")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(16.))
            .py(px(8.));
        if history.entries().is_empty() {
            return list.child(div().p_3().text_color(rgb(0x607282)).child(t("no_history")));
        }
        let mut date = String::new();
        for (index, entry) in history.entries().iter().enumerate() {
            let day = entry.day();
            if day != date {
                date = day;
                list = list.child(
                    div()
                        .pt(px(12.))
                        .pb(px(4.))
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(0x087d70))
                        .child(date.clone()),
                );
            }
            let preview = entry
                .text
                .lines()
                .find(|line| !line.trim().is_empty())
                .unwrap_or_else(|| t("blank_lines"));
            let kind = t(if entry.automatic() {
                "auto_entry"
            } else {
                "snapshot"
            });
            let count = t("rows").replace("{count}", &entry.results.len().to_string());
            let answer = entry.results.iter().rev().flatten().next();
            list = list.child(
                div()
                    .id(("page", index))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .py(px(10.))
                    .border_b_1()
                    .border_color(rgb(0xdde6e8))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(rgb(0x627687))
                                    .child(format!("{}   ·   {kind}   ·   {count}", entry.clock())),
                            )
                            .child(div().truncate().child(preview.to_owned())),
                    )
                    .when_some(answer, |row, value| {
                        let value = preview_result(value, Lang::current(), keywake_sdk::messages());
                        row.child(
                            div()
                                .max_w(relative(0.34))
                                .truncate()
                                .text_size(px(13.))
                                .text_color(rgb(0x087d70))
                                .child(format!("{} {}", t("last_result"), value)),
                        )
                    })
                    .when(!confirming, |row| {
                        row.child(Self::button(action, cx, move |this, w, cx| {
                            this.restore(index, w, cx)
                        }))
                    }),
            );
        }
        list
    }
}

#[cfg(test)]
mod tests {
    use super::{Lang, Messages, append_text, preview_result};

    #[test]
    fn preview_translates_saved_errors_and_keeps_saved_numbers() {
        let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("locales");
        let messages = Messages::from_directory(&directory, &[]);
        for (key, from, to) in [
            ("division_by_zero", Lang::Zh, Lang::En),
            ("overflow", Lang::En, Lang::Zh),
        ] {
            let saved = messages.get(from, key);
            assert_ne!(saved, messages.get(to, key));
            assert_eq!(preview_result(saved, to, &messages), messages.get(to, key));
        }
        assert_eq!(preview_result("-1.00001", Lang::En, &messages), "-1.00001");
    }

    #[test]
    fn restore_adds_a_separate_block_without_overwriting_the_draft() {
        assert_eq!(append_text("", "9+3\n笔记"), "9+3\n笔记");
        assert_eq!(append_text("待算\n12+", "4*5"), "\n\n4*5");
    }
}
