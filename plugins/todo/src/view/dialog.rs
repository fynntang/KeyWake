use super::*;

enum Mode {
    New,
    Task(Item),
    Group(Option<Group>),
}

pub(super) struct Dialog {
    mode: Mode,
    pub(super) title: Entity<InputState>,
    pub(super) body: Entity<TextareaState>,
    pub(super) bucket: Bucket,
    pub(super) split: Split,
    pub(super) confirming: bool,
}

impl Dialog {
    pub(super) fn focus(&self, w: &mut Window, cx: &mut Context<Todo>) {
        if matches!(self.mode, Mode::New) {
            self.body.update(cx, |s, cx| s.focus(w, cx));
        } else {
            self.title.update(cx, |s, cx| s.focus(w, cx));
        }
    }

    pub(super) fn composing(&self, cx: &App) -> bool {
        self.title.read(cx).is_composing() || self.body.read(cx).is_composing()
    }
}

impl Todo {
    fn show(&mut self, mode: Mode, bucket: Bucket, w: &mut Window, cx: &mut Context<Self>) {
        let (title, note) = match &mode {
            Mode::Task(item) => (item.title.clone(), item.note.clone()),
            Mode::Group(Some(g)) => (g.name.clone(), String::new()),
            _ => Default::default(),
        };
        let title = cx.new(|cx| InputState::new(w, cx).default_value(title));
        let body = cx.new(|cx| TextareaState::new(w, cx).default_value(note));
        cx.observe(&body, |_, _, cx| cx.notify()).detach();
        cx.subscribe_in(&title, w, |this, _, e: &InputEvent, w, cx| {
            if matches!(e, InputEvent::PressEnter { .. }) {
                this.submit(w, cx);
            }
        })
        .detach();
        let dialog = Dialog {
            mode,
            title,
            body,
            bucket,
            split: Split::Lines,
            confirming: false,
        };
        dialog.focus(w, cx);
        self.dialog = Some(dialog);
        self.error = None;
        cx.notify();
    }

    pub(super) fn create(&mut self, bucket: Bucket, w: &mut Window, cx: &mut Context<Self>) {
        self.show(Mode::New, bucket, w, cx);
    }

    pub(super) fn edit(&mut self, item: Item, w: &mut Window, cx: &mut Context<Self>) {
        let bucket = item.group.map(Bucket::Group).unwrap_or(Bucket::Pending);
        self.show(Mode::Task(item), bucket, w, cx);
    }

    pub(super) fn edit_group(
        &mut self,
        group: Option<Group>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show(Mode::Group(group), self.bucket, w, cx);
    }

    pub(super) fn cancel(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.error = None;
        if let Some(dialog) = &mut self.dialog
            && dialog.confirming
        {
            dialog.confirming = false;
            dialog.focus(w, cx);
        } else {
            self.dialog = None;
            self.focus_body(w, cx);
        }
        cx.notify();
    }

