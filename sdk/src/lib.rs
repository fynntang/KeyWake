//! A plugin owns one GPUI entity for its entire window lifetime.
use gpui_kit::{prelude::*, *};
use keywake_platform::{CAN_PIN, NATIVE_DOCK};
use keywake_protocol::{Command, Event, HOSTED, receive, send};
use keywake_ui::{self as ui, Control};
use std::sync::atomic::{AtomicBool, Ordering};
use std::{io, thread};

pub use keywake_i18n::{Lang, Language, Messages};
pub use keywake_protocol::preview;
pub mod options;
pub mod permissions;

/// One plugin per process. Resolve its resource directory once, then only
/// switch the selected language on a Configure message.
pub fn messages() -> &'static Messages {
    static RESOURCES: std::sync::LazyLock<Messages> = std::sync::LazyLock::new(|| {
        let directory = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(std::path::Path::to_owned));
        let custom = std::env::var_os("KEYWAKE_LOCALES_DIR")
            .map(std::path::PathBuf::from)
            .filter(|dir| {
                dir.is_absolute()
                    && std::env::args_os().nth(1).as_deref() != Some(std::ffi::OsStr::new(HOSTED))
            });
        if let Some(path) = custom {
            return Messages::from_directory(&path, &[]);
        }
        directory
            .map(|path| Messages::from_plugin(&path))
            .unwrap_or_default()
    });
    &RESOURCES
}
mod panel;
mod paths;
pub enum SearchEvent {
    Set(String),
    Submit,
    Detached,
}
type Search<T> = fn(&mut T, SearchEvent, &mut Window, &mut Context<T>);
static HEADER: AtomicBool = AtomicBool::new(false);
pub fn header_active() -> bool {
    HEADER.load(Ordering::Relaxed)
}
pub fn focus_header() {
    if header_active() {
        emit(Event::HeaderFocus);
    }
}
pub fn set_header_text(text: &str) {
    if header_active() && text.len() <= 8192 {
        emit(Event::Header(text.into()));
    }
}
pub fn run_searchable<T: Render>(
    title: Title,
    build: fn(&mut Window, &mut Context<T>) -> T,
    focus: Focus<T>,
    changed: Changed<T>,
    search: Search<T>,
) {
    launch(
        title(),
        Some((title, changed)),
        build,
        focus,
        Some(search),
        None,
        None,
    );
}
pub use paths::{PluginPaths, paths};
// One window per process. Preserve data until the plugin reports that its
// session is safe to discard.
static HIDDEN: AtomicBool = AtomicBool::new(false);
static HIDE_AWARE: AtomicBool = AtomicBool::new(false);
/// Register interest in retained-window hides and consume the latest notification.
pub fn take_hidden() -> bool {
    HIDE_AWARE.store(true, Ordering::Relaxed);
    HIDDEN.swap(false, Ordering::AcqRel)
}
static HAS_DRAFT: AtomicBool = AtomicBool::new(true);
pub fn set_has_draft(present: bool) {
    HAS_DRAFT.store(present, Ordering::Relaxed);
}

#[cfg(all(test, windows, feature = "window-tests"))]
mod window_tests;

type Focus<T> = fn(&T, &mut Window, &mut Context<T>);
type Changed<T> = fn(&mut T, &mut Window, &mut Context<T>);
type Title = fn() -> &'static str;

/// Start under KeyWake, or directly as an independent window for debugging.
pub fn run<T: Render>(
    title: &'static str,
    build: fn(&mut Window, &mut Context<T>) -> T,
    focus: Focus<T>,
) {
    launch(title, None, build, focus, None, None, None);
}

pub fn run_localized<T: Render>(
    title: Title,
    build: fn(&mut Window, &mut Context<T>) -> T,
    focus: Focus<T>,
    changed: Changed<T>,
) {
    launch(
        title(),
        Some((title, changed)),
        build,
        focus,
        None,
        None,
        None,
    );
}

