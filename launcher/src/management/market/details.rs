use super::*;

// Long URLs and hashes must remain legible in the narrow settings pane.
pub(super) fn wrap(value: &str, columns: usize) -> String {
    let mut width = 0;
    let mut s = String::new();
    for ch in value.chars() {
        width += if ch.is_ascii() { 1 } else { 2 };
        if width > columns {
            s.push('\n');
            width = if ch.is_ascii() { 1 } else { 2 };
        }
        s.push(ch);
    }
    s
}

fn detail_row(key: &'static str, value: &str, columns: usize) -> Div {
    row()
        .items_start()
        .py(px(3.))
        .child(muted().w(px(94.)).flex_none().child(key))
        .child(
            muted()
                .flex_1()
                .min_w_0()
                .text_color(rgb(0x223142))
                .child(wrap(value, columns)),
        )
}

impl Management {
    pub(in crate::management) fn listing_details(
        &self,
        i: usize,
        j: usize,
        app: &Launcher,
        cx: &Context<Self>,
    ) -> Div {
        let t = |k| text(app.lang, k);
        let Some((_, item)) = app.market.catalog.as_ref().and_then(|m| m.listing(i, j)) else {
            return muted().child(t("market_unavailable"));
        };
        let local = app.plugins.iter().find(|p| p.id == item.identity);
        let home = item.homepage.clone();
        let mut panel = div()
            .child(
                row()
                    .gap(px(14.))
                    .child(ui::plugin_icon(listing_icon(app, i, j, item), 40.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(heading(item.name.get(app.lang).to_owned()))
                            .child(
                                muted().child(format!("v{}   ·   {}", item.version, item.author)),
                            ),
                    ),
            )
            .child(muted().mt(px(8.)).child(item.identity.clone()))
            .child(
                div()
                    .my(px(12.))
                    .line_height(px(21.))
                    .child(item.description.get(app.lang).to_owned()),
            )
            .child(detail_row(t("market_origin"), t("market_bundled"), 42))
            .child(detail_row(t("market_target"), &current_target(), 42));
        if let Some(pkg) = item.package() {
            panel = panel
                .child(detail_row(t("market_download"), &pkg.location, 32))
                .child(detail_row("ZIP SHA-256", &pkg.sha256, 32))
                .child(detail_row(t("market_exe_hash"), &pkg.executable_sha256, 32));
        }
        let mut actions = row().flex_wrap().mt(px(12.));
        if let Some(p) = local {
            let id = p.id.clone();
            panel = panel.child(detail_row(
                t("installed_size"),
                &format!(
                    "{}   ·   {}",
                    size_label(app.lang, p.bytes),
                    version(app.lang, &p.version)
                ),
                42,
            ));
            actions = actions
                .flex_wrap()
                .child(self.program_actions(app, p, cx))
                .child(
                    action("installed-details", t("market_present"), false, false).on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.page = Page::Plugin(id.clone());
                            cx.notify();
                        }),
                    ),
                );
        } else if let Some(pkg) = item.package()
            && app
                .market
                .catalog
                .as_ref()
                .is_some_and(|m| m.available(i, j))
        {
            panel = panel.child(detail_row(
                t("package_size"),
                &size_label(app.lang, pkg.bytes),
                42,
            ));
            actions = actions.child(
                action("go-install", t("market_install"), true, false).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.page = Page::Confirm(i, j);
                        cx.notify();
                    },
                )),
            );
        } else {
            actions = actions.child(muted().child(t("market_unavailable")));
        }
        panel
            .child(
                actions.child(
                    label_link("listing-home", t("market_home"))
                        .on_click(move |_, _, cx| cx.open_url(&home)),
                ),
            )
            .child(history(app.lang, &item.releases))
    }

    pub(in crate::management) fn confirm(
        &self,
        i: usize,
        j: usize,
        app: &Launcher,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let available = f32::from(window.viewport_size().width) - 184. - 60. - 104.;
        let columns = (available / 7.8).floor().max(28.) as usize;
        let detail = |key, value: &str| detail_row(key, value, columns);
        let t = |key| text(app.lang, key);
        let Some((_, item)) = app.market.catalog.as_ref().and_then(|m| m.listing(i, j)) else {
            return muted().child(t("market_unavailable"));
        };
        let Some(pkg) = item.package() else {
            return muted().child(t("market_platform"));
        };
        let busy = app.market.progress.is_some();
        let home = item.homepage.clone();
        div()
            .child(
                row()
                    .gap(px(13.))
                    .child(ui::plugin_icon(listing_icon(app, i, j, item), 40.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(heading(item.name.get(app.lang).to_owned()))
                            .child(muted().child(format!(
                                "{}   ·   v{}   ·   {}",
                                item.identity, item.version, item.author
                            ))),
                    )
                    .child(
                        label_link("review-home", t("market_home"))
                            .on_click(move |_, _, cx| cx.open_url(&home)),
                    ),
            )
            .child(
                muted()
                    .mt(px(11.))
                    .mb(px(10.))
                    .child(item.description.get(app.lang).to_owned()),
            )
            .child(detail(t("market_origin"), t("market_bundled")))
            .child(detail(t("market_repository"), &item.homepage))
            .child(detail(
                t("market_target"),
                &format!("{}   ·   {}", pkg.target, size_label(app.lang, pkg.bytes)),
            ))
            .child(detail(t("market_download"), &pkg.location))
            .child(detail_row(
                "ZIP SHA-256",
                &pkg.sha256,
                if columns < 64 { 32 } else { 64 },
            ))
            .child(detail_row(
                t("market_exe_hash"),
                &pkg.executable_sha256,
                if columns < 64 { 32 } else { 64 },
            ))
            .child(
                div()
                    .mt(px(12.))
                    .border_t_1()
                    .border_color(rgb(0xe5ebef))
                    .pt(px(12.))
                    .child(muted().text_color(rgb(0x934016)).child(t("market_risk"))),
            )
            .child(
                row()
                    .mt(px(14.))
                    .justify_end()
                    .child(
                        action("cancel-install", t("market_cancel"), false, false).on_click(
                            cx.listener(|this, _, w, cx| {
                                this.navigate(Destination::Discover, w, cx)
                            }),
                        ),
                    )
                    .child(
                        action("confirm-install", t("market_confirm"), true, busy).when(
                            !busy,
                            |d| {
                                d.on_click(
                                    cx.listener(move |this, _, _, cx| {
                                        this.confirm_install(i, j, cx)
                                    }),
                                )
                            },
                        ),
                    ),
            )
    }

    pub(in crate::management) fn confirm_install(
        &mut self,
        i: usize,
        j: usize,
        cx: &mut Context<Self>,
    ) {
        if matches!(self.page,Page::Confirm(a,b) if a==i && b==j) {
            self.page = Page::Discover;
            self.submit(Change::Install(i, j), cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::wrap;

    #[test]
    fn narrow_panes_preserve_every_digit_of_each_fingerprint() {
        let digest = "0123456789abcdef".repeat(4);
        let wrapped = wrap(&digest, 32);
        assert_eq!(wrapped.lines().count(), 2);
        assert!(wrapped.lines().all(|line| line.len() == 32));
        assert_eq!(wrapped.replace('\n', ""), digest);
    }
}
