use super::*;

impl Editor {
    pub(super) fn open_examples(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.input.read(cx).is_composing() {
            self.status = Some("composing");
            cx.notify();
        } else {
            self.show(Page::Examples, w, cx);
        }
    }

    pub(super) fn examples(cx: &Context<Self>) -> impl IntoElement {
        let mut list = div()
            .id("samples")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px_4()
            .pb_3();
        for (title, rows) in [
            (
                "everyday",
                [
                    ("arithmetic", "(32 + 8) / 2"),
                    ("discount", "200 * 15%"),
                    ("variables", t("variable_sample")),
                    ("continuation", "1250\n- 8"),
                    ("negative", "-8"),
                ]
                .as_slice(),
            ),
            (
                "more",
                [
                    ("science", "2**3"),
                    ("programmer", "hex(255)"),
                    ("matrix", "det({1 2;3 4})"),
                    ("length", r#"LEN("0012")"#),
                ]
                .as_slice(),
            ),
        ] {
            list = list.child(
                div()
                    .pt_3()
                    .pb_1()
                    .px_2()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(14.))
                    .text_color(rgb(0x087d70))
                    .child(t(title)),
            );
            for &(label, sample) in rows {
                list = list.child(
                    div()
                        .id(label)
                        .role(Role::Button)
                        .aria_label(t(label))
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap_x_2()
                        .px_2()
                        .py_2()
                        .rounded_md()
                        .cursor_pointer()
                        .hover(|s| s.bg(rgb(0xd7ede7)))
                        .text_size(px(14.))
                        .text_color(rgb(0x253345))
                        .child(t(label))
                        .child(
                            div()
                                .font_family(MONO)
                                .text_color(rgb(0x536677))
                                .child(sample.replace('\n', "  ↵  ")),
                        )
                        .on_click(
                            cx.listener(move |this, _, w, cx| this.append_block(sample, w, cx)),
                        ),
                );
            }
        }
        list
    }
}
