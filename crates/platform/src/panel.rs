//! Position new panels under the pointer and resize existing windows in place.
use std::{cell::RefCell, collections::HashMap, rc::Rc};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint, MonitorFromWindow,
    },
    UI::{
        HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI},
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

const RESIZE_ID: usize = 0x4b57525a;

#[derive(Clone, Copy)]
struct Drag {
    size: (f32, f32),
    monitor: isize,
    dpi: u32,
    sizing: bool,
}

struct Watch {
    drag: Option<Drag>,
    save: Rc<dyn Fn((f32, f32))>,
}

thread_local! {
    static WATCHES: RefCell<HashMap<HWND, Watch>> = RefCell::default();
}

/// Bind once on the owning thread. Rebinding discards an unfinished drag.
pub fn watch_resize(id: isize, callback: impl Fn((f32, f32)) + 'static) {
    let hwnd = id as HWND;
    if unsafe { SetWindowSubclass(hwnd, Some(resize_event), RESIZE_ID, 0) } != 0 {
        let watch = Watch {
            drag: None,
            save: Rc::new(callback),
        };
        let _ = WATCHES.try_with(|all| all.borrow_mut().insert(hwnd, watch));
    }
}

pub fn forget_resize(id: isize) {
    let hwnd = id as HWND;
    unsafe { RemoveWindowSubclass(hwnd, Some(resize_event), RESIZE_ID) };
    let _ = WATCHES.try_with(|all| all.borrow_mut().remove(&hwnd));
}

fn normal_frame(hwnd: HWND) -> Option<Drag> {
    unsafe {
        let dpi = GetDpiForWindow(hwnd);
        if dpi == 0 || IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 || IsZoomed(hwnd) != 0 {
            return None;
        }
        let size = logical_size(hwnd as isize);
        (size.0 > 0. && size.1 > 0.).then(|| Drag {
            size,
            monitor: MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) as isize,
            dpi,
            sizing: false,
        })
    }
}

unsafe extern "system" fn resize_event(
    hwnd: HWND,
    msg: u32,
    w: usize,
    l: isize,
    _: usize,
    _: usize,
) -> isize {
    match msg {
        WM_NCDESTROY => forget_resize(hwnd as isize),
        WM_ENTERSIZEMOVE | WM_SIZING | WM_EXITSIZEMOVE | WM_DPICHANGED | WM_CLOSE
        | WM_SHOWWINDOW | WM_CANCELMODE => {
            let start = if msg == WM_ENTERSIZEMOVE {
                normal_frame(hwnd)
            } else {
                None
            };
            let finished = WATCHES.try_with(|all| {
                let mut watches = all.borrow_mut();
                let watch = watches.get_mut(&hwnd)?;
                match msg {
                    WM_SIZING => watch.drag.as_mut()?.sizing = true,
                    WM_EXITSIZEMOVE => {
                        let drag = watch.drag.take()?;
                        return drag.sizing.then(|| (drag, watch.save.clone()));
                    }
                    _ => watch.drag = start,
                }
                None
            });
            // Release the registry borrow before querying Win32 or calling user code.
            if let Ok(Some((drag, save))) = finished
                && let Some(end) = normal_frame(hwnd)
                && drag.monitor == end.monitor
                && drag.dpi == end.dpi
                && drag.size != end.size
            {
                save(end.size);
            }
        }
        _ => {}
    }
    unsafe { DefSubclassProc(hwnd, msg, w, l) }
}

/// Exercise the same sizing messages on an isolated test window without moving the cursor.
#[cfg(feature = "window-tests")]
pub fn simulate_resize(id: isize, width: f32, height: f32) {
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;
    let hwnd = id as HWND;
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, &mut pid);
        assert_eq!(pid, GetCurrentProcessId());
        let mut rect = fitted_rect(id, (width, height), None).expect("normal test window");
        SendMessageW(hwnd, WM_ENTERSIZEMOVE, 0, 0);
        SendMessageW(
            hwnd,
            WM_SIZING,
            WMSZ_BOTTOMRIGHT as usize,
            (&raw mut rect) as isize,
        );
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            rect.left,
            rect.top,
            rect.right - rect.left,
            rect.bottom - rect.top,
            SWP_NOACTIVATE | SWP_NOZORDER,
        );
        SendMessageW(hwnd, WM_EXITSIZEMOVE, 0, 0);
    }
}

fn fit_at(work: RECT, origin: POINT, scale: f32, size: (f32, f32)) -> RECT {
    let axis = |start: i32, end: i32, anchor: i32, logical: f32| {
        let extent = ((logical * scale).round() as i32).clamp(1, end - start);
        let pos = anchor.clamp(start, end - extent);
        (pos, pos + extent)
    };
    let (left, right) = axis(work.left, work.right, origin.x, size.0);
    let (top, bottom) = axis(work.top, work.bottom, origin.y, size.1);
    RECT {
        left,
        top,
        right,
        bottom,
    }
}

pub(crate) fn fitted_rect(id: isize, size: (f32, f32), restore: Option<RECT>) -> Option<RECT> {
    let hwnd = id as HWND;
    if ![size.0, size.1]
        .into_iter()
        .all(|n| n.is_finite() && n > 0.)
    {
        return None;
    }
    unsafe {
        let mut rect = RECT::default();
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let dpi = GetDpiForWindow(hwnd);
        if dpi == 0
            || (restore.is_none() && IsZoomed(hwnd) != 0)
            || IsIconic(hwnd) != 0
            || GetWindowRect(hwnd, &mut rect) == 0
            || GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info) == 0
            || info.rcWork.right <= info.rcWork.left
            || info.rcWork.bottom <= info.rcWork.top
        {
            return None;
        }
        let rect = restore.unwrap_or(rect);
        Some(fit_at(
            info.rcWork,
            POINT {
                x: rect.left,
                y: rect.top,
            },
            dpi as f32 / 96.,
            size,
        ))
    }
}

