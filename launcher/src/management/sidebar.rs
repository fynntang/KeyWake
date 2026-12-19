use super::*;
use gpui_kit::component::input::InputState;
use std::collections::HashMap;

pub(super) struct Sidebar {
    expanded: bool,
    query: Entity<InputState>,
}

impl Sidebar {
    pub(super) fn new(w: &mut Window, cx: &mut Context<Management>) -> Self {
        let query = cx.new(|cx| InputState::new(w, cx));
        let mut previous = None;
        cx.observe(&query, move |_, field, cx| {
            let state = field.read(cx);
            let current = Some((state.value(), state.is_composing()));
            if current != previous {
                previous = current;
                cx.notify();
            }
        })
        .detach();
        Self {
            expanded: true,
            query,
        }
    }
}

fn nav(id: &'static str, label: String, icon: IconName, active: bool) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .aria_selected(active)
        .flex()
        .items_center()
        .flex_none()
        .h(px(36.))
        .gap(px(8.))
        .px(px(9.))
        .cursor_pointer()
        .rounded(px(7.))
        .text_size(px(13.))
        .text_color(rgb(0x465a68))
        .when(active, |d| {
            d.bg(rgb(0xdff3ee))
                .text_color(rgb(0x006c60))
                .font_weight(FontWeight::SEMIBOLD)
        })
        .hover(|s| s.bg(rgb(0xe1f1ed)))
        .child(
            match id {
                "market_title" => Icon::default().data(include_bytes!("market.svg")),
                "installed" => Icon::default().data(include_bytes!("installed.svg")),
                _ => Icon::new(icon),
            }
            .with_size(px(16.)),
        )
        .child(div().min_w_0().truncate().child(label))
}

impl Management {
    pub(super) fn sidebar_escape(&self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let field = &self.sidebar.query;
        let state = field.read(cx);
        if !self.sidebar.expanded || !state.focus_handle(cx).is_focused(w) {
            return false;
        }
        if state.is_composing() {
            return true;
        }
        if state.value().is_empty() {
            return false;
        }
        field.update(cx, |s, cx| s.set_value("", w, cx));
        true
    }

    pub(super) fn sidebar(&self, app: &Launcher, cx: &Context<Self>) -> Div {
        let lang = app.lang;
        let t = |key| text(lang, key);
        let expanded = self.sidebar.expanded;
        let mut panel = div()
            .w(px(212.))
            .flex_none()
            .h_full()
            .px(px(10.))
            .py(px(12.))
            .flex()
            .flex_col()
            .gap(px(3.))
            .border_r_1()
            .border_color(rgb(0xe5ebef));
        for (to, key, icon, active) in [
            (
                Destination::General,
                "general",
                IconName::Settings2,
                matches!(self.page, Page::General),
            ),
            (
                Destination::Discover,
                "market_title",
                IconName::Store,
                matches!(
                    self.page,
                    Page::Discover | Page::Development | Page::Confirm(..) | Page::Listing(..)
                ),
            ),
        ] {
            panel = panel.child(
                nav(key, t(key).into(), icon, active)
                    .on_click(cx.listener(move |this, _, w, cx| this.navigate(to, w, cx))),
            );
        }
        panel = panel
            .child(div().h(px(1.)).mx(px(8.)).my(px(5.)).bg(rgb(0xe5ebef)))
            .child(
                row()
                    .gap(px(2.))
                    .flex_none()
                    .child(
                        nav(
                            "installed",
                            format!("{} ({})", t("sidebar_installed"), app.plugins.len()),
                            IconName::Puzzle,
                            matches!(self.page, Page::Overview),
                        )
                        .flex_1()
                        .min_w_0()
                        .on_click(cx.listener(|this, _, w, cx| {
                            this.navigate(Destination::Installed, w, cx)
                        })),
                    )
                    .child(
                        div()
                            .id("toggle-installed")
                            .role(Role::Button)
                            .aria_label(t(if expanded {
                                "collapse_installed"
                            } else {
                                "expand_installed"
                            }))
                            .cursor_pointer()
                            .size(px(28.))
                            .rounded_md()
                            .flex()
                            .items_center()
                            .justify_center()
                            .hover(|s| s.bg(rgb(0xe1f1ed)))
                            .child(
                                Icon::new(if expanded {
                                    IconName::ChevronDown
                                } else {
                                    IconName::ChevronRight
                                })
                                .with_size(px(16.)),
                            )
                            .on_click(cx.listener(|this, _, w, cx| {
                                this.sidebar.expanded = !this.sidebar.expanded;
                                w.focus(&this.focus, cx);
                                cx.notify();
                            })),
                    ),
            )
            .child(if expanded {
                self.plugin_links(app, cx)
            } else {
                div().flex_1()
            });
        panel
            .child(div().h(px(1.)).mx(px(8.)).my(px(5.)).bg(rgb(0xe5ebef)))
            .child(
                nav(
                    "launcher",
                    lang.text("open").into(),
                    IconName::Search,
                    false,
                )
                .on_click(cx.listener(|this, _, _, cx| this.act(Action::Return, cx))),
            )
            .child(
                nav("quit", lang.text("exit").into(), IconName::CircleX, false)
                    .tooltip(move |w, cx| {
                        component::tooltip::Tooltip::new(text(lang, "quit_hint")).build(w, cx)
                    })
                    .on_click(cx.listener(|this, _, _, cx| this.act(Action::Exit, cx))),
            )
    }

