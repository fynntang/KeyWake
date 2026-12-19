//! Shared frame and titlebar widgets. The caller decides what each button does.
use gpui_kit::{
    component::{Icon, IconName, Sizable},
    prelude::*,
    *,
};
use keywake_i18n::Lang;
use keywake_platform::BAR_HEIGHT;
mod icons;
mod palette;
pub use icons::{
    checked_icon, location_icon, plugin_icon, preview_icon, resolve_icon, window_icon,
};
pub use palette::{apply_theme, rgb, rgba, theme_changed};

/// Override just the attached root. Controls and menus keep their own solid
/// theme colors, and changing themes cannot reintroduce a second backdrop.
#[cfg(windows)]
pub fn hosted_surface(window: &mut Window, hosted: bool, cx: &mut App) {
    if !hosted {
        palette::blend_frame(window);
    }
    if !keywake_platform::supports_alpha(native_id(window)) {
        return;
    }
    gpui_kit::base::Root::update(window, cx, |root, _, cx| {
        root.style().background = if hosted {
            div().bg(transparent_black()).style().background.clone()
        } else {
            None
        };
        cx.notify();
    });
}

pub fn configure_language(language: keywake_i18n::Language) {
    keywake_i18n::set_language(language);
    component::set_locale(if Lang::current() == Lang::Zh {
        "zh-CN"
    } else {
        "en"
    });
}

pub fn pin_icon(active: bool) -> Icon {
    Icon::default().data(if active {
        include_bytes!("pin-filled.svg")
    } else {
        include_bytes!("pin.svg")
    })
}

pub fn init(cx: &mut App) {
    gpui_kit::init(cx);
    component::set_locale(if Lang::current() == Lang::Zh {
        "zh-CN"
    } else {
        "en"
    });
    let choice = match std::env::var("KEYWAKE_THEME").as_deref() {
        Ok("dark") => keywake_protocol::Appearance::Dark,
        Ok("light") => keywake_protocol::Appearance::Light,
        _ => keywake_protocol::Appearance::System,
    };
    apply_theme(choice, cx);
    cx.on_window_closed(|cx, _| {
        if cx.windows().is_empty() {
            cx.quit();
        }
    })
    .detach();
}

pub fn options(cx: &App, title: &'static str, height: f32) -> WindowOptions {
    WindowOptions {
        #[cfg(windows)]
        window_background: WindowBackgroundAppearance::MicaBackdrop,
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(640.), px(height)),
            cx,
        ))),
        window_min_size: Some(size(px(480.), px(164.))),
        titlebar: Some(TitlebarOptions {
            title: Some(title.into()),
            appears_transparent: true,
            ..Default::default()
        }),
        ..Default::default()
    }
}

/// Set the surface color once per process. GPUI Kit paints its root behind
/// all content, so changing only the foreground view would hide the backdrop.
pub fn configure_surface(window: &Window, cx: &mut App) {
    let id = native_id(window);
    #[cfg(windows)]
    {
        keywake_platform::client_frame(id);
        // Recalculating the non-client frame synchronously emits WM_SIZE.
        // Wait until GPUI has released its borrow of the window.
        cx.foreground_executor()
            .spawn(async move {
                keywake_platform::refresh_frame(id);
            })
            .detach();
    }
    keywake_platform::round_window(id);
    palette::surface(keywake_platform::frost(id), cx);
    #[cfg(windows)]
    palette::blend_frame(window);
}

#[cfg(windows)]
pub fn native_id(window: &Window) -> isize {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match HasWindowHandle::window_handle(window).map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(w)) => w.hwnd.get(),
        _ => 0,
    }
}

#[cfg(not(windows))]
pub fn native_id(_: &Window) -> isize {
    0
}

pub fn toggle_zoom(window: &Window) {
    #[cfg(windows)]
    keywake_platform::toggle_zoom(native_id(window));
    #[cfg(not(windows))]
    window.zoom_window();
}

pub fn detach_key(event: &KeyDownEvent, cx: &App) -> bool {
    event.keystroke.key == "d" && event.keystroke.modifiers == Modifiers::secondary_key(cx)
}

