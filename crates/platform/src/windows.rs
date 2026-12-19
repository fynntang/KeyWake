use std::{cell::Cell, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::{
        Dwm::*,
        Gdi::{ClientToScreen, CreateRoundRectRgn, DeleteObject, SetWindowRgn},
    },
    UI::{Controls::MARGINS, WindowsAndMessaging::*},
};

pub const NATIVE_DOCK: bool = true;
pub const CAN_PIN: bool = true;
pub mod icon;
pub mod tooltip;

#[cfg(feature = "window-tests")]
mod verification;
#[cfg(feature = "window-tests")]
pub use verification::*;

pub fn taskbar(window: isize, listed: bool) {
    unsafe {
        let hwnd = window as HWND;
        let old = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let style = (old & !(WS_EX_APPWINDOW | WS_EX_TOOLWINDOW))
            | if listed {
                WS_EX_APPWINDOW
            } else {
                WS_EX_TOOLWINDOW
            };
        if old != style {
            let visible = IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0;
            if visible {
                ShowWindow(hwnd, SW_HIDE);
            }
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style as isize);
            refresh_frame(window);
            if visible {
                ShowWindow(hwnd, SW_SHOW);
            }
        }
    }
}

pub fn foreground_process(pid: u32) -> bool {
    unsafe {
        let mut current = 0;
        GetWindowThreadProcessId(GetForegroundWindow(), &mut current);
        current != 0 && current == pid
    }
}

pub fn foreground(window: isize) -> bool {
    unsafe {
        GetForegroundWindow() == window as HWND
            && IsWindowVisible(window as HWND) != 0
            && IsIconic(window as HWND) == 0
    }
}

#[cfg(feature = "window-tests")]
pub fn verify_taskbar(id: isize, listed: bool) {
    let ex = unsafe { GetWindowLongPtrW(id as HWND, GWL_EXSTYLE) as u32 };
    assert_eq!(ex & WS_EX_TOOLWINDOW == 0, listed);
    assert_eq!(ex & WS_EX_APPWINDOW != 0, listed);
}

/// A top-level owner's taskbar transition does not transform its owned
/// popup with it. Keep transitions local to independent windows.
pub fn attached_transitions(owner: isize, attached: bool) -> bool {
    set_dwm(
        owner as HWND,
        DWMWA_TRANSITIONS_FORCEDISABLED,
        i32::from(attached),
    )
}

const CAPTION_BITS: u32 = WS_DLGFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX;

/// GPUI hides the non-client layout but leaves WS_SYSMENU and both box
/// styles. DWM can still composite their glyphs through an acrylic surface.
/// Keep the sizing frame and GPUI's explicit drag targets.
pub fn client_frame(window: isize) {
    let hwnd = window as HWND;
    tooltip::install(hwnd);
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        SetWindowLongPtrW(
            hwnd,
            GWL_STYLE,
            ((style & !CAPTION_BITS) | WS_BORDER) as isize,
        );
    }
}

