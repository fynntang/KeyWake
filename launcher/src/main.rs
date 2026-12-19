#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod access;
#[cfg(windows)]
mod capture;
mod content;
mod desktop;
mod drag;
mod home;
mod local;
mod locations;
mod management;
mod marketplace;
mod panel;
mod resources;
mod session;
mod settings;
mod view;
mod web;
#[cfg(all(test, windows, feature = "window-tests"))]
mod window_tests;

use gpui_kit::{
    component::input::{InputEvent, InputState},
    *,
};
use keywake_catalog::{Home, Plugin};
use keywake_i18n::Lang;
use keywake_platform::{NATIVE_DOCK, hotkey};
use keywake_protocol::{Command, Event};
use keywake_runtime::Session;
use keywake_ui::{self as ui, Control};
use resources::scan;
use std::{path::PathBuf, time::Duration};

const BRAND_ICON: u16 = 101;
#[cfg(windows)]
fn brand_icons(w: &Window) -> keywake_platform::icon::WindowIcons {
    keywake_platform::icon::WindowIcons::from_resource(ui::native_id(w), BRAND_ICON)
}

fn main() {
    // Handle commands before creating GPUI windows, registering the hotkey
    // or connecting to Explorer. A running launcher is independent of this CLI.
    if std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == "--version" || a == "-V")
    {
        keywake_platform::console::report(concat!("KeyWake ", env!("CARGO_PKG_VERSION")), false);
        return;
    }
    if let Some(response) = keywake_scaffold::command(std::env::args_os().skip(1)) {
        keywake_platform::console::report(&response.message, response.code != 0);
        std::process::exit(response.code);
    }
    gpui_kit::application()
        .with_assets(assets::Assets)
        .run(|cx| {
            ui::init(cx);
            #[cfg(not(target_os = "macos"))]
            let root = std::env::current_exe()
                .expect("current_exe")
                .parent()
                .unwrap()
                .to_owned();
            #[cfg(target_os = "macos")]
            let root = {
                let path = std::env::home_dir()
                    .expect("macOS home directory")
                    .join("Library/Application Support/KeyWake");
                std::fs::create_dir_all(&path).expect("KeyWake Application Support");
                path
            };
            let general = keywake_catalog::General::load(&root);
            ui::configure_language(general.language);
            let lang = Lang::current();
            let (plugins, errors) = scan(&root, lang);
            ui::apply_theme(general.theme, cx);
            let (home, error) = Home::load(&general.data_dir, &plugins);
            let height = (home::home_height(group_counts(&home, &plugins, [false; 2]), 640.)
                + 94.
                + home::installed_height(plugins.len().min(16), 640.))
            .min(568.);
            let options = ui::options(cx, lang.text("app"), height);
            gpui_kit::open_window(options, cx, move |w, cx| {
                cx.new(|cx| Launcher::new(root, plugins, errors, (home, error), w, cx))
            })
            .detach_and_log_err(cx);
        });
}

fn list_height(count: usize) -> f32 {
    112. + count.clamp(1, 5) as f32 * 64.
}

fn group_counts(home: &Home, plugins: &[Plugin], expanded: [bool; 2]) -> [usize; 2] {
    [0, 1].map(|i| home.group(plugins, i == 1, expanded[i]).0.len())
}

struct Attached {
    parked: bool,
    manual: std::rc::Rc<std::cell::Cell<bool>>,
    header: Option<Entity<InputState>>,
    session: Session,
    generation: u64,
    plugin: Plugin,
    ready: bool,
    detaching: bool,
    suspending: bool,
}

