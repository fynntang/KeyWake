use super::*;

pub(crate) struct Consent {
    inline: bool,
    icon: String,
    launcher: WeakEntity<Launcher>,
    focus: FocusHandle,
    lang: Lang,
    days: u8,
    paused: bool,
    failed: bool,
    busy: bool,
    #[cfg(windows)]
    _icons: Option<keywake_platform::icon::WindowIcons>,
}

impl Launcher {
    pub(crate) fn show_first_permission(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.needs_permission
            || self.hidden
            || (self.settings && !self.resume_panel)
            || self.exiting
            || self.active.is_some()
            || (!w.is_visible() && !self.resume_panel)
        {
            return;
        }
        self.needs_permission = false;
        self.read_panel_options();
        let Some((_, days)) = self.panel_options else {
            return;
        };
        let Some(plugin) = self
            .plugins
            .iter()
            .find(|p| p.builtin_panel() && p.unavailable.is_none())
        else {
            return;
        };
        let icon = plugin.icon.clone();
        let paused = self.previously_paused();
        if self.panel_consent.is_some() {
            return;
        }
        #[cfg(all(test, windows, feature = "window-tests"))]
        if std::env::var_os("KEYWAKE_TEST_MARKET").is_some() {
            crate::window_tests::first_frame(w);
        }
        // Dismissal, including losing the window, is a persistent refusal.
        if !self.set_permission(false, cx) {
            self.status = Some("storage_error");
            cx.notify();
            return;
        }
        let lang = self.lang;
        let launcher = cx.weak_entity();
        self.first_dialog = Some(cx.new(|cx| {
            let focus = cx.focus_handle();
            w.focus(&focus, cx);
            Consent {
                inline: true,
                icon,
                launcher,
                focus,
                lang,
                days,
                paused,
                failed: false,
                busy: false,
                #[cfg(windows)]
                _icons: None,
            }
        }));
        self.present(w, cx);
    }