type Content<T> = fn(&mut T, String, &mut Window, &mut Context<T>);
pub fn run_with_content<T: Render>(
    title: Title,
    build: fn(&mut Window, &mut Context<T>) -> T,
    focus: Focus<T>,
    changed: Changed<T>,
    receive: Content<T>,
) {
    launch(
        title(),
        Some((title, changed)),
        build,
        focus,
        None,
        Some(receive),
        None,
    );
}

pub type Titlebar<T> = fn(&mut T, &mut Window, &mut Context<T>) -> AnyElement;

/// Supply the leading portion of an independent window's title bar.
/// Include a drag region and expose request_feedback from plugin settings.
pub fn run_with_titlebar<T: Render>(
    title: Title,
    build: fn(&mut Window, &mut Context<T>) -> T,
    focus: Focus<T>,
    changed: Changed<T>,
    receive: Content<T>,
    bar: Titlebar<T>,
) {
    launch(
        title(),
        Some((title, changed)),
        build,
        focus,
        None,
        Some(receive),
        Some(bar),
    );
}

/// Open the current plugin's host-managed settings, never another plugin's.
pub fn open_plugin_settings() {
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new(HOSTED)) {
        emit(Event::Request(Command::Settings));
    }
}
pub fn request_feedback() {
    emit(Event::Request(Command::Feedback));
}

fn launch<T: Render>(
    title: &'static str,
    localized: Option<(Title, Changed<T>)>,
    build: fn(&mut Window, &mut Context<T>) -> T,
    focus: Focus<T>,
    search: Option<Search<T>>,
    receive_content: Option<Content<T>>,
    titlebar: Option<Titlebar<T>>,
) {
    let mut args = std::env::args().skip(1);
    let owner: Option<isize> = if args.next().as_deref() == Some(HOSTED) {
        let Some(id) = args.next().and_then(|v| v.parse().ok()) else {
            return;
        };
        Some(id)
    } else {
        None
    };
    let mut icon = args.next().unwrap_or_default();
    let mut native_png = Vec::new();
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|p| p.to_owned()))
    {
        if owner.is_none()
            && let Ok(raw) = std::fs::read(dir.join("plugin.json"))
            && let Ok(spec) = serde_json::from_slice::<serde_json::Value>(&raw)
        {
            icon = spec["icon"].as_str().unwrap_or("puzzle").to_owned();
        }
        (icon, native_png) = ui::window_icon(&dir, &icon);
    }
    #[cfg(windows)]
    keywake_platform::icon::plugin_app_id();
    #[cfg(not(windows))]
    drop(native_png);
    let spec = panel::manifest();
    if owner.is_some() {
        permissions::connect();
    }
    let feedback = owner.is_some()
        && spec["feedback"]["page"]
            .as_str()
            .is_some_and(|url| url.starts_with("https://"));
    let hosted = owner.is_some_and(|id| id != 0);
    HEADER.store(
        hosted && NATIVE_DOCK && search.is_some() && spec.get("header_search").is_some(),
        Ordering::Relaxed,
    );
    gpui_kit::application()
        .with_assets(assets::Assets)
        .run(move |cx| {
            ui::init(cx);
            let mut options = ui::options(cx, title, 420.);
            if !hosted {
                panel::options(&spec, &mut options, cx);
            }
            if NATIVE_DOCK && hosted {
                options.show = false;
                options.focus = false;
                options.window_min_size = None;
            }
            gpui_kit::open_window(options, cx, move |window, cx| {
                #[cfg(windows)]
                let native_icons =
                    keywake_platform::icon::WindowIcons::new(ui::native_id(window), native_png);
                ui::configure_surface(window, cx);
                if !hosted {
                    panel::present(&spec, window, cx);
                }
                let content = cx.new(|cx| build(window, cx));
                cx.new(|cx| {
                    cx.observe_window_appearance(window, |_, _, cx| ui::theme_changed(cx))
                        .detach();
                    if let Some(owner) = owner {
                        Shell::<T>::connect(owner, window, cx);
                    }
                    let focus_handle = cx.focus_handle();
                    if window.focused(cx).is_none() {
                        window.focus(&focus_handle, cx);
                    }
                    #[cfg(windows)]
                    cx.observe_window_bounds(window, |shell: &mut Shell<T>, _, _| {
                        shell.native_icons.refresh()
                    })
                    .detach();
                    if titlebar.is_some() {
                        cx.observe(&content, |_, _, cx| cx.notify()).detach();
                    }
                    Shell {
                        title,
                        localized,
                        icon,
                        #[cfg(windows)]
                        native_icons,
                        content,
                        focus,
                        connected: feedback,
                        hosted,
                        search,
                        receive_content,
                        titlebar,
                        focus_handle,
                    }
                })
            })
            .detach_and_log_err(cx);
        });
}

