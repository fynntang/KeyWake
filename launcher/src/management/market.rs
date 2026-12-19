//! Search the bundled, reviewed catalog. Development builds are managed separately.
use super::*;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use keywake_market::{Change, Listing};

mod details;
mod development;
const BATCH: usize = 24;

pub(super) struct Fields {
    pub(super) query: Entity<InputState>,
    limit: usize,
    packing: bool,
}

impl Fields {
    pub(super) fn new(w: &mut Window, cx: &mut Context<Management>) -> Self {
        let query = cx.new(|cx| InputState::new(w, cx));
        cx.subscribe(&query, |this, _, e: &InputEvent, cx| {
            if matches!(e, InputEvent::Change) {
                this.browse.limit = BATCH;
                cx.notify();
            }
        })
        .detach();
        let mut previous = false;
        cx.observe(&query, move |_, field, cx| {
            let state = field.read(cx);
            let active = state.is_composing() || !state.value().is_empty();
            if active != previous {
                previous = active;
                cx.notify();
            }
        })
        .detach();
        Self {
            query,
            limit: BATCH,
            packing: false,
        }
    }
}

pub(super) fn field(input: &Entity<InputState>, label: &'static str, cx: &App) -> Div {
    let state = input.read(cx);
    div()
        .relative()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .h(px(36.))
        .border_1()
        .rounded(px(7.))
        .border_color(rgb(0xd9e2e7))
        .bg(rgb(0xffffff))
        .when(state.value().is_empty() && !state.is_composing(), |d| {
            d.child(
                muted()
                    .absolute()
                    .left(px(13.))
                    .right(px(8.))
                    .truncate()
                    .child(label),
            )
        })
        .child(
            Input::new(input)
                .aria_label(label)
                .appearance(false)
                .px(px(10.))
                .cleanable(true),
        )
}

