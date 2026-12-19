use super::*;
use serde_json::Value;
pub fn starts_hidden() -> bool {
    cfg!(windows)
        && std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new(HOSTED))
        && std::env::var_os("KEYWAKE_BACKGROUND_START").as_deref()
            == Some(std::ffi::OsStr::new("1"))
}
pub fn manifest() -> Value {
    std::env::current_exe()
        .ok()
        .and_then(|p| std::fs::read(p.with_file_name("plugin.json")).ok())
        .and_then(|v| serde_json::from_slice(&v).ok())
        .unwrap_or_default()
}
pub(super) fn saved_size() -> Option<(f32, f32)> {
    let (width, height) = keywake_options::window_size(&paths()?.config, false)?;
    Some((width as f32, height as f32))
}

#[cfg(windows)]
pub(super) fn remember(id: isize) {
    if let Some(space) = paths() {
        keywake_platform::panel::watch_resize(id, move |size| {
            let _ = keywake_options::save_window_size(&space.config, false, size);
        });
    }
}

fn dims(s: &Value) -> Option<(f32, f32)> {
    let w = &s["window"];
    if let Some((width, height)) = saved_size() {
        let min = w["min_width"].as_u64().unwrap_or(312).clamp(312, 4096) as f32;
        return Some((width.max(min), height));
    }
    serde_json::from_value::<keywake_protocol::InitialSize>(w["detached"].clone())
        .ok()
        .map(|s| s.logical(false))
        .or_else(|| (w["placement"] == "bottom_right").then_some((370., 570.)))
}
pub fn options(s: &Value, opts: &mut WindowOptions, cx: &App) {
    if let Some((width, height)) = dims(s) {
        let minimum = s["window"]["min_width"].as_u64().unwrap_or(312) as f32;
        opts.window_min_size = Some(size(px(minimum.max(312.).min(width)), px(214.)));
        opts.window_bounds = Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(width), px(height)),
            cx,
        )));
    }
    // Even an unsized standalone plugin must get WM_SETICON before first show.
    #[cfg(windows)]
    {
        opts.show = false;
        opts.focus = false;
    }
}
fn pin_file() -> Option<std::path::PathBuf> {
    Some(paths()?.config.join("window-pin"))
}
pub fn save_pin(pin: bool) {
    if manifest()["window"]["remember_pin"] == true
        && let Some(path) = pin_file()
        && let Some(folder) = path.parent()
        && std::fs::create_dir_all(folder).is_ok()
        && !path.is_symlink()
    {
        let _ = std::fs::write(path, if pin { "1" } else { "0" });
    }
}
pub fn present(s: &Value, w: &Window, cx: &mut App) {
    #[cfg(windows)]
    {
        let id = ui::native_id(w);
        remember(id);
        let size = dims(s);
        let corner = s["window"]["placement"] == "bottom_right";
        let pin = s["window"]["remember_pin"] == true
            && pin_file()
                .and_then(|p| std::fs::read(p).ok())
                .is_some_and(|raw| raw == b"1");
        cx.foreground_executor()
            .spawn(async move {
                if let Some((x, y)) = size {
                    if corner {
                        keywake_platform::panel::position_panel(id, x, y);
                    } else {
                        keywake_platform::panel::center_window(id, x, y);
                    }
                }
                if !starts_hidden() {
                    keywake_platform::panel::activate_panel(id);
                }
                if pin {
                    keywake_platform::pin(id, true);
                }
            })
            .detach();
    }
    #[cfg(not(windows))]
    let _ = (s, w, cx);
}
