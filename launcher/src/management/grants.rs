use super::*;
use crate::access::{self, Key};
use keywake_catalog::permissions::Trigger;
use keywake_protocol::PermissionState as State;

struct Sheet {
    launcher: WeakEntity<Launcher>,
    focus: FocusHandle,
    rows: Vec<Key>,
    #[cfg(windows)]
    _icons: keywake_platform::icon::WindowIcons,
}
impl Launcher {
    pub(crate) fn review_pending(&mut self, cx: &mut Context<Self>) {
        if self.access.pending.is_empty()
            || self.verifying
            || self.exiting
            || self.access.opening
            || self.first_dialog.is_some()
            || self.needs_permission
        {
            return;
        }
        if let Some(win) = self.access.sheet
            && win.update(cx, |_, _, _| {}).is_ok()
        {
            return;
        }
        self.access.opening = true;
        let mut options = ui::options(cx, text(self.lang, "grant_title"), 466.);
        options.window_bounds = Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(580.), px(466.)),
            cx,
        )));
        options.window_min_size = Some(size(px(460.), px(300.)));
        let launcher = cx.weak_entity();
        let task = gpui_kit::open_window(options, cx, move |w, cx| {
            ui::configure_surface(w, cx);
            cx.new(|cx| {
                let weak = cx.weak_entity();
                w.on_window_should_close(cx, move |w, cx| {
                    weak.update(cx, |sheet: &mut Sheet, cx| sheet.dismiss(w, cx))
                        .is_err()
                });
                let focus = cx.focus_handle();
                w.focus(&focus, cx);
                if let Some(a) = launcher.upgrade() {
                    cx.observe(&a, |_: &mut Sheet, _, cx| cx.notify()).detach();
                }
                Sheet {
                    launcher,
                    focus,
                    rows: Vec::new(),
                    #[cfg(windows)]
                    _icons: crate::brand_icons(w),
                }
            })
        });
        cx.spawn(async move |app, cx| {
            let result = task.await;
            let _ = app.update(cx, |a, cx| {
                a.access.opening = false;
                a.access.sheet = result.ok().map(|(w, _)| w);
                cx.notify();
            });
        })
        .detach();
    }
    fn grant_row(
        &self,
        key: &Key,
        index: usize,
        launcher: WeakEntity<Launcher>,
        sheet: bool,
    ) -> Div {
        let Some((p, r)) = self.declaration(key) else {
            return div();
        };
        let t = |k| text(self.lang, k);
        let state = self
            .access
            .states
            .get(key)
            .copied()
            .unwrap_or(State::Unavailable);
        let status = t(match state {
            State::Unknown => "grant_pending",
            State::Denied => "grant_denied",
            State::Allowed => "grant_allowed",
            State::Unavailable => "grant_failed",
        });
        let mut body = div()
            .py(px(12.))
            .border_b_1()
            .border_color(rgb(0xe5ebef))
            .text_size(px(13.));
        if sheet {
            body = body.child(
                row().gap_2().child(ui::plugin_icon(&p.icon, 30.)).child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .truncate()
                                .child(p.name.clone()),
                        )
                        .child(muted().child(format!("{} · {}", source(self.lang, p), p.id))),
                ),
            );
        }
        let trigger = t(match r.trigger {
            Trigger::Start => "grant_start",
            Trigger::Use => "grant_use",
        });
        body = body
            .child(
                div()
                    .mt(px(7.))
                    .line_height(px(19.))
                    .child(r.purpose(self.lang).to_owned()),
            )
            .child(
                muted()
                    .mt(px(4.))
                    .child(format!("{trigger} · {} / {}", r.id, r.scope)),
            );
        let mut buttons = row().mt(px(8.)).gap_2().child(
            div()
                .flex_1()
                .text_color(rgb(if state == State::Allowed {
                    0x087d70
                } else {
                    0x5f7183
                }))
                .child(status),
        );
        let action = |allow: bool, label: &'static str| {
            let launcher = launcher.clone();
            let key = key.clone();
            market::action(
                (if allow { "grant" } else { "deny" }, index),
                label,
                allow,
                false,
            )
            .on_click(move |_, _window, cx| {
                let _ = launcher.update(cx, |a, cx| {
                    if sheet && !a.access.pending.iter().any(|(_, k)| k == &key) {
                        return;
                    }
                    #[cfg(windows)]
                    let capture = sheet
                        && allow
                        && key.0 == crate::capture::ID
                        && a.access.pending.as_slice() == [(0, key.clone())];
                    if !a.decide(&key, allow, cx) {
                        return;
                    }
                    #[cfg(windows)]
                    if capture {
                        let sheet_id = ui::native_id(_window);
                        a.access.sheet = None;
                        _window.remove_window();
                        let main = a.main_window;
                        let weak = cx.weak_entity();
                        cx.defer(move |cx| {
                            let _ = main.update(cx, |_, w, cx| {
                                let _ = weak.update(cx, |a, cx| {
                                    if let Some(p) = a
                                        .plugins
                                        .iter()
                                        .find(|p| p.id == crate::capture::ID)
                                        .cloned()
                                    {
                                        a.open_capture(p, sheet_id, w, cx);
                                    }
                                });
                            });
                        });
                    }
                });
            })
        };
        if !sheet || state == State::Unknown {
            if matches!(state, State::Unknown | State::Allowed) {
                buttons = buttons.child(action(
                    false,
                    t(if state == State::Allowed {
                        "grant_revoke"
                    } else {
                        "grant_deny"
                    }),
                ));
            }
            if matches!(state, State::Unknown | State::Denied) {
                buttons = buttons.child(action(true, t("grant_allow")));
            }
        }
        body.child(buttons)
            .when(self.access.error.as_ref() == Some(key), |d| {
                d.child(muted().text_color(rgb(0xac411c)).child(t("grant_failed")))
            })
    }
}
impl Management {
    pub(super) fn permission_options(
        &self,
        a: &Launcher,
        p: &Plugin,
        _: &Context<Self>,
    ) -> Option<Div> {
        let mut block = div()
            .mt(px(16.))
            .child(section(text(a.lang, "grant_title")));
        let mut count = 0;
        for r in p.permissions.iter().filter(|r| !access::history(p, r)) {
            block = block.child(a.grant_row(&Key::new(p, r), count, self.launcher.clone(), false));
            count += 1;
        }
        (count > 0).then_some(block)
    }
}

