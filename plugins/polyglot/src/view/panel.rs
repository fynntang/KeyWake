use super::*;
use gpui_kit::component::{
    IconName, Sizable, Theme,
    button::{Button, ButtonVariants},
    scroll::ScrollableElement,
    switch::Switch,
};

fn badge(site: Site) -> Div {
    let (letter, color) = match site {
        Site::Youdao => ("Y", 0xc53545),
        Site::Tencent => ("T", 0x2868cb),
        Site::Sogou => ("S", 0xca5418),
        Site::Deepl => ("D", 0x183650),
        Site::Microsoft => ("M", 0x027b7d),
        Site::Caiyun => ("C", 0x7154bb),
        Site::Cnki => ("知", 0x254898),
        Site::Google => ("G", 0x3068d2),
    };
    div()
        .flex_none()
        .size(px(19.))
        .rounded(px(5.))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .bg(gpui_kit::rgb(color))
        .text_color(gpui_kit::rgb(0xffffff))
        .child(letter)
}

fn button(id: &'static str, icon: IconName, label: &'static str) -> Button {
    Button::new(id)
        .small()
        .ghost()
        .icon(icon)
        .accessibility_label(t(label))
        .tooltip(t(label))
}

fn subtitle() -> Div {
    div().text_size(px(12.)).text_color(rgb(0x637385))
}

impl Panel {
    pub(crate) fn titlebar(&mut self, w: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let enabled = &self.prefs.enabled;
        let width = f32::from(w.viewport_size().width);
        let current = enabled
            .iter()
            .position(|s| Some(*s) == self.selected)
            .unwrap_or(0);
        let overflow = width < 252. + enabled.len() as f32 * 114.;
        let count = if overflow {
            (((width - 320.) / 114.) as usize).max(1)
        } else {
            enabled.len()
        };
        let first = current
            .saturating_sub(count / 2)
            .min(enabled.len().saturating_sub(count));
        let mut row = div().flex().flex_1().h_full().min_w_0().items_center();
        if overflow && !enabled.is_empty() {
            let prev = enabled[(current + enabled.len() - 1) % enabled.len()];
            row = row.child(
                button("prev", IconName::ChevronLeft, "prev")
                    .on_click(cx.listener(move |this, _, _, cx| this.select(prev, cx))),
            );
        }
        let mut tabs = div()
            .flex()
            .items_center()
            .gap(px(4.))
            .h_full()
            .overflow_hidden()
            .min_w_0();
        for &site in enabled.iter().skip(first).take(count) {
            let name = t(site.key());
            let active = self.active() == Some(site);
            tabs = tabs.child(
                div()
                    .id(site.key())
                    .role(Role::Button)
                    .aria_label(name)
                    .cursor_pointer()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(6.))
                    .rounded(px(7.))
                    .text_size(px(13.))
                    .h(px(32.))
                    .px(px(8.))
                    .when(active, |d| {
                        d.bg(rgb(0xe8f6f2))
                            .text_color(rgb(0x006c60))
                            .font_weight(FontWeight::MEDIUM)
                    })
                    .hover(|d| d.bg(rgb(0xeaf7f3)))
                    .child(badge(site))
                    .child(name)
                    .on_click(cx.listener(move |this, _, _, cx| this.select(site, cx))),
            );
        }
        row = row.child(tabs);
        if overflow && !enabled.is_empty() {
            let next = enabled[(current + 1) % enabled.len()];
            row = row.child(
                button("next", IconName::ChevronRight, "next")
                    .on_click(cx.listener(move |this, _, _, cx| this.select(next, cx))),
            );
        }
        row.child(ui::drag().flex_1().min_w(px(20.)))
            .child(ui::control(
                ui::Control::Settings,
                self.settings,
                cx.listener(|this, _, _, cx| this.gear(cx)),
            ))
            .into_any_element()
    }

    fn preferences(&self, cx: &Context<Self>) -> Div {
        let mut list = div()
            .flex()
            .flex_col()
            .px(px(22.))
            .pb(px(12.))
            .flex_1()
            .min_h_0();
        for site in Site::ALL {
            let name = t(site.key());
            list = list.child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .h(px(36.))
                    .border_b_1()
                    .border_color(rgb(0xe5ebef))
                    .child(badge(site))
                    .child(name)
                    .child(subtitle().flex_1().truncate().child(site.host()))
                    .child(
                        Switch::new(("site", site as usize))
                            .checked(self.prefs.enabled.contains(&site))
                            .color(rgb(0x087d70))
                            .accessibility_label(name)
                            .on_change(
                                cx.listener(move |this, _: &bool, _, cx| this.toggle(site, cx)),
                            ),
                    ),
            );
        }
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_none()
                    .px(px(22.))
                    .pt(px(14.))
                    .pb(px(6.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .child(
                                div()
                                    .flex_1()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(t("settings")),
                            )
                            .child(
                                Button::new("feedback")
                                    .small()
                                    .ghost()
                                    .label(t("feedback"))
                                    .on_click(|_, _, _| keywake_sdk::request_feedback()),
                            )
                            .child(
                                Button::new("done")
                                    .small()
                                    .primary()
                                    .label(t("done"))
                                    .on_click(cx.listener(|this, _, _, cx| this.gear(cx))),
                            ),
                    )
                    .when_some(self.selected, |d, site| {
                        d.child(
                            Button::new("open")
                                .small()
                                .ghost()
                                .icon(IconName::ExternalLink)
                                .label(t("external"))
                                .on_click(move |_, _, cx| open_external(site, cx)),
                        )
                    })
                    .child(subtitle().mt(px(3.)).child(t("settings_help")))
                    .when(self.settings_error, |d| {
                        d.child(subtitle().text_color(rgb(0xa53c1e)).child(t("storage")))
                    }),
            )
            .child(list.overflow_y_scrollbar().id("all-sites"))
    }

    fn body(&self, cx: &Context<Self>) -> Div {
        let content = div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(10.))
            .px(px(22.));
        let Some(site) = self.selected else {
            if !self.prefs.enabled.is_empty() {
                return content;
            }
            return content
                .child(
                    div()
                        .rounded(px(12.))
                        .px(px(14.))
                        .py(px(8.))
                        .bg(rgb(0xeaf7f3))
                        .text_color(rgb(0x006c60))
                        .text_size(px(19.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("文 ⇄ A"),
                )
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(16.))
                        .child(t("none")),
                )
                .child(subtitle().child(t("privacy")))
                .child(
                    Button::new("customize")
                        .small()
                        .ghost()
                        .label(t("settings"))
                        .on_click(cx.listener(|this, _, _, cx| this.gear(cx))),
                );
        };
        let status = self.tabs[&site].status;
        if matches!(status, Status::Loading | Status::Ready) {
            // In production this region is covered by the native child.
            #[cfg(test)]
            return content
                .child(badge(site))
                .child(t(site.key()))
                .child("Offline test");
            #[cfg(not(test))]
            return content;
        }
        content
            .child(badge(site))
            .child(div().font_weight(FontWeight::MEDIUM).child(t(site.key())))
            .child(subtitle().child(t(if status == Status::Failed {
                "failed"
            } else {
                "unavailable"
            })))
            .child(subtitle().child(site.host()))
            .child(
                div()
                    .flex()
                    .gap(px(10.))
                    .mt(px(6.))
                    .child(
                        Button::new("retry")
                            .small()
                            .label(t("retry"))
                            .on_click(cx.listener(move |this, _, _, cx| this.select(site, cx))),
                    )
                    .child(
                        Button::new("browser")
                            .small()
                            .primary()
                            .label(t("external"))
                            .on_click(move |_, _, cx| open_external(site, cx)),
                    ),
            )
    }
}

