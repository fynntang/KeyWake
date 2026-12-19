//! Both details screens operate on an installed identity, never a display name.
use super::market::action;
use super::*;

impl Management {
    pub(super) fn program_actions(&self, app: &Launcher, p: &Plugin, cx: &Context<Self>) -> Div {
        let t = |k| text(app.lang, k);
        let selected = p.clone();
        let id = p.id.clone();
        let end_id = id.clone();
        let busy = app.market.progress.is_some();
        let running = app.plugin_status(&p.id) != "stopped";
        let disabled = busy || p.unavailable.is_some();
        let another = app.active.as_ref().is_some_and(|a| a.plugin.id != p.id);
        row()
            .flex_wrap()
            .child(
                action("launch-program", t("program_open"), true, disabled).when(!disabled, |d| {
                    d.on_click(cx.listener(move |this, _, _, cx| {
                        if another {
                            this.notice = Some("program_other");
                            cx.notify();
                            return;
                        }
                        this.open_program(id.clone(), cx);
                    }))
                }),
            )
            .when(!p.id.starts_with("dev-"), |d| {
                d.child(
                    action("uninstall", t("uninstall"), false, busy)
                        .text_color(rgb(0xa53c1e))
                        .when(!busy, |d| {
                            d.on_click(cx.listener(move |this, _, _, cx| {
                                this.page = Page::Uninstall(Box::new(selected.clone()));
                                this.notice = None;
                                cx.notify();
                            }))
                        }),
                )
            })
            .when(running, |d| {
                d.child(
                    action("end-program", t("end_program"), false, false)
                        .text_color(rgb(0xa53c1e))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.page = Page::End(end_id.clone());
                            this.notice = None;
                            cx.notify();
                        })),
                )
                .child(muted().child(t(app.plugin_status(&p.id))))
            })
            .when_some(p.unavailable, |d, why| {
                d.child(muted().text_color(rgb(0xa53c1e)).child(t(why)))
            })
    }

    pub(super) fn end_confirmation(&self, app: &Launcher, p: &Plugin, cx: &Context<Self>) -> Div {
        let t = |k| text(app.lang, k);
        let id = p.id.clone();
        let cancel_id = id.clone();
        let running = app.plugin_status(&id) != "stopped";
        div()
            .child(heading(t("end_title")))
            .child(
                row()
                    .my(px(18.))
                    .child(ui::plugin_icon(&p.icon, 40.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(heading(p.name.clone()))
                            .child(muted().child(p.id.clone())),
                    ),
            )
            .child(
                div()
                    .line_height(px(22.))
                    .text_color(rgb(0xa53c1e))
                    .child(t(if running { "end_warning" } else { "stopped" })),
            )
            .child(
                row()
                    .mt(px(20.))
                    .justify_end()
                    .child(
                        action("cancel-end", t("market_cancel"), false, false).on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.page = Page::Plugin(cancel_id.clone());
                                cx.notify();
                            }),
                        ),
                    )
                    .when(running, |d| {
                        d.child(
                            action("confirm-end", t("end_program"), true, false)
                                .bg(rgb(0xa53c1e))
                                .hover(|s| s.bg(rgb(0x852b16)))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if !matches!(&this.page, Page::End(target) if target == &id) {
                                        return;
                                    }
                                    this.page = Page::Plugin(id.clone());
                                    let _ = this.launcher.update(cx, |a, cx| {
                                        if a.plugin_status(&id) != "stopped" {
                                            a.end_plugin(&id, cx);
                                        }
                                    });
                                    cx.notify();
                                })),
                        )
                    }),
            )
    }

    fn open_program(&mut self, id: String, cx: &mut Context<Self>) {
        let weak = self.launcher.clone();
        let Some(view) = weak.upgrade() else { return };
        let main = view.read(cx).main_window;
        cx.defer(move |cx| {
            let _ = main.update(cx, |_, w, cx| {
                let _ = weak.update(cx, |a, cx| {
                    let Some(p) = a.plugins.iter().find(|p| p.id == id).cloned() else {
                        return;
                    };
                    if a.active.as_ref().is_some_and(|entry| entry.plugin.id != id) {
                        return;
                    }
                    a.wake(w, cx);
                    if a.active.is_none() {
                        a.open(p, w, cx);
                    }
                });
            });
        });
    }

    pub(super) fn removal(&self, app: &Launcher, p: &Plugin, cx: &Context<Self>) -> Div {
        let t = |k| text(app.lang, k);
        let id = p.id.clone();
        let selected = p.clone();
        let running = app.plugin_status(&p.id) != "stopped";
        let busy = app.market.progress.is_some();
        div()
            .child(heading(t("remove_title")))
            .child(
                row()
                    .my(px(18.))
                    .child(ui::plugin_icon(&p.icon, 40.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                row()
                                    .child(heading(p.name.clone()))
                                    .child(muted().child(version(app.lang, &p.version))),
                            )
                            .child(muted().child(format!(
                                "{}  ·  {}",
                                provided(app.lang, &p.author),
                                p.id
                            ))),
                    ),
            )
            .child(div().line_height(px(22.)).child(t("remove_data")))
            .child(muted().mt(px(10.)).child(t(if p.system {
                "restore_info"
            } else {
                "reinstall_info"
            })))
            .when(running, |d| {
                d.child(
                    div()
                        .mt(px(13.))
                        .text_color(rgb(0xa53c1e))
                        .child(t("uninstall_busy")),
                )
            })
            .child(
                row()
                    .mt(px(20.))
                    .justify_end()
                    .child(
                        action("cancel-remove", t("market_cancel"), false, false).on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.page = Page::Plugin(id.clone());
                                this.notice = None;
                                cx.notify();
                            }),
                        ),
                    )
                    .child(
                        action("confirm-remove", t("remove_confirm"), true, busy || running)
                            .bg(rgb(0xa53c1e))
                            .when(!busy && !running, |d| {
                                d.hover(|s| s.bg(rgb(0x852b16)))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                    if !matches!(&this.page,Page::Uninstall(p) if p.id==selected.id)
                                    {
                                        return;
                                    }
                                    let _ = this
                                        .launcher
                                        .update(cx, |a, cx| a.remove_program(selected.clone(), cx));
                                    this.page = Page::Overview;
                                    this.notice = None;
                                    cx.notify();
                                }))
                            }),
                    ),
            )
    }
}

