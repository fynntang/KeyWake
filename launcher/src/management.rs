use super::{Control, Launcher, Plugin, ui};
use gpui_kit::assets::IconName;
use gpui_kit::{
    component::{
        Disableable, Icon, Sizable,
        button::{Button, ButtonVariants},
        scroll::ScrollableElement,
        switch::Switch,
    },
    prelude::*,
    *,
};
use keywake_catalog::{Destination, Policy};
use keywake_i18n::Lang;
use keywake_ui::rgb;

pub(super) mod consent;
mod feedback;
mod general;
mod grants;
mod info;
mod market;
mod panel;
mod program;
mod scope;
mod sidebar;
use info::{history, provided, size_label, version};

enum Page {
    Overview,
    General,
    Discover,
    Development,
    Confirm(usize, usize),
    Plugin(String),
    End(String),
    Uninstall(Box<Plugin>),
    Feedback(String),
    Listing(usize, usize),
}

pub(super) enum Action {
    Return,
    Rescan,
    Exit,
}

pub(super) struct Management {
    #[cfg(windows)]
    icons: keywake_platform::icon::WindowIcons,
    launcher: WeakEntity<Launcher>,
    focus: FocusHandle,
    page: Page,
    fields: Option<general::Fields>,
    browse: market::Fields,
    sidebar: sidebar::Sidebar,
    scope: scope::Editor,
    panel: panel::Options,
    feedback: Option<feedback::Form>,
    notice: Option<&'static str>,
}

pub(super) fn text(lang: Lang, key: &str) -> &'static str {
    keywake_i18n::embedded_messages!().get(lang, key)
}

pub(super) fn title(lang: Lang) -> &'static str {
    text(lang, "title")
}

pub(super) fn destination_name(to: Destination, lang: Lang) -> &'static str {
    text(
        lang,
        match to {
            Destination::General => "title",
            Destination::Installed => "installed",
            Destination::Discover => "market_title",
        },
    )
}

fn muted() -> Div {
    div()
        .text_size(px(12.))
        .line_height(px(19.))
        .text_color(rgb(0x5f7183))
}

fn row() -> Div {
    div().flex().items_center().gap(px(10.))
}

fn heading(name: impl Into<SharedString>) -> Div {
    div()
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(19.))
        .child(name.into())
}

fn section(name: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(0x5f7183))
        .pb(px(9.))
        .border_b_1()
        .border_color(rgb(0xe5ebef))
        .child(name.into())
}

fn source(lang: Lang, plugin: &Plugin) -> &'static str {
    if plugin.id.starts_with("dev-") {
        text(lang, "dev_badge")
    } else if plugin.system {
        lang.text("system")
    } else {
        text(lang, "third_party")
    }
}

fn language_list(lang: Lang, plugin: &Plugin) -> String {
    if plugin.languages.is_empty() {
        return text(lang, "undeclared").into();
    }
    plugin
        .languages
        .iter()
        .map(|code| match code.as_str() {
            "zh" | "en" => text(lang, code),
            other => other,
        })
        .collect::<Vec<_>>()
        .join("  ·  ")
}

fn shortcut(app: &Launcher) -> String {
    match &app.hotkey {
        Some(h) if h.shortcut() != app.general.shortcut => {
            format!("{}  {}", app.lang.text("alternate"), h.shortcut())
        }
        Some(h) => h.shortcut().into(),
        None => app.lang.text("hotkey_error").into(),
    }
}

impl Management {
    pub(super) fn new(
        launcher: WeakEntity<Launcher>,
        to: Destination,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        ui::configure_surface(window, cx);
        #[cfg(windows)]
        cx.observe_window_bounds(window, |this, _, _| this.icons.refresh())
            .detach();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        if let Some(app) = launcher.upgrade() {
            cx.observe(&app, |this, app, cx| {
                if let Page::End(id) = &this.page
                    && app.read(cx).plugin_status(id) == "stopped"
                {
                    this.page = Page::Plugin(id.clone());
                }
                cx.notify();
            })
            .detach();
        }
        let mut view = Self {
            #[cfg(windows)]
            icons: super::brand_icons(window),
            launcher,
            focus,
            page: Page::General,
            feedback: None,
            fields: None,
            browse: market::Fields::new(window, cx),
            sidebar: sidebar::Sidebar::new(window, cx),
            scope: scope::Editor::new(window, cx),
            panel: panel::Options::default(),
            notice: None,
        };
        view.navigate(to, window, cx);
        view
    }

