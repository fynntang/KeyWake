use super::*;

fn row() -> Div {
    div().flex().items_center().gap(px(7.))
}
fn muted() -> Div {
    div()
        .text_size(px(12.))
        .text_color(rgb(0x637385))
        .line_height(px(18.))
}
fn icon(name: IconName) -> Icon {
    Icon::new(name).with_size(px(15.))
}
fn action(id: impl Into<ElementId>, name: IconName, key: &str) -> Button {
    Button::new(id)
        .small()
        .ghost()
        .icon(name)
        .accessibility_label(t(key))
        .tooltip(t(key))
}
fn button(key: &'static str) -> Button {
    Button::new(key)
        .small()
        .ghost()
        .label(t(key))
        .accessibility_label(t(key))
}
fn time(seconds: u64) -> String {
    i64::try_from(seconds)
        .ok()
        .and_then(|n| jiff::Timestamp::from_second(n).ok())
        .map(|v| {
            jiff::tz::TimeZone::system()
                .to_datetime(v)
                .strftime("%m-%d  %H:%M")
                .to_string()
        })
        .unwrap_or_default()
}
fn label(filter: Filter) -> (&'static str, IconName) {
    match filter {
        Filter::All => ("all", IconName::Inbox),
        Filter::Text => ("text", IconName::FileText),
        Filter::Images => ("images", IconName::GalleryVerticalEnd),
        Filter::Files => ("files", IconName::Folder),
        Filter::Favorites => ("favorites", IconName::Star),
    }
}