    fn plugin_links(&self, app: &Launcher, cx: &Context<Self>) -> Div {
        let filter = self.sidebar.query.read(cx).value().trim().to_lowercase();
        let mut counts = HashMap::new();
        for p in &app.plugins {
            *counts.entry(&p.name).or_insert(0usize) += 1;
        }
        let mut list = div().size_full();
        let mut found = false;
        for p in &app.plugins {
            if !filter.is_empty()
                && ![&p.name, &p.id, &p.author]
                    .iter()
                    .any(|s| s.to_lowercase().contains(&filter))
                && !p.matches(&filter)
            {
                continue;
            }
            found = true;
            let active = match &self.page {
                Page::Plugin(id) | Page::Feedback(id) | Page::End(id) => id == &p.id,
                Page::Uninstall(target) => target.id == p.id,
                _ => false,
            };
            let id = p.id.clone();
            let detail = format!("{} · {}", p.name, id);
            list = list.child(
                div()
                    .id(format!("link-{id}"))
                    .role(Role::Button)
                    .aria_label(detail.clone())
                    .aria_selected(active)
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(7.))
                    .text_size(px(13.))
                    .cursor_pointer()
                    .when(active, |d| {
                        d.bg(rgb(0xdff3ee))
                            .text_color(rgb(0x006c60))
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .hover(|s| s.bg(rgb(0xe1f1ed)))
                    .child(ui::plugin_icon(&p.icon, 21.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().truncate().child(p.name.clone()))
                            .when(p.id.starts_with("dev-"), |d| {
                                d.child(muted().truncate().child(text(app.lang, "dev_badge")))
                            })
                            .when(counts[&p.name] > 1, |d| {
                                d.child(muted().truncate().child(id.clone()))
                            }),
                    )
                    .tooltip(move |w, cx| {
                        component::tooltip::Tooltip::new(detail.clone()).build(w, cx)
                    })
                    .on_click(cx.listener(move |this, _, w, cx| {
                        this.notice = None;
                        this.feedback = None;
                        w.focus(&this.focus, cx);
                        this.select_plugin(Some((id.clone(), false)), w, cx);
                    })),
            );
        }
        if !found {
            list = list.child(muted().p_2().child(text(
                app.lang,
                if app.plugins.is_empty() {
                    "empty"
                } else {
                    "filter_empty"
                },
            )));
        }
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(5.))
            .when(app.plugins.len() > 6 || !filter.is_empty(), |d| {
                d.child(row().flex_none().child(market::field(
                    &self.sidebar.query,
                    text(app.lang, "filter_installed"),
                    cx,
                )))
            })
            .child(
                div()
                    .min_h_0()
                    .flex_1()
                    .child(list.overflow_y_scrollbar().id("sidebar-installed")),
            )
    }
}