impl Launcher {
    fn remove_program(&mut self, p: Plugin, cx: &mut Context<Self>) {
        if p.id.starts_with("dev-") || self.market.progress.is_some() {
            return;
        }
        self.market.target = None;
        if self.plugin_status(&p.id) != "stopped" {
            self.market.result = Some(Err("uninstall_busy"));
            cx.notify();
            return;
        }
        self.market.progress = Some("removing");
        self.market.removing = Some(p.id.clone());
        self.market.result = None;
        self.preview_task = None;
        self.preview = None;
        let locations = self
            .general
            .data_locations(&self.data_root)
            .unwrap_or_default();
        let root = self.root.clone();
        cx.notify();
        cx.spawn(async move |weak, cx| {
            let id = p.id.clone();
            let result = cx
                .background_executor()
                .spawn(async move { keywake_market::uninstall(&root, &locations, &p, false) })
                .await;
            let _ = weak.update(cx, |a, cx| {
                a.market.progress = None;
                a.market.removing = None;
                a.market.result = Some(result.map(|_| "removed"));
                a.management_action(Action::Rescan, cx);
                if !a.plugins.iter().any(|p| p.id == id)
                    && (!a.home.forget(&id) || !a.preferences.forget(&id))
                {
                    a.market.result = Some(Err("unsaved"));
                }
                cx.notify();
            });
        })
        .detach();
    }
}