    pub(super) fn select_plugin(
        &mut self,
        plugin: Option<(String, bool)>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((id, write)) = plugin {
            if write {
                self.open_feedback(id, w, cx);
            } else {
                self.page = Page::Plugin(id);
                cx.notify();
            }
        }
    }
    pub(super) fn navigate(
        &mut self,
        to: Destination,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.notice = None;
        self.feedback = None;
        self.page = match to {
            Destination::General => {
                self.open_general(window, cx);
                return;
            }
            Destination::Installed => Page::Overview,
            Destination::Discover => {
                self.browse.query.update(cx, |s, cx| s.focus(window, cx));
                Page::Discover
            }
        };
        cx.notify();
    }

    fn act(&mut self, action: Action, cx: &mut Context<Self>) {
        let refresh = matches!(action, Action::Rescan);
        if refresh {
            self.feedback = None;
            self.page = Page::Overview;
        }
        let result = self.launcher.update(cx, |app, cx| {
            app.management_action(action, cx);
            app.plugin_index_status()
        });
        if refresh {
            self.notice = Some(result.unwrap_or("index_issues"));
        }
        cx.notify();
    }

    fn header(&self, lang: Lang, window: &Window) -> Div {
        ui::bar()
            .child(
                ui::drag()
                    .flex_1()
                    .justify_start()
                    .pl(px(8.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title(lang)),
            )
            .child(ui::control(Control::Minimize, false, |_, w, _| {
                w.minimize_window()
            }))
            .child(ui::control(
                Control::Zoom,
                window.is_maximized(),
                |_, w, _| ui::toggle_zoom(w),
            ))
            .child(ui::control(Control::Close, false, |_, w, _| {
                w.remove_window()
            }))
    }

    #[cfg(all(test, windows, feature = "window-tests"))]
    pub(super) fn test_on_listing(&self) -> bool {
        matches!(self.page, Page::Listing(0, 0))
    }

    #[cfg(all(test, windows, feature = "window-tests"))]
    pub(super) fn test_query(&mut self, value: &str, w: &mut Window, cx: &mut Context<Self>) {
        self.browse
            .query
            .update(cx, |field, cx| field.set_value(value, w, cx));
        cx.notify();
    }

    #[cfg(all(test, windows, feature = "window-tests"))]
    pub(super) fn test_page(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        if id == "general"
            && let Some(fields) = &self.fields
        {
            fields.demo(w, cx);
        }
        self.page = match id {
            "general" => Page::General,
            "apps" => Page::Overview,
            "discover" => Page::Discover,
            "listing" => Page::Listing(0, 0),
            "development" => Page::Development,
            _ => Page::Plugin(id.to_owned()),
        };
        self.notice = None;
        cx.notify();
    }

    fn page_heading(&self, app: &Launcher, status: String, cx: &Context<Self>) -> Div {
        let lang = app.lang;
        let back = matches!(
            self.page,
            Page::Uninstall(_)
                | Page::End(_)
                | Page::Plugin(_)
                | Page::Feedback(_)
                | Page::Confirm(..)
                | Page::Listing(..)
                | Page::Development
        );
        let label = text(
            lang,
            match self.page {
                Page::Discover | Page::Confirm(..) | Page::Listing(..) | Page::Development => {
                    "market_title"
                }
                Page::General => "general",
                Page::Feedback(_) | Page::End(_) => "back_plugin",
                _ => "installed",
            },
        );
        let success = matches!(
            self.notice,
            None | Some(
                "dev_packed" | "saved" | "scanned" | "restart" | "theme_saved" | "language_saved"
            )
        );
        let title = if back {
            div()
                .id("back-apps")
                .role(Role::Button)
                .aria_label(label)
                .cursor_pointer()
                .flex()
                .gap(px(7.))
                .items_center()
                .text_color(rgb(0x087d70))
                .child(Icon::new(IconName::ArrowLeft).with_size(px(16.)))
                .child(label)
                .on_click(cx.listener(|this, _, _, cx| {
                    if let Page::End(id) = &this.page {
                        this.page = Page::Plugin(id.clone());
                        cx.notify();
                        return;
                    }
                    if matches!(this.page, Page::Feedback(_)) {
                        this.feedback_escape(cx);
                        return;
                    }
                    this.page = if matches!(
                        this.page,
                        Page::Confirm(..) | Page::Listing(..) | Page::Development
                    ) {
                        Page::Discover
                    } else {
                        Page::Overview
                    };
                    this.notice = None;
                    cx.notify();
                }))
                .into_any_element()
        } else {
            heading(label).flex_none().into_any_element()
        };
        row()
            .mb(px(
                if matches!(self.page, Page::Overview | Page::Discover) {
                    12.
                } else {
                    22.
                },
            ))
            .child(title)
            .child(
                muted()
                    .flex_1()
                    .min_w_0()
                    .text_right()
                    .text_color(rgb(if success { 0x087d70 } else { 0xa53c1e }))
                    .child(status),
            )
            .when(matches!(self.page, Page::Discover), |row| {
                row.child(self.development_navigation(app, cx))
            })
            .when(matches!(self.page, Page::Overview), |row| {
                row.child(
                    Button::new("rescan")
                        .ghost()
                        .small()
                        .icon(component::IconName::RefreshCw)
                        .accessibility_label(text(lang, "rescan_all"))
                        .label(format!("{}   F5", text(lang, "rescan_all")))
                        .on_click(cx.listener(|this, _, _, cx| this.act(Action::Rescan, cx))),
                )
            })
    }

    fn overview(&self, app: &Launcher, cx: &Context<Self>) -> Div {
        let t = |key| text(app.lang, key);
        let builtin = |id: &'static str, icon: IconName, label: &'static str, hint: String| {
            div()
                .id(id)
                .px(px(12.))
                .h(px(60.))
                .flex()
                .items_center()
                .gap(px(14.))
                .cursor_pointer()
                .rounded_md()
                .hover(|s| s.bg(rgb(0xeaf7f3)))
                .child(if id == "return" {
                    ui::plugin_icon(
                        &ui::preview_icon(include_bytes!("../assets/keywake.png")),
                        34.,
                    )
                } else {
                    div()
                        .size(px(34.))
                        .rounded_lg()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(rgb(0xe8f6f2))
                        .text_color(rgb(0x087d70))
                        .child(Icon::new(icon).with_size(px(18.)))
                        .into_any_element()
                })
                .child(div().flex_1().child(label))
                .child(muted().child(hint))
                .child(
                    Icon::new(IconName::ChevronRight)
                        .with_size(px(15.))
                        .text_color(rgb(0x718390)),
                )
        };
        let mut panel = div()
            .child(section(t("apps")))
            .child(muted().child(t("launch_actions")))
            .child(
                builtin("return", IconName::Search, t("launcher"), shortcut(app))
                    .on_click(cx.listener(|this, _, _, cx| this.act(Action::Return, cx))),
            )
            .child(
                builtin(
                    "preferences",
                    IconName::Settings,
                    title(app.lang),
                    if cfg!(target_os = "macos") {
                        "⌘,"
                    } else {
                        "Ctrl+,"
                    }
                    .into(),
                )
                .on_click(cx.listener(|this, _, w, cx| this.open_general(w, cx))),
            )
            .child(section(format!("{}   {}", t("installed"), app.plugins.len())).mt(px(20.)))
            .child(market::status(app));
        if app.plugins.is_empty() {
            panel = panel.child(muted().p_3().child(t("empty")));
        }
        for p in &app.plugins {
            let id = p.id.clone();
            let status = p.unavailable.unwrap_or_else(|| app.plugin_status(&id));
            panel = panel.child(
                div()
                    .id(format!("plugin-{id}"))
                    .role(Role::Button)
                    .aria_label(format!("{} · {}", p.name, t(status)))
                    .px(px(12.))
                    .py(px(12.))
                    .rounded_md()
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(0xeaf7f3)))
                    .child(ui::plugin_icon(&p.icon, 34.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                row()
                                    .child(div().truncate().child(p.name.clone()))
                                    .child(muted().child(version(app.lang, &p.version)))
                                    .child(muted().child(source(app.lang, p))),
                            )
                            .child(muted().truncate().child(format!(
                                "{}   ·   {}   ·   {}",
                                provided(app.lang, &p.author),
                                size_label(app.lang, p.bytes),
                                p.id
                            )))
                            .child(muted().truncate().child(p.description.clone())),
                    )
                    .child(
                        row()
                            .gap(px(6.))
                            .text_size(px(12.))
                            .text_color(rgb(0x637385))
                            .child(div().size(px(7.)).rounded_full().bg(rgb(
                                if status == "stopped" {
                                    0xb2c0c8
                                } else {
                                    0x087d70
                                },
                            )))
                            .child(if p.unavailable.is_some() {
                                t("incompatible")
                            } else {
                                t(status)
                            }),
                    )
                    .child(
                        Icon::new(IconName::ChevronRight)
                            .with_size(px(15.))
                            .text_color(rgb(0x718390)),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.page = Page::Plugin(id.clone());
                        this.notice = None;
                        cx.notify();
                    })),
            );
        }
        panel
            .when(!app.errors.is_empty(), |d| {
                d.child(
                    section(t("scan_errors"))
                        .mt(px(14.))
                        .text_color(rgb(0x934016)),
                )
                .children(app.errors.iter().cloned().map(|line| muted().child(line)))
            })
            .child(muted().mt(px(14.)).child(t("location")))
    }

    fn plugin(&self, app: &Launcher, plugin: &Plugin, cx: &Context<Self>) -> Div {
        let t = |key: &str| text(app.lang, key);
        let id = plugin.id.clone();
        let policy = app.preferences.for_plugin(plugin);
        let status = plugin
            .unavailable
            .unwrap_or_else(|| app.plugin_status(&plugin.id));
        let mut panel = div()
            .child(
                row()
                    .child(ui::plugin_icon(&plugin.icon, 40.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                row()
                                    .child(heading(plugin.name.clone()))
                                    .child(muted().child(version(app.lang, &plugin.version))),
                            )
                            .child(muted().child(source(app.lang, plugin))),
                    )
                    .child(
                        muted()
                            .px(px(9.))
                            .py(px(3.))
                            .rounded_md()
                            .bg(rgb(0xeaf3f6))
                            .when(status != "stopped", |d| d.text_color(rgb(0x087d70)))
                            .child(if plugin.unavailable.is_some() {
                                t("incompatible")
                            } else {
                                t(status)
                            }),
                    ),
            )
            .child(
                row()
                    .mt(px(9.))
                    .child(muted().flex_1().min_w_0().child(format!(
                        "{}   ·   {} {}\n{}",
                        provided(app.lang, &plugin.author),
                        t("installed_size"),
                        size_label(app.lang, plugin.bytes),
                        plugin.id
                    )))
                    .child(
                        Button::new("feedback")
                            .small()
                            .label(t("feedback"))
                            .on_click(cx.listener(move |this, _, w, cx| {
                                this.open_feedback(id.clone(), w, cx)
                            })),
                    ),
            )
            .child(self.program_actions(app, plugin, cx).mt(px(10.)))
            .child(div().mt(px(12.)).child(plugin.description.clone()))
            .child(muted().mt(px(6.)).child(format!(
                "{}    {}",
                t("languages"),
                language_list(app.lang, plugin)
            )))
            .child(
                row()
                    .flex_wrap()
                    .my(px(16.))
                    .gap(px(6.))
                    .child(muted().child(t("commands")))
                    .children(plugin.commands.iter().map(|command| {
                        div()
                            .rounded_md()
                            .bg(rgb(0xeaf3f6))
                            .text_color(rgb(0x37596b))
                            .text_size(px(12.))
                            .px(px(8.))
                            .py(px(3.))
                            .child(command.clone())
                    })),
            );

        let types = plugin
            .content
            .iter()
            .filter_map(|s| match s.as_str() {
                "english" => Some(t("english_input")),
                "json" => Some("JSON"),
                "arithmetic" => Some(t("math_input")),
                _ => None,
            })
            .collect::<Vec<_>>();
        if !types.is_empty() {
            panel = panel.child(muted().mb_2().child(format!(
                "{}    {}",
                t("content_types"),
                types.join(" · ")
            )));
        }
        if plugin.unavailable.is_some() {
            return panel.child(history(app.lang, &plugin.releases));
        }
        if plugin.standalone {
            panel = panel.child(muted().child(t("standalone_only")));
        }
        let clipboard = plugin.builtin_panel();
        if clipboard {
            panel = panel.child(self.panel_options(app, cx));
        }
        panel = panel.children(self.permission_options(app, plugin, cx));
        let background_block = if !cfg!(windows) {
            Some("windows_only")
        } else if !plugin.background {
            Some("unsupported")
        } else {
            None
        };
        let preload_block = background_block
            .or((plugin.standalone && !clipboard).then_some("standalone_no_preload"))
            .or((policy.auto_detach && !clipboard).then_some("detach_conflict"))
            .or((!plugin.system).then_some("system_only"))
            .or(policy.quit_on_background.then_some("quit_conflict"));
        for (key, checked, blocked) in [
            ("auto_detach", policy.auto_detach, None),
            (
                "quit_on_background",
                policy.quit_on_background,
                background_block,
            ),
            ("preload", policy.preload, preload_block),
            (
                "preview",
                policy.preview,
                (!plugin.arithmetic_preview).then_some("no_preview"),
            ),
        ] {
            if (plugin.standalone && key == "auto_detach") || (clipboard && key == "preview") {
                continue;
            }
            let hint = blocked
                .map(t)
                .unwrap_or_else(|| text(app.lang, &format!("{key}_hint")));
            let mut setting = row()
                .py(px(12.))
                .border_t_1()
                .border_color(rgb(0xe7edf1))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(div().font_weight(FontWeight::MEDIUM).child(t(key)))
                        .child(muted().mt(px(3.)).child(hint)),
                );
            {
                let id = plugin.id.clone();
                let control = Switch::new(format!("{id}-{key}"))
                    .checked(checked)
                    .disabled(blocked.is_some())
                    .color(rgb(0x087d70))
                    .accessibility_label(format!("{} · {}", plugin.name, t(key)))
                    .on_change(cx.listener(move |this, value: &bool, _, cx| {
                        let saved = this
                            .launcher
                            .update(cx, |app, cx| {
                                let next = changed(policy, key, *value);
                                app.update_policy(&id, next, cx)
                            })
                            .unwrap_or(false);
                        this.notice = Some(if saved { "saved" } else { "unsaved" });
                        cx.notify();
                    }));
                setting = setting.child(if clipboard && key == "preload" {
                    panel::tracked("panel-preload", control)
                } else {
                    control.into_any_element()
                });
            }
            panel = panel.child(setting);
        }
        panel.child(history(app.lang, &plugin.releases))
    }
}