    pub(super) fn submit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.dialog.take() else { return };
        if d.composing(cx) || d.confirming {
            self.dialog = Some(d);
            return;
        }
        let title = d.title.read(cx).value();
        let body = d.body.read(cx).value();
        if !self.change(cx, |list| match &d.mode {
            Mode::New => list.add(&body, d.bucket, d.split),
            Mode::Task(item) => list.edit(item, &title, &body, d.bucket.group()),
            Mode::Group(group) => list.save_group(group.as_ref(), &title),
        }) {
            self.dialog = Some(d);
            return;
        }
        if !self.sticky {
            if matches!(d.mode, Mode::Group(None)) {
                if let Ok(list) = &self.shared.read(cx).list
                    && let Some(g) = list.groups().last()
                {
                    self.bucket = Bucket::Group(g.id);
                }
            } else if matches!(d.mode, Mode::New) {
                self.bucket = d.bucket;
            }
        }
        self.clear_query(w, cx);
    }

    pub(super) fn delete(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(mut d) = self.dialog.take() else {
            return;
        };
        if !d.confirming {
            d.confirming = true;
            self.dialog = Some(d);
            self.error = None;
            cx.notify();
            return;
        }
        if self.change(cx, |list| match &d.mode {
            Mode::Task(item) => list.remove(item),
            Mode::Group(Some(group)) => list.remove_group(group),
            _ => Err(Error::Conflict),
        }) {
            self.clear_query(w, cx);
        } else {
            self.dialog = Some(d);
        }
    }

    pub(super) fn overlay(&self, d: &Dialog, list: &List, w: &Window, cx: &Context<Self>) -> Div {
        let new = matches!(d.mode, Mode::New);
        let groups = matches!(d.mode, Mode::Group(_));
        let deletable = matches!(d.mode, Mode::Task(_) | Mode::Group(Some(_)));
        let heading = match d.mode {
            Mode::New => "new",
            Mode::Task(_) => "edit",
            Mode::Group(None) => "add_group",
            Mode::Group(Some(_)) => "edit_group",
        };
        let mut content = div().p(px(16.)).child(
            div()
                .mb(px(10.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(16.))
                .child(t(heading)),
        );
        if d.confirming {
            content = content
                .child(div().mb(px(8.)).truncate().child(d.title.read(cx).value()))
                .child(t(if groups {
                    "confirm_group"
                } else {
                    "confirm_delete"
                }));
        } else {
            if !groups {
                let options = list::buckets(list)
                    .filter(|b| new || *b != Bucket::Done)
                    .map(|bucket| {
                        let name = if !new && bucket == Bucket::Pending {
                            t("none").into()
                        } else {
                            list::name(list, bucket)
                        };
                        div()
                            .id(format!("choice-{bucket:?}"))
                            .flex_none()
                            .max_w(px(180.))
                            .truncate()
                            .px(px(9.))
                            .py(px(5.))
                            .cursor_pointer()
                            .rounded(px(5.))
                            .text_size(px(13.))
                            .when(d.bucket == bucket, |r| {
                                r.bg(rgb(0xdff3ee)).text_color(rgb(0x006c60))
                            })
                            .hover(|s| s.bg(rgb(0xe1f1ed)))
                            .child(name)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(d) = &mut this.dialog {
                                    d.bucket = bucket;
                                }
                                cx.notify();
                            }))
                    });
                content = content.child(
                    row()
                        .h(px(38.))
                        .children(options)
                        .overflow_x_scrollbar()
                        .id("choose-group"),
                );
            }
            if !new {
                content = content.child(
                    div()
                        .mb(px(8.))
                        .child(Input::new(&d.title).aria_label(t(heading))),
                );
            }
            if !groups {
                content = content
                    .child(
                        div()
                            .text_color(rgb(0x637385))
                            .text_size(px(12.))
                            .mb(px(5.))
                            .child(t(if new { "input" } else { "notes" })),
                    )
                    .child(
                        Textarea::new(&d.body)
                            .h(px(if new {
                                (f32::from(w.viewport_size().height) - 208.).clamp(110., 164.)
                            } else {
                                96.
                            }))
                            .aria_label(t(if new { "input" } else { "notes" })),
                    );
            }
            if new {
                let n = parse(&d.body.read(cx).value(), d.split).len();
                let choices = [(Split::Lines, "lines"), (Split::Paragraphs, "paragraphs")].map(
                    |(mode, key)| {
                        text_button(key, key)
                            .ghost()
                            .when(mode == d.split, |b| {
                                b.bg(rgb(0xeaf7f3)).text_color(rgb(0x006c60))
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(d) = &mut this.dialog {
                                    d.split = mode;
                                }
                                cx.notify();
                            }))
                    },
                );
                content = content.child(
                    row().mt(px(6.)).flex_wrap().children(choices).child(
                        div()
                            .text_size(px(12.))
                            .text_color(rgb(0x006c60))
                            .child(t("count").replace("{n}", &n.to_string())),
                    ),
                );
            }
        }
        let bar = row()
            .mt(px(10.))
            .when(deletable && !d.confirming, |r| {
                r.child(
                    text_button("remove", "delete")
                        .ghost()
                        .text_color(rgb(0xa53c1e))
                        .on_click(cx.listener(|this, _, w, cx| this.delete(w, cx))),
                )
            })
            .child(div().flex_1())
            .child(
                text_button("cancel", "cancel")
                    .ghost()
                    .on_click(cx.listener(|this, _, w, cx| this.cancel(w, cx))),
            )
            .child(if d.confirming {
                text_button("confirm-delete", "delete")
                    .danger()
                    .on_click(cx.listener(|this, _, w, cx| this.delete(w, cx)))
            } else {
                text_button("save", if new { "add" } else { "save" })
                    .primary()
                    .on_click(cx.listener(|this, _, w, cx| this.submit(w, cx)))
            });
        let width = (f32::from(w.viewport_size().width) - 24.).min(508.);
        div()
            .absolute()
            .inset_0()
            .occlude()
            .bg(gpui_kit::rgba(0x10172170))
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .bg(rgb(0xffffff))
                    .w(px(width))
                    .max_h(relative(0.96))
                    .rounded(px(10.))
                    .shadow_lg()
                    .child(
                        content
                            .when_some(self.error, |s, e| s.child(error_label(e)))
                            .child(bar),
                    )
                    .overflow_y_scrollbar()
                    .id("task-dialog"),
            )
    }
}