fn open_external(site: Site, cx: &mut App) {
    #[cfg(not(test))]
    cx.open_url(site.url());
    #[cfg(test)]
    let _ = (site, cx);
}

impl Render for Panel {
    fn render(&mut self, _w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let area = self.area.clone();
        let events = self.events.clone();
        let bounds = canvas(
            move |bounds, w, cx| {
                let physical = |v: Pixels| (f32::from(v) * w.scale_factor()).round() as i32;
                let measured = Area {
                    x: physical(bounds.origin.x),
                    y: physical(bounds.origin.y),
                    width: physical(bounds.size.width).max(0) as u32,
                    height: physical(bounds.size.height).max(0) as u32,
                    dark: Theme::global(cx).is_dark(),
                };
                if area.replace(measured) != measured {
                    let _ = events.try_send(PageEvent::Sync);
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0();
        let body = if self.settings {
            self.preferences(cx)
        } else {
            self.body(cx)
        };
        let frame = ui::frame().flex_1().min_h_0().bg(rgb(0xffffff));
        #[cfg(all(test, windows, feature = "window-tests"))]
        let frame = frame.child(
            ui::bar().child(self.titlebar(_w, cx)).children(
                [
                    ui::Control::Pin,
                    ui::Control::Minimize,
                    ui::Control::Zoom,
                    ui::Control::Close,
                ]
                .into_iter()
                .map(|c| ui::control(c, false, |_, _, _| {})),
            ),
        );
        frame
            .when_some(self.local.as_ref(), |d, local| {
                d.child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .px(px(12.))
                        .py(px(6.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(Textarea::new(local).h(px(62.))),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(4.))
                                .child(subtitle().child(t("local")))
                                .child(
                                    div()
                                        .flex()
                                        .gap(px(4.))
                                        .child(
                                            Button::new("copy")
                                                .small()
                                                .primary()
                                                .label(t("copy"))
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    if let Some(local) = this.local.take() {
                                                        let value =
                                                            local.read(cx).value().to_string();
                                                        cx.write_to_clipboard(
                                                            ClipboardItem::new_string(value),
                                                        );
                                                        this.sync(cx);
                                                    }
                                                })),
                                        )
                                        .child(
                                            Button::new("dismiss")
                                                .small()
                                                .ghost()
                                                .label(t("dismiss"))
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.local = None;
                                                    this.sync(cx)
                                                })),
                                        ),
                                ),
                        ),
                )
            })
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .child(bounds)
                    .child(body),
            )
    }
}
