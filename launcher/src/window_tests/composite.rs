//! Read-only DWM integration check for the launcher's controlled, opaque test backdrop.

use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::Path, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HWND, RECT},
    Graphics::{
        Dwm::{DWMWA_CLOAKED, DwmFlush, DwmGetWindowAttribute},
        Gdi::*,
    },
    System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    },
    UI::{HiDpi::*, WindowsAndMessaging::*},
};

type Bounds = [i32; 4];

pub(super) use keywake_platform::test_pointer as pointer;

#[derive(PartialEq, Eq)]
struct Scene {
    crop: Bounds,
    backing: Bounds,
    layers: Layers,
}

#[derive(PartialEq, Eq)]
struct Layers {
    popup: (HWND, u32, Bounds),
    hint: Option<(HWND, Bounds)>,
}

fn bounds(r: RECT) -> Bounds {
    [r.left, r.top, r.right, r.bottom]
}

pub(super) fn pid(hwnd: HWND) -> Option<u32> {
    let mut id = 0;
    (unsafe { GetWindowThreadProcessId(hwnd, &mut id) } != 0 && id != 0).then_some(id)
}

// Called only for a direct popup of the test host. Its image must be the copy
// installed by this invocation of launcher_smoke, never a user's live plugin.
pub(super) fn test_scratchpad(id: u32) -> Option<()> {
    let mut path = vec![0u16; 32768];
    let mut len = path.len() as u32;
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id);
        if process.is_null() {
            return None;
        }
        let ok = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut len);
        CloseHandle(process);
        if ok == 0 {
            return None;
        }
    }
    let file = std::path::PathBuf::from(OsString::from_wide(&path[..len as usize]))
        .canonicalize()
        .ok()?;
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../target/window-tests")
        .canonicalize()
        .ok()?;
    let relative = file.strip_prefix(root).ok()?;
    let run = relative.iter().next()?.to_str()?;
    let stamp = run.strip_prefix(&format!("{}-", std::process::id()))?;
    if stamp.is_empty() || !stamp.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    (relative == Path::new(run).join("plugins/fynntang/keywake/scratchpad/scratchpad.exe"))
        .then_some(())
}

fn gpui_window(hwnd: HWND) -> Option<WINDOWINFO> {
    checked_window(hwnd, &["Zed::Window", "GpuiFast::Window"])
}

fn checked_window(hwnd: HWND, classes: &[&str]) -> Option<WINDOWINFO> {
    let mut info = WINDOWINFO {
        cbSize: size_of::<WINDOWINFO>() as u32,
        ..Default::default()
    };
    let mut class = [0u16; 64];
    let mut cloaked = 0u32;
    unsafe {
        let len = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32);
        let matches = classes.iter().any(|name| {
            class[..len as usize]
                .iter()
                .copied()
                .eq(name.encode_utf16())
        });
        if !matches
            || GetAncestor(hwnd, GA_ROOT) != hwnd
            || GetWindowInfo(hwnd, &mut info) == 0
            || IsWindowVisible(hwnd) == 0
            || IsIconic(hwnd) != 0
            || !GetWindow(hwnd, GW_CHILD).is_null()
            || DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED as u32,
                (&raw mut cloaked).cast(),
                size_of::<u32>() as u32,
            ) < 0
            || cloaked != 0
        {
            return None;
        }
    }
    Some(info)
}

fn scene(owner: HWND, backing: HWND) -> Option<Scene> {
    let current = std::process::id();
    if owner == backing || pid(owner)? != current || pid(backing)? != current {
        return None;
    }
    let client = gpui_window(owner)?.rcClient;
    let back = gpui_window(backing)?;
    let mut crop = client;
    unsafe {
        if client.right <= client.left
            || client.bottom <= client.top
            || InflateRect(&mut crop, 3, 3) == 0
            || back.dwExStyle & (WS_EX_TRANSPARENT | WS_EX_LAYERED) != 0
            || GetWindowRgnBox(backing, &mut RECT::default()) != RGN_ERROR
        {
            return None;
        }
        // Stay inside the solid part of the backing, clear of its frame and corners.
        let mut safe = back.rcClient;
        let mut monitor = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let screen = MonitorFromRect(&crop, MONITOR_DEFAULTTONULL);
        if screen.is_null()
            || GetMonitorInfoW(screen, &mut monitor) == 0
            || InflateRect(&mut safe, -16, -16) == 0
        {
            return None;
        }
        for outer in [safe, monitor.rcMonitor] {
            if crop.left < outer.left
                || crop.top < outer.top
                || crop.right > outer.right
                || crop.bottom > outer.bottom
            {
                return None;
            }
        }
        if crop.left <= monitor.rcMonitor.left && crop.right >= monitor.rcMonitor.right {
            return None;
        }
    }
    Some(Scene {
        crop: bounds(crop),
        backing: bounds(back.rcClient),
        layers: layers(owner, client, crop, backing)?,
    })
}

