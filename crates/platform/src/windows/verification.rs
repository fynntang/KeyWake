//! Native checks for GPUI window tests. All rectangles are in
//! screen pixels and use Win32's [left, top, right, bottom] convention.
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, POINT, RECT},
    Graphics::Gdi::ClientToScreen,
    System::Threading::GetCurrentProcessId,
    UI::WindowsAndMessaging::*,
};

fn test_owner(hwnd: HWND) -> bool {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid) != 0 && pid == GetCurrentProcessId() }
}

/// Dispatch a client move directly to this test's own GPUI window. No global
/// input injection and no change to the physical cursor's position.
pub fn test_hover(id: isize, x: i32, y: i32) {
    let hwnd = id as HWND;
    assert!(test_owner(hwnd));
    let coordinates = (x as u16 as isize) | ((y as u16 as isize) << 16);
    unsafe {
        SendMessageW(hwnd, WM_MOUSEMOVE, 0, coordinates);
    }
}

/// The real pointer stays put. This test owns both ends of the hover and
/// explicitly delivers leave instead of tracking the user's physical cursor.
pub fn test_pointer(id: isize, position: Option<(i32, i32)>) {
    use windows_sys::Win32::UI::{Controls::WM_MOUSELEAVE, Input::KeyboardAndMouse::*};
    let hwnd = id as HWND;
    assert!(test_owner(hwnd));
    unsafe {
        if let Some((x, y)) = position {
            test_hover(id, x, y);
            TrackMouseEvent(&mut TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_CANCEL | TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            });
            PeekMessageW(
                &mut MSG::default(),
                hwnd,
                WM_MOUSELEAVE,
                WM_MOUSELEAVE,
                PM_REMOVE,
            );
        } else {
            SendMessageW(hwnd, WM_MOUSELEAVE, 0, 0);
        }
    }
}

/// The SDK smoke test maximizes a window underneath a real stationary
/// cursor. Windows recomputes its non-client hover after Z-order changes.
/// While simulating a stationary pointer, keep those unrelated moves out
/// of this test HWND only. Explicit test moves and leaves still run normally.
pub fn test_dwell(id: isize, position: Option<(i32, i32)>) {
    use windows_sys::Win32::UI::{Controls::WM_MOUSELEAVE, Shell::*};
    const DWELL: usize = 0x4b574454;
    unsafe extern "system" fn stationary(
        hwnd: HWND,
        msg: u32,
        wp: usize,
        lp: isize,
        id: usize,
        _: usize,
    ) -> isize {
        unsafe {
            match msg {
                WM_MOUSEMOVE | WM_NCMOUSEMOVE | WM_MOUSELEAVE => return 0,
                WM_NCDESTROY => {
                    RemoveWindowSubclass(hwnd, Some(stationary), id);
                }
                _ => {}
            }
            DefSubclassProc(hwnd, msg, wp, lp)
        }
    }
    let hwnd = id as HWND;
    assert!(test_owner(hwnd));
    unsafe {
        RemoveWindowSubclass(hwnd, Some(stationary), DWELL);
    }
    test_pointer(id, position);
    if position.is_some() {
        assert_ne!(
            unsafe { SetWindowSubclass(hwnd, Some(stationary), DWELL, 0) },
            0
        );
    }
}

pub fn test_hint(id: isize) -> Option<[i32; 4]> {
    assert!(test_owner(id as HWND));
    let hwnd = super::tooltip::visible_popup(id)?;
    let [left, top, _, _] = owner_client(id);
    let mut r = RECT::default();
    unsafe {
        if !test_owner(hwnd) || IsWindowVisible(hwnd) == 0 || GetWindowRect(hwnd, &mut r) == 0 {
            return None;
        }
    }
    Some([r.left - left, r.top - top, r.right - left, r.bottom - top])
}

pub fn owner_client(owner: isize) -> [i32; 4] {
    let hwnd = owner as HWND;
    assert!(test_owner(hwnd), "expected this test process's host window");
    let mut rect = RECT::default();
    let mut origin = POINT::default();
    unsafe {
        assert_ne!(GetClientRect(hwnd, &mut rect), 0);
        assert_ne!(ClientToScreen(hwnd, &mut origin), 0);
    }
    [
        origin.x,
        origin.y,
        origin.x + rect.right,
        origin.y + rect.bottom,
    ]
}

struct Search {
    owner: HWND,
    popup: HWND,
}

unsafe extern "system" fn find_popup(hwnd: HWND, param: LPARAM) -> i32 {
    // EnumWindows invokes the callback synchronously. Only inspect direct
    // popups of the verified host, never search by a global window title.
    unsafe {
        let search = &mut *(param as *mut Search);
        if GetWindow(hwnd, GW_OWNER) != search.owner
            || GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & WS_POPUP == 0
            || GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW == 0
        {
            return 1;
        }
        // Exclude auxiliary IME windows. The launcher and plugin both use GPUI.
        let mut host_class = [0; 256];
        let mut popup_class = [0; 256];
        if GetClassNameW(search.owner, host_class.as_mut_ptr(), 256) == 0
            || GetClassNameW(hwnd, popup_class.as_mut_ptr(), 256) == 0
            || host_class != popup_class
        {
            return 1;
        }
        // Background plugins may still be attached. Prefer a visible one.
        search.popup = hwnd;
        i32::from(IsWindowVisible(hwnd) == 0)
    }
}

pub fn owned_popup(owner: isize) -> Option<(String, bool, [i32; 4])> {
    let owner = owner as HWND;
    if !test_owner(owner) {
        return None;
    }
    let mut search = Search {
        owner,
        popup: std::ptr::null_mut(),
    };
    unsafe {
        EnumWindows(Some(find_popup), (&raw mut search) as LPARAM);
        let hwnd = search.popup;
        let mut r = RECT::default();
        if hwnd.is_null() || GetWindow(hwnd, GW_OWNER) != owner || GetWindowRect(hwnd, &mut r) == 0
        {
            return None;
        }
        let mut title = vec![0; GetWindowTextLengthW(hwnd) as usize + 1];
        let len = GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32);
        Some((
            String::from_utf16_lossy(&title[..len as usize]),
            IsWindowVisible(hwnd) != 0,
            [r.left, r.top, r.right, r.bottom],
        ))
    }
}

/// Only the visible GPUI popup directly owned by this test process's host.
pub fn test_owned_popup(owner: isize) -> Option<isize> {
    let owner = owner as HWND;
    if !test_owner(owner) {
        return None;
    }
    let mut search = Search {
        owner,
        popup: std::ptr::null_mut(),
    };
    unsafe {
        EnumWindows(Some(find_popup), (&raw mut search) as LPARAM);
        let hwnd = search.popup;
        (!hwnd.is_null() && GetWindow(hwnd, GW_OWNER) == owner && IsWindowVisible(hwnd) != 0)
            .then_some(hwnd as isize)
    }
}