    pub(crate) fn dismiss_first_permission(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.first_dialog.take().is_some() && !self.hidden && !self.exiting {
            if std::mem::take(&mut self.resume_panel)
                && let Some(p) = self.plugins.iter().find(|p| p.builtin_panel()).cloned()
            {
                self.open(p, w, cx);
                return;
            }
            // Restore GPUI focus only. Never call SetForegroundWindow on dismissal.
            self.present(w, cx);
            self.review_pending(cx);
        }
    }
    fn previously_paused(&self) -> bool {
        self.panel_config()
            .and_then(|path| keywake_options::read(&path).ok())
            .is_some_and(|v| v["enabled"] == false)
    }
    pub(crate) fn ask_permission(&mut self, cx: &mut Context<Self>) {
        if let Some(handle) = self.consent_window.take()
            && handle.update(cx, |_, w, _| w.activate_window()).is_ok()
        {
            self.consent_window = Some(handle);
            return;
        }
        let Some((_, days)) = self.panel_options else {
            return;
        };
        let paused = self.previously_paused();
        let Some(icon) = self
            .plugins
            .iter()
            .find(|p| p.builtin_panel())
            .map(|p| p.icon.clone())
        else {
            return;
        };
        let lang = self.lang;
        let launcher = cx.weak_entity();
        let dimensions = size(px(494.), px(326.));
        let mut opts = ui::options(cx, text(lang, "history_title"), 326.);
        opts.window_bounds = Some(WindowBounds::Windowed(Bounds::centered(
            None, dimensions, cx,
        )));
        opts.window_min_size = Some(dimensions);
        let task = gpui_kit::open_window(opts, cx, move |w, cx| {
            ui::configure_surface(w, cx);
            cx.new(|cx| {
                let weak = cx.weak_entity();
                w.on_window_should_close(cx, move |_, cx| {
                    weak.upgrade()
                        .is_none_or(|dialog: Entity<Consent>| !dialog.read(cx).busy)
                });
                let focus = cx.focus_handle();
                w.focus(&focus, cx);
                Consent {
                    inline: false,
                    icon,
                    launcher,
                    focus,
                    days,
                    lang,
                    paused,
                    failed: false,
                    busy: false,
                    #[cfg(windows)]
                    _icons: Some(crate::brand_icons(w)),
                }
            })
        });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |a, cx| {
                match result {
                    Ok((win, _)) => a.consent_window = Some(win),
                    Err(_) => a.status = Some("settings_error"),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(test)]
pub(crate) static MOCK_REJECT: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

impl Consent {
    fn finish_verification(&mut self, verified: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.busy = false;
        let applied = self
            .launcher
            .update(cx, |app, cx| {
                app.verifying = false;
                app.read_panel_options();
                verified
                    && !app.exiting
                    && (!self.inline || (!app.hidden && app.first_dialog.is_some()))
                    && app.panel_options.is_some_and(|(_, days)| days == self.days)
                    && app.set_permission(true, cx)
            })
            .unwrap_or(false);
        if applied {
            self.close(w, cx);
        } else {
            self.failed = true;
            cx.notify();
        }
    }

    fn verify(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.failed = false;
        let _ = self.launcher.update(cx, |app, _| app.verifying = true);
        cx.notify();
        #[cfg(test)]
        self.finish_verification(
            std::env::var_os("KEYWAKE_PRIVATE_DESKTOP").is_some()
                && !MOCK_REJECT.swap(false, std::sync::atomic::Ordering::Relaxed),
            w,
            cx,
        );
        #[cfg(not(test))]
        {
            let id = ui::native_id(w);
            let message = text(self.lang, "verify_history");
            cx.spawn_in(w, async move |dialog, cx| {
                let ok = cx
                    .background_executor()
                    .spawn(async move { keywake_identity::verify(id, message).is_ok() })
                    .await;
                let _ = dialog.update_in(cx, |view, w, cx| view.finish_verification(ok, w, cx));
            })
            .detach();
        }
    }
    fn close(&self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        if self.inline {
            let _ = self
                .launcher
                .update(cx, |a, cx| a.dismiss_first_permission(w, cx));
        } else {
            if w.is_window_active()
                && let Some(manager) = self.launcher.upgrade().and_then(|a| a.read(cx).manager)
            {
                let _ = manager.update(cx, |_, window, _| window.activate_window());
            }
            w.remove_window();
        }
    }
}

impl Render for Consent {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = |key| text(self.lang, key);
        ui::frame()
            .track_focus(&self.focus)
            .flex_1()
            .min_h_0()
            .capture_key_down(cx.listener(|this, e: &KeyDownEvent, w, cx| {
                cx.stop_propagation();
                w.prevent_default();
                if e.keystroke.key == "escape" && !e.is_held {
                    this.close(w, cx);
                }
            }))
            .child(
                ui::bar()
                    .child(
                        ui::drag()
                            .flex_1()
                            .justify_start()
                            .pl(px(10.))
                            .gap(px(10.))
                            .child(ui::plugin_icon(&self.icon, 28.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(16.))
                            .child(t("history_title"))
                            .child(muted().text_size(px(11.)).child(keywake_catalog::CLIPBOARD)),
                    )
                    .child(ui::control(
                        Control::Close,
                        false,
                        cx.listener(|this, _, w, cx| this.close(w, cx)),
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .px(px(24.))
                    .pt(px(15.))
                    .gap(px(10.))
                    .line_height(px(21.))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(19.))
                            .child(t("history_question")),
                    )
                    .child(t("history_scope").replace("{days}", &self.days.to_string()))
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(rgb(0x52677b))
                            .child(t("history_stop")),
                    )
                    .when(self.paused, |d| {
                        d.child(div().text_size(px(13.)).child(t("history_paused")))
                    })
                    .when(self.failed, |d| {
                        d.child(
                            div()
                                .text_size(px(12.))
                                .text_color(rgb(0xac411c))
                                .child(t("verify_denied")),
                        )
                    }),
            )
            .child(
                row()
                    .justify_end()
                    .gap(px(10.))
                    .px(px(24.))
                    .pb(px(19.))
                    .child(
                        market::action("decline", t("history_decline"), false, false)
                            .on_click(cx.listener(|this, _, w, cx| this.close(w, cx))),
                    )
                    .child(
                        market::action(
                            "allow",
                            t(if self.busy {
                                "verifying"
                            } else {
                                "history_allow"
                            }),
                            true,
                            self.busy,
                        )
                        .on_click(cx.listener(|this, _, w, cx| this.verify(w, cx))),
                    ),
            )
    }
}
