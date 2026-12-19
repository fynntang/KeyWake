use super::{Launcher, ui};
use gpui_kit::{
    AnyElement, Context, FontWeight, MouseButton, Role, Window,
    component::{Sizable, tooltip::Tooltip},
    div,
    prelude::*,
    px, relative,
};

mod label;
const SIDE: f32 = 12.;
const PADDING: f32 = 8.;
const HEADING: f32 = 28.;
const ROW: f32 = 80.;
const EMPTY: f32 = 24.;
const MARKET: &str = "builtin:market";

pub(super) fn columns(width: f32) -> usize {
    (((width - 2. * SIDE) / 75.) as usize).clamp(1, 8)
}

pub(super) fn installed_height(n: usize, width: f32) -> f32 {
    // The marketplace action takes one row when no plugins are available.
    HEADING + n.div_ceil(columns(width)).max(1) as f32 * ROW
}
pub(super) fn home_height(counts: [usize; 2], width: f32) -> f32 {
    let rows = counts.map(|count| match count {
        0 => EMPTY,
        n => n.div_ceil(columns(width)) as f32 * ROW,
    });
    2. * (PADDING + HEADING) + rows[0] + rows[1]
}

pub(super) fn vertical(
    selected: usize,
    groups: [usize; 3],
    count: usize,
    cols: usize,
    down: bool,
) -> usize {
    let mut rows = Vec::new();
    let mut first = 0;
    for n in groups {
        for i in (0..n).step_by(cols) {
            rows.push((first + i, (n - i).min(cols)))
        }
        first += n;
    }
    rows.extend((first..count).map(|i| (i, 1)));
    let Some(current) = rows
        .iter()
        .position(|&(start, len)| selected >= start && selected < start + len)
    else {
        return 0;
    };
    let next = if down {
        (current + 1) % rows.len()
    } else {
        current.checked_sub(1).unwrap_or(rows.len() - 1)
    };
    rows[next].0 + (selected - rows[current].0).min(rows[next].1 - 1)
}

// ScrollHandle indexes direct children, including each heading and empty hint.
pub(super) fn home_row(selected: usize, recent_count: usize, width: f32) -> usize {
    let cols = columns(width);
    if selected < recent_count {
        1 + selected / cols
    } else {
        2 + recent_count.div_ceil(cols).max(1) + (selected - recent_count) / cols
    }
}

