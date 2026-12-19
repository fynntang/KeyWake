use crate::view::t;
use gpui_kit::{
    component::{
        Disableable, Icon, IconName, Sizable,
        button::{Button, ButtonCustomVariant, ButtonVariants},
        scroll::ScrollableElement,
    },
    prelude::*,
    *,
};
use keywake_ui::{self as ui, Control, rgb};
use todo_core::{
    Item,
    report::{Period, Report},
};

pub(crate) fn open(items: Vec<Item>, cx: &mut App) {
    let mut opts = ui::options(cx, t("report_title"), 554.);
    opts.window_bounds = Some(WindowBounds::Windowed(Bounds::centered(
        None,
        size(px(812.), px(554.)),
        cx,
    )));
    opts.window_min_size = Some(size(px(670.), px(360.)));
    gpui_kit::open_window(opts, cx, move |w, cx| {
        ui::configure_surface(w, cx);
        cx.new(|cx| {
            let focus = cx.focus_handle();
            w.focus(&focus, cx);
            Summary {
                report: Report::new(items),
                focus,
                copied: false,
            }
        })
    })
    .detach();
}

struct Summary {
    report: Report,
    focus: FocusHandle,
    copied: bool,
}

fn row() -> Div {
    div().flex().items_center().gap(px(8.))
}

fn muted() -> Div {
    div()
        .text_size(px(12.))
        .line_height(px(18.))
        .text_color(rgb(0x5f7183))
}

fn label(period: Period) -> &'static str {
    t(match period {
        Period::Day => "report_day",
        Period::Week => "report_week",
        Period::Month => "report_month",
    })
}

impl Summary {
    fn changed(&mut self, cx: &mut Context<Self>) {
        self.copied = false;
        cx.notify();
    }

