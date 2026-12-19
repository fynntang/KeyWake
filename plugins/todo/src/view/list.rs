use super::*;
use std::ops::Range;

pub(super) fn buckets(list: &List) -> impl Iterator<Item = Bucket> + '_ {
    [Bucket::Pending, Bucket::Done]
        .into_iter()
        .chain(list.groups().iter().map(|g| Bucket::Group(g.id)))
}

pub(super) fn name(list: &List, bucket: Bucket) -> String {
    match bucket {
        Bucket::Pending => t("pending").into(),
        Bucket::Done => t("done").into(),
        Bucket::Group(id) => list
            .groups()
            .iter()
            .find(|g| g.id == id)
            .map(|g| g.name.clone())
            .unwrap_or_default(),
    }
}

fn count(list: &List, bucket: Bucket) -> usize {
    list.items().iter().filter(|i| bucket.contains(i)).count()
}

fn action(id: &'static str, icon: IconName, key: &str, compact: bool) -> Button {
    if compact {
        icon_button(id, icon, key)
    } else {
        text_button(id, key).ghost().icon(icon)
    }
}

impl Todo {
    pub(super) fn content(&self, list: &List, w: &Window, cx: &Context<Self>) -> Div {
        let width = f32::from(w.viewport_size().width);
        let panel = div().flex().flex_col().size_full().flex_1().min_h_0();
        if self.sticky {
            return panel
                .bg(gpui_kit::rgb(if component::Theme::global(cx).is_dark() {
                    0x373329
                } else {
                    0xfffbd5
                }))
                .child(self.note_header(list, w, cx))
                .child(self.tasks(list, self.bucket, cx))
                .child(
                    row().px(px(10.)).py(px(7.)).child(
                        Input::new(&self.query)
                            .aria_label(t("quick"))
                            .appearance(false),
                    ),
                );
        }
        let panel = panel.when(!self.header_search(), |panel| {
            panel.child(
                row()
                    .h(px(44.))
                    .flex_none()
                    .px(px(14.))
                    .border_b_1()
                    .border_color(rgb(0xe5ebef))
                    .child(
                        Icon::new(IconName::Search)
                            .with_size(px(16.))
                            .text_color(rgb(0x637385)),
                    )
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&self.query)
                                .aria_label(t("search"))
                                .appearance(false)
                                .cleanable(true),
                        ),
                    )
                    .when(
                        !self.query.read(cx).value().trim().is_empty() && width > 500.,
                        |r| {
                            r.child(
                                text_button("quick-task", "enter_add")
                                    .ghost()
                                    .on_click(cx.listener(|this, _, w, cx| this.quick(w, cx))),
                            )
                        },
                    ),
            )
        });
        let body = row().gap_0().flex_1().min_h_0().items_stretch();
        if self.board {
            let rail_width = 116.;
            let rail = div()
                .flex()
                .flex_col()
                .flex_none()
                .w(px(rail_width))
                .px(px(4.))
                .py(px(8.))
                .gap(px(6.))
                .border_r_1()
                .border_color(rgb(0xe5ebef))
                .child(self.mode_button(false, cx))
                .child(self.report_button(false, cx))
                .child(self.add_group_button(cx));
            let column_width = ((width - rail_width) / 3.).clamp(232., 345.);
            let columns = buckets(list)
                .map(|bucket| {
                    self.column(list, bucket, column_width, cx)
                        .flex_none()
                        .w(px(column_width))
                        .border_r_1()
                        .border_color(rgb(0xe5ebef))
                        .when(bucket == self.bucket, |d| d.bg(rgb(0xedf4f3)))
                })
                .collect::<Vec<_>>();
            panel.child(
                body.child(rail).child(
                    row()
                        .gap_0()
                        .items_stretch()
                        .flex_1()
                        .min_w_0()
                        .children(columns)
                        .overflow_x_scrollbar()
                        .id("board"),
                ),
            )
        } else {
            let sidebar_width = (width * 0.245).clamp(112., 220.);
            let sidebar = div()
                .flex()
                .flex_col()
                .w(px(sidebar_width))
                .flex_none()
                .border_r_1()
                .border_color(rgb(0xe5ebef))
                .p(px(5.))
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .children(buckets(list).map(|b| {
                            let label = name(list, b);
                            row()
                                .id(format!("group-{b:?}"))
                                .role(Role::Button)
                                .aria_label(label.clone())
                                .cursor_pointer()
                                .rounded(px(6.))
                                .h(px(36.))
                                .px(px(9.))
                                .when(b == self.bucket, |d| {
                                    d.bg(rgb(0xdff3ee))
                                        .text_color(rgb(0x006c60))
                                        .font_weight(FontWeight::SEMIBOLD)
                                })
                                .hover(|d| d.bg(rgb(0xe1f1ed)))
                                .when(width >= 540., |d| {
                                    d.child(Icon::new(IconName::Menu).with_size(px(13.)))
                                })
                                .child(div().flex_1().min_w_0().truncate().child(label))
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(rgb(0x637385))
                                        .child(count(list, b).to_string()),
                                )
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.bucket = b;
                                    this.error = None;
                                    cx.notify();
                                }))
                        }))
                        .overflow_y_scrollbar()
                        .id("groups"),
                )
                .child(self.add_group_button(cx));
            panel.child(
                body.child(sidebar).child(
                    self.column(list, self.bucket, width - sidebar_width, cx)
                        .flex_1()
                        .min_w_0(),
                ),
            )
        }
    }

    fn add_group_button(&self, cx: &Context<Self>) -> Button {
        text_button("new-group", "add_group")
            .ghost()
            .icon(IconName::Plus)
            .on_click(cx.listener(|this, _, w, cx| this.edit_group(None, w, cx)))
    }

    fn report_button(&self, compact: bool, cx: &Context<Self>) -> Button {
        action("report", IconName::ChartPie, "report_open", compact).on_click(cx.listener(
            |this, _, _, cx| {
                if let Ok(list) = &this.shared.read(cx).list {
                    let items = list.items().to_vec();
                    crate::report::open(items, cx);
                }
            },
        ))
    }

    fn mode_button(&self, compact: bool, cx: &Context<Self>) -> Button {
        let (icon, label) = if self.board {
            (IconName::PanelLeft, "list")
        } else {
            (IconName::LayoutDashboard, "board")
        };
        action("mode", icon, label, compact).on_click(cx.listener(|this, _, _, cx| {
            this.board = !this.board;
            cx.notify();
        }))
    }

    fn column(&self, list: &List, bucket: Bucket, width: f32, cx: &Context<Self>) -> Stateful<Div> {
        let bar = row()
            .h(px(44.))
            .flex_none()
            .px(px(10.))
            .gap(px(2.))
            .child(
                div()
                    .id("group-name")
                    .overflow_hidden()
                    .cursor_pointer()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(15.))
                    .child(name(list, bucket))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.bucket = bucket;
                        cx.notify();
                    })),
            )
            .when_some(
                list.groups()
                    .iter()
                    .find(|g| Some(g.id) == bucket.group())
                    .cloned(),
                |r, g| {
                    r.child(
                        icon_button("edit-group", IconName::Ellipsis, "edit_group").on_click(
                            cx.listener(move |this, _, w, cx| {
                                this.edit_group(Some(g.clone()), w, cx)
                            }),
                        ),
                    )
                },
            )
            .when(!self.board, |r| {
                let compact = width < 425.;
                r.child(self.report_button(compact, cx))
                    .child(self.mode_button(compact, cx))
            })
            .child(
                icon_button("new-task", IconName::Plus, "new")
                    .on_click(cx.listener(move |this, _, w, cx| this.create(bucket, w, cx))),
            )
            .child(
                icon_button("note", IconName::ExternalLink, "sticky")
                    .on_click(cx.listener(move |this, _, _, cx| this.stick(bucket, cx))),
            );
        div()
            .id(format!("column-{bucket:?}"))
            .flex()
            .flex_col()
            .h_full()
            .child(bar)
            .child(self.tasks(list, bucket, cx))
    }

    fn tasks(&self, list: &List, bucket: Bucket, cx: &Context<Self>) -> AnyElement {
        let filter = if self.sticky {
            String::new()
        } else {
            self.query.read(cx).value().to_string()
        };
        let ids: Vec<_> = list
            .items()
            .iter()
            .filter(|i| bucket.contains(i) && i.matches(&filter))
            .map(|i| i.id)
            .collect();
        if ids.is_empty() {
            return div()
                .flex_1()
                .p(px(12.))
                .text_size(px(13.))
                .text_color(rgb(0x637385))
                .child(t(if filter.trim().is_empty() {
                    "no_tasks"
                } else {
                    "no_matches"
                }))
                .into_any_element();
        }
        uniform_list(
            format!("tasks-{bucket:?}"),
            ids.len(),
            cx.processor(move |this, range: Range<usize>, _, cx| {
                let Ok(list) = &this.shared.read(cx).list else {
                    return Vec::new();
                };
                range
                    .filter_map(|n| {
                        let id = ids.get(n)?;
                        let item = list.items().iter().find(|i| i.id == *id)?;
                        Some(this.card(item, cx))
                    })
                    .collect()
            }),
        )
        .flex_1()
        .min_h_0()
        .w_full()
        .into_any_element()
    }

    fn card(&self, item: &Item, cx: &Context<Self>) -> Div {
        let id = item.id;
        let done = item.done;
        let toggle = item.clone();
        let edit = item.clone();
        let timer = item.clone();
        let check = div()
            .id(format!("check-{id}"))
            .role(Role::Button)
            .aria_label(format!(
                "{} {}",
                t(if done { "restore" } else { "complete" }),
                item.title
            ))
            .size(px(26.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .child(
                div()
                    .size(px(17.))
                    .border_1()
                    .border_color(rgb(if done { 0x087d70 } else { 0x718390 }))
                    .rounded(px(4.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(done, |d| {
                        d.bg(rgb(0x087d70)).child(
                            Icon::new(IconName::Check)
                                .text_color(rgb(0xffffff))
                                .with_size(px(13.)),
                        )
                    }),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.change(cx, |list| list.toggle(&toggle));
            }));
        let body = div()
            .id(format!("edit-{id}"))
            .role(Role::Button)
            .aria_label(item.title.clone())
            .cursor_pointer()
            .min_w_0()
            .flex_1()
            .text_color(rgb(if done { 0x718390 } else { 0x223142 }))
            .child(div().truncate().child(item.title.clone()))
            .when(!item.note.is_empty(), |d| {
                d.child(
                    div()
                        .text_size(px(11.))
                        .truncate()
                        .text_color(rgb(0x637385))
                        .child(item.note.lines().next().unwrap_or_default().to_owned()),
                )
            })
            .on_click(cx.listener(move |this, _, w, cx| this.edit(edit.clone(), w, cx)));
        div().h(px(52.)).px(px(10.)).pb(px(6.)).child(
            row()
                .size_full()
                .gap(px(4.))
                .px(px(6.))
                .rounded(px(6.))
                .when(!self.sticky, |r| {
                    r.bg(rgb(0xffffff)).border_1().border_color(rgb(0xe5ebef))
                })
                .child(check)
                .child(body)
                .when(!self.sticky, |r| {
                    r.child(
                        text_button(format!("focus-{id}"), "focus")
                            .ghost()
                            .on_click(move |_, _, cx| crate::timer::open(timer.clone(), cx)),
                    )
                }),
        )
    }

    pub(super) fn stick(&self, bucket: Bucket, cx: &mut Context<Self>) {
        let shared = self.shared.clone();
        let mut options = ui::options(cx, t("sticky"), 320.);
        options.window_bounds = Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(326.), px(320.)),
            cx,
        )));
        options.window_min_size = Some(size(px(306.), px(215.)));
        gpui_kit::open_window(options, cx, move |w, cx| {
            ui::configure_surface(w, cx);
            cx.new(|cx| Self::with_model(shared, bucket, true, w, cx))
        })
        .detach_and_log_err(cx);
    }

    fn note_header(&self, list: &List, w: &Window, cx: &Context<Self>) -> Div {
        row()
            .h(px(39.))
            .flex_none()
            .px(px(7.))
            .gap(px(2.))
            .bg(gpui_kit::rgb(if component::Theme::global(cx).is_dark() {
                0x464030
            } else {
                0xfff7bc
            }))
            .child(
                ui::drag()
                    .flex_1()
                    .min_w_0()
                    .justify_start()
                    .pl(px(6.))
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(name(list, self.bucket)),
                    ),
            )
            .child(
                icon_button("note-add", IconName::Plus, "new")
                    .on_click(cx.listener(|this, _, w, cx| this.create(this.bucket, w, cx))),
            )
            .when(keywake_platform::CAN_PIN, |r| {
                let pin = keywake_platform::is_pinned(ui::native_id(w));
                r.child(ui::control(
                    ui::Control::Pin,
                    pin,
                    cx.listener(move |_, _, w, cx| {
                        keywake_platform::pin(ui::native_id(w), !pin);
                        cx.notify();
                    }),
                ))
            })
            .child(ui::control(ui::Control::Close, false, |_, w, _| {
                w.remove_window()
            }))
    }
}
