//! A non-activating, click-through hint above the host and its plugin popup.
use std::ptr::{null, null_mut};
use windows_sys::{
    Win32::{
        Foundation::{
            ERROR_CLASS_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, POINT, RECT, SIZE,
            WPARAM,
        },
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
    },
    core::w,
};

fn px(logical: i32, dpi: u32) -> i32 {
    (logical * dpi as i32 + 48) / 96
}

// Owner and monitor are in screen coordinates. The button is client-relative.
fn place(owner: RECT, target: RECT, work: RECT, text_width: i32, dpi: u32) -> Option<RECT> {
    let gap = px(4, dpi);
    let height = px(29, dpi);
    let min_x = owner.left.max(work.left) + gap;
    let max_x = owner.right.min(work.right) - gap;
    let width = (text_width + px(20, dpi)).min(max_x - min_x);
    if width <= px(20, dpi) {
        return None;
    }
    let center = owner.left + (target.left + target.right) / 2;
    let left = (center - width / 2).clamp(min_x, max_x - width);
    let below = owner.top + px(crate::BAR_HEIGHT as i32, dpi).max(target.bottom) + gap;
    let above = owner.top - height - gap;
    let top = if below.max(work.top) + height <= work.bottom {
        below.max(work.top)
    } else if above >= work.top && above + height <= work.bottom {
        above
    } else {
        return None;
    };
    Some(RECT {
        left,
        top,
        right: left + width,
        bottom: top + height,
    })
}

struct Hint {
    font: HFONT,
    text: Vec<u16>,
    dark: bool,
    dpi: u32,
}

impl Drop for Hint {
    fn drop(&mut self) {
        unsafe {
            DeleteObject(self.font);
        }
    }
}

impl Hint {
    fn paint(&self, hwnd: HWND, dc: HDC) {
        // GDI COLORREF is 0x00BBGGRR.
        let (fill, border, ink) = if self.dark {
            (0x3a3027, 0x645648, 0xfcf9f4)
        } else {
            (0xffffff, 0xd9d1c7, 0x423122)
        };
        unsafe {
            let mut rect = RECT::default();
            GetClientRect(hwnd, &mut rect);
            let brush = GetStockObject(DC_BRUSH);
            SetDCBrushColor(dc, fill);
            FillRect(dc, &rect, brush);
            let region = CreateRectRgn(0, 0, 0, 0);
            if !region.is_null() {
                if GetWindowRgn(hwnd, region) != RGN_ERROR {
                    SetDCBrushColor(dc, border);
                    FrameRgn(dc, region, brush, 1, 1);
                }
                DeleteObject(region);
            }
            let old = SelectObject(dc, self.font);
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(dc, ink);
            rect.left += px(6, self.dpi);
            rect.right -= px(6, self.dpi);
            DrawTextW(
                dc,
                self.text.as_ptr(),
                -1,
                &mut rect,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
            );
            SelectObject(dc, old);
        }
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_NCHITTEST => return HTTRANSPARENT as isize,
            WM_MOUSEACTIVATE => return MA_NOACTIVATE as isize,
            WM_ERASEBKGND => return 1,
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut ps);
                if !dc.is_null()
                    && let Some(hint) =
                        (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Hint).as_ref()
                {
                    hint.paint(hwnd, dc);
                }
                EndPaint(hwnd, &ps);
                return 0;
            }
            WM_NCDESTROY => {
                let ptr = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) as *mut Hint;
                if !ptr.is_null() {
                    drop(Box::from_raw(ptr));
                }
            }
            _ => {}
        }
        DefWindowProcW(hwnd, msg, wp, lp)
    }
}

