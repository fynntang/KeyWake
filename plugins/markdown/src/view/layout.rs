use super::*;

fn row() -> Div {
    div().flex().items_center()
}
fn line() -> Div {
    row()
        .w_full()
        .flex_none()
        .border_b_1()
        .border_color(rgb(0xe5ebef))
        .px(px(8.))
        .gap(px(3.))
}

fn tool(key: &'static str, icon: IconName) -> Stateful<Div> {
    let button = row()
        .id(key)
        .role(Role::Button)
        .aria_label(t(key))
        .accessibility_id(key)
        .relative()
        .justify_center()
        .size(px(28.))
        .flex_none()
        .rounded_md()
        .cursor_pointer()
        .text_color(rgb(0x506071))
        .hover(|s| s.bg(rgb(0xe1f1ed)).text_color(rgb(0x007263)))
        .child(editor_icon(icon).with_size(px(16.)));
    ui::with_hint(button, t(key))
}

fn action_button(
    key: &'static str,
    icon: IconName,
    action: Action,
    cx: &Context<Notes>,
) -> Stateful<Div> {
    tool(key, icon).on_click(cx.listener(move |this, _, w, cx| this.act(action, w, cx)))
}

fn menu_item(view: &WeakEntity<Notes>, label: &'static str, action: Action) -> PopupMenuItem {
    let weak = view.clone();
    PopupMenuItem::new(t(label)).on_click(move |_, w, cx| {
        let _ = weak.update(cx, |this, cx| this.act(action, w, cx));
    })
}

fn context(
    menu: PopupMenu,
    view: &WeakEntity<Notes>,
    id: u64,
    parent: Option<u64>,
    folder: bool,
) -> PopupMenu {
    menu.item(menu_item(view, "note", Action::New(parent)))
        .item(menu_item(view, "folder", Action::Folder(parent)))
        .separator()
        .item(menu_item(view, "import", Action::Import(parent)))
        .item(menu_item(
            view,
            if folder { "export_folder" } else { "export" },
            Action::Export(id),
        ))
        .separator()
        .item(menu_item(view, "rename", Action::Rename(id)))
        .item(menu_item(view, "delete", Action::Delete(id)))
}