impl Sheet {
    fn dismiss(&self, w: &mut Window, cx: &mut Context<Self>) {
        let _ = self.launcher.update(cx, |a, cx| {
            a.access.pending.retain(|(_, k)| !self.rows.contains(k));
            a.access.sheet = None;
            if w.is_window_active() && !a.hidden && a.active.is_none() && !a.settings {
                let _ = a.main_window.update(cx, |_, w, _| w.activate_window());
            }
            cx.notify();
        });
        w.remove_window();
    }
}
impl Render for Sheet {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(app) = self.launcher.upgrade() else {
            return div();
        };
        let a = app.read(cx);
        for (_, k) in &a.access.pending {
            if !self.rows.contains(k) {
                self.rows.push(k.clone());
            }
        }
        let t = |k| text(a.lang, k);
        let mut list = div().flex_1().min_h_0().px(px(22.));
        for (i, key) in self.rows.iter().enumerate() {
            if a.access.pending.iter().any(|(_, k)| k == key)
                || a.access
                    .states
                    .get(key)
                    .is_some_and(|v| *v != State::Unknown)
            {
                list = list.child(a.grant_row(key, i, self.launcher.clone(), true));
            }
        }
        ui::frame()
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(|this, e: &KeyDownEvent, w, cx| {
                if e.keystroke.key == "escape" {
                    cx.stop_propagation();
                    w.prevent_default();
                    this.dismiss(w, cx);
                }
            }))
            .child(
                ui::bar()
                    .child(
                        ui::drag()
                            .flex_1()
                            .justify_start()
                            .pl(px(10.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(format!("{} · {}", a.lang.text("app"), t("grant_title"))),
                    )
                    .child(ui::control(
                        Control::Close,
                        false,
                        cx.listener(|this, _, w, cx| this.dismiss(w, cx)),
                    )),
            )
            .child(list.overflow_y_scrollbar().id("requests"))
            .child(
                row()
                    .gap_3()
                    .px(px(22.))
                    .py(px(12.))
                    .child(muted().flex_1().child(t("grant_help")))
                    .child(
                        market::action(
                            "later",
                            t(if a.access.pending.is_empty() {
                                "grant_done"
                            } else {
                                "grant_later"
                            }),
                            false,
                            false,
                        )
                        .on_click(cx.listener(|this, _, w, cx| this.dismiss(w, cx))),
                    ),
            )
    }
}