pub(super) fn show(owner: HWND, target: RECT, text: &str, dark: bool) -> Option<HWND> {
    unsafe {
        let dpi = GetDpiForWindow(owner);
        let mut origin = POINT::default();
        let mut client = RECT::default();
        if dpi == 0
            || text.trim().is_empty()
            || GetClientRect(owner, &mut client) == 0
            || ClientToScreen(owner, &mut origin) == 0
        {
            return None;
        }
        client.left = origin.x;
        client.top = origin.y;
        client.right += origin.x;
        client.bottom += origin.y;
        let center = POINT {
            x: origin.x + (target.left + target.right) / 2,
            y: origin.y + (target.top + target.bottom) / 2,
        };
        let mut monitor = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(
            MonitorFromPoint(center, MONITOR_DEFAULTTONEAREST),
            &mut monitor,
        ) == 0
        {
            return None;
        }
        let class = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: GetModuleHandleW(null()),
            lpszClassName: w!("KeyWake.ControlHint"),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
            return None;
        }
        let font = CreateFontW(
            -px(13, dpi),
            0,
            0,
            0,
            FW_NORMAL as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            OUT_DEFAULT_PRECIS as u32,
            CLIP_DEFAULT_PRECIS as u32,
            CLEARTYPE_QUALITY as u32,
            DEFAULT_PITCH as u32,
            w!("Microsoft YaHei UI"),
        );
        if font.is_null() {
            return None;
        }
        let hint = Box::new(Hint {
            font,
            text: text.encode_utf16().chain([0]).collect(),
            dark,
            dpi,
        });
        let dc = GetDC(owner);
        if dc.is_null() {
            return None;
        }
        let old = SelectObject(dc, font);
        let mut size = SIZE::default();
        let measured = GetTextExtentPoint32W(
            dc,
            hint.text.as_ptr(),
            hint.text.len() as i32 - 1,
            &mut size,
        );
        SelectObject(dc, old);
        ReleaseDC(owner, dc);
        if measured == 0 {
            return None;
        }
        let rect = place(client, target, monitor.rcWork, size.cx, dpi)?;
        let (width, height) = (rect.right - rect.left, rect.bottom - rect.top);
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
            class.lpszClassName,
            hint.text.as_ptr(),
            WS_POPUP,
            rect.left,
            rect.top,
            width,
            height,
            owner,
            null_mut(),
            class.hInstance,
            null(),
        );
        if hwnd.is_null() {
            return None;
        }
        // The window now owns the font and text until WM_NCDESTROY, even if showing fails.
        let ptr = Box::into_raw(hint);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr as isize);
        if GetWindowLongPtrW(hwnd, GWLP_USERDATA) != ptr as isize {
            drop(Box::from_raw(ptr));
            DestroyWindow(hwnd);
            return None;
        }
        let diameter = px(12, dpi);
        let region = CreateRoundRectRgn(0, 0, width + 1, height + 1, diameter, diameter);
        if !region.is_null() && SetWindowRgn(hwnd, region, 0) == 0 {
            DeleteObject(region);
        }
        if SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA) == 0
            || SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                rect.left,
                rect.top,
                width,
                height,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            ) == 0
        {
            DestroyWindow(hwnd);
            return None;
        }
        UpdateWindow(hwnd);
        Some(hwnd)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT {
            left,
            top,
            right,
            bottom,
        }
    }

    #[test]
    fn centers_below_title_bar_at_high_dpi() {
        let r = place(
            rect(100, 100, 1060, 730),
            rect(222, 18, 270, 66),
            rect(0, 0, 1920, 1040),
            90,
            144,
        )
        .unwrap();
        assert_eq!([r.left, r.top, r.right, r.bottom], [286, 190, 406, 234]);
    }

    #[test]
    fn clamps_to_owner_and_work_area_on_a_left_monitor() {
        let work = rect(-1920, 0, 0, 1040);
        let owner = rect(-320, 100, 320, 520);
        let r = place(owner, rect(272, 12, 304, 44), work, 100, 96).unwrap();
        assert_eq!(r.right, -4);
        let r = place(owner, rect(0, 12, 32, 44), work, 700, 96).unwrap();
        assert_eq!([r.left, r.right], [-316, -4]);
    }

    #[test]
    fn flips_above_a_title_bar_near_the_taskbar() {
        let button = rect(84, 12, 116, 44);
        let work = rect(0, 0, 1920, 1040);
        let r = place(rect(0, 970, 640, 1390), button, work, 90, 96).unwrap();
        assert_eq!([r.top, r.bottom], [937, 966]);
        assert!(place(rect(0, 0, 640, 420), button, rect(0, 0, 640, 80), 90, 96).is_none());
    }
}
