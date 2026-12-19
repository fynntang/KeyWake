use super::*;
use gpui_kit::{
    component::{Icon, IconName, Sizable},
    prelude::*,
};

impl Launcher {
    fn key(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(field) = self.active.as_ref().and_then(|a| a.header.as_ref()) {
            let state = field.read(cx);
            if state.is_composing() {
                return;
            }
            if event.keystroke.key == "f"
                && event.keystroke.modifiers == Modifiers::secondary_key(cx)
            {
                field.update(cx, |s, cx| s.focus(w, cx));
                cx.stop_propagation();
                return;
            }
            if event.keystroke.key == "escape" && !state.value().is_empty() {
                field.update(cx, |s, cx| s.set_value("", w, cx));
                cx.stop_propagation();
                return;
            }
        }
        if self.active.is_some() && ui::detach_key(event, cx) {
            cx.stop_propagation();
            if !event.is_held {
                self.detach(w);
            }
            return;
        }
        if self.search.read(cx).is_composing() {
            return;
        }
        let count = self.result_count(cx);
        let key = event.keystroke.key.as_str();
        let home = self.home_visible(cx);
        if self.content.editor.is_some() {
            if key == "escape" {
                self.content.editor = None;
                self.present(w, cx);
                cx.stop_propagation();
            }
            return;
        }
        if self.local.peek.is_some() && key == "escape" {
            self.local.clear_peek();
            self.present(w, cx);
            self.scroll
                .scroll_to_item(self.search_row(home::columns(w.viewport_size().width.into()), cx));
            cx.stop_propagation();
            return;
        }
        if key == "enter" && event.keystroke.modifiers.control && self.selected_file(cx).is_some() {
            self.activate_local(true, w, cx);
            cx.stop_propagation();
            w.prevent_default();
            return;
        }
        if key == "backspace"
            && self.content.text.is_some()
            && self.search.read(cx).value().is_empty()
        {
            self.reset_query(w, cx);
            self.present(w, cx);
            cx.stop_propagation();
            return;
        }
        if key == "space"
            && self.clicked
            && let Some(file) = self.selected_file(cx).cloned()
        {
            self.peek_file(file, w, cx);
            cx.stop_propagation();
            w.prevent_default();
            return;
        }
        let width = w.viewport_size().width.into();
        let cols = home::columns(width);
        let nav = self.active.is_none() && count != 0;
        let recent = self.tiles(false, self.expanded[0]).0.len();
        match key {
            "," if event.keystroke.modifiers == Modifiers::secondary_key(cx) => {
                self.act(Control::Settings, w, cx)
            }
            "escape" if !home => {
                self.reset_query(w, cx);
                self.present(w, cx);
            }
            "escape" if self.active.is_none() => self.hide_search(w),
            "escape" => self.act(Control::Minimize, w, cx),
            "f4" if event.keystroke.modifiers.alt => self.act(Control::Close, w, cx),
            "f5" => self.rescan(w, cx),
            "left" | "right" | "up" | "down"
                if nav && event.keystroke.modifiers == Modifiers::default() =>
            {
                let forward = matches!(key, "down" | "right");
                if !home
                    && self.selected >= self.local.matched.len()
                    && matches!(key, "left" | "right")
                {
                    return;
                }
                self.local.clear_peek();
                self.clicked = true;
                self.selected = if matches!(key, "up" | "down") {
                    let groups = if home {
                        let pinned = self.tiles(true, self.expanded[1]).0.len();
                        [recent, pinned, count - recent - pinned]
                    } else {
                        [self.local.matched.len(), 0, 0]
                    };
                    home::vertical(self.selected, groups, count, cols, forward)
                } else if forward {
                    (self.selected + 1) % count
                } else {
                    self.selected.checked_sub(1).unwrap_or(count - 1)
                };
                let row = if home {
                    let pinned = self.tiles(true, self.expanded[1]).0.len();
                    if self.selected >= recent + pinned {
                        3 + recent.div_ceil(cols).max(1)
                            + pinned.div_ceil(cols).max(1)
                            + (self.selected - recent - pinned) / cols
                    } else {
                        home::home_row(self.selected, recent, width)
                    }
                } else {
                    self.search_row(cols, cx)
                };
                self.scroll.scroll_to_item(row);
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn header(&self, w: &Window, cx: &Context<Self>) -> Div {
        let mut bar = ui::bar();
        if let Some(active) = &self.active {
            let plugin = &active.plugin;
            bar = bar
                .child(
                    ui::drag()
                        .justify_start()
                        .pl(px(6.))
                        .gap(px(8.))
                        .max_w(relative(0.39))
                        .min_w_0()
                        .child(ui::plugin_icon(&plugin.icon, 25.))
                        .child(
                            div()
                                .truncate()
                                .text_size(px(14.))
                                .font_weight(FontWeight::MEDIUM)
                                .child(plugin.name.clone()),
                        ),
                )
                .child(ui::drag().w(px(18.)).flex_none());
            if let (Some(field), Some(label)) = (&active.header, &plugin.header_search) {
                let state = field.read(cx);
                bar = bar
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .relative()
                            .flex()
                            .items_center()
                            .when(state.value().is_empty() && !state.is_composing(), |d| {
                                d.child(
                                    div()
                                        .absolute()
                                        .left(px(5.))
                                        .right(px(2.))
                                        .truncate()
                                        .text_color(ui::rgb(0x728597))
                                        .text_size(px(14.))
                                        .child(label.clone()),
                                )
                            })
                            .child(
                                gpui_kit::component::input::Input::new(field)
                                    .aria_label(label.clone())
                                    .appearance(false)
                                    .px(px(3.)),
                            ),
                    )
                    .child(ui::drag().w(px(30.)).flex_none());
            } else {
                bar = bar.child(ui::drag().flex_1());
            }
        } else {
            return self.search_bar(cx);
        }
        if self.active.is_none() {
            return bar;
        }
        for button in [
            Control::Detach,
            Control::Settings,
            Control::Minimize,
            Control::Zoom,
            Control::Close,
        ] {
            if button == Control::Detach && !self.active.as_ref().is_some_and(|a| a.ready) {
                continue;
            }
            let active = (button == Control::Settings && self.settings)
                || (button == Control::Zoom && w.is_maximized());
            bar = bar.child(ui::control(
                button,
                active,
                cx.listener(move |this, _, w, cx| this.act(button, w, cx)),
            ));
        }
        bar
    }

    fn list(&self, w: &Window, cx: &Context<Self>) -> AnyElement {
        if let Some(command) = self.terminal(cx) {
            if let Some(warning) = self.terminal_warning(&command, w) {
                return div()
                    .p_4()
                    .flex_1()
                    .child(super::management::text(self.lang, warning))
                    .into_any_element();
            }
            let label = if command.is_empty() {
                "terminal_open"
            } else {
                "terminal_run"
            };
            return div()
                .id("terminal-action")
                .flex()
                .flex_1()
                .items_center()
                .px_4()
                .gap_3()
                .cursor_pointer()
                .bg(ui::rgb(0xeaf7f3))
                .child(div().flex_none().text_color(ui::rgb(0x087d70)).child(">_"))
                .child(
                    div()
                        .flex_none()
                        .child(super::management::text(self.lang, label)),
                )
                .child(
                    div()
                        .text_size(px(15.))
                        .whitespace_nowrap()
                        .text_color(ui::rgb(0x087d70))
                        .child(command.clone()),
                )
                .on_click(cx.listener(move |a, _, w, cx| a.run_terminal(command.clone(), w, cx)))
                .into_any_element();
        }
        if let Some((url, domain)) = self.url(cx) {
            return div()
                .id("open-url")
                .flex()
                .flex_1()
                .items_center()
                .px_4()
                .gap_3()
                .cursor_pointer()
                .bg(ui::rgb(0xeaf7f3))
                .child(Icon::new(IconName::ExternalLink).with_size(px(22.)))
                .child(self.lang.text("open_url"))
                .child(div().truncate().text_color(ui::rgb(0x087d70)).child(domain))
                .on_click(cx.listener(move |a, _, w, cx| a.open_url(url.clone(), w, cx)))
                .into_any_element();
        }
        let results = self.results(cx);
        if self.content.text.is_none()
            && let Some(to) = keywake_catalog::destination(&self.search.read(cx).value())
        {
            let icon = match to {
                keywake_catalog::Destination::General => IconName::Settings,
                keywake_catalog::Destination::Installed => IconName::LayoutDashboard,
                _ => IconName::Search,
            };
            return div()
                .px(px(12.))
                .py(px(8.))
                .flex_1()
                .child(
                    div()
                        .id("open-settings")
                        .h(px(64.))
                        .flex()
                        .items_center()
                        .px(px(14.))
                        .gap(px(12.))
                        .rounded_lg()
                        .bg(keywake_ui::rgb(0xeaf7f3))
                        .cursor_pointer()
                        .child(Icon::new(icon).with_size(px(21.)))
                        .child(management::destination_name(to, self.lang))
                        .on_click(cx.listener(move |this, _, _, cx| this.open_page(to, cx))),
                )
                .into_any_element();
        }
        if let Some((id, value)) = &self.preview
            && let Some(p) = self.plugins.iter().find(|item| &item.id == id)
        {
            let item = p.clone();
            return div()
                .px(px(12.))
                .py(px(8.))
                .flex_1()
                .child(
                    div()
                        .id("preview")
                        .h(px(64.))
                        .flex()
                        .items_center()
                        .px(px(14.))
                        .gap(px(12.))
                        .rounded_lg()
                        .bg(keywake_ui::rgb(0xeaf7f3))
                        .cursor_pointer()
                        .child(ui::plugin_icon(&p.icon, 36.))
                        .child(
                            div()
                                .text_size(px(20.))
                                .text_color(keywake_ui::rgb(0x087d70))
                                .child(format!("= {value}")),
                        )
                        .child(div().flex_1())
                        .child(p.name.clone())
                        .on_click(cx.listener(move |this, _, w, cx| {
                            this.open_preview(item.clone(), w, cx)
                        })),
                )
                .into_any_element();
        }
        let mut list = div()
            .id("plugins")
            .track_scroll(&self.scroll)
            .min_h_0()
            .flex_1()
            .overflow_y_scroll()
            .px(px(10.))
            .pt(px(8.))
            .mb(px(6.));
        if self.locations.count() != 0 {
            list = list.children(self.location_rows(cx));
        } else if self.result_count(cx) == 0 {
            list = list.child(div().p_4().text_color(keywake_ui::rgb(0x657587)).child(
                if self.local.lookup.is_some() {
                    self.lang.text("finding")
                } else {
                    super::management::text(self.lang, "no_match")
                },
            ));
        }
        list = list.children(self.grid(w, cx));
        for (i, item) in results.iter().enumerate() {
            let i = i + self.locations.count() + self.local.matched.len();
            let selected = i == self.selected;
            let item = (*item).clone();
            list = list.child(
                div()
                    .id(("plugin", i))
                    .h(px(64.))
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .rounded_lg()
                    .px(px(14.))
                    .cursor_pointer()
                    .when(selected, |d| d.bg(keywake_ui::rgb(0xeaf7f3)))
                    .hover(|s| s.bg(keywake_ui::rgb(0xe2f2ed)))
                    .child(ui::plugin_icon(&item.icon, 36.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(9.))
                                    .child(
                                        div()
                                            .text_size(px(15.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .truncate()
                                            .child(item.name.clone()),
                                    )
                                    .when_some(item.id.rsplit_once('/'), |d, (project, _)| {
                                        d.child(
                                            div()
                                                .text_size(px(12.))
                                                .text_color(keywake_ui::rgb(0x5f7183))
                                                .truncate()
                                                .child(project.to_owned()),
                                        )
                                    })
                                    .child(
                                        div()
                                            .text_size(px(11.))
                                            .text_color(keywake_ui::rgb(0x42766c))
                                            .child(self.lang.text(if item.system {
                                                "system"
                                            } else {
                                                "extension"
                                            })),
                                    ),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(12.))
                                    .text_color(keywake_ui::rgb(0x5c707d))
                                    .child(item.description.clone()),
                            ),
                    )
                    .when(selected, |d| {
                        d.child(
                            div()
                                .text_color(keywake_ui::rgb(0x087d70))
                                .child(Icon::new(IconName::ArrowRight).with_size(px(17.))),
                        )
                    })
                    .on_click(cx.listener(move |this, _, w, cx| this.open(item.clone(), w, cx))),
            );
        }
        list.children(self.tail_rows(w, cx)).into_any_element()
    }

    fn footer(&self, cx: &Context<Self>) -> Div {
        let footer = div()
            .flex()
            .items_center()
            .justify_between()
            .h(px(38.))
            .px(px(20.))
            .text_size(px(12.))
            .text_color(keywake_ui::rgb(0x667687))
            .child(if self.local.peek.is_some() {
                div().child(self.lang.text("preview_exit"))
            } else if self.selected_file(cx).is_some() && self.status.is_none() {
                div().child(self.lang.text("file_keys"))
            } else if self.locations.count() != 0 {
                self.location_footer()
            } else if let Some(key) = self.status {
                div()
                    .text_color(keywake_ui::rgb(
                        if matches!(key, "failed" | "index_issues") {
                            0xac411c
                        } else {
                            0x087d70
                        },
                    ))
                    .child(
                        if matches!(
                            key,
                            "market_hash" | "no_match" | "terminal_invalid" | "terminal_failed"
                        ) {
                            super::management::text(self.lang, key)
                        } else {
                            self.lang.text(key)
                        },
                    )
            } else if let Some(error) = self.errors.first() {
                div()
                    .truncate()
                    .text_color(keywake_ui::rgb(0xac411c))
                    .child(error.clone())
            } else {
                div().child(self.lang.text("keys"))
            })
            .child(if let Some(hotkey) = &self.hotkey {
                if hotkey.shortcut() == self.general.shortcut {
                    div().child(hotkey.shortcut().to_owned())
                } else {
                    div().child(format!(
                        "{}  {}",
                        self.lang.text("alternate"),
                        hotkey.shortcut()
                    ))
                }
            } else if cfg!(test) {
                div().child("KeyWake · Test")
            } else {
                div()
                    .text_color(keywake_ui::rgb(0xac411c))
                    .child(self.lang.text("hotkey_error"))
            });
        footer.flex_none()
    }
}

impl Render for Launcher {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.needs_permission && self.active.is_none() && !self.hidden && !self.settings {
            // Queue from render, so GPUI submits the search frame before onboarding.
            let view = cx.weak_entity();
            window.on_next_frame(move |w, cx| {
                let _ = view.update(cx, |a, cx| a.show_first_permission(w, cx));
            });
        }
        if let Some(dialog) = &self.first_dialog {
            return ui::frame()
                .child(
                    self.search_bar(cx)
                        .child(div().absolute().inset_0().occlude()),
                )
                .child(dialog.clone());
        }
        if self.active.is_none() {
            self.local_icons(cx);
        }
        ui::frame()
            .when(self.active.is_some(), |d| {
                d.track_focus(&self.settings_focus)
            })
            .capture_key_down(cx.listener(Self::key))
            .child(self.header(window, cx))
            .child(if self.show_plugin(cx) {
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(keywake_ui::rgb(0x63788e))
                    .when(!self.active.as_ref().is_some_and(|a| a.ready), |d| {
                        d.child(self.lang.text("opening"))
                    })
                    .into_any_element()
            } else {
                let body = if self.content.editor.is_some() {
                    self.edit_source(cx)
                } else if self.local.peek.is_some() {
                    self.preview_body(cx)
                } else if self.home_visible(cx) {
                    self.home_view(window, cx)
                } else {
                    self.list(window, cx)
                };
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .min_h_0()
                    .child(body)
                    .child(self.footer(cx))
                    .into_any_element()
            })
    }
}
