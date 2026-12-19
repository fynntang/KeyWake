use super::*;
use gpui_kit::{AnyElement, MouseMoveEvent, MouseUpEvent, Pixels};

pub(super) fn display(answer: &Calculation) -> &str {
    match answer {
        Calculation::Value(value) => value,
        Calculation::DivisionByZero => t("division_by_zero"),
        Calculation::Domain => t("domain"),
        Calculation::Overflow => t("overflow"),
    }
}

fn panel_width(space: f32, pointer_x: f32) -> f32 {
    let width = space - pointer_x - 6.;
    if width < 44. {
        0.
    } else {
        width.clamp(panel::MIN_WIDTH, (space - 176.).max(panel::MIN_WIDTH))
    }
}

// Wrap very long runs of digits explicitly, without changing the copied text.
fn wrapped(value: &str, columns: usize) -> String {
    let mut out = String::new();
    for (i, ch) in value.chars().enumerate() {
        if i > 0 && i % columns == 0 {
            out.push('\n');
        }
        out.push(ch);
    }
    out
}

impl Editor {
    pub(super) fn divider(&self, cx: &Context<Self>) -> impl IntoElement {
        let closed = self.width() == 0.;
        let hint = t(if closed { "show_results" } else { "resize" });
        let moving = cx.listener(|this, e: &MouseMoveEvent, w, cx| {
            if this.drag_width.is_some() {
                if e.dragging() {
                    this.drag_width = Some(panel_width(
                        w.viewport_size().width.into(),
                        e.position.x.into(),
                    ));
                    cx.stop_propagation();
                } else {
                    this.drag_width = None;
                }
                cx.notify();
            }
        });
        let end = cx.listener(|this, _: &MouseUpEvent, _, cx| {
            if let Some(width) = this.drag_width.take() {
                this.status = this.panel.finish(width).err().map(|_| "config_error");
                cx.notify();
            }
        });
        div()
            .id("splitter")
            .aria_label(hint)
            .flex_none()
            .h_full()
            .w(px(if closed { 22. } else { 12. }))
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0xadd4c930))
            .when(closed, |d| {
                d.cursor_pointer().text_color(rgb(0x087d70)).child("‹")
            })
            .when(!closed, |d| d.cursor_col_resize())
            .hover(|s| s.bg(rgb(0xc3e5dd)))
            .tooltip(move |w, cx| Tooltip::new(hint).build(w, cx))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, w, cx| {
                    w.prevent_default();
                    cx.stop_propagation();
                    if closed {
                        this.status = this.panel.reopen().err().map(|_| "config_error");
                    } else {
                        this.drag_width = Some(this.panel.visible_width());
                    }
                    cx.notify();
                }),
            )
            .child(
                // Capture moves outside the narrow handle, including the input area.
                canvas(
                    |_, _, _| (),
                    move |_, _, w, _| {
                        w.on_mouse_event(move |e: &MouseMoveEvent, phase, w, cx| {
                            if phase.capture() {
                                moving(e, w, cx);
                            }
                        });
                        w.on_mouse_event(move |e: &MouseUpEvent, phase, w, cx| {
                            if phase.capture() && e.button == MouseButton::Left {
                                end(e, w, cx);
                            }
                        });
                    },
                )
                .w(px(if closed { 1. } else { 3. }))
                .h(px(28.))
                .rounded_full()
                .when(!closed, |d| {
                    d.bg(rgb(if self.drag_width.is_some() {
                        0x087d70
                    } else {
                        0x8cbab2
                    }))
                }),
            )
    }

    pub(super) fn results(&self, width: f32, cx: &Context<Self>) -> impl IntoElement {
        let owner = cx.entity();
        let scroll = self.input.clone();
        div()
            .w(px(width))
            .h_full()
            .flex_none()
            .overflow_hidden()
            .bg(rgba(0xe8f6f25c))
            .on_scroll(move |event, _, cx| {
                scroll.update(cx, |state, cx| {
                    let delta = event
                        .delta
                        .pixel_delta(state.line_height().unwrap_or(px(28.)));
                    state.scroll_by_y_f64(f32::from(delta.y).into(), cx);
                });
            })
            .child(
                // The textarea just laid out this frame. Its visible logical rows
                // already account for soft wraps and the exact scroll position.
                canvas(
                    move |bounds, window, cx| {
                        let editor = owner.read(cx);
                        let input = editor.input.read(cx);
                        let mut column = div().relative().size_full();
                        for row in input.visible_row_range().unwrap_or_default() {
                            let Some(rect) = input.row_bounds(row) else {
                                continue;
                            };
                            let Some(Some(value)) = editor.answers.get(row) else {
                                continue;
                            };
                            let height = input.line_height().unwrap_or(rect.size.height);
                            let top = rect.bottom() - height - bounds.top();
                            column =
                                column.child(Self::answer(&owner, row, value, top, height, width));
                        }
                        let mut column = column.into_any_element();
                        column.prepaint_as_root(bounds.origin, bounds.size.into(), window, cx);
                        column
                    },
                    |_, mut column, window, cx| column.paint(window, cx),
                )
                .size_full(),
            )
    }

    fn answer(
        owner: &Entity<Self>,
        row: usize,
        answer: &Calculation,
        top: Pixels,
        height: Pixels,
        width: f32,
    ) -> AnyElement {
        let value = display(answer);
        let number = matches!(answer, Calculation::Value(_));
        let controls = value.chars().any(char::is_control);
        let long = controls
            || value
                .chars()
                .map(|c| if c.is_ascii() { 10. } else { 16. })
                .sum::<f32>()
                > width - 24.;
        let preview = if controls {
            value
                .replace('\n', "\\n")
                .replace('\r', "\\r")
                .replace('\t', "\\t")
        } else {
            value.to_owned()
        };
        let hint = t(if long { "view_full" } else { "copy" });
        let owner = owner.clone();
        div()
            .id(("result", row))
            .absolute()
            .top(top)
            .w_full()
            .h(height)
            .line_height(height)
            .px(px(12.))
            .text_size(px(16.))
            .text_right()
            .font_weight(FontWeight::MEDIUM)
            .text_color(rgb(if number { 0x087d70 } else { 0xa34f18 }))
            .truncate()
            .when(number, |item| item.font_family(MONO))
            .when(!number, |item| {
                let message = value.to_owned();
                item.tooltip(move |w, cx| Tooltip::new(message.clone()).build(w, cx))
            })
            .child(preview)
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .when(number, |item| {
                item.cursor_pointer()
                    .hover(|s| s.bg(rgb(0xe4f4ef)))
                    .active(|s| s.bg(rgb(0xc9ebe1)))
                    .tooltip(move |w, cx| Tooltip::new(hint).build(w, cx))
                    .on_click(move |_, w, cx| {
                        owner.update(cx, |editor, cx| {
                            let Some(Some(Calculation::Value(value))) = editor.answers.get(row)
                            else {
                                return;
                            };
                            if long {
                                editor.show(Page::Detail(value.clone()), w, cx);
                            } else {
                                cx.write_to_clipboard(ClipboardItem::new_string(value.clone()));
                                editor.status = Some("copied");
                                cx.notify();
                            }
                        })
                    })
            })
            .into_any_element()
    }

    pub(super) fn detail(text: &str, w: &Window) -> impl IntoElement {
        let cols = ((f32::from(w.viewport_size().width) - 48.) / 11.) as usize;
        div()
            .id("full-result")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(16.))
            .font_family(MONO)
            .text_size(px(17.))
            .line_height(px(26.))
            .text_color(rgb(0x087d70))
            .child(wrapped(text, cols.max(1)))
    }

    pub(super) fn copy_detail(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if let Page::Detail(value) = &self.page {
            cx.write_to_clipboard(ClipboardItem::new_string(value.clone()));
            self.status = Some("copied");
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_preserves_input_space_and_collapses_at_right_edge() {
        assert_eq!(panel_width(640., 4.), 464.);
        assert_eq!(panel_width(640., 410.), 224.);
        assert_eq!(panel_width(640., 621.), 0.);
    }

    #[test]
    fn detail_keeps_all_digits() {
        let number = format!("-1.{}", "123456789".repeat(140));
        assert_eq!(wrapped(&number, 45).replace('\n', ""), number);
    }
}