struct Launcher {
    #[cfg(windows)]
    task_icons: Option<keywake_platform::icon::WindowIcons>,
    exiting: bool,
    root: PathBuf,
    data_root: PathBuf,
    dev_enabled: bool,
    general: keywake_catalog::General,
    tray: Option<keywake_platform::tray::Tray>,
    hidden: bool,
    search_width: Option<Pixels>,
    restore_search: bool,
    lang: Lang,
    hotkey: Option<hotkey::Hotkey>,
    plugins: Vec<Plugin>,
    errors: Vec<String>,
    search: Entity<InputState>,
    local: local::Local,
    next_apps: Option<Vec<keywake_apps::Application>>,
    file_scope: keywake_local::Scope,
    content: content::Payload,
    match_copy: bool,
    panel_options: Option<(bool, u8)>,
    access: access::Access,
    panel_consent: Option<bool>,
    panel_revoked: bool,
    resume_panel: bool,
    consent_window: Option<AnyWindowHandle>,
    first_dialog: Option<Entity<management::consent::Consent>>,
    needs_permission: bool,
    verifying: bool,
    panel_recording: bool,
    launching_panel: Option<bool>,
    clicked: bool,
    locations: locations::Search,
    search_press: Option<drag::Press>,
    settings_focus: FocusHandle,
    selected: usize,
    home: Home,
    expanded: [bool; 3],
    scroll: ScrollHandle,
    settings: bool,
    manager: Option<AnyWindowHandle>,
    market: marketplace::Controller,
    main_window: AnyWindowHandle,
    preferences: keywake_catalog::Preferences,
    preview: Option<(String, String)>,
    preview_task: Option<Task<()>>,
    background: Vec<Attached>,
    detached: Vec<Attached>,
    status: Option<&'static str>,
    terminal_pending: bool,
    active: Option<Attached>,
    generation: u64,
}