pub(super) fn action(
    id: impl Into<ElementId>,
    label: &'static str,
    primary: bool,
    busy: bool,
) -> Stateful<Div> {
    let button = div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .flex_none()
        .flex()
        .justify_center()
        .items_center()
        .h(px(30.))
        .px(px(13.))
        .rounded(px(6.))
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .when(primary, |d| d.bg(rgb(0x087d70)).text_color(rgb(0xffffff)))
        .when(!primary, |d| d.bg(rgb(0xeaf7f3)).text_color(rgb(0x006c60)))
        .when(busy, |d| d.opacity(0.55))
        .when(!busy, |d| {
            d.cursor_pointer()
                .hover(|s| s.bg(rgb(if primary { 0x006c60 } else { 0xe1f1ed })))
        })
        .child(label);
    #[cfg(all(test, windows, feature = "window-tests"))]
    let button = button.relative().child(
        canvas(
            move |bounds, _, _| crate::window_tests::market::record(label, bounds),
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0(),
    );
    button
}

fn label_link(id: impl Into<ElementId>, label: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .cursor_pointer()
        .text_size(px(12.))
        .text_color(rgb(0x087d70))
        .hover(|s| s.underline())
        .child(label)
}

pub(super) fn status(app: &Launcher) -> Div {
    let mut panel = div();
    if app.market.target.is_some() {
        return panel;
    }
    if let Some(msg) = app.market.progress.map(Ok).or(app.market.result) {
        let (key, color) = match msg {
            Ok(k) => (k, 0x087d70),
            Err(k) => (k, 0xa53c1e),
        };
        panel = panel.child(
            muted()
                .mb(px(8.))
                .text_color(rgb(color))
                .child(text(app.lang, key)),
        );
    }
    panel
}

impl Management {
    pub(super) fn install_status(&self, app: &Launcher) -> Option<Div> {
        let (i, j) = app.market.target?;
        let (_, item) = app.market.catalog.as_ref()?.listing(i, j)?;
        let result = app.market.progress.map(Ok).or(app.market.result)?;
        let (key, color) = match result {
            Ok(k) => (k, 0x087d70),
            Err(k) => (k, 0xa53c1e),
        };
        let mut message = text(app.lang, key).to_owned();
        let mut fraction = None;
        if let Some((bytes, total)) = app.market.transfer {
            message.push_str(&format!("  {}", size_label(app.lang, Some(bytes))));
            if let Some(len) = total.filter(|n| *n > 0 && *n >= bytes) {
                message.push_str(&format!(
                    " / {}   {}%",
                    size_label(app.lang, total),
                    bytes * 100 / len
                ));
                fraction = Some(bytes as f32 / len as f32);
            }
        }
        Some(
            div()
                .flex_none()
                .border_t_1()
                .border_color(rgb(0xe5ebef))
                .px(px(18.))
                .py(px(10.))
                .child(
                    row()
                        .child(ui::plugin_icon(listing_icon(app, i, j, item), 24.))
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .child(
                                    div()
                                        .truncate()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_size(px(14.))
                                        .child(item.name.get(app.lang).to_owned()),
                                )
                                .child(muted().text_color(rgb(color)).child(message))
                                .when_some(fraction, |d, f| {
                                    d.child(
                                        div()
                                            .mt(px(5.))
                                            .h(px(3.))
                                            .bg(rgb(0xe5ebef))
                                            .child(div().h_full().w(relative(f)).bg(rgb(color))),
                                    )
                                }),
                        ),
                ),
        )
    }

    fn install_button(
        &self,
        app: &Launcher,
        i: usize,
        j: usize,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let busy = app.market.progress.is_some() || self.browse.packing;
        let target = app.market.target == Some((i, j));
        let label = match (target, app.market.progress, app.market.result) {
            (true, Some(stage), _) => stage,
            (true, None, Some(Err(_))) => "market_retry",
            _ => "market_install",
        };
        action(
            format!("install-{i}-{j}"),
            text(app.lang, label),
            true,
            busy,
        )
        .when(target && busy, |b| b.opacity(1.))
        .when(!busy, |b| {
            b.tab_index(0)
                .focus_visible(|s| s.underline())
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.page = Page::Confirm(i, j);
                    cx.notify();
                }))
        })
    }

    #[cfg(all(test, windows, feature = "window-tests"))]
    pub(crate) fn test_market_state(&self, cx: &App) -> (bool, String) {
        (
            matches!(self.page, Page::Development),
            self.browse.query.read(cx).value().to_string(),
        )
    }

    fn submit(&mut self, op: Change, cx: &mut Context<Self>) {
        self.notice = None;
        _ = self
            .launcher
            .update(cx, |app, cx| app.market_change(op, cx));
        cx.notify();
    }

    pub(super) fn market_escape(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let input = match self.page {
            Page::Discover => &self.browse.query,
            _ => return false,
        };
        if input.read(cx).is_composing() {
            return true;
        }
        if !input.read(cx).value().is_empty() {
            input.update(cx, |s, cx| s.set_value("", w, cx));
            cx.notify();
            return true;
        }
        false
    }

    pub(super) fn discover(&self, app: &Launcher, cx: &Context<Self>) -> Div {
        let Some(market) = app.market.catalog.as_deref() else {
            return div();
        };
        let t = |key| text(app.lang, key);
        let hits = market.search(&self.browse.query.read(cx).value(), None);
        let busy = app.market.progress.is_some() || self.browse.packing;
        let mut panel = div()
            .when(app.dev_enabled, |p| {
                p.child(self.development_actions(app, cx))
            })
            .child(
                row()
                    .gap(px(12.))
                    .mb(px(12.))
                    .child(
                        Icon::new(IconName::Search)
                            .with_size(px(18.))
                            .text_color(rgb(0x5f7183)),
                    )
                    .child(field(&self.browse.query, t("market_search"), cx))
                    .child(muted().child(format!("{}  {}", t("market_results"), hits.len()))),
            );
        panel = panel.child(
            row()
                .flex_wrap()
                .mb(px(10.))
                .child(
                    muted()
                        .flex_1()
                        .min_w(px(150.))
                        .child(t(if app.market.updated {
                            "market_session"
                        } else {
                            "market_snapshot"
                        })),
                )
                .child(
                    action("refresh-official", t("market_refresh"), false, busy).when(!busy, |b| {
                        b.tab_index(0)
                            .focus_visible(|s| s.underline())
                            .on_click(cx.listener(|this, _, _, cx| this.submit(Change::Update, cx)))
                    }),
                )
                .child(
                    label_link("official-request", t("source_request")).on_click(|_, _, _cx| {
                        #[cfg(not(test))]
                        _cx.open_url("https://github.com/fynntang/KeyWake/issues");
                    }),
                ),
        );
        panel = panel.child(status(app));
        if let Some(error) = market.sources().first().and_then(|src| src.error) {
            panel = panel.child(muted().text_color(rgb(0xa53c1e)).child(format!(
                "{} · {}",
                t("market_bundled"),
                t(error)
            )));
        }
        if hits.is_empty() {
            panel = panel.child(muted().py(px(18.)).child(t("market_none")));
        }
        for &(i, j) in hits.iter().take(self.browse.limit) {
            let Some((_, item)) = market.listing(i, j) else {
                continue;
            };
            panel = panel.child(self.listing(app, (i, j), item, cx));
        }
        if hits.len() > self.browse.limit {
            panel = panel.child(
                label_link("market-more", t("market_more")).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.browse.limit += BATCH;
                        cx.notify();
                    },
                )),
            );
        }
        panel
    }

    fn listing(
        &self,
        app: &Launcher,
        (i, j): (usize, usize),
        item: &Listing,
        cx: &Context<Self>,
    ) -> Div {
        let t = |key| text(app.lang, key);
        let local = app.plugins.iter().find(|p| p.id == item.identity);
        let known = local.is_some();
        let bytes = if let Some(p) = local {
            p.bytes
        } else {
            item.package().and_then(|pkg| pkg.bytes)
        };
        let different = local.filter(|p| p.version != item.version);
        let button = if known {
            let id = item.identity.clone();
            action(
                format!("installed-{i}-{j}"),
                t("market_present"),
                false,
                false,
            )
            .tab_index(0)
            .focus_visible(|s| s.underline())
            .on_click(cx.listener(move |this, _, _, cx| {
                this.page = Page::Plugin(id.clone());
                this.notice = None;
                cx.notify();
            }))
            .into_any_element()
        } else if app
            .market
            .catalog
            .as_ref()
            .is_some_and(|m| m.available(i, j))
        {
            self.install_button(app, i, j, cx).into_any_element()
        } else {
            muted().child(t("market_unavailable")).into_any_element()
        };
        let name = item.name.get(app.lang).to_owned();
        row()
            .border_b_1()
            .border_color(rgb(0xe5ebef))
            .py(px(9.))
            .child(ui::plugin_icon(listing_icon(app, i, j, item), 36.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        row()
                            .gap(px(7.))
                            .child(
                                div()
                                    .id(format!("details-{i}-{j}"))
                                    .role(Role::Button)
                                    .aria_label(format!("{} · {}", name, t("details")))
                                    .tab_index(0)
                                    .cursor_pointer()
                                    .focus_visible(|s| s.underline())
                                    .hover(|s| s.underline().text_color(rgb(0x087d70)))
                                    .min_w_0()
                                    .max_w(relative(0.48))
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_size(px(15.))
                                    .line_height(px(21.))
                                    .child(name)
                                    .map(|d| {
                                        #[cfg(all(test, windows, feature = "window-tests"))]
                                        if (i, j) == (0, 0) {
                                            return d.relative().child(
                                                canvas(
                                                    |bounds, _, _| {
                                                        crate::window_tests::market::record(
                                                            "first-title",
                                                            bounds,
                                                        )
                                                    },
                                                    |_, _, _, _| {},
                                                )
                                                .absolute()
                                                .inset_0(),
                                            );
                                        }
                                        d
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.page = Page::Listing(i, j);
                                        cx.notify();
                                    })),
                            )
                            .child(
                                muted()
                                    .min_w_0()
                                    .max_w(relative(0.24))
                                    .truncate()
                                    .child(format!("v{}", item.version)),
                            )
                            .child(
                                muted()
                                    .flex_1()
                                    .min_w_0()
                                    .text_right()
                                    .truncate()
                                    .child(item.author.clone()),
                            )
                            .child(muted().flex_none().child(size_label(app.lang, bytes))),
                    )
                    .child(
                        muted()
                            .mt(px(2.))
                            .truncate()
                            .child(item.description.get(app.lang).to_owned()),
                    )
                    .when_some(different, |d, p| {
                        d.child(muted().mt(px(2.)).text_color(rgb(0x087d70)).child(format!(
                            "{} {} · {} v{} · {}",
                            t("local_version"),
                            version(app.lang, &p.version),
                            t("market_version"),
                            item.version,
                            t("market_upgrade")
                        )))
                    }),
            )
            .child(button)
    }
}

fn listing_icon<'a>(app: &'a Launcher, i: usize, j: usize, item: &'a Listing) -> &'a str {
    if let Some(p) = app.plugins.iter().find(|p| p.id == item.identity) {
        return &p.icon;
    }
    app.market.icons.get(&(i, j)).unwrap_or(&item.icon)
}

fn current_target() -> String {
    keywake_market::platform()
}