impl Board {
    fn header(&self, cx: &Context<Self>) -> Div {
        let active = self.recording();
        let state = if active {
            "recording"
        } else if !self.authorized() || self.history.is_err() || self.backend.is_none() {
            "stopped"
        } else {
            "paused"
        };
        let color = if active { 0x087d70 } else { 0x637385 };
        row()
            .h(px(47.))
            .px(px(15.))
            .flex_none()
            .when_some(self.query.as_ref(), |r, query| {
                r.child(icon(IconName::Search).text_color(rgb(0x637385)))
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(query)
                                .aria_label(t("search"))
                                .appearance(false)
                                .cleanable(true),
                        ),
                    )
            })
            .when(self.query.is_none(), |r| r.child(div().flex_1()))
            .child(
                row()
                    .flex_none()
                    .gap(px(5.))
                    .child(div().size(px(6.)).rounded_full().bg(rgb(color)))
                    .child(muted().text_color(rgb(color)).child(t(state)))
                    .when(
                        self.authorized() && self.history.is_ok() && self.backend.is_some(),
                        |r| {
                            let (glyph, label) = if active {
                                (IconName::Pause, "pause")
                            } else {
                                (IconName::Play, "resume")
                            };
                            r.child(
                                action("toggle-recording", glyph, label)
                                    .on_click(cx.listener(|this, _, _, cx| this.toggle(cx))),
                            )
                        },
                    ),
            )
            .child(
                action("settings", IconName::Settings2, "settings").on_click(|_, _, _| {
                    keywake_sdk::open_plugin_settings();
                }),
            )
    }

    fn locked_panel(&self, cx: &Context<Self>) -> Div {
        let (headline, message, button_key) = if !self.privacy.available() {
            ("unavailable", "no_monitor", None)
        } else if self.legacy {
            if self.authorized {
                ("legacy", "migration_details", Some("migrate"))
            } else {
                ("legacy", "migration_permission", None)
            }
        } else if let Err(e) = self.history {
            ("unavailable", error(e), None)
        } else {
            ("locked", "verify_details", Some("unlock"))
        };
        div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .px(px(24.))
            .gap(px(12.))
            .text_center()
            .child(
                Icon::new(IconName::Inbox)
                    .with_size(px(28.))
                    .text_color(rgb(0x087d70)),
            )
            .child(div().font_weight(FontWeight::SEMIBOLD).child(t(headline)))
            .child(muted().max_w(px(320.)).child(t(message)))
            .when_some(button_key, |d, key| {
                d.child(
                    Button::new(key)
                        .label(t(if self.privacy.pending {
                            "verifying"
                        } else {
                            key
                        }))
                        .accessibility_label(t(key))
                        .custom(
                            ButtonCustomVariant::new(cx)
                                .color(rgb(0xdff3ee).into())
                                .foreground(rgb(0x006c60).into())
                                .hover(rgb(0xdaefea).into())
                                .active(rgb(0xdfeae9).into()),
                        )
                        .disabled(self.privacy.pending)
                        .on_click(cx.listener(|this, _, w, cx| this.unlock(w, cx))),
                )
            })
            .when_some(self.privacy.problem, |d, p| {
                d.child(muted().max_w(px(320.)).child(t(p)))
            })
    }

    fn tabs(&self, w: &Window, cx: &Context<Self>) -> Div {
        let compact = w.viewport_size().width < px(520.);
        let mut tabs = row()
            .h(px(40.))
            .flex_none()
            .px(px(if compact { 4. } else { 10. }))
            .gap(px(2.))
            .border_b_1()
            .border_color(rgb(0xe5ebef));
        for filter in FILTERS {
            let (key, glyph) = label(filter);
            let count = self
                .items()
                .iter()
                .filter(|c| c.matches(filter, ""))
                .count();
            let active = self.filter == filter;
            let name = t(key);
            tabs = tabs.child(
                row()
                    .id(key)
                    .role(Role::Button)
                    .aria_label(name)
                    .aria_selected(active)
                    .cursor_pointer()
                    .h(px(30.))
                    .flex_auto()
                    .justify_center()
                    .gap(px(if compact { 3. } else { 5. }))
                    .rounded_md()
                    .text_size(px(if compact { 11.5 } else { 13. }))
                    .line_height(px(18.))
                    .whitespace_nowrap()
                    .text_color(rgb(0x637385))
                    .when(active, |r| r.bg(rgb(0xdff3ee)).text_color(rgb(0x006c60)))
                    .when(!active, |r| r.hover(|s| s.bg(rgb(0xe1f1ed))))
                    .child(Icon::new(glyph).with_size(px(if compact { 13. } else { 15. })))
                    .child(name)
                    .child(count.to_string())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.filter = filter;
                        this.reset(cx);
                    })),
            );
        }
        tabs
    }

    fn entry(&self, clip: &Clip, index: usize, cx: &Context<Self>) -> Div {
        let id = clip.id;
        let expanded = self.expanded.contains(&id);
        let selected = self.selected.iter().position(|v| *v == id);
        let cursor = self.cursor == index;
        let chosen = selected.is_some() || (self.selected.is_empty() && cursor);
        let (body, info, long) = match &clip.content {
            Content::Text(text) => {
                let n = text.chars().count();
                let long = n > 56 || text.lines().count() > 2;
                let preview = if expanded {
                    text.clone()
                } else {
                    text.chars().take(180).collect()
                };
                (
                    div()
                        .line_height(px(20.))
                        .when(!expanded, |d| d.line_clamp(2))
                        .child(preview),
                    format!("{n} {}", t("chars")),
                    long,
                )
            }
            Content::Files(paths) => {
                let mut body = div();
                for path in paths.iter().take(if expanded { paths.len() } else { 2 }) {
                    let name = if expanded {
                        path.as_str()
                    } else {
                        path.rsplit(['\\', '/']).next().unwrap_or(path)
                    };
                    body = body.child(
                        row()
                            .child(icon(IconName::File).text_color(rgb(0x637385)))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .when(!expanded, |d| d.truncate())
                                    .child(name.to_owned()),
                            ),
                    );
                }
                (body, format!("{} {}", paths.len(), t("file_count")), true)
            }
            Content::Image(pic) => {
                let mut body = div().flex().justify_center().items_center();
                if let Some(image) = self.pictures.get(&id) {
                    body = body.child(
                        img(image.clone())
                            .w_full()
                            .h(px(if expanded { 192. } else { 68. }))
                            .object_fit(ObjectFit::Contain),
                    );
                } else {
                    body = body.child(t("invalid"));
                }
                (body, format!("{} × {}", pic.width, pic.height), true)
            }
        };
        let trigger = div()
            .id(("clip", id))
            .role(Role::Button)
            .aria_label(t("select"))
            .aria_selected(chosen)
            .flex_1()
            .min_w_0()
            .cursor_pointer()
            .child(body)
            .child(
                row()
                    .mt(px(4.))
                    .child(muted().child(time(clip.time)))
                    .child(div().flex_1())
                    .child(muted().child(info)),
            )
            .on_click(cx.listener(move |this, e: &ClickEvent, w, cx| {
                this.choose(id, e.modifiers().shift || e.modifiers().control, w, cx);
                if e.click_count() == 2 {
                    this.copy(true, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _, w, cx| {
                    if !this.selected.contains(&id) {
                        this.choose(id, false, w, cx);
                    }
                    this.panel = Panel::Actions;
                    cx.stop_propagation();
                    cx.notify();
                }),
            );
        let star = action(
            ("star", id),
            if clip.favorite {
                IconName::StarFill
            } else {
                IconName::Star
            },
            if clip.favorite {
                "unfavorite"
            } else {
                "favorite"
            },
        )
        .on_click(cx.listener(move |this, _, _, cx| this.change(cx, |h| h.favorite(id))));
        row()
            .w_full()
            .py(px(6.))
            .pl(px(8.))
            .pr(px(5.))
            .gap(px(9.))
            .rounded(px(7.))
            .border_1()
            .border_color(rgb(0xe5ebef))
            .bg(rgb(0xffffff))
            .when(chosen, |d| d.bg(rgb(0xeaf7f3)).border_color(rgb(0x087d70)))
            .when(cursor && !chosen, |d| d.border_color(rgb(0x718390)))
            .when(!chosen, |d| d.hover(|s| s.bg(rgb(0xedf4f3))))
            .child(
                div()
                    .id(("mark", id))
                    .role(Role::Button)
                    .aria_label(t("select_more"))
                    .aria_selected(selected.is_some())
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(21.))
                    .flex_none()
                    .cursor_pointer()
                    .rounded_md()
                    .text_size(px(12.))
                    .text_color(rgb(0x758393))
                    .when(selected.is_some(), |d| {
                        d.bg(rgb(0x087d70)).text_color(rgb(0xffffff))
                    })
                    .child((selected.unwrap_or(index) + 1).to_string())
                    .on_click(cx.listener(move |this, _, w, cx| this.choose(id, true, w, cx))),
            )
            .child(trigger)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(star)
                    .when(long, |d| {
                        d.child(
                            action(
                                ("expand", id),
                                if expanded {
                                    IconName::ChevronUp
                                } else {
                                    IconName::ChevronDown
                                },
                                if expanded { "collapse" } else { "expand" },
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    if !this.expanded.remove(&id) {
                                        this.expanded.insert(id);
                                    }
                                    cx.notify();
                                },
                            )),
                        )
                    }),
            )
    }

    fn empty(&self) -> Div {
        let (headline, message) = if let Err(err) = self.history {
            ("unavailable", error(err))
        } else if self.backend.is_none() {
            ("unavailable", "unsupported")
        } else if !self.items().is_empty() || self.filter != Filter::All {
            ("no_match", "try_search")
        } else if self.recording() {
            ("waiting", "")
        } else {
            ("empty", "")
        };
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .flex_col()
            .gap(px(9.))
            .px(px(30.))
            .child(
                Icon::new(IconName::Inbox)
                    .with_size(px(28.))
                    .text_color(rgb(0x087d70)),
            )
            .child(div().font_weight(FontWeight::SEMIBOLD).child(t(headline)))
            .when(!message.is_empty(), |d| {
                d.child(muted().text_center().max_w(px(390.)).child(t(message)))
            })
    }

    fn footer(&self, narrow: bool, cx: &Context<Self>) -> Div {
        let footer = row()
            .flex_none()
            .border_t_1()
            .border_color(rgb(0xe5ebef))
            .px(px(12.))
            .min_h(px(43.))
            .py(px(6.))
            .when(narrow, |d| d.flex_wrap().justify_end().gap(px(4.)));
        if self.panel == Panel::Confirm {
            return footer
                .child(
                    muted()
                        .when(narrow, |d| d.w_full())
                        .when(!narrow, |d| d.flex_1())
                        .child(t("confirm")),
                )
                .child(button("cancel").on_click(cx.listener(|this, _, _, cx| {
                    this.panel = Panel::None;
                    cx.notify();
                })))
                .child(
                    button("keep").on_click(
                        cx.listener(|this, _, _, cx| this.change(cx, |h| h.clear(false))),
                    ),
                )
                .child(
                    button("clear_all")
                        .on_click(cx.listener(|this, _, _, cx| this.change(cx, |h| h.clear(true)))),
                );
        }
        let ids = self.targets(cx);
        let empty = ids.is_empty();
        let key = if ids.len() > 1 { "merge" } else { "copy" };
        let notice = if let Some(msg) = self.notice {
            t(msg).to_owned()
        } else if !self.selected.is_empty() {
            format!("{}  {}", t("selected"), self.selected.len())
        } else {
            t("hint").to_owned()
        };
        footer
            .child(
                muted()
                    .when(narrow && self.notice.is_some(), |d| d.w_full())
                    .when(!narrow || self.notice.is_none(), |d| d.flex_1())
                    .min_w_0()
                    .child(notice),
            )
            .child(
                action("clear", IconName::CircleX, "clear")
                    .disabled(self.items().is_empty())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.panel = Panel::Confirm;
                        cx.notify();
                    })),
            )
            .child(
                action("remove", IconName::Delete, "delete")
                    .disabled(empty)
                    .on_click(cx.listener(|this, _, _, cx| this.delete(cx))),
            )
            .child(
                Button::new("copy")
                    .small()
                    .icon(IconName::Copy)
                    .label(t(key))
                    .custom(
                        ButtonCustomVariant::new(cx)
                            .color(rgb(0xdff3ee).into())
                            .foreground(rgb(0x006c60).into())
                            .hover(rgb(0xdaefea).into())
                            .active(rgb(0xdfeae9).into()),
                    )
                    .disabled(empty || self.backend.is_none())
                    .on_click(cx.listener(|this, _, _, cx| this.copy(false, cx))),
            )
    }

    fn menu(&self, cx: &Context<Self>) -> Div {
        let menu = row()
            .flex_wrap()
            .px(px(14.))
            .py(px(6.))
            .bg(rgb(0xedf4f3))
            .flex_none();
        let mut menu = menu.child(
            button("copy_action").on_click(cx.listener(|this, _, _, cx| this.copy(false, cx))),
        );
        if let [id] = self.selected.as_slice() {
            let id = *id;
            let favorite = self.items().iter().any(|c| c.id == id && c.favorite);
            menu = menu.child(
                button(if favorite { "unfavorite" } else { "favorite" }).on_click(
                    cx.listener(move |this, _, _, cx| this.change(cx, |h| h.favorite(id))),
                ),
            );
        }
        menu.child(button("delete").on_click(cx.listener(|this, _, _, cx| this.delete(cx))))
            .child(div().flex_1())
            .child(button("cancel").on_click(cx.listener(|this, _, _, cx| {
                this.panel = Panel::None;
                cx.notify();
            })))
    }
}