impl Launcher {
    fn new(
        root: PathBuf,
        plugins: Vec<Plugin>,
        errors: Vec<String>,
        (home, error): (Home, bool),
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        ui::configure_surface(w, cx);
        let lang = Lang::current();
        let search = cx.new(|cx| InputState::new(w, cx));
        // IME preedit updates the field without emitting InputEvent::Change.
        // Only the composition boundaries affect the empty search hint.
        let mut composing = false;
        cx.observe(&search, move |_, input, cx| {
            let next = input.read(cx).is_composing();
            if next != composing {
                composing = next;
                cx.notify();
            }
        })
        .detach();
        search.update(cx, |s, cx| s.focus(w, cx));
        let general = keywake_catalog::General::load(&root);
        let data_root = general.data_dir.clone();
        cx.observe_window_appearance(w, |_, _, cx| ui::theme_changed(cx))
            .detach();
        cx.observe_window_bounds(w, |this, w, cx| {
            #[cfg(windows)]
            if let Some(icons) = &mut this.task_icons {
                icons.refresh();
            }
            if this.restore_search && !w.is_maximized() && this.active.is_none() && !this.hidden {
                this.restore_search = false;
                // Win32 can send WM_MOVE with the maximized viewport still in GPUI.
                // Let the matching WM_SIZE finish before deriving search height/width.
                let launcher = cx.weak_entity();
                w.on_next_frame(move |window, cx| {
                    let _ = launcher.update(cx, |app, cx| {
                        if app.active.is_none() && !app.hidden {
                            app.present(window, cx);
                            app.search_width = None;
                        }
                    });
                });
            }
            if NATIVE_DOCK {
                this.command(Command::Layout);
            }
        })
        .detach();
        #[cfg(windows)]
        cx.observe_window_visibility(w, |this, visibility, _, cx| {
            if !visibility.is_visible() {
                return;
            }
            if let Some(active) = &mut this.active {
                active.suspending = false;
                if active.ready && !active.detaching {
                    active.session.send(Command::Focus);
                }
            }
            cx.notify();
        })
        .detach();
        cx.subscribe_in(
            &search,
            w,
            |this, _, event: &InputEvent, w, cx| match event {
                InputEvent::Change => {
                    this.selected = 0;
                    this.scroll.scroll_to_item(0);
                    this.status = None;
                    if this.content.text.is_none() {
                        this.request_locations(w, cx);
                        this.request_local(w, cx);
                    }
                    this.request_preview(w, cx);
                    if this.active.is_none() {
                        this.present(w, cx);
                    }
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => {
                    if this.search.read(cx).is_composing() {
                        return;
                    }
                    if let Some(command) = this.terminal(cx) {
                        this.run_terminal(command, w, cx);
                    } else {
                        this.activate_result(w, cx);
                    }
                }
                _ => {}
            },
        )
        .detach();
        let (preferences, load_error) = keywake_catalog::Preferences::load(&data_root);
        let mut this = Self {
            #[cfg(windows)]
            task_icons: Some(brand_icons(w)),
            exiting: false,
            preferences,
            manager: None,
            market: marketplace::Controller::default(),
            main_window: w.window_handle(),
            preview: None,
            preview_task: None,
            background: Vec::new(),
            detached: Vec::new(),
            root,
            lang,
            data_root,
            dev_enabled: general.dev_plugins,
            general,
            tray: None,
            hidden: false,
            search_width: None,
            restore_search: false,
            hotkey: None,
            plugins,
            errors,
            search,
            local: Default::default(),
            next_apps: None,
            file_scope: Default::default(),
            content: Default::default(),
            match_copy: true,
            panel_options: None,
            access: Default::default(),
            panel_consent: None,
            panel_revoked: false,
            resume_panel: false,
            consent_window: None,
            first_dialog: None,
            needs_permission: false,
            verifying: false,
            panel_recording: false,
            launching_panel: None,
            clicked: false,
            locations: locations::Search::default(),
            search_press: None,
            settings_focus: cx.focus_handle(),
            selected: 0,
            settings: false,
            home,
            expanded: [false; 3],
            scroll: ScrollHandle::new(),
            status: (error || load_error).then_some("storage_error"),
            terminal_pending: false,
            active: None,
            generation: 0,
        };
        this.init_local(cx);
        this.init_copy();
        this.read_panel_options();
        this.refresh_grants();
        this.watch_settings(cx);
        #[cfg(all(test, windows, feature = "window-tests"))]
        if std::env::var_os("KEYWAKE_TEST_EDGES").is_some()
            || std::env::var_os("KEYWAKE_TEST_MARKET").is_some()
        {
            // The isolated appearance test never registers a desktop shortcut or tray.
            if std::env::var_os("KEYWAKE_TEST_MARKET").is_some() {
                this.preload(w, cx);
            }
            return this;
        }
        this.desktop(w, cx);
        this.preload(w, cx);
        this
    }

    fn results(&self, cx: &App) -> Vec<&Plugin> {
        let query = self.search.read(cx).value();
        if self.content.text.is_some() {
            return vec![];
        }
        if query.is_empty() {
            return [0, 1]
                .into_iter()
                .flat_map(|i| self.home.group(&self.plugins, i == 1, self.expanded[i]).0)
                .collect();
        }
        self.plugins.iter().filter(|p| p.matches(&query)).collect()
    }

    fn toggle_pin(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        self.status = (!self.home.toggle(id)).then_some("storage_error");
        self.selected = self.selected.min(self.result_count(cx).saturating_sub(1));
        self.present(w, cx);
    }

    fn expand(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        self.expanded[index] = !self.expanded[index];
        self.selected = 0;
        self.present(w, cx);
    }
    fn command(&self, message: Command) {
        if let Some(active) = &self.active {
            active.session.send(message);
        }
    }

    fn reset_query(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.locations.clear();
        self.clear_content();
        self.clicked = false;
        self.local.clear();
        self.apply_apps();
        self.preview = None;
        self.preview_task = None;
        self.selected = 0;
        self.expanded = [false; 3];
        self.scroll.scroll_to_item(0);
        self.search.update(cx, |s, cx| {
            if !s.value().is_empty() {
                s.set_value("", w, cx);
            }
        });
    }

    fn show_plugin(&self, cx: &App) -> bool {
        self.active.is_some() && self.search.read(cx).value().is_empty()
    }

    fn present(&self, w: &mut Window, cx: &mut Context<Self>) {
        let height = if self.first_dialog.is_some() {
            394.
        } else if self.active.is_some() {
            w.viewport_size().height.into()
        } else if self.local.peek.is_some() {
            442.
        } else if self.home_visible(cx) {
            let counts = [0, 1].map(|i| self.tiles(i == 1, self.expanded[i]).0.len());
            (home::home_height(counts, w.viewport_size().width.into())
                + 94.
                + home::installed_height(
                    self.group_tiles(2, self.expanded[2]).0.len(),
                    w.viewport_size().width.into(),
                ))
            .min(568.)
        } else {
            self.search_height(w, cx)
        };
        if !w.is_maximized()
            && (w.viewport_size().height != px(height)
                || self.active.is_none() && self.search_width.is_some())
        {
            w.resize(size(
                if self.active.is_none() {
                    self.search_width.unwrap_or(w.viewport_size().width)
                } else {
                    w.viewport_size().width
                },
                px(height),
            ));
        }
        if self.first_dialog.is_some() {
            cx.notify();
            return;
        }
        if self.show_plugin(cx) {
            w.focus(&self.settings_focus, cx);
            if self
                .active
                .as_ref()
                .is_some_and(|a| a.ready && !a.suspending)
            {
                self.command(Command::Focus);
            }
        } else {
            self.command(Command::Hide);
            self.search.update(cx, |s, cx| s.focus(w, cx));
        }
        cx.notify();
    }

    fn finish(&mut self, event: Option<Event>, w: &mut Window, cx: &mut Context<Self>) {
        #[cfg(windows)]
        keywake_platform::panel::forget_resize(ui::native_id(w));
        self.active = None;
        self.restore_search = w.is_maximized();
        self.list_on_taskbar(false, w, cx);
        #[cfg(windows)]
        {
            self.task_icons = Some(brand_icons(w));
        }
        #[cfg(windows)]
        keywake_platform::attached_transitions(ui::native_id(w), false);
        self.reset_query(w, cx);
        if event.is_none() {
            self.status = Some("failed");
        }
        self.present(w, cx);
        if !w.is_maximized() {
            self.search_width = None;
        }
        if event == Some(Event::Detached) {
            self.hide_search(w);
        } else {
            w.activate_window();
            if self.restore_search {
                ui::toggle_zoom(w);
            }
        }
    }

    fn detach(&mut self, w: &Window) {
        #[cfg(not(windows))]
        let _ = w;
        if let Some(active) = &mut self.active
            && !active.detaching
        {
            active.detaching = true;
            let desired = if active.manual.get() {
                None
            } else {
                active.plugin.detached_size
            };
            #[cfg(windows)]
            keywake_platform::panel::forget_resize(ui::native_id(w));
            active
                .session
                .send(desired.map_or(Command::Detach, Command::DetachSized));
        }
    }

    fn act(&mut self, button: Control, w: &mut Window, cx: &mut Context<Self>) {
        match button {
            Control::Settings => {
                if let Some(a) = &self.active {
                    self.show_page(
                        keywake_catalog::Destination::Installed,
                        Some((a.plugin.id.clone(), false)),
                        cx,
                    )
                } else {
                    self.open_settings(cx)
                }
            }
            Control::Detach => self.detach(w),
            Control::Zoom => ui::toggle_zoom(w),
            Control::Minimize => {
                if let Some(active) = &mut self.active
                    && NATIVE_DOCK
                    && active.ready
                    && !active.detaching
                {
                    if !active.suspending {
                        active.suspending = true;
                        active.session.send(Command::Suspend);
                    }
                } else {
                    w.minimize_window();
                }
            }
            Control::Close if self.active.is_some() => {
                self.background_plugin(w, cx);
            }
            Control::Close => self.hide_search(w),
            Control::Feedback | Control::Pin => {}
        }
    }

    fn plugin_index_status(&self) -> &'static str {
        if self.errors.is_empty() {
            "scanned"
        } else {
            "index_issues"
        }
    }

    fn rescan(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.scan_plugins();
        self.read_panel_options();
        self.refresh_grants();
        self.refresh_apps(true);
        self.selected = self.selected.min(self.result_count(cx).saturating_sub(1));
        self.status = Some(self.plugin_index_status());
        self.present(w, cx);
    }
}