struct Shell<T: Render> {
    title: &'static str,
    localized: Option<(Title, Changed<T>)>,
    icon: String,
    #[cfg(windows)]
    native_icons: keywake_platform::icon::WindowIcons,
    content: Entity<T>,
    focus: Focus<T>,
    connected: bool,
    hosted: bool,
    search: Option<Search<T>>,
    receive_content: Option<Content<T>>,
    titlebar: Option<Titlebar<T>>,
    focus_handle: FocusHandle,
}

fn emit(event: Event) {
    let _ = send(io::stdout().lock(), event);
}

/// Report only the current recording switch. Clipboard content stays local.
pub fn report_recording(enabled: bool) {
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new(HOSTED)) {
        emit(Event::Recording(enabled));
    }
}

// Both the custom close control and WM_CLOSE enqueue intent. Processing it
// alongside the host's commands preserves the order of Retain and Activate,
// and keeps synchronous Win32 visibility messages outside GPUI updates.
enum Input {
    Host(Command),
    UserClose,
}

struct Session(async_channel::Sender<Input>);
impl Global for Session {}

fn request_close(cx: &App) -> bool {
    let Some(session) = cx.try_global::<Session>() else {
        return false; // Running the plugin directly, with no host.
    };
    match session.0.try_send(Input::UserClose) {
        Ok(()) => true,
        Err(async_channel::TrySendError::Closed(_)) => false,
        Err(async_channel::TrySendError::Full(message)) => {
            let tx = session.0.clone();
            cx.spawn(async move |_| {
                let _ = tx.send(message).await;
            })
            .detach();
            true
        }
    }
}