impl Render for Board {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.check_lock(cx);
        let frame = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::key))
            .child(self.header(cx));
        if self.query.is_none() {
            return frame.child(self.locked_panel(cx));
        }
        let ids = self.visible(cx);
        let narrow = w.viewport_size().width < px(480.);
        if let Ok(history) = &self.history {
            for clip in history.items() {
                if let Content::Image(pic) = &clip.content
                    && ids.contains(&clip.id)
                    && !self.pictures.contains_key(&clip.id)
                    && let Ok(png) = pic.thumbnail(640, 380)
                {
                    self.pictures
                        .insert(clip.id, Arc::new(Image::from_bytes(ImageFormat::Png, png)));
                }
            }
        }
        let mut list = div()
            .id("history")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .px(px(9.))
            .py(px(3.));
        if ids.is_empty() {
            list = list.child(self.empty());
        }
        for (index, clip) in self
            .items()
            .iter()
            .filter(|c| ids.contains(&c.id))
            .enumerate()
        {
            list = list.child(div().py(px(2.)).child(self.entry(clip, index, cx)));
        }
        frame
            .child(self.tabs(w, cx))
            .child(list.scrollbar(&self.scroll, ScrollbarAxis::Vertical))
            .when(self.panel == Panel::Actions, |d| d.child(self.menu(cx)))
            .child(self.footer(narrow, cx))
    }
}