impl Notes {
    fn tree(&self, w: &Window, cx: &Context<Self>) -> Div {
        let width = (f32::from(w.viewport_size().width) * 0.28).clamp(166., 246.);
        let query = self.search.read(cx).value();
        let rows = self.book.rows(&query);
        let collapsed = self
            .book
            .entries
            .iter()
            .all(|e| e.body.is_some() || e.folded);
        let buttons = line()
            .h(px(36.))
            .justify_between()
            .when(self.book.entries.iter().any(|e| e.body.is_none()), |d| {
                d.child(action_button(
                    if collapsed { "expand" } else { "collapse" },
                    if collapsed {
                        IconName::ChevronsUpDown
                    } else {
                        IconName::ChevronsDownUp
                    },
                    Action::Collapse,
                    cx,
                ))
            })
            .child(div().flex_1())
            .child(action_button(
                "import",
                IconName::FileUp,
                Action::Import(None),
                cx,
            ))
            .child(action_button(
                "folder",
                IconName::FolderPlus,
                Action::Folder(None),
                cx,
            ))
            .child(action_button(
                "note",
                IconName::FilePlus,
                Action::New(None),
                cx,
            ));
        let list = div()
            .id("tree")
            .min_h_0()
            .flex_1()
            .overflow_y_scrollbar()
            .p(px(6.))
            .when(rows.is_empty(), |d| {
                d.child(
                    div()
                        .p(px(7.))
                        .text_color(rgb(0x637385))
                        .text_size(px(12.))
                        .child(t(if query.is_empty() {
                            "empty"
                        } else {
                            "no_result"
                        })),
                )
            })
            .children(rows.into_iter().filter_map(|(id, depth)| {
                let e = self.book.entry(id)?;
                let folder = e.body.is_none();
                let parent = if folder { Some(id) } else { e.parent };
                let weak = cx.weak_entity();
                let selected = self.book.active == Some(id);
                let glyph = if !folder {
                    IconName::FileText
                } else if e.folded {
                    IconName::ChevronRight
                } else {
                    IconName::ChevronDown
                };
                Some(
                    row()
                        .id(("note-row", id))
                        .w_full()
                        .min_w_0()
                        .h(px(31.))
                        .gap(px(6.))
                        .rounded_md()
                        .pl(px(7. + depth as f32 * 11.))
                        .pr(px(5.))
                        .cursor_pointer()
                        .text_size(px(13.))
                        .when_else(
                            selected,
                            |d| {
                                d.bg(rgb(0xdff3ee))
                                    .text_color(rgb(0x007263))
                                    .font_weight(FontWeight::SEMIBOLD)
                            },
                            |d| d.hover(|s| s.bg(rgb(0xe8edef))),
                        )
                        .child(Icon::new(glyph).with_size(px(15.)))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .child(if e.title.trim().is_empty() {
                                    t("untitled").to_string()
                                } else {
                                    e.title.clone()
                                }),
                        )
                        .on_click(cx.listener(move |this, _, w, cx| this.select(id, w, cx)))
                        .context_menu(move |menu, _, _| context(menu, &weak, id, parent, folder)),
                )
            }));
        div()
            .flex()
            .flex_col()
            .h_full()
            .flex_none()
            .w(px(width))
            .bg(rgb(0xf7f9fa))
            .border_r_1()
            .border_color(rgb(0xe5ebef))
            .when(!keywake_sdk::header_active(), |d| {
                d.child(
                    row()
                        .h(px(44.))
                        .flex_none()
                        .px(px(9.))
                        .child(Input::new(&self.search).small().cleanable(true)),
                )
            })
            .child(buttons)
            .child(list)
    }

    fn header(&self, cx: &Context<Self>) -> Div {
        let weak = cx.weak_entity();
        let note = self.book.active;
        let size = self.book.font;
        let menu = Button::new("more")
            .small()
            .ghost()
            .icon(Icon::new(IconName::Ellipsis))
            .accessibility_label(t("more"))
            .dropdown_menu(move |menu, _, _| {
                let menu = menu
                    .item(menu_item(&weak, "toolbar", Action::Toolbar))
                    .item(menu_item(&weak, "larger", Action::Size(1)).disabled(size >= 24))
                    .item(menu_item(&weak, "smaller", Action::Size(-1)).disabled(size <= 12))
                    .separator()
                    .item(menu_item(&weak, "import", Action::Import(None)));
                if let Some(id) = note {
                    menu.item(menu_item(&weak, "export", Action::Export(id)))
                        .separator()
                        .item(menu_item(&weak, "delete", Action::Delete(id)))
                } else {
                    menu
                }
            });
        line()
            .h(px(44.))
            .child(action_button(
                "sidebar",
                IconName::PanelLeft,
                Action::Sidebar,
                cx,
            ))
            .child(div().flex_1().min_w_0().when(note.is_some(), |d| {
                d.child(
                    Input::new(&self.fields.title)
                        .appearance(false)
                        .font_weight(FontWeight::SEMIBOLD),
                )
            }))
            .when(!self.sidebar, |d| {
                d.child(action_button(
                    "note",
                    IconName::FilePlus,
                    Action::New(None),
                    cx,
                ))
            })
            .when(note.is_some(), |d| {
                d.child(if self.book.preview {
                    action_button("write", IconName::Pencil, Action::Preview, cx)
                } else {
                    action_button("read", IconName::Eye, Action::Preview, cx)
                })
            })
            .child(menu)
    }

    fn toolbar(&self, cx: &Context<Self>) -> Div {
        line().h(px(36.)).gap(px(1.)).children(
            [
                ("heading", IconName::Heading2),
                ("bold", IconName::Bold),
                ("italic", IconName::Italic),
                ("strike", IconName::Strikethrough),
                ("list", IconName::List),
                ("todo", IconName::ListTodo),
                ("quote", IconName::Quote),
                ("link", IconName::Link),
                ("code", IconName::Code),
                ("table", IconName::Table),
            ]
            .map(|(key, icon)| {
                tool(key, icon).on_click(cx.listener(move |this, _, w, cx| this.insert(key, w, cx)))
            }),
        )
    }

    fn overlay(&self, dialog: &Dialog, cx: &Context<Self>) -> Div {
        let delete = matches!(dialog.action, Action::Delete(_));
        let heading = match dialog.action {
            Action::Folder(_) => "folder",
            Action::Delete(_) => "delete",
            _ => "rename",
        };
        let card = div()
            .w(px(328.))
            .p(px(17.))
            .rounded_lg()
            .bg(rgb(0xffffff))
            .shadow_md()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .mb(px(12.))
                    .child(t(heading)),
            )
            .when_else(
                delete,
                |d| {
                    d.child(div().truncate().child(dialog.name.read(cx).value()))
                        .child(
                            div()
                                .mt(px(7.))
                                .text_color(rgb(0xa63230))
                                .child(t("delete_prompt")),
                        )
                },
                |d| d.child(Input::new(&dialog.name)),
            )
            .when_some(self.error, |d, err| {
                d.child(
                    div()
                        .mt(px(6.))
                        .text_color(rgb(0xa63230))
                        .child(message(err)),
                )
            })
            .child(
                row()
                    .justify_end()
                    .mt(px(14.))
                    .gap(px(8.))
                    .child(
                        Button::new("cancel")
                            .small()
                            .label(t("cancel"))
                            .on_click(cx.listener(|this, _, w, cx| this.cancel(w, cx))),
                    )
                    .child(
                        Button::new("confirm")
                            .small()
                            .primary()
                            .label(t(if delete { "delete" } else { "okay" }))
                            .on_click(cx.listener(|this, _, w, cx| this.submit(w, cx))),
                    ),
            );
        row()
            .absolute()
            .inset_0()
            .justify_center()
            .occlude()
            .bg(gpui_kit::rgba(0x12203050))
            .child(card)
    }

    fn content(&mut self, cx: &Context<Self>) -> Div {
        let page = div().flex_1().min_h_0().w_full();
        if self.book.active.is_none() {
            return page
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(12.))
                .child(t("empty"))
                .child(
                    Button::new("empty-note")
                        .primary()
                        .label(t("note"))
                        .on_click(cx.listener(|this, _, w, cx| this.act(Action::New(None), w, cx))),
                );
        }
        if self.book.preview {
            return page.flex().child(self.reader(cx));
        }
        let size = self.book.font as f32;
        page.flex().justify_center().py(px(7.)).px(px(12.)).child(
            div().max_w(px(780.)).w_full().h_full().child(
                Textarea::new(&self.fields.body)
                    .appearance(false)
                    .h(relative(1.))
                    .aria_label(t("edit_prompt"))
                    .font_family(if cfg!(windows) {
                        "Consolas"
                    } else {
                        "monospace"
                    })
                    .text_size(px(size))
                    .line_height(px(size * 1.75))
                    .text_color(rgb(0x223142)),
            ),
        )
    }
}