impl<T: Render> Shell<T> {
    fn connect(owner: isize, window: &mut Window, cx: &mut Context<Self>) {
        let (tx, rx) = async_channel::bounded(32);
        cx.set_global(Session(tx.clone()));
        thread::spawn(move || {
            let mut stdin = io::stdin().lock();
            loop {
                // Session holds another sender, so EOF must explicitly end the session.
                let command = receive::<Command>(&mut stdin).unwrap_or(Command::End);
                if let Command::Permission {
                    permission,
                    scope,
                    state,
                } = command
                {
                    permissions::update(permission, scope, state);
                    continue;
                }
                let done = matches!(command, Command::End | Command::Close);
                if done {
                    permissions::disconnect();
                    let _ = tx.send_blocking(Input::Host(command));
                    break;
                }
                if tx.send_blocking(Input::Host(command)).is_err() {
                    permissions::disconnect();
                    break;
                }
            }
        });
        window.on_window_should_close(cx, |_, cx| !request_close(cx));
        #[cfg(windows)]
        let handle = ui::native_id(window);
        cx.spawn_in(window, async move |view, cx| {
            let mut attached = owner != 0;
            let mut retain = false;
            #[cfg(windows)]
            let mut dock = if attached {
                let Some(dock) = keywake_platform::Dock::attach(owner, handle) else {
                    let _ = cx.update(|w, _| w.remove_window());
                    return;
                };
                let _ = cx.update(|w, cx| ui::hosted_surface(w, true, cx));
                Some(dock)
            } else {
                None
            };
            emit(if attached {
                Event::Ready
            } else if panel::starts_hidden() {
                Event::Parked
            } else {
                Event::Detached
            });
            while let Ok(input) = rx.recv().await {
                let command = match input {
                    Input::Host(Command::ReloadOptions) => {
                        options::changed();
                        continue;
                    }
                    Input::Host(Command::Retain(value)) => {
                        retain = value;
                        continue;
                    }
                    Input::UserClose if attached => {
                        emit(Event::Request(Command::Close));
                        continue;
                    }
                    Input::UserClose if retain => {
                        if HIDE_AWARE.load(Ordering::Relaxed) {
                            HIDDEN.store(true, Ordering::Release);
                            let _ = view.update_in(cx, |shell, _, cx| {
                                shell.content.update(cx, |_, cx| cx.notify())
                            });
                            let _ = cx.update(|w, cx| {
                                let _ = w.draw(cx);
                                w.refresh();
                            });
                        }
                        #[cfg(windows)]
                        keywake_platform::panel::park(handle);
                        #[cfg(target_os = "macos")]
                        let _ = cx.update(|_, cx| cx.hide());
                        #[cfg(not(any(windows, target_os = "macos")))]
                        let _ = cx.update(|w, _| w.minimize_window());
                        emit(Event::Parked);
                        continue;
                    }
                    Input::UserClose | Input::Host(Command::End | Command::Close) => break,
                    Input::Host(command) => command,
                };
                if !attached {
                    match command {
                        Command::Activate => {
                            #[cfg(windows)]
                            keywake_platform::panel::activate_panel(handle);
                            #[cfg(not(windows))]
                            let _ = cx.update(|w, _| w.activate_window());
                            emit(Event::Detached);
                            continue;
                        }
                        Command::Configure { .. } | Command::Content(_) => {}
                        _ => continue,
                    }
                }

                if matches!(
                    command,
                    Command::Background {
                        quit_if_clean: true
                    }
                ) && !HAS_DRAFT.load(Ordering::Relaxed)
                {
                    break;
                }
                #[cfg(windows)]
                if attached {
                    let Ok(scale) = cx.update(|w, _| w.scale_factor()) else {
                        return;
                    };
                    let Some(frame) = dock.as_ref() else { return };
                    match command {
                        Command::Hide | Command::Suspend | Command::Background { .. } => {
                            frame.hide()
                        }
                        Command::Layout => frame.layout(scale, false),
                        Command::Focus => frame.layout(scale, true),
                        Command::Detach | Command::DetachSized(_) => {
                            let size = if let Command::DetachSized(s) = command {
                                Some(s.logical(false))
                            } else {
                                None
                            };
                            if let Some(frame) = dock.take() {
                                frame.detach_sized(scale, panel::saved_size().or(size));
                                panel::remember(handle);
                            }
                        }
                        _ => {}
                    }
                }
                #[cfg(not(windows))]
                if matches!(
                    command,
                    Command::Hide | Command::Suspend | Command::Background { .. }
                ) {
                    let _ = cx.update(|w, _| w.minimize_window());
                }
                if view
                    .update_in(cx, |s, w, cx| s.apply(command.clone(), w, cx))
                    .is_err()
                {
                    return;
                }
                match command {
                    Command::Background { .. } => emit(Event::Background),
                    Command::Suspend => emit(Event::Suspended),
                    Command::Focus => emit(Event::Running),
                    Command::Detach | Command::DetachSized(_) => {
                        attached = false;
                        emit(Event::Detached);
                    }
                    _ => {}
                }
            }
            // Closing the root through GPUI lets plugins flush pending edits and
            // close their own secondary windows through on_window_closed.
            let _ = cx.update(|w, _| w.remove_window());
            emit(Event::Closed);
        })
        .detach();
    }
    fn apply(&mut self, command: Command, window: &mut Window, cx: &mut Context<Self>) {
        match command {
            Command::Content(text) => {
                if let Some(receive) = self.receive_content {
                    self.content
                        .update(cx, |body, cx| receive(body, text, window, cx));
                }
            }
            Command::Configure { theme, language } => {
                ui::configure_language(language);
                ui::apply_theme(theme, cx);
                if let Some((title, change)) = self.localized {
                    self.title = title();
                    window.set_window_title(self.title);
                    self.content
                        .update(cx, |content, cx| change(content, window, cx));
                }
                cx.notify();
            }
            Command::Header(_) | Command::Submit if header_active() => {
                if let Some(callback) = self.search {
                    let ev = if let Command::Header(s) = command {
                        SearchEvent::Set(s)
                    } else {
                        SearchEvent::Submit
                    };
                    self.content
                        .update(cx, |body, cx| callback(body, ev, window, cx));
                }
            }
            Command::DetachSized(_) | Command::Detach | Command::Focus => {
                if matches!(command, Command::Detach | Command::DetachSized(_)) {
                    self.hosted = false;
                    #[cfg(not(windows))]
                    if let Command::DetachSized(s) = command {
                        let (x, y) = s.logical(false);
                        window.resize(size(px(x), px(y)));
                    }
                    if HEADER.swap(false, Ordering::Relaxed)
                        && let Some(callback) = self.search
                    {
                        self.content.update(cx, |body, cx| {
                            callback(body, SearchEvent::Detached, window, cx)
                        });
                    }
                    #[cfg(windows)]
                    ui::hosted_surface(window, false, cx);
                    cx.notify();
                }
                if !NATIVE_DOCK {
                    window.activate_window();
                }
                self.content
                    .update(cx, |content, cx| (self.focus)(content, window, cx));
            }
            Command::Minimize => window.minimize_window(),
            Command::Zoom => ui::toggle_zoom(window),
            _ => {}
        }
    }

