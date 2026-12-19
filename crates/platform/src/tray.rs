//! Notification area integration. The hidden message window belongs to the
//! GPUI thread so its lifetime and native menu stay on that thread.
#[derive(Clone, Copy, Debug)]
pub enum Action {
    Open,
    Settings,
    Exit,
    Lost,
}

#[cfg(all(windows, feature = "window-tests"))]
pub use win::inspect_tray_icon;
#[cfg(windows)]
pub use win::{Tray, hide, install, show};

#[cfg(not(windows))]
pub struct Tray;
#[cfg(not(windows))]
impl Tray {
    pub fn relabel(&mut self, _: [&str; 4]) {}
}
#[cfg(not(windows))]
pub fn install(_: [&str; 4], _: u16) -> Option<(Tray, async_channel::Receiver<Action>)> {
    None
}

#[cfg(windows)]
mod win {
    use super::Action;
    use std::ptr::{null, null_mut};
    use windows_sys::{
        Win32::{
            Foundation::*,
            System::LibraryLoader::GetModuleHandleW,
            UI::{Shell::*, WindowsAndMessaging::*},
        },
        core::w,
    };

    const CALLBACK: u32 = WM_APP + 72;
    struct Data {
        events: async_channel::Sender<Action>,
        menu: HMENU,
        icon: NOTIFYICONDATAW,
        _handle: crate::icon::Owned,
        taskbar_created: u32,
    }
    pub struct Tray(Box<Data>);

    fn tooltip(label: &str) -> [u16; 128] {
        let mut tip = [0; 128];
        let mut used = 0;
        for ch in label.chars() {
            if used + ch.len_utf16() >= tip.len() {
                break;
            }
            used += ch.encode_utf16(&mut tip[used..]).len();
        }
        tip
    }

    impl Tray {
        /// Labels have the same order as install: tooltip, open, settings, quit.
        pub fn relabel(&mut self, labels: [&str; 4]) {
            for (id, label) in labels.iter().enumerate().skip(1) {
                let mut wide: Vec<_> = label.encode_utf16().chain([0]).collect();
                let info = MENUITEMINFOW {
                    cbSize: size_of::<MENUITEMINFOW>() as u32,
                    fMask: MIIM_STRING,
                    dwTypeData: wide.as_mut_ptr(),
                    ..Default::default()
                };
                unsafe {
                    SetMenuItemInfoW(self.0.menu, id as u32, 0, &info);
                }
            }
            // Keep the latest tooltip for TaskbarCreated, but update only the
            // text in Explorer so the icon and its callback stay registered.
            self.0.icon.szTip = tooltip(labels[0]);
            let update = NOTIFYICONDATAW {
                uFlags: NIF_TIP,
                ..self.0.icon
            };
            unsafe {
                Shell_NotifyIconW(NIM_MODIFY, &update);
            }
        }
    }

    pub fn hide(id: isize) {
        unsafe {
            ShowWindowAsync(id as HWND, SW_HIDE);
        }
    }
    pub fn show(id: isize) {
        unsafe {
            ShowWindowAsync(id as HWND, SW_SHOW);
        }
    }

    impl Drop for Tray {
        fn drop(&mut self) {
            unsafe {
                let hwnd = self.0.icon.hWnd;
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                Shell_NotifyIconW(NIM_DELETE, &self.0.icon);
                DestroyMenu(self.0.menu);
                DestroyWindow(hwnd);
            }
        }
    }

    unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        unsafe {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Data;
            if let Some(data) = ptr.as_ref() {
                if msg == CALLBACK {
                    let action = match lp as u32 {
                        WM_LBUTTONUP => Some(Action::Open),
                        WM_RBUTTONUP => {
                            let mut p = POINT::default();
                            GetCursorPos(&mut p);
                            SetForegroundWindow(hwnd);
                            let item = TrackPopupMenu(
                                data.menu,
                                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                                p.x,
                                p.y,
                                0,
                                hwnd,
                                null(),
                            );
                            PostMessageW(hwnd, WM_NULL, 0, 0);
                            match item {
                                1 => Some(Action::Open),
                                2 => Some(Action::Settings),
                                3 => Some(Action::Exit),
                                _ => None,
                            }
                        }
                        _ => None,
                    };
                    if let Some(action) = action {
                        let _ = data.events.try_send(action);
                    }
                    return 0;
                }
                if msg != 0
                    && msg == data.taskbar_created
                    && Shell_NotifyIconW(NIM_ADD, &data.icon) == 0
                {
                    let _ = data.events.try_send(Action::Lost);
                }
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
    }

    fn glyph(hwnd: HWND, id: u16) -> Option<crate::icon::Owned> {
        use windows_sys::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
        let side = unsafe { GetSystemMetricsForDpi(SM_CXSMICON, GetDpiForWindow(hwnd)) };
        crate::icon::resource(id, side)
    }
    #[cfg(feature = "window-tests")]
    pub fn inspect_tray_icon(window: isize, id: u16, check: impl FnOnce(HICON)) {
        let h = glyph(window as HWND, id).expect("tray icon");
        check(h.0);
    }

    pub fn install(
        labels: [&str; 4],
        resource: u16,
    ) -> Option<(Tray, async_channel::Receiver<Action>)> {
        let (tx, rx) = async_channel::unbounded();
        unsafe {
            let class = WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: GetModuleHandleW(null()),
                lpszClassName: w!("KeyWake.TrayWindow"),
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
                return None;
            }
            let hwnd = CreateWindowExW(
                0,
                class.lpszClassName,
                null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                class.hInstance,
                null(),
            );
            if hwnd.is_null() {
                return None;
            }
            let Some(handle) = glyph(hwnd, resource) else {
                DestroyWindow(hwnd);
                return None;
            };
            let icon = NOTIFYICONDATAW {
                cbSize: size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: hwnd,
                uID: 1,
                uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
                uCallbackMessage: CALLBACK,
                hIcon: handle.0,
                szTip: tooltip(labels[0]),
                ..Default::default()
            };
            let mut tray = Tray(Box::new(Data {
                events: tx,
                menu: CreatePopupMenu(),
                icon,
                _handle: handle,
                taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
            }));
            if tray.0.menu.is_null() || tray.0.icon.hIcon.is_null() {
                return None;
            }
            for (i, label) in labels.iter().enumerate().skip(1) {
                let wide: Vec<_> = label.encode_utf16().chain([0]).collect();
                if AppendMenuW(tray.0.menu, MF_STRING, i, wide.as_ptr()) == 0 {
                    return None;
                }
            }
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, (&raw mut *tray.0) as isize);
            if Shell_NotifyIconW(NIM_ADD, &tray.0.icon) == 0 {
                return None;
            }
            Some((tray, rx))
        }
    }

    #[cfg(test)]
    mod tests {
        use super::tooltip;

        #[test]
        fn tip_is_terminated_and_never_splits_a_surrogate_pair() {
            let tip = tooltip(&format!("{}🌏", "a".repeat(126)));
            assert_eq!(&tip[126..], &[0, 0]);
            assert_eq!(tooltip("轻唤")[2], 0);
            assert_eq!(tooltip(&"a".repeat(128))[127], 0);
        }
    }
}
