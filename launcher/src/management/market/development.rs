//! Explicit, local-only native development, separate from official listings.
use super::*;

impl Management {
    pub(in crate::management) fn development_navigation(
        &self,
        app: &Launcher,
        cx: &Context<Self>,
    ) -> Div {
        let label = text(app.lang, "dev_title");
        let switch = Switch::new("development")
            .checked(app.dev_enabled)
            .disabled(app.market.progress.is_some() || self.browse.packing)
            .color(rgb(0x087d70))
            .accessibility_label(label)
            .on_change(cx.listener(|this, value: &bool, w, cx| {
                if *value {
                    this.notice = None;
                    this.page = Page::Development;
                    w.focus(&this.focus, cx);
                    cx.notify();
                } else {
                    this.toggle_development(false, w, cx);
                }
            }));
        row()
            .flex_none()
            .gap(px(7.))
            .child(muted().child(label))
            .child(panel::tracked(label, switch))
    }

    fn toggle_development(&mut self, enabled: bool, w: &mut Window, cx: &mut Context<Self>) {
        let saved = self
            .launcher
            .update(cx, |app, cx| {
                app.market.progress.is_none()
                    && app.dev_enabled != enabled
                    && app.set_dev_enabled(enabled, w, cx)
            })
            .unwrap_or(false);
        if saved {
            self.navigate(Destination::Discover, w, cx);
        } else {
            self.notice = Some("dev_error");
            cx.notify();
        }
    }

    fn choose_build(&mut self, pack: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(app) = self.launcher.upgrade() else {
            return;
        };
        let state = app.read(cx);
        if !state.dev_enabled || self.browse.packing || state.market.progress.is_some() {
            return;
        }
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(text(state.lang, "dev_select").into()),
        });
        self.notice = None;
        cx.spawn_in(w, async move |view, cx| {
            let dir = match picked.await {
                Ok(Ok(Some(paths))) if paths.len() == 1 => paths.into_iter().next().unwrap(),
                Ok(Ok(None)) => return,
                _ => {
                    let _ = view.update(cx, |this, cx| {
                        this.notice = Some("market_path");
                        cx.notify();
                    });
                    return;
                }
            };
            let _ = view.update_in(cx, |this, _, cx| {
                if !matches!(this.page, Page::Discover) || !app.read(cx).dev_enabled {
                    return;
                }
                if !pack {
                    let result = app.update(cx, |a, cx| a.change_unpacked(&dir, true, cx));
                    this.notice = result.err();
                    cx.notify();
                    return;
                }
                let name = format!(
                    "{}.zip",
                    dir.file_name().unwrap_or_default().to_string_lossy()
                );
                let output = cx.prompt_for_new_path(dir.parent().unwrap_or(&dir), Some(&name));
                this.browse.packing = true;
                cx.notify();
                cx.spawn(async move |view, cx| {
                    let result = match output.await {
                        Ok(Ok(Some(dest))) => Some(
                            cx.background_executor()
                                .spawn(async move { keywake_market::pack_development(&dir, &dest) })
                                .await,
                        ),
                        Ok(Ok(None)) => None,
                        _ => Some(Err("market_path")),
                    };
                    let _ = view.update(cx, |this, cx| {
                        this.browse.packing = false;
                        this.notice = result.map(|r| r.err().unwrap_or("dev_packed"));
                        cx.notify();
                    });
                })
                .detach();
            });
        })
        .detach();
    }

    pub(super) fn development_actions(&self, app: &Launcher, cx: &Context<Self>) -> Div {
        let t = |key| text(app.lang, key);
        let busy = self.browse.packing || app.market.progress.is_some();
        let mut tools = row().flex_wrap().gap(px(7.));
        for (key, pack) in [("dev_load", false), ("dev_pack", true)] {
            tools = tools.child(action(key, t(key), false, busy).when(!busy, |b| {
                b.on_click(cx.listener(move |this, _, w, cx| this.choose_build(pack, w, cx)))
            }));
        }
        let dir = app.root.join("dev-plugins");
        tools = tools.child(label_link("dev-open", t("dev_open")).on_click(cx.listener(
            move |this, _, _, cx| {
                #[cfg(not(test))]
                let opened = {
                    use keywake_locations::{Action, Provider};
                    keywake_location_platform::System
                        .open(&dir, Action::Folder)
                        .is_ok()
                };
                #[cfg(test)]
                let opened = dir.is_dir();
                this.notice = (!opened).then_some("dev_open_error");
                cx.notify();
            },
        )));
        let mut block = div().mb(px(12.)).child(tools);
        if self.browse.packing {
            block = block.child(muted().child(t("dev_packing")));
        }
        for (i, path) in app.general.unpacked.iter().enumerate() {
            let path = path.clone();
            let label = path.display().to_string();
            block = block.child(
                row()
                    .mt(px(5.))
                    .child(
                        muted()
                            .id(("dev-path", i))
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .tooltip({
                                let label = label.clone();
                                move |w, cx| {
                                    component::tooltip::Tooltip::new(label.clone()).build(w, cx)
                                }
                            })
                            .child(label),
                    )
                    .child(
                        action(("dev-forget", i), t("dev_forget"), false, busy).when(!busy, |b| {
                            b.on_click(cx.listener(move |this, _, _, cx| {
                                this.notice = this
                                    .launcher
                                    .update(cx, |a, cx| a.change_unpacked(&path, false, cx))
                                    .unwrap_or(Err("dev_error"))
                                    .err();
                                cx.notify();
                            }))
                        }),
                    ),
            );
        }
        block
    }

    pub(in crate::management) fn development(
        &self,
        app: &Launcher,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let t = |key| text(app.lang, key);
        let dir = app.root.join("dev-plugins");
        let columns = ((f32::from(window.viewport_size().width) - 300.) / 9.).max(20.) as usize;
        let shown = dir.to_string_lossy();
        let path = details::wrap(shown.strip_prefix(r"\\?\").unwrap_or(&shown), columns);
        div()
            .text_size(px(14.))
            .line_height(px(22.))
            .child(heading(t("dev_heading")))
            .child(muted().mt(px(9.)).child(t("dev_help")))
            .child(
                div()
                    .my(px(14.))
                    .p(px(12.))
                    .rounded(px(6.))
                    .bg(rgb(0xeaf7f3))
                    .text_color(rgb(0x006c60))
                    .text_size(px(13.))
                    .child(path)
                    .child(muted().mt(px(5.)).child(t("dev_structure"))),
            )
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t("dev_warning")),
            )
            .child(div().mt(px(6.)).child(t("dev_risk")))
            .child(muted().mt(px(8.)).child(t("dev_manage")))
            .child(
                row()
                    .flex_wrap()
                    .mt(px(18.))
                    .child(
                        action("dev-back", t("market_cancel"), false, false).on_click(cx.listener(
                            |this, _, w, cx| this.navigate(Destination::Discover, w, cx),
                        )),
                    )
                    .child(action("dev-toggle", t("dev_enable"), true, false).on_click(
                        cx.listener(|this, _, w, cx| {
                            if matches!(this.page, Page::Development) {
                                this.toggle_development(true, w, cx);
                            }
                        }),
                    )),
            )
    }
}