    fn button(
        &self,
        control: Control,
        window: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<T> {
        let active = match control {
            Control::Pin => keywake_platform::is_pinned(ui::native_id(window)),
            Control::Zoom => window.is_maximized(),
            _ => false,
        };
        ui::control(
            control,
            active,
            cx.listener(move |this, _, w, cx| this.act(control, w, cx)),
        )
    }

    fn act(&mut self, control: Control, w: &mut Window, cx: &mut Context<Self>) {
        let action = match control {
            Control::Minimize => Command::Minimize,
            Control::Zoom => Command::Zoom,
            Control::Close => Command::Close,
            Control::Settings => Command::Settings,
            Control::Detach => Command::Detach,
            Control::Pin => {
                let id = ui::native_id(w);
                keywake_platform::pin(id, !keywake_platform::is_pinned(id));
                panel::save_pin(keywake_platform::is_pinned(id));
                cx.notify();
                return;
            }
            Control::Feedback => {
                if self.connected {
                    emit(Event::Request(Command::Feedback));
                }
                return;
            }
        };
        if self.hosted {
            emit(Event::Request(action));
        } else {
            cx.notify();
            if action == Command::Close {
                if !request_close(cx) {
                    w.remove_window();
                }
            } else {
                self.apply(action, w, cx);
            }
        }
    }
}

impl<T: Render> Render for Shell<T> {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        ui::frame()
            .track_focus(&self.focus_handle)
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if this.hosted && ui::detach_key(event, cx) {
                    cx.stop_propagation();
                    if !event.is_held {
                        emit(Event::Request(Command::Detach));
                    }
                }
            }))
            .when(!self.hosted || !NATIVE_DOCK, |root| {
                root.child(
                    ui::bar()
                        .map(|row| {
                            if let Some(bar) = self.titlebar {
                                let header = self.content.update(cx, |v, cx| bar(v, window, cx));
                                row.child(
                                    div()
                                        .flex()
                                        .h_full()
                                        .items_center()
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .child(header),
                                )
                            } else {
                                row.child(
                                    ui::drag()
                                        .flex_1()
                                        .justify_start()
                                        .pl(px(4.))
                                        .gap(px(9.))
                                        .child(ui::plugin_icon(&self.icon, 28.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(self.title),
                                )
                            }
                        })
                        .when(self.hosted, |row| {
                            row.child(self.button(Control::Settings, window, cx))
                                .child(self.button(Control::Detach, window, cx))
                        })
                        .when(
                            !self.hosted && self.connected && self.titlebar.is_none(),
                            |row| row.child(self.button(Control::Feedback, window, cx)),
                        )
                        .when(!self.hosted && CAN_PIN, |row| {
                            row.child(self.button(Control::Pin, window, cx))
                        })
                        .child(self.button(Control::Minimize, window, cx))
                        .child(self.button(Control::Zoom, window, cx))
                        .child(self.button(Control::Close, window, cx)),
                )
            })
            .child(self.content.clone())
    }
}