// The only permitted order is optional hint, scratchpad, host, opaque backing.
// For a bounds-only query we can stop at the host without reading any pixels.
fn layers(owner: HWND, client: RECT, crop: RECT, stop: HWND) -> Option<Layers> {
    let mut host_seen = false;
    let mut popup = None;
    let mut hint: Option<(HWND, Bounds)> = None;
    unsafe {
        let mut hwnd = GetTopWindow(null_mut());
        // Follow real top-to-bottom Z order. Fail closed on a broken or changing
        // chain. Windows below the opaque backing cannot contribute to this area.
        for _ in 0..4096 {
            if hwnd.is_null() || IsWindow(hwnd) == 0 {
                return None;
            }
            if hwnd == owner {
                host_seen = true;
            }
            if hwnd == stop {
                return host_seen.then_some(Layers {
                    popup: popup?,
                    hint,
                });
            }
            if hwnd != owner && IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0 {
                let mut r = RECT::default();
                if GetWindowRect(hwnd, &mut r) == 0 {
                    return None;
                }
                if IntersectRect(&mut RECT::default(), &crop, &r) != 0 {
                    if host_seen || popup.is_some() || GetWindow(hwnd, GW_OWNER) != owner {
                        return None;
                    }
                    let id = pid(hwnd)?;
                    if id == std::process::id() {
                        let info = checked_window(hwnd, &["KeyWake.ControlHint"])?;
                        let required =
                            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
                        if hint.is_some()
                            || info.dwStyle & WS_POPUP == 0
                            || info.dwExStyle & required != required
                            || r.left < client.left
                            || r.right > client.right
                            || r.bottom > client.bottom
                            || r.right <= r.left
                            || r.bottom <= r.top
                        {
                            return None;
                        }
                        hint = Some((hwnd, bounds(r)));
                    } else {
                        // The attached sheet starts immediately below the title bar.
                        if r.left != client.left
                            || r.right != client.right
                            || r.top <= client.top
                            || r.bottom != client.bottom
                            || hint.is_some_and(|(_, rect)| rect[1] < r.top)
                        {
                            return None;
                        }
                        test_scratchpad(id)?;
                        let plugin = gpui_window(hwnd)?;
                        if plugin.dwStyle & WS_POPUP == 0
                            || plugin.dwExStyle & WS_EX_TOOLWINDOW == 0
                        {
                            return None;
                        }
                        popup = Some((hwnd, id, bounds(r)));
                    }
                }
            }
            let next = GetWindow(hwnd, GW_HWNDNEXT);
            if next.is_null() || GetWindow(next, GW_HWNDPREV) != hwnd {
                return None;
            }
            hwnd = next;
        }
    }
    None
}

fn physical<T>(read: impl FnOnce() -> Option<T>) -> Option<T> {
    unsafe {
        let old = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        if old.is_null() {
            return None;
        }
        let result = read();
        SetThreadDpiAwarenessContext(old);
        result
    }
}

/// Bounds of the visible test hint in physical pixels relative to the host client.
pub(super) fn visible_hint(owner: isize) -> Option<[i32; 4]> {
    let owner = owner as HWND;
    physical(|| {
        if pid(owner)? != std::process::id() {
            return None;
        }
        let client = gpui_window(owner)?.rcClient;
        let (_, [left, top, right, bottom]) = layers(owner, client, client, owner)?.hint?;
        Some([
            left.checked_sub(client.left)?,
            top.checked_sub(client.top)?,
            right.checked_sub(client.left)?,
            bottom.checked_sub(client.top)?,
        ])
    })
}

/// Return top-down RGB8 for only this host's client area plus a 3-physical-pixel rim.
pub fn composed_frame(owner: isize, backing: isize) -> Option<(u32, u32, Vec<u8>)> {
    physical(|| sample(owner as HWND, backing as HWND))
}

fn sample(owner: HWND, backing: HWND) -> Option<(u32, u32, Vec<u8>)> {
    unsafe {
        if DwmFlush() < 0 {
            return None;
        }
        let before = scene(owner, backing)?;
        let mut visible = RECT::default();
        let _ = DwmGetWindowAttribute(
            owner,
            windows_sys::Win32::Graphics::Dwm::DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            (&raw mut visible).cast(),
            size_of::<RECT>() as u32,
        );
        eprintln!(
            "DWM visible {:?} client + 3px {:?}",
            bounds(visible),
            before.crop
        );
        let [left, top, right, bottom] = before.crop;
        let (w, h) = (right.checked_sub(left)?, bottom.checked_sub(top)?);
        let count = w.checked_mul(h)?;
        if w <= 0 || h <= 0 || count > 16_777_216 {
            return None;
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        let mem = CreateCompatibleDC(null_mut());
        if mem.is_null() {
            return None;
        }
        let mut pixels = null_mut();
        let bitmap = CreateDIBSection(mem, &info, DIB_RGB_COLORS, &mut pixels, null_mut(), 0);
        if bitmap.is_null() {
            DeleteDC(mem);
            return None;
        }
        let previous = SelectObject(mem, bitmap);
        let result = (|| {
            if pixels.is_null()
                || previous.is_null()
                || previous as isize == -1
                || scene(owner, backing)? != before
            {
                return None;
            }
            let screen = GetDC(null_mut());
            if screen.is_null() {
                return None;
            }
            let ok = BitBlt(mem, 0, 0, w, h, screen, left, top, SRCCOPY | CAPTUREBLT) != 0
                && GdiFlush() != 0;
            ReleaseDC(null_mut(), screen);
            if !ok || DwmFlush() < 0 || scene(owner, backing)? != before {
                return None;
            }
            let bgra = std::slice::from_raw_parts(pixels.cast::<u8>(), count as usize * 4);
            let mut rgb = Vec::with_capacity(count as usize * 3);
            for p in bgra.as_chunks::<4>().0 {
                rgb.extend_from_slice(&[p[2], p[1], p[0]]);
            }
            Some((w as u32, h as u32, rgb))
        })();
        DeleteDC(mem);
        DeleteObject(bitmap);
        result
    }
}