fn changed(mut policy: Policy, key: &str, value: bool) -> Policy {
    match key {
        "auto_detach" => {
            policy.auto_detach = value;
            if value {
                policy.preload = false;
            }
        }
        "quit_on_background" => {
            policy.quit_on_background = value;
            if value {
                policy.preload = false;
            }
        }
        "preload" => policy.preload = value,
        "preview" => policy.preview = value,
        _ => unreachable!(),
    }
    policy
}

impl Render for Management {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(launcher) = self.launcher.upgrade() else {
            return ui::frame().into_any_element();
        };
        let app = launcher.read(cx);
        if !matches!(&self.page, Page::Plugin(id) if id == keywake_catalog::CLIPBOARD) {
            self.panel = panel::Options::default();
        }
        self.panel.sync(app.panel_options);
        let (page_id, content) = match &self.page {
            Page::Plugin(id) => app
                .plugins
                .iter()
                .find(|p| p.id == *id)
                .map(|p| (format!("details-{}", p.id), self.plugin(app, p, cx))),
            Page::End(id) => app
                .plugins
                .iter()
                .find(|p| p.id == *id)
                .map(|p| ("end-program".into(), self.end_confirmation(app, p, cx))),
            Page::General => self.fields.as_ref().map(|fields| {
                (
                    "general-fields".into(),
                    fields.render(app, cx).child(self.scope.render(app, cx)),
                )
            }),
            Page::Overview => None,
            Page::Uninstall(p) => Some(("uninstall".into(), self.removal(app, p, cx))),
            Page::Feedback(_) => Some(("feedback".into(), self.feedback_page(app, cx))),
            Page::Listing(i, j) => Some((
                format!("listing-{i}-{j}"),
                self.listing_details(*i, *j, app, cx),
            )),
            Page::Discover => Some(("market-discover".into(), self.discover(app, cx))),
            Page::Development => Some((
                "local-development".into(),
                self.development(app, window, cx),
            )),
            Page::Confirm(i, j) => Some((
                "market-confirm".into(),
                self.confirm(*i, *j, app, window, cx),
            )),
        }
        .unwrap_or_else(|| ("overview".into(), self.overview(app, cx)));
        let status = match self.notice {
            Some("scanned") => text(app.lang, "index_requested").into(),
            Some("index_issues") => app.lang.text("index_issues").into(),
            Some(key) => text(app.lang, key).into(),
            None => String::new(),
        };
        ui::frame()
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, w, cx| {
                match event.keystroke.key.as_str() {
                    "escape" if this.sidebar_escape(w, cx) => {}
                    "escape" if this.panel.cancel() => cx.notify(),
                    "escape"
                        if matches!(
                            this.page,
                            Page::Confirm(..) | Page::Listing(..) | Page::Development
                        ) =>
                    {
                        this.navigate(Destination::Discover, w, cx)
                    }
                    "escape" if matches!(this.page, Page::Uninstall(_)) => {
                        this.page = Page::Overview;
                        cx.notify();
                    }
                    "escape" if matches!(this.page, Page::End(_)) => {
                        if let Page::End(id) = &this.page {
                            this.page = Page::Plugin(id.clone());
                            cx.notify();
                        }
                    }
                    "escape" if matches!(this.page, Page::Feedback(_)) => this.feedback_escape(cx),
                    "escape" if this.market_escape(w, cx) => {}
                    "escape" => w.remove_window(),
                    "f5" if !event.is_held => this.act(Action::Rescan, cx),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .child(self.header(app.lang, window))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(self.sidebar(app, cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .flex()
                            .flex_col()
                            .bg(rgb(0xffffff))
                            .child(
                                div()
                                    .flex_1()
                                    .min_h_0()
                                    .w_full()
                                    .px(px(if window.viewport_size().width < px(800.) {
                                        16.
                                    } else {
                                        26.
                                    }))
                                    .py(px(22.))
                                    .child(self.page_heading(app, status, cx))
                                    .child(content)
                                    .overflow_y_scrollbar()
                                    .id(page_id),
                            )
                            .when(
                                matches!(
                                    self.page,
                                    Page::Discover | Page::Listing(..) | Page::Overview
                                ),
                                |d| d.children(self.install_status(app)),
                            ),
                    ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{Policy, changed};

    #[test]
    fn each_language_distinguishes_plugin_state_from_policy_help() {
        for lang in [keywake_i18n::Lang::Zh, keywake_i18n::Lang::En] {
            for key in ["running", "starting", "background", "detached", "stopped"] {
                assert_ne!(super::text(lang, key), "…", "missing status {key}");
            }
            assert_ne!(
                super::text(lang, "detached"),
                super::text(lang, "end_warning")
            );
        }
    }

    #[test]
    fn auto_detach_disables_preload_but_preserves_quit_and_preview() {
        let preloaded = Policy {
            preload: true,
            preview: true,
            ..Default::default()
        };
        let exiting = changed(preloaded, "quit_on_background", true);
        assert!(exiting.quit_on_background && !exiting.preload);
        for policy in [preloaded, exiting] {
            let detached = changed(policy, "auto_detach", true);
            assert!(detached.auto_detach && detached.preview);
            assert!(!detached.preload);
            assert_eq!(detached.quit_on_background, policy.quit_on_background);
        }
    }
}