pub(super) struct Tile<'a> {
    pub id: String,
    pub name: &'a str,
    pub icon: &'a str,
    pub detail: String,
}
impl Launcher {
    pub(super) fn tile<'a>(&'a self, key: &str) -> Option<Tile<'a>> {
        if let Some(a) = self.local.app(key) {
            return Some(Tile {
                id: key.into(),
                name: &a.name,
                icon: self.local.icon(&a.id),
                detail: format!("{} · {}", a.name, a.source),
            });
        }
        let p = self
            .plugins
            .iter()
            .find(|p| p.unavailable.is_none() && super::Home::key(&p.id) == key)?;
        let detail = if self
            .plugins
            .iter()
            .any(|item| item.name == p.name && item.id != p.id)
        {
            format!("{} · {}", p.name, p.id)
        } else {
            p.name.clone()
        };
        Some(Tile {
            id: p.id.clone(),
            name: &p.name,
            icon: &p.icon,
            detail,
        })
    }
    pub(super) fn group_tiles(&self, group: usize, expanded: bool) -> (Vec<Tile<'_>>, bool) {
        if group < 2 {
            return self.tiles(group == 1, expanded);
        }
        let mut items = self
            .plugins
            .iter()
            .filter(|p| p.unavailable.is_none())
            .filter_map(|p| self.tile(super::Home::key(&p.id)))
            .collect::<Vec<_>>();
        if items.is_empty() {
            items.push(Tile {
                id: MARKET.into(),
                name: super::management::text(self.lang, "market_title"),
                icon: "",
                detail: super::management::text(self.lang, "home_install").into(),
            });
        }
        let more = items.len() > super::Home::LIMIT;
        if !expanded {
            items.truncate(super::Home::LIMIT)
        }
        (items, more)
    }
    pub(super) fn tiles(&self, pinned: bool, expanded: bool) -> (Vec<Tile<'_>>, bool) {
        let mut available = self.home.ids(pinned).iter().filter_map(|id| self.tile(id));
        let items: Vec<_> = available
            .by_ref()
            .take(if expanded {
                usize::MAX
            } else {
                super::Home::LIMIT
            })
            .collect();
        let more = items.len() > super::Home::LIMIT || available.next().is_some();
        (items, more)
    }
    pub(super) fn launch_tile(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        if id == MARKET {
            self.open_page(keywake_catalog::Destination::Discover, cx)
        } else if let Some(app) = self.local.app(id).cloned() {
            self.launch_local(Some(app), None, false, w, cx)
        } else if let Some(p) = self.plugins.iter().find(|p| p.id == id).cloned() {
            self.open(p, w, cx)
        }
    }
    pub(super) fn home_view(&self, w: &Window, cx: &Context<Self>) -> AnyElement {
        let cols = columns(w.viewport_size().width.into());
        let mut view = div()
            .id("home")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .px(px(SIDE))
            .py(px(PADDING));
        let mut index = 0;
        for group in 0..3 {
            let pinned = group == 1;
            let expanded = self.expanded[group];
            let (items, more) = self.group_tiles(group, expanded);
            let market = items.first().is_some_and(|item| item.id == MARKET);
            let title = if market {
                super::management::text(self.lang, "market_title")
            } else {
                self.lang
                    .text(["recent", "pinned", "home_installed"][group])
            };
            view = view.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(px(HEADING))
                    .px(px(8.))
                    .text_size(px(12.))
                    .text_color(keywake_ui::rgb(0x637385))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                    .when(more, |header| {
                        let toggle = if expanded {
                            self.lang.text("collapse").to_owned()
                        } else {
                            let total = self.group_tiles(group, true).0.len();
                            format!("{} ({total})", self.lang.text("show_all"))
                        };
                        header.child(
                            div()
                                .id(("expand", group))
                                .role(Role::Button)
                                .aria_label(format!("{title} · {toggle}"))
                                .rounded_md()
                                .px(px(6.))
                                .py(px(2.))
                                .cursor_pointer()
                                .text_color(keywake_ui::rgb(0x087d70))
                                .hover(|s| s.bg(keywake_ui::rgb(0xeaf7f3)))
                                .child(toggle)
                                .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
                                .on_click(
                                    cx.listener(move |this, _, w, cx| this.expand(group, w, cx)),
                                ),
                        )
                    }),
            );
            if items.is_empty() {
                view = view.child(
                    div()
                        .h(px(EMPTY))
                        .px(px(8.))
                        .text_size(px(12.))
                        .text_color(keywake_ui::rgb(0x758393))
                        .child(
                            self.lang
                                .text(if pinned { "no_pinned" } else { "no_recent" }),
                        ),
                );
            }
            for chunk in items.chunks(cols) {
                let mut row = div().flex().w_full().h(px(ROW));
                for item in chunk {
                    row = row.child(self.home_item(item, index, cols, w, cx));
                    index += 1;
                }
                view = view.child(row);
            }
        }
        view.into_any_element()
    }

    pub(super) fn home_item(
        &self,
        item: &Tile,
        index: usize,
        cols: usize,
        w: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        if item.id == MARKET {
            use gpui_kit::component::{Icon, IconName};
            return div()
                .id("home-market")
                .role(Role::Button)
                .aria_label(item.name.to_owned())
                .w_full()
                .h(px(62.))
                .flex()
                .items_center()
                .rounded_lg()
                .px(px(14.))
                .gap(px(12.))
                .cursor_pointer()
                .when(index == self.selected, |d| d.bg(ui::rgb(0xe8f6f2)))
                .hover(|s| s.bg(ui::rgb(0xe1f1ed)))
                .text_color(ui::rgb(0x087d70))
                .child(
                    Icon::default()
                        .data(include_bytes!("management/market.svg"))
                        .with_size(px(22.)),
                )
                .child(div().flex_1().text_size(px(14.)).child(item.detail.clone()))
                .child(Icon::new(IconName::ArrowRight).with_size(px(17.)))
                .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
                .on_click(cx.listener(|this, _, w, cx| this.launch_tile(MARKET, w, cx)))
                .into_any_element();
        }
        let pinned = self.home.is_pinned(&item.id);
        let pin = self
            .lang
            .text(if pinned { "unpin_item" } else { "pin_item" });
        let id = item.id.clone();
        let name = if item.id.starts_with("app:page:")
            && self
                .local
                .apps
                .iter()
                .any(|a| !a.id.starts_with("page:") && a.name.eq_ignore_ascii_case(item.name))
        {
            format!("{} · {}", item.name, self.lang.text("settings"))
        } else {
            item.name.to_owned()
        };
        let q = self.search.read(cx).value().trim().to_ascii_lowercase();
        let grid = !q.is_empty();
        let available =
            (f32::from(w.viewport_size().width) - if grid { 20. } else { 2. * SIDE }) / cols as f32;
        let width = if grid {
            available.min(148.) - 16.
        } else {
            available.min(106.) - 10.
        };
        let disambiguated = item.detail.clone();
        let open = id.clone();
        // Open and pin are sibling buttons. A pin press must never start a plugin.
        div()
            .relative()
            .group("tile")
            .w(relative(1. / cols as f32))
            .max_w(px(if grid { 148. } else { 106. }))
            .min_w_0()
            .overflow_hidden()
            .h_full()
            .flex_none()
            .child(
                div()
                    .id(("open", index))
                    .role(Role::Button)
                    .aria_label(disambiguated.clone())
                    .size_full()
                    .rounded_lg()
                    .flex()
                    .flex_col()
                    .items_center()
                    .pt(px(if grid { 9. } else { 8. }))
                    .gap(px(if grid { 6. } else { 3. }))
                    .cursor_pointer()
                    .when(index == self.selected, |d| d.bg(keywake_ui::rgb(0xe8f6f2)))
                    .hover(|s| s.bg(keywake_ui::rgb(0xe1f1ed)))
                    .child(
                        if item.id.starts_with("app:page:") || item.icon == "application" {
                            div()
                                .flex()
                                .items_center()
                                .justify_center()
                                .size(px(36.))
                                .rounded_lg()
                                .bg(ui::rgb(0xe5edff))
                                .text_color(ui::rgb(0x355dc4))
                                .child(
                                    gpui_kit::component::Icon::new(
                                        if item.id.starts_with("app:page:") {
                                            gpui_kit::component::IconName::Settings
                                        } else {
                                            gpui_kit::component::IconName::LayoutDashboard
                                        },
                                    )
                                    .with_size(px(22.)),
                                )
                                .into_any_element()
                        } else {
                            ui::plugin_icon(item.icon, 36.)
                        },
                    )
                    .child(label::caption(w, &name, &q, width).px(px(if grid { 7. } else { 4. })))
                    .tooltip(move |w, cx| Tooltip::new(disambiguated.clone()).build(w, cx))
                    .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
                    .on_click(cx.listener(move |this, _, w, cx| this.launch_tile(&open, w, cx))),
            )
            .child(
                div()
                    .id(("pin", index))
                    .role(Role::Button)
                    .aria_label(format!("{pin} · {}", item.name))
                    .absolute()
                    .top(px(1.))
                    .right(px(1.))
                    .size(px(22.))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .bg(keywake_ui::rgb(0xffffff))
                    .text_color(keywake_ui::rgb(0x087d70))
                    .invisible()
                    .group_hover("tile", |s| s.visible())
                    .hover(|s| {
                        s.bg(keywake_ui::rgb(0x087d70))
                            .text_color(keywake_ui::rgb(0xffffff))
                    })
                    .child(ui::pin_icon(pinned).with_size(px(14.)))
                    .tooltip(move |w, cx| Tooltip::new(pin).build(w, cx))
                    .on_mouse_down(MouseButton::Left, |_, w, cx| {
                        w.prevent_default();
                        cx.stop_propagation();
                    })
                    .on_click(cx.listener(move |this, _, w, cx| {
                        cx.stop_propagation();
                        this.toggle_pin(&id, w, cx);
                    })),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_tracks_visible_items_and_width() {
        assert_eq!(vertical(0, [0, 1, 6], 7, 8, true), 1);
        assert_eq!(vertical(6, [0, 1, 6], 7, 8, false), 0);
        assert_eq!(vertical(8, [9, 0, 0], 11, 8, true), 9);
        assert_eq!(columns(640.), 8);
        assert_eq!(columns(480.), 6);
        assert_eq!(columns(1200.), 8);
        assert_eq!(installed_height(0, 640.), installed_height(1, 640.));
        assert_eq!(vertical(0, [0, 0, 1], 1, 8, true), 0);
        assert_eq!(home_height([0, 0], 640.), 120.);
        assert_eq!(home_height([16, 16], 640.), 392.);
        assert_eq!(home_height([17, 8], 640.), 392.);
        assert!(home_height([16, 16], 480.) > home_height([16, 16], 640.));
    }

    #[test]
    fn keyboard_selection_skips_titles_and_empty_rows() {
        assert_eq!(home_row(0, 0, 640.), 3);
        assert_eq!(home_row(8, 9, 640.), 2);
        assert_eq!(home_row(9, 9, 640.), 4);
        assert_eq!(home_row(17, 9, 640.), 5);
    }
}