pub const DETACH_SHORTCUT: &str = if cfg!(target_os = "macos") {
    "⌘D"
} else {
    "Ctrl+D"
};

pub fn frame() -> Div {
    div()
        .size_full()
        .flex()
        .flex_col()
        .overflow_hidden()
        .text_color(rgb(0x223142))
        .text_size(px(14.))
}

pub fn bar() -> Div {
    div()
        .w_full()
        .h(px(BAR_HEIGHT))
        .flex_none()
        .flex()
        .items_center()
        .px(px(12.))
        .gap(px(4.))
        .border_b_1()
        .border_color(rgb(0xe5ebef))
}

pub fn drag() -> Div {
    div()
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .window_control_area(WindowControlArea::Drag)
        .on_mouse_down(MouseButton::Left, |event, window, _| {
            if cfg!(target_os = "linux") {
                if event.click_count == 2 {
                    window.zoom_window();
                } else {
                    window.start_window_move();
                }
            }
        })
}

#[derive(Debug, Copy, Clone, PartialEq)]
pub enum Control {
    Feedback,
    Settings,
    Detach,
    Pin,
    Minimize,
    Zoom,
    Close,
}

/// Keep the trigger in the accessible GPUI control. Only the hint itself
/// needs a separate surface on Windows, above the hosted editor process.
pub fn with_hint(button: Stateful<Div>, label: impl Into<SharedString>) -> Stateful<Div> {
    let label = label.into();
    let button = button.on_mouse_down(MouseButton::Left, |_, window, _| {
        window.prevent_default();
        #[cfg(windows)]
        keywake_platform::tooltip::dismiss(native_id(window));
    });
    #[cfg(windows)]
    {
        use gpui_kit::component::ActiveTheme;
        button.child(
            canvas(
                move |bounds, w, cx| {
                    if bounds.contains(&w.mouse_position())
                        && w.is_window_hovered()
                        && !w.last_input_was_keyboard()
                        && !w.last_input_was_touch()
                    {
                        let scale = w.scale_factor();
                        let target = [bounds.left(), bounds.top(), bounds.right(), bounds.bottom()]
                            .map(|x| (f32::from(x) * scale).round() as i32);
                        keywake_platform::tooltip::arm(
                            native_id(w),
                            target,
                            &label,
                            cx.theme().is_dark(),
                        );
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        )
    }
    #[cfg(not(windows))]
    button.tooltip(move |window, cx| {
        component::tooltip::Tooltip::new(label.clone()).build(window, cx)
    })
}

pub fn control(
    kind: Control,
    active: bool,
    handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    use Control::*;
    let (key, icon) = match kind {
        Feedback => (
            "feedback",
            Icon::default().data(include_bytes!("feedback.svg")),
        ),
        Settings => ("settings", Icon::new(IconName::Settings)),
        Detach => ("detach", Icon::new(IconName::ExternalLink)),
        Pin => (if active { "unpin" } else { "pin" }, pin_icon(active)),
        Minimize => ("min", Icon::new(IconName::WindowMinimize)),
        Zoom if active => ("restore", Icon::new(IconName::WindowRestore)),
        Zoom => ("max", Icon::new(IconName::WindowMaximize)),
        Close => ("close", Icon::new(IconName::WindowClose)),
    };
    let label = Lang::current().text(key);
    let hint = if kind == Detach {
        format!("{label}   {DETACH_SHORTCUT}")
    } else {
        label.to_owned()
    };
    let close = kind == Close;
    div()
        .id(key)
        .role(Role::Button)
        .aria_label(label)
        .accessibility_id(key)
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded_md()
        .cursor_pointer()
        .size(px(32.))
        .text_color(rgb(0x506071))
        .text_size(px(13.))
        .when(kind != Zoom && active, |b| {
            b.bg(rgb(0xd4f3eb)).text_color(rgb(0x007263))
        })
        .hover(move |s| {
            if close {
                s.bg(rgb(0xce3c43)).text_color(rgb(0xffffff))
            } else {
                s.bg(rgb(0xdfeae9))
            }
        })
        .child(icon.with_size(px(16.)))
        .map(|button| with_hint(button, hint))
        .on_click(handler)
        .into_any_element()
}