/// Resize the complete frame, keeping its top left where the work area allows.
pub fn fit_window(id: isize, width: f32, height: f32) {
    if let Some(rect) = fitted_rect(id, (width, height), None) {
        unsafe {
            SetWindowPos(
                id as HWND,
                std::ptr::null_mut(),
                rect.left,
                rect.top,
                rect.right - rect.left,
                rect.bottom - rect.top,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
        }
    }
}

/// Only for the first show of a standalone window. The actual monitor
/// work area can be smaller or offset relative to GPUI's display bounds.
pub fn center_window(id: isize, width: f32, height: f32) {
    let Some(rect) = fitted_rect(id, (width, height), None) else {
        return;
    };
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        let h = id as HWND;
        if GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut info) == 0 {
            return;
        }
        let work = info.rcWork;
        let width = rect.right - rect.left;
        let height = rect.bottom - rect.top;
        SetWindowPos(
            h,
            std::ptr::null_mut(),
            work.left + (work.right - work.left - width) / 2,
            work.top + (work.bottom - work.top - height) / 2,
            width,
            height,
            SWP_NOACTIVATE | SWP_NOZORDER,
        );
    }
}

/// Current outer dimensions in logical pixels, or zero if the handle is gone.
pub fn logical_size(id: isize) -> (f32, f32) {
    let hwnd = id as HWND;
    let mut rect = RECT::default();
    unsafe {
        let dpi = GetDpiForWindow(hwnd);
        if dpi == 0 || GetWindowRect(hwnd, &mut rect) == 0 {
            return (0., 0.);
        }
        let scale = dpi as f32 / 96.;
        (
            (rect.right - rect.left) as f32 / scale,
            (rect.bottom - rect.top) as f32 / scale,
        )
    }
}

fn fit(work: RECT, scale: f32, width: f32, height: f32) -> (f32, f32, f32, f32) {
    let axis = |start: i32, end: i32, logical: f32| {
        let available = (end - start).max(1) as f32;
        let gap = (12. * scale).round().min((available / 4.).floor());
        let extent = (logical * scale).round().clamp(1., available - 2. * gap);
        (end as f32 - gap - extent, extent)
    };
    let (x, w) = axis(work.left, work.right, width);
    let (y, h) = axis(work.top, work.bottom, height);
    (x, y, w, h)
}

pub fn panel_bounds(width: f32, height: f32) -> (f32, f32, f32, f32) {
    unsafe {
        let mut cursor = POINT::default();
        GetCursorPos(&mut cursor);
        let monitor = MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            info.rcWork = RECT {
                left: 0,
                top: 0,
                right: GetSystemMetrics(SM_CXSCREEN),
                bottom: GetSystemMetrics(SM_CYSCREEN),
            };
            SystemParametersInfoW(SPI_GETWORKAREA, 0, (&raw mut info.rcWork).cast(), 0);
        }
        let (mut dx, mut dy) = (96, 96);
        let scale = if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) == 0 && dx > 0
        {
            dx as f32 / 96.
        } else {
            1.
        };
        fit(info.rcWork, scale, width, height)
    }
}

pub fn position_panel(hwnd: isize, width: f32, height: f32) {
    let (x, y, w, h) = panel_bounds(width, height);
    unsafe {
        SetWindowPos(
            hwnd as HWND,
            std::ptr::null_mut(),
            x as i32,
            y as i32,
            w as i32,
            h as i32,
            SWP_NOACTIVATE | SWP_NOZORDER,
        );
    }
}

/// Hidden top-level windows have no taskbar button. Leave their styles,
/// topmost flag and placement intact for the next activation.
pub fn park(hwnd: isize) {
    unsafe {
        ShowWindow(hwnd as HWND, SW_HIDE);
    }
}

pub fn activate_panel(hwnd: isize) {
    let hwnd = hwnd as HWND;
    unsafe {
        if IsIconic(hwnd) != 0 {
            ShowWindow(hwnd, SW_RESTORE);
        } else if IsWindowVisible(hwnd) == 0 {
            ShowWindow(hwnd, SW_SHOW);
        }
        SetForegroundWindow(hwnd);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frame_uses_dpi_and_moves_only_to_keep_inside_work_area() {
        let work = RECT {
            left: -1280,
            top: 40,
            right: 0,
            bottom: 760,
        };
        let bounds = |x, y, size| {
            let r = fit_at(work, POINT { x, y }, 1.25, size);
            [r.left, r.top, r.right, r.bottom]
        };
        assert_eq!(bounds(-1200, 80, (640., 480.)), [-1200, 80, -400, 680]);
        assert_eq!(bounds(-600, 350, (640., 480.)), [-800, 160, 0, 760]);
        assert_eq!(bounds(-1300, 0, (640., 480.)), [-1280, 40, -480, 640]);
        assert_eq!(bounds(-600, 350, (2000., 1200.)), [-1280, 40, 0, 760]);
    }

    #[test]
    fn scaled_panel_respects_taskbar_and_negative_origin() {
        let work = RECT {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1020,
        };
        assert_eq!(fit(work, 1.5, 370., 570.), (-573., 147., 555., 855.));
        let small = RECT {
            left: 40,
            top: 40,
            right: 540,
            bottom: 720,
        };
        assert_eq!(fit(small, 2., 370., 570.), (64., 64., 452., 632.));
    }
}
