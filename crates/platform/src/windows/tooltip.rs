//! One delayed hint per GPUI thread. Only an active hover owns a timer.
//! The popup is separate from both the header and the hosted plugin surface.
mod popup;

use std::{
    cell::RefCell,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    UI::{
        Controls::WM_MOUSELEAVE,
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

const TIMER: usize = 0x4b57_4854;
const DELAY: Duration = Duration::from_millis(420);

struct Hint {
    owner: HWND,
    bounds: [i32; 4],
    text: String,
    dark: bool,
    foreground: HWND,
    phase: Phase,
}

#[derive(Clone, Copy)]
enum Phase {
    Waiting(Instant),
    Visible(HWND),
    // A click must not open the same hint again on the next repaint.
    Dismissed,
}

thread_local! {
    static HINT: RefCell<Option<Hint>> = const {RefCell::new(None)};
}

pub(super) fn install(hwnd: HWND) {
    unsafe {
        SetWindowSubclass(hwnd, Some(watch), TIMER, 0);
    }
}

/// The GPUI button supplies its real layout in physical client coordinates.
pub fn arm(id: isize, bounds: [i32; 4], text: &str, dark: bool) {
    let owner = id as HWND;
    if owner.is_null() {
        return;
    }
    let same = HINT.with_borrow(|current| {
        current.as_ref().is_some_and(|hint| {
            hint.owner == owner
                && hint.bounds == bounds
                && (matches!(hint.phase, Phase::Dismissed)
                    || (hint.text == text && hint.dark == dark))
        })
    });
    if same {
        return;
    }
    if let Some(previous) = HINT.take() {
        close(previous);
    }
    let start = Instant::now();
    if unsafe { SetTimer(owner, TIMER, DELAY.as_millis() as u32, None) } != 0 {
        HINT.set(Some(Hint {
            owner,
            bounds,
            text: text.to_owned(),
            dark,
            foreground: unsafe { GetForegroundWindow() },
            phase: Phase::Waiting(start),
        }));
    }
}

fn close(hint: Hint) {
    unsafe {
        KillTimer(hint.owner, TIMER);
        if let Phase::Visible(popup) = hint.phase
            && GetWindow(popup, GW_OWNER) == hint.owner
        {
            DestroyWindow(popup);
        }
    }
}

fn take(owner: HWND) -> Option<Hint> {
    HINT.with_borrow_mut(|state| state.take_if(|h| h.owner == owner))
}

fn leave(owner: HWND) {
    if let Some(hint) = take(owner) {
        close(hint);
    }
}

pub fn dismiss(id: isize) {
    if let Some(hint) = take(id as HWND) {
        block_until_leave(hint);
    }
}

fn block_until_leave(hint: Hint) {
    let blocked = Hint {
        text: String::new(),
        phase: Phase::Dismissed,
        ..hint
    };
    close(hint);
    HINT.set(Some(blocked));
}

fn tick(owner: HWND) {
    let Some(mut hint) = take(owner) else {
        return;
    };
    unsafe {
        if IsWindowVisible(owner) == 0 || IsIconic(owner) != 0 {
            close(hint);
            return;
        }
        // Focus can belong to the hosted editor in another process, so an
        // app switch during the dwell need not deactivate our header.
        if hint.foreground != GetForegroundWindow() {
            block_until_leave(hint);
            return;
        }
        match hint.phase {
            Phase::Waiting(start) if start.elapsed() >= DELAY => {
                let [left, top, right, bottom] = hint.bounds;
                let rect = RECT {
                    left,
                    top,
                    right,
                    bottom,
                };
                let Some(popup) = popup::show(owner, rect, &hint.text, hint.dark) else {
                    close(hint);
                    return;
                };
                hint.phase = Phase::Visible(popup);
                if SetTimer(owner, TIMER, 120, None) == 0 {
                    close(hint);
                    return;
                }
            }
            Phase::Waiting(start) => {
                // A stale timer message can arrive after moving to another
                // button. Wait only for the remaining part of the new dwell.
                let remaining = DELAY.saturating_sub(start.elapsed()).as_millis() as u32;
                SetTimer(owner, TIMER, remaining.max(1), None);
            }
            _ => {}
        }
    }
    HINT.set(Some(hint));
}

unsafe extern "system" fn watch(
    hwnd: HWND,
    msg: u32,
    wp: usize,
    lp: isize,
    id: usize,
    _: usize,
) -> isize {
    match msg {
        WM_TIMER if wp == TIMER => {
            tick(hwnd);
            return 0;
        }
        WM_MOUSEMOVE => {
            let x = lp as i16 as i32;
            let y = (lp >> 16) as i16 as i32;
            let outside = HINT.with_borrow(|s| {
                s.as_ref().is_some_and(|h| {
                    let [left, top, right, bottom] = h.bounds;
                    h.owner == hwnd && (x < left || x >= right || y < top || y >= bottom)
                })
            });
            if outside {
                leave(hwnd);
            }
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN | WM_POINTERDOWN
        | WM_KEYDOWN | WM_SYSKEYDOWN | WM_MOUSEWHEEL => dismiss(hwnd as isize),
        WM_MOUSELEAVE | WM_NCMOUSEMOVE | WM_CANCELMODE | WM_SHOWWINDOW | WM_MOVE | WM_SIZE
        | WM_DPICHANGED | WM_DESTROY => leave(hwnd),
        WM_KILLFOCUS => dismiss(hwnd as isize),
        WM_ACTIVATEAPP | WM_ACTIVATE if wp as u16 == 0 => dismiss(hwnd as isize),
        WM_NCDESTROY => {
            leave(hwnd);
            unsafe {
                RemoveWindowSubclass(hwnd, Some(watch), id);
            }
        }
        _ => {}
    }
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}

#[cfg(feature = "window-tests")]
pub(super) fn visible_popup(id: isize) -> Option<HWND> {
    HINT.with_borrow(|s| match s.as_ref()? {
        Hint {
            owner,
            phase: Phase::Visible(hwnd),
            ..
        } if *owner == id as HWND => Some(*hwnd),
        _ => None,
    })
}