    fn toolbar(&self, cx: &Context<Self>) -> Div {
        let current = self.report.current();
        let mut tabs = row().gap(px(3.)).rounded_lg().bg(rgb(0xf0f4f6)).p(px(3.));
        for period in [Period::Day, Period::Week, Period::Month] {
            let selected = self.report.period() == period;
            let name = label(period);
            tabs = tabs.child(
                div()
                    .id(name)
                    .role(Role::Button)
                    .aria_label(name)
                    .aria_selected(selected)
                    .px(px(12.))
                    .py(px(6.))
                    .rounded_md()
                    .cursor_pointer()
                    .when(selected, |d| {
                        d.bg(rgb(0xdff3ee))
                            .text_color(rgb(0x007263))
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .when(!selected, |d| d.hover(|s| s.bg(rgb(0xe1f1ed))))
                    .child(name)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.report.period() != period {
                            this.report.select(period);
                            this.changed(cx);
                        }
                    })),
            );
        }
        let arrow = |forward: bool| {
            let key = if forward {
                "report_next"
            } else {
                "report_previous"
            };
            Button::new(key)
                .ghost()
                .small()
                .icon(if forward {
                    IconName::ChevronRight
                } else {
                    IconName::ChevronLeft
                })
                .disabled(forward && current)
                .accessibility_label(t(key))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.report.shift(forward);
                    this.changed(cx);
                }))
        };
        row()
            .h(px(60.))
            .px(px(18.))
            .flex_none()
            .border_b_1()
            .border_color(rgb(0xe5ebef))
            .child(tabs)
            .child(div().flex_1())
            .child(
                Button::new("current-period")
                    .ghost()
                    .small()
                    .label(t("report_current"))
                    .disabled(current)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.report.select(this.report.period());
                        this.changed(cx);
                    })),
            )
            .child(arrow(false))
            .child(div().text_size(px(13.)).child(self.report.dates()))
            .child(arrow(true))
    }

    fn tasks(&self, cx: &Context<Self>) -> Div {
        let mut rows = div().flex_1().min_h_0().px(px(10.)).pb(px(12.));
        let mut total = 0;
        let mut selected = 0;
        for done in [true, false] {
            let group: Vec<_> = self
                .report
                .rows()
                .filter(|entry| entry.done == done)
                .collect();
            if group.is_empty() {
                continue;
            }
            let caption = t(if done {
                "report_done"
            } else {
                "report_pending"
            });
            rows = rows.child(
                muted()
                    .font_weight(FontWeight::SEMIBOLD)
                    .px(px(10.))
                    .py(px(7.))
                    .child(format!("{caption}   {}", group.len())),
            );
            for entry in group {
                let id = entry.id;
                let included = self.report.included(id);
                selected += usize::from(included);
                total += 1;
                rows = rows.child(
                    row()
                        .id(("report-row", id))
                        .role(Role::Button)
                        .aria_label(entry.title.clone())
                        .aria_selected(included)
                        .rounded_md()
                        .px(px(10.))
                        .py(px(9.))
                        .cursor_pointer()
                        .hover(|s| s.bg(rgb(0xeaf7f3)))
                        .child(
                            div()
                                .size(px(17.))
                                .flex_none()
                                .rounded(px(5.))
                                .border_1()
                                .border_color(rgb(if included { 0x087d70 } else { 0x718390 }))
                                .flex()
                                .justify_center()
                                .items_center()
                                .when(included, |d| {
                                    d.bg(rgb(0x087d70))
                                        .text_color(rgb(0xffffff))
                                        .child(Icon::new(IconName::Check).with_size(px(13.)))
                                }),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .line_clamp(2)
                                .child(entry.title.clone()),
                        )
                        .child(muted().child(entry.date.strftime("%m-%d").to_string()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.report.toggle(id);
                            this.changed(cx);
                        })),
                );
            }
        }
        if total == 0 {
            rows = rows.child(muted().p_3().child(t("report_empty")));
        }
        if self.report.undated > 0 {
            rows = rows.child(muted().p_3().child(format!(
                "{}  {}",
                t("report_undated"),
                self.report.undated
            )));
        }
        let all = selected == total;
        div()
            .w(relative(0.43))
            .h_full()
            .flex()
            .flex_col()
            .border_r_1()
            .border_color(rgb(0xe5ebef))
            .child(
                row()
                    .px(px(18.))
                    .h(px(50.))
                    .flex_none()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(t("report_selection")),
                    )
                    .child(muted().child(format!("{selected}/{total}")))
                    .child(div().flex_1())
                    .child(
                        Button::new("select-tasks")
                            .ghost()
                            .small()
                            .disabled(total == 0)
                            .label(t(if all { "report_none" } else { "report_all" }))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.report.select_all(!all);
                                this.changed(cx);
                            })),
                    ),
            )
            .child(rows.overflow_y_scrollbar().id("report-tasks"))
            .child(
                muted()
                    .px(px(18.))
                    .py(px(12.))
                    .flex_none()
                    .child(t("report_rules")),
            )
    }

    fn preview(&self, cx: &Context<Self>) -> Div {
        let output = self.report.summary(
            label(self.report.period()),
            t("report_done"),
            t("report_pending"),
        );
        let empty = output.is_empty();
        let mut paper = div().flex_1().min_h_0().p(px(18.)).line_height(px(23.));
        if empty {
            paper = paper.child(muted().child(t(if self.report.rows().next().is_some() {
                "report_unselected"
            } else {
                "report_empty"
            })));
        } else {
            for (i, line) in output.lines().enumerate() {
                if line.is_empty() {
                    paper = paper.child(div().h(px(14.)));
                    continue;
                }
                paper = paper.child(
                    div()
                        .when(i == 0, |d| {
                            d.font_weight(FontWeight::SEMIBOLD).text_size(px(16.))
                        })
                        .when(i > 0 && !line.starts_with('•'), |d| {
                            d.font_weight(FontWeight::SEMIBOLD)
                                .mb(px(4.))
                                .text_color(rgb(0x007263))
                        })
                        .child(line.to_owned()),
                );
            }
        }
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .px(px(18.))
            .child(
                row()
                    .h(px(50.))
                    .flex_none()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(Icon::new(IconName::FileText).with_size(px(16.)))
                    .child(t("report_preview")),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_h_0()
                    .flex_1()
                    .bg(rgb(0xffffff))
                    .rounded_lg()
                    .border_1()
                    .border_color(rgb(0xe5ebef))
                    .child(paper.overflow_y_scrollbar().id("report-preview")),
            )
            .child(
                row()
                    .flex_none()
                    .py(px(14.))
                    .child(muted().flex_1().min_w_0().child(t("report_local")))
                    .child(
                        Button::new("copy-report")
                            .custom(
                                ButtonCustomVariant::new(cx)
                                    .color(rgb(0xdff3ee).into())
                                    .foreground(rgb(0x006c60).into())
                                    .hover(rgb(0xdaefea).into())
                                    .active(rgb(0xdfeae9).into()),
                            )
                            .icon(if self.copied {
                                IconName::Check
                            } else {
                                IconName::Copy
                            })
                            .label(t(if self.copied {
                                "report_copied"
                            } else {
                                "report_copy"
                            }))
                            .disabled(empty)
                            .h(px(32.))
                            .px(px(13.))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if !output.is_empty() {
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        output.clone(),
                                    ));
                                    this.copied = true;
                                    cx.notify();
                                }
                            })),
                    ),
            )
    }
}

impl Render for Summary {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        ui::frame()
            .track_focus(&self.focus)
            .capture_key_down(|event, w, cx| {
                if event.keystroke.key == "escape" {
                    w.remove_window();
                    cx.stop_propagation();
                }
            })
            .child(
                ui::bar()
                    .child(
                        ui::drag()
                            .flex_1()
                            .justify_start()
                            .gap(px(9.))
                            .pl(px(6.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(
                                Icon::new(IconName::Calendar)
                                    .with_size(px(18.))
                                    .text_color(rgb(0x087d70)),
                            )
                            .child(t("report_title")),
                    )
                    .child(ui::control(Control::Minimize, false, |_, w, _| {
                        w.minimize_window()
                    }))
                    .child(ui::control(Control::Zoom, w.is_maximized(), |_, w, _| {
                        ui::toggle_zoom(w)
                    }))
                    .child(ui::control(Control::Close, false, |_, w, _| {
                        w.remove_window()
                    })),
            )
            .child(self.toolbar(cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(self.tasks(cx))
                    .child(self.preview(cx)),
            )
    }
}