/// Use the mouse position recorded by GPUI, not a later cursor sample.
/// Posted SC_MOVE can miss quick drags whose button is already up.
pub fn move_by(window: isize, dx: i32, dy: i32) {
    unsafe {
        let hwnd = window as HWND;
        let mut rect = RECT::default();
        if IsZoomed(hwnd) == 0 && GetWindowRect(hwnd, &mut rect) != 0 {
            SetWindowPos(
                hwnd,
                null_mut(),
                rect.left + dx,
                rect.top + dy,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }
}

#[cfg(feature = "window-tests")]
pub fn restore_taskbar(id: isize) {
    unsafe {
        assert_ne!(IsIconic(id as HWND), 0);
        ShowWindowAsync(id as HWND, SW_RESTORE);
    }
}

pub fn refresh_frame(window: isize) {
    unsafe {
        SetWindowPos(
            window as HWND,
            null_mut(),
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

/// Read back the native hit result outside the GPUI update that painted this
/// test window. No input is injected into the desktop.
#[cfg(feature = "window-tests")]
pub fn verify_client_targets(id: isize, scale: f32) {
    let hwnd = id as HWND;
    unsafe {
        let mut rect = RECT::default();
        assert_ne!(GetClientRect(hwnd, &mut rect), 0);
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        assert_eq!(
            style & CAPTION_BITS,
            0,
            "unexpected native caption {style:#x}"
        );
        for offset in [22., 64., 100., 136., 172.] {
            let mut p = POINT {
                x: rect.right - (offset * scale).round() as i32,
                y: (28. * scale).round() as i32,
            };
            assert_ne!(ClientToScreen(hwnd, &mut p), 0);
            let point = (p.x as u16 as isize) | ((p.y as u16 as isize) << 16);
            let result = SendMessageW(hwnd, WM_NCHITTEST, 0, point);
            assert_eq!(
                result, HTCLIENT as isize,
                "caption hit at {offset}, style {style:#x}"
            );
        }
        eprintln!(
            "client hit tests OK: style {style:#x}, width {}, scale {scale}",
            rect.right
        );
    }
}

fn set_dwm(hwnd: HWND, attribute: DWMWINDOWATTRIBUTE, value: i32) -> bool {
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            attribute as u32,
            (&raw const value).cast(),
            size_of::<i32>() as u32,
        ) >= 0
    }
}

/// Let DWM decide when to square the frame, including maximized windows.
pub fn round_window(window: isize) {
    let hwnd = window as HWND;
    // Suppress only the DWM outline. The GUI still needs the non-client sizing
    // frame for hit testing, the native shadow and normal placement.
    suppress_outline(hwnd);
    set_dwm(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND);
}

/// COLOR_NONE hides the accent stroke, but exposes the raw glass in the
/// non-client gutter. Blend that last physical pixel with the client surface.
pub fn blend_frame(window: isize, rgb: u32) {
    let hwnd = window as HWND;
    if unsafe { GetWindow(hwnd, GW_OWNER).is_null() } {
        let bgr = (rgb >> 16) | (rgb & 0xff00) | ((rgb & 0xff) << 16);
        set_dwm(hwnd, DWMWA_BORDER_COLOR, bgr as i32);
    }
}

fn suppress_outline(hwnd: HWND) -> bool {
    set_dwm(hwnd, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE as i32)
}

/// Request Desktop Acrylic. Older Windows versions keep the solid UI fallback.
pub fn frost(window: isize) -> bool {
    let hwnd = window as HWND;
    let margins = MARGINS {
        cxLeftWidth: -1,
        cxRightWidth: -1,
        cyTopHeight: -1,
        cyBottomHeight: -1,
    };
    set_dwm(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_TRANSIENTWINDOW)
        && unsafe { DwmExtendFrameIntoClientArea(hwnd, &margins) >= 0 }
}

/// The owner already has an acrylic surface across its entire client area.
/// An owned popup with a second system backdrop leaves a rectangular tint
/// outside its GDI region. Remove the backdrop AND the extended glass frame.
fn dock_surface(hwnd: HWND) -> bool {
    suppress_outline(hwnd);
    set_dwm(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_NONE);
    unsafe { DwmExtendFrameIntoClientArea(hwnd, &MARGINS::default()) };
    set_dwm(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND)
}

/// DirectComposition supplies a premultiplied-alpha swapchain. Older HWND
/// renderers ignore alpha, so keep the solid fallback on those systems.
pub fn supports_alpha(window: isize) -> bool {
    unsafe {
        GetWindowLongPtrW(window as HWND, GWL_EXSTYLE) as u32 & WS_EX_NOREDIRECTIONBITMAP != 0
    }
}

/// GPUI 0.3's Windows zoom() only issues SW_MAXIMIZE. Let Windows keep
/// the normal placement, including the monitor and the last dragged size.
pub fn toggle_zoom(window: isize) {
    let hwnd = window as HWND;
    unsafe {
        let target = if IsZoomed(hwnd) != 0 {
            SW_RESTORE
        } else {
            SW_MAXIMIZE
        };
        ShowWindowAsync(hwnd, target);
    }
}

pub fn is_pinned(window: isize) -> bool {
    unsafe { GetWindowLongPtrW(window as HWND, GWL_EXSTYLE) & WS_EX_TOPMOST as isize != 0 }
}

/// An owned popup stays above the launcher and is minimized with it. Only the
/// plugin thread changes its own styles, outside any GPUI app update.
pub struct Dock {
    owner: HWND,
    window: HWND,
    style: isize,
    extended: isize,
    rounding: bool,
    clip: Cell<Option<(i32, i32, i32)>>,
}

impl Dock {
    pub fn attach(owner: isize, window: isize) -> Option<Self> {
        let (owner, window) = (owner as HWND, window as HWND);
        unsafe {
            if IsWindow(owner) == 0 || IsWindow(window) == 0 {
                return None;
            }
            let style = GetWindowLongPtrW(window, GWL_STYLE);
            let extended = GetWindowLongPtrW(window, GWL_EXSTYLE);
            SetWindowLongPtrW(window, GWLP_HWNDPARENT, owner as isize);
            if GetWindow(window, GW_OWNER) != owner {
                return None;
            }
            SetWindowLongPtrW(window, GWL_STYLE, WS_POPUP as isize);
            SetWindowLongPtrW(
                window,
                GWL_EXSTYLE,
                (extended & !(WS_EX_APPWINDOW as isize)) | WS_EX_TOOLWINDOW as isize,
            );
            Some(Self {
                owner,
                window,
                style,
                extended,
                rounding: dock_surface(window),
                clip: Cell::new(None),
            })
        }
    }

    fn clip_bottom(&self, width: i32, height: i32, scale: f32) {
        if !self.rounding {
            return;
        }
        let radius = (8. * scale).round() as i32;
        let clip = (unsafe { IsZoomed(self.owner) } == 0).then_some((width, height, radius));
        if self.clip.get() == clip {
            return; // Moving alone does not change the popup's region.
        }
        unsafe {
            let region = if clip.is_some() {
                // Put the upper arc outside the popup to keep the titlebar seam square.
                let d = radius * 2;
                let r = CreateRoundRectRgn(0, -radius, width + 1, height + 1, d, d);
                if r.is_null() {
                    return;
                }
                r
            } else {
                null_mut()
            };
            if SetWindowRgn(self.window, region, 1) != 0 {
                self.clip.set(clip); // Windows now owns the region.
            } else if !region.is_null() {
                DeleteObject(region);
            }
        }
    }

    pub fn layout(&self, scale: f32, focus: bool) {
        unsafe {
            let mut rect = RECT::default();
            let mut origin = POINT::default();
            if IsIconic(self.owner) != 0
                || GetClientRect(self.owner, &mut rect) == 0
                || ClientToScreen(self.owner, &mut origin) == 0
            {
                return;
            }
            let top = (super::BAR_HEIGHT * scale).round() as i32;
            let height = (rect.bottom - top).max(1);
            let flags = if focus {
                SWP_SHOWWINDOW | SWP_FRAMECHANGED
            } else {
                SWP_NOACTIVATE | SWP_NOZORDER
            };
            SetWindowPos(
                self.window,
                null_mut(),
                origin.x,
                origin.y + top,
                rect.right,
                height,
                flags,
            );
            self.clip_bottom(rect.right, height, scale);
            if focus {
                SetForegroundWindow(self.window);
            }
        }
    }

    pub fn hide(&self) {
        unsafe {
            ShowWindow(self.window, SW_HIDE);
        }
    }

    pub fn detach(self, scale: f32) {
        self.detach_sized(scale, None);
    }

    /// Optional logical size includes the independent title bar. Apply it
    /// before showing the popup so there is no intermediate visible resize.
    pub fn detach_sized(self, scale: f32, size: Option<(f32, f32)>) {
        unsafe {
            let mut rect = RECT::default();
            // The launcher and the independent GPUI window have identical
            // non-client borders. Reuse the host's outer rect to keep the
            // drawing area in place after the thick frame returns.
            let maximized = IsZoomed(self.owner) != 0;
            GetWindowRect(self.owner, &mut rect);
            if maximized {
                let mut placement = WINDOWPLACEMENT {
                    length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
                    ..Default::default()
                };
                if GetWindowPlacement(self.owner, &mut placement) != 0 {
                    rect = placement.rcNormalPosition;
                }
            }
            rect.bottom = rect.bottom.max(rect.top + (220. * scale) as i32);
            if let Some(size) = size
                && let Some(fitted) =
                    super::panel::fitted_rect(self.owner as isize, size, Some(rect))
            {
                rect = fitted;
            }
            ShowWindow(self.window, SW_HIDE);
            if self.clip.get().is_some() {
                SetWindowRgn(self.window, null_mut(), 0);
            }
            SetWindowLongPtrW(self.window, GWLP_HWNDPARENT, 0);
            SetWindowLongPtrW(self.window, GWL_STYLE, self.style & !(WS_VISIBLE as isize));
            SetWindowLongPtrW(self.window, GWL_EXSTYLE, self.extended);
            round_window(self.window as isize);
            frost(self.window as isize);
            SetWindowPos(
                self.window,
                null_mut(),
                rect.left,
                rect.top,
                rect.right - rect.left,
                rect.bottom - rect.top,
                SWP_FRAMECHANGED | SWP_SHOWWINDOW,
            );
            if maximized {
                ShowWindow(self.window, SW_MAXIMIZE);
            }
            SetForegroundWindow(self.window);
        }
    }
}

pub fn pin(window: isize, pinned: bool) -> bool {
    let order = if pinned { HWND_TOPMOST } else { HWND_NOTOPMOST };
    unsafe {
        SetWindowPos(
            window as HWND,
            order,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        ) != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Graphics::Gdi::{CreateRectRgn, GetWindowRgn, PtInRegion, RGN_ERROR};
    use windows_sys::core::w;

    struct TestWindow(HWND);

    impl Drop for TestWindow {
        fn drop(&mut self) {
            unsafe {
                DestroyWindow(self.0);
            }
        }
    }

    fn window(style: WINDOW_STYLE) -> TestWindow {
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW,
                w!("STATIC"),
                w!("KeyWake window test"),
                style,
                80,
                80,
                480,
                320,
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
            )
        };
        assert!(!hwnd.is_null(), "{}", std::io::Error::last_os_error());
        TestWindow(hwnd)
    }

    fn rect(hwnd: HWND) -> [i32; 4] {
        let mut r = RECT::default();
        assert_ne!(unsafe { GetWindowRect(hwnd, &mut r) }, 0);
        [r.left, r.top, r.right, r.bottom]
    }

    fn zoom(hwnd: HWND, maximized: bool) {
        toggle_zoom(hwnd as isize);
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut msg = MSG::default();
        unsafe {
            while (IsZoomed(hwnd) != 0) != maximized {
                assert!(Instant::now() < deadline, "expected maximized={maximized}");
                if PeekMessageW(&mut msg, hwnd, 0, 0, PM_REMOVE) != 0 {
                    DispatchMessageW(&msg);
                } else {
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
        }
    }

    fn clipped_corners(hwnd: HWND) -> Option<[bool; 4]> {
        let [left, top, right, bottom] = rect(hwnd);
        let (x, y) = (right - left - 1, bottom - top - 1);
        unsafe {
            let copy = CreateRectRgn(0, 0, 0, 0);
            assert!(!copy.is_null());
            let corners = (GetWindowRgn(hwnd, copy) != RGN_ERROR).then(|| {
                [(0, 0), (x, 0), (0, y), (x, y)].map(|(x, y)| PtInRegion(copy, x, y) == 0)
            });
            DeleteObject(copy);
            corners
        }
    }

    #[test]
    #[ignore = "needs a Windows 11 build 22621+ desktop"]
    fn desktop_acrylic_and_popup_corners() {
        let host = window(WS_OVERLAPPEDWINDOW | WS_VISIBLE);
        let plugin = window(WS_OVERLAPPEDWINDOW);
        round_window(host.0 as isize);
        assert!(frost(host.0 as isize));
        let mut backdrop = DWMSBT_AUTO;
        let status = unsafe {
            DwmGetWindowAttribute(
                host.0,
                DWMWA_SYSTEMBACKDROP_TYPE as u32,
                (&raw mut backdrop).cast(),
                size_of::<DWM_SYSTEMBACKDROP_TYPE>() as u32,
            )
        };
        assert_eq!(status, 0);
        assert_eq!(backdrop, DWMSBT_TRANSIENTWINDOW);

        let verify_material = |hwnd: HWND, expected: i32| {
            let mut actual = 0i32;
            unsafe {
                assert_eq!(
                    DwmGetWindowAttribute(
                        hwnd,
                        DWMWA_SYSTEMBACKDROP_TYPE as u32,
                        (&raw mut actual).cast(),
                        size_of::<i32>() as u32
                    ),
                    0
                );
            }
            assert_eq!(actual, expected);
            // DWMWA_BORDER_COLOR is a set-only attribute on this Windows build.
            // The separate composed-frame test verifies the resulting pixels.
            assert!(suppress_outline(hwnd));
        };
        assert!(frost(plugin.0 as isize));
        let dock = Dock::attach(host.0 as isize, plugin.0 as isize).unwrap();
        verify_material(host.0, DWMSBT_TRANSIENTWINDOW);
        verify_material(plugin.0, DWMSBT_NONE);
        dock.layout(1., true);
        let bottom_only = Some([false, false, true, true]);
        assert_eq!(clipped_corners(plugin.0), bottom_only);
        zoom(host.0, true);
        dock.layout(1., false);
        assert_eq!(clipped_corners(plugin.0), None);
        zoom(host.0, false);
        dock.layout(1., false);
        assert_eq!(clipped_corners(plugin.0), bottom_only);
        dock.detach(1.);
        assert_eq!(clipped_corners(plugin.0), None);
        verify_material(plugin.0, DWMSBT_TRANSIENTWINDOW);
    }

    #[test]
    #[ignore = "needs a Windows desktop"]
    fn dock_detach_zoom_and_pin() {
        let host = window(WS_POPUP | WS_VISIBLE);
        let plugin = window(WS_OVERLAPPEDWINDOW);
        let hwnd = plugin.0;
        let dock = Dock::attach(host.0 as isize, hwnd as isize).unwrap();
        assert_eq!(unsafe { GetWindow(hwnd, GW_OWNER) }, host.0);
        dock.layout(1.0, true);
        assert_ne!(unsafe { IsWindowVisible(hwnd) }, 0);
        assert_ne!(unsafe { MoveWindow(host.0, 128, 128, 512, 384, 0) }, 0);
        dock.layout(1.5, false);
        let normal = rect(host.0);
        let mut docked = normal;
        docked[1] += (crate::BAR_HEIGHT * 1.5).round() as i32;
        assert_eq!(rect(hwnd), docked);
        dock.hide();
        assert_eq!(unsafe { IsWindowVisible(hwnd) }, 0);
        dock.detach(1.5);
        assert!(unsafe { GetWindow(hwnd, GW_OWNER) }.is_null());
        assert_ne!(unsafe { IsWindowVisible(hwnd) }, 0);
        assert_eq!(rect(hwnd), normal);
        for _ in 0..2 {
            zoom(hwnd, true);
            assert_ne!(rect(hwnd), normal);
            zoom(hwnd, false);
            assert_eq!(rect(hwnd), normal);
        }
        for pinned in [true, false] {
            assert!(pin(hwnd as isize, pinned));
            assert_eq!(is_pinned(hwnd as isize), pinned);
        }
    }
}