impl Render for Notes {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = ui::frame()
            .relative()
            .min_h_0()
            .flex_1()
            .bg(rgb(0xffffff))
            .track_focus(&self.surface)
            .capture_key_down(cx.listener(Self::key));
        if self.store.is_none() {
            return root.child(
                div()
                    .m_auto()
                    .px(px(18.))
                    .child(message(self.error.unwrap_or(Error::Storage))),
            );
        }
        let count = self
            .book
            .current()
            .and_then(|e| e.body.as_ref())
            .map_or(0, |s| s.chars().count());
        let footer = row()
            .min_h(px(24.))
            .w_full()
            .gap(px(10.))
            .px(px(13.))
            .py(px(3.))
            .text_size(px(11.))
            .text_color(rgb(0x637385))
            .when_else(
                self.error.is_some(),
                |d| {
                    d.text_color(rgb(0xa63230))
                        .child(message(self.error.unwrap()))
                },
                |d| {
                    d.child(t(self.notice.unwrap_or(if self.dirty {
                        "saving"
                    } else {
                        "saved"
                    })))
                    .child(div().flex_1())
                    .child(t("chars").replace("{n}", &count.to_string()))
                    .child(format!("{} px", self.book.font))
                },
            );
        let editor = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .child(self.header(cx))
            .when(self.book.toolbar && self.book.active.is_some(), |d| {
                d.child(self.toolbar(cx))
            })
            .child(self.content(cx))
            .child(footer);
        root.child(
            div()
                .size_full()
                .flex()
                .when(self.sidebar, |d| d.child(self.tree(w, cx)))
                .child(editor),
        )
        .when_some(self.dialog.as_ref(), |d, dialog| {
            d.child(self.overlay(dialog, cx))
        })
    }
}
