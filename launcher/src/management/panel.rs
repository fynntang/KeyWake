//! The launcher owns the live values. Only a pending destructive change is local.
use super::*;

#[derive(Default)]
pub(super) struct Options {
    pending: Option<(u8, u8)>,
    failed: bool,
}

impl Options {
    pub(super) fn sync(&mut self, current: Option<(bool, u8)>) {
        if let Some((before, _)) = self.pending
            && current.map(|(_, days)| days) != Some(before)
        {
            self.pending = None;
        }
    }

    pub(super) fn cancel(&mut self) -> bool {
        self.pending.take().is_some()
    }
}

pub(super) fn tracked(_key: &'static str, element: impl IntoElement) -> AnyElement {
    #[cfg(all(test, windows, feature = "window-tests"))]
    let element = div().relative().flex_none().child(element).child(
        canvas(
            move |bounds, _, _| crate::window_tests::market::record(_key, bounds),
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0(),
    );
    element.into_any_element()
}

impl Management {
    fn save_panel(&mut self, enabled: Option<bool>, days: Option<u8>, cx: &mut Context<Self>) {
        let pending = self.panel.pending.take();
        self.panel.failed = !self
            .launcher
            .update(cx, |a, cx| {
                let Some((_, current)) = a.panel_options else {
                    return false;
                };
                if let Some(next) = days
                    && next < current
                    && pending != Some((current, next))
                {
                    return false;
                }
                a.set_panel_options(enabled, days, cx)
            })
            .unwrap_or(false);
        cx.notify();
    }

    pub(super) fn panel_options(&self, app: &Launcher, cx: &Context<Self>) -> Div {
        let t = |key| text(app.lang, key);
        let area = div().mt(px(14.)).mb(px(12.));
        let Some((enabled, days)) = app.panel_options else {
            return area.child(muted().text_color(rgb(0xa53c1e)).child(t("panel_invalid")));
        };
        let mut choices = row().gap(px(4.)).flex_wrap();
        for (next, key) in [
            (1, "panel-days-1"),
            (3, "panel-days-3"),
            (7, "panel-days-7"),
            (14, "panel-days-14"),
            (30, "panel-days-30"),
        ] {
            let selected = days == next;
            choices = choices.child(tracked(
                key,
                div()
                    .id(key)
                    .role(Role::Button)
                    .aria_label(format!("{} · {next}", t("panel_days")))
                    .aria_selected(selected)
                    .w(px(38.))
                    .h(px(30.))
                    .rounded(px(6.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .text_size(px(13.))
                    .bg(rgb(0xf0f4f6))
                    .when(selected, |d| d.bg(rgb(0x087d70)).text_color(rgb(0xffffff)))
                    .when(!selected, |d| d.hover(|s| s.bg(rgb(0xe1f1ed))))
                    .child(next.to_string())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.panel.failed = false;
                        this.panel.pending = (next < days).then_some((days, next));
                        if next > days {
                            this.save_panel(None, Some(next), cx);
                        } else {
                            cx.notify();
                        }
                    })),
            ));
        }
        let allowed = app.panel_consent == Some(true);
        let mut area = area
            .child(
                row()
                    .justify_between()
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .child(t(if app.panel_recording {
                                "history_running"
                            } else if allowed {
                                "history_idle"
                            } else {
                                "history_off"
                            })),
                    )
                    .child(
                        market::action(
                            "grant-history",
                            t(if allowed {
                                "history_revoke"
                            } else {
                                "history_review"
                            }),
                            !allowed,
                            false,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.panel.failed = !this
                                .launcher
                                .update(cx, |a, cx| {
                                    if allowed {
                                        a.revoke_panel(cx)
                                    } else {
                                        a.ask_permission(cx);
                                        true
                                    }
                                })
                                .unwrap_or(false);
                            cx.notify();
                        })),
                    ),
            )
            .when(allowed, |area| {
                area.child(
                    row()
                        .justify_between()
                        .child(
                            div()
                                .font_weight(FontWeight::MEDIUM)
                                .child(t("panel_record")),
                        )
                        .child(tracked(
                            "panel-record",
                            Switch::new("panel-record")
                                .checked(enabled)
                                .color(rgb(0x087d70))
                                .accessibility_label(t("panel_record"))
                                .on_change(cx.listener(|this, value: &bool, _, cx| {
                                    this.save_panel(Some(*value), None, cx)
                                })),
                        )),
                )
            })
            .child(muted().mt(px(4.)).child(t("panel_privacy")))
            .child(
                row()
                    .mt(px(12.))
                    .justify_between()
                    .flex_wrap()
                    .child(div().font_weight(FontWeight::MEDIUM).child(t("panel_days")))
                    .child(choices),
            )
            .child(muted().mt(px(4.)).child(t("panel_limit")));
        if let Some((before, next)) = self.panel.pending {
            area = area.child(
                div()
                    .mt(px(9.))
                    .child(
                        muted()
                            .text_color(rgb(0xa53c1e))
                            .child(t("panel_warning").replace("{days}", &next.to_string())),
                    )
                    .child(
                        row()
                            .mt(px(8.))
                            .justify_end()
                            .child(
                                market::action("panel-cancel", t("market_cancel"), false, false)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.panel.cancel();
                                        cx.notify();
                                    })),
                            )
                            .child(
                                market::action("panel-confirm", t("panel_confirm"), true, false)
                                    .bg(rgb(0xa53c1e))
                                    .hover(|s| s.bg(rgb(0x852b16)))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if this.panel.pending == Some((before, next)) {
                                            this.save_panel(None, Some(next), cx);
                                        }
                                    })),
                            ),
                    ),
            );
        }
        area.when(self.panel.failed, |d| {
            d.child(
                muted()
                    .mt(px(7.))
                    .text_color(rgb(0xa53c1e))
                    .child(t("panel_failed")),
            )
        })
    }
}

#[core::prelude::v1::test]
fn retention_confirmation_tracks_current_policy() {
    let mut state = Options {
        pending: Some((7, 3)),
        failed: false,
    };
    state.sync(Some((true, 7)));
    assert_eq!(state.pending, Some((7, 3)));
    state.sync(Some((true, 14)));
    assert_eq!(state.pending, None);
    state.pending = Some((14, 3));
    assert!(state.cancel());
    assert!(!state.cancel());
}
