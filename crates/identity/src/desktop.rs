use super::Error;
use std::{cell::Cell, collections::HashMap, rc::Rc};
use windows::{
    Security::Credentials::UI::{
        UserConsentVerificationResult as Verification, UserConsentVerifier,
        UserConsentVerifierAvailability,
    },
    Win32::{
        Foundation::HWND as Owner,
        System::WinRT::{
            IUserConsentVerifierInterop, RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize,
        },
    },
    core::{HSTRING, factory},
};
use windows_future::IAsyncOperation;
use windows_sys::Win32::{
    Foundation::HWND,
    System::{
        RemoteDesktop::{
            NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification,
            WTSUnRegisterSessionNotification,
        },
        Threading::{GetCurrentProcessId, GetCurrentThreadId},
    },
    UI::{
        Shell::{DefSubclassProc, GetWindowSubclass, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

/// Call on a worker while the owning UI thread pumps messages. No application
/// control receives the PIN or biometric input. Only Verified grants access.
pub fn verify(hwnd: isize, message: &str) -> Result<(), Error> {
    if hwnd == 0 || message.is_empty() {
        return Err(Error::Unavailable);
    }
    let message = message.to_owned();
    // A fresh MTA avoids changing the apartment of a GPUI executor thread.
    std::thread::Builder::new()
        .spawn(move || request(hwnd as HWND, &message))
        .map_err(|_| Error::Unavailable)?
        .join()
        .map_err(|_| Error::Failed)?
}

fn request(hwnd: HWND, message: &str) -> Result<(), Error> {
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { RoUninitialize() };
        }
    }
    unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.map_err(|_| Error::Unavailable)?;
    let _apartment = Apartment;
    let availability = UserConsentVerifier::CheckAvailabilityAsync()
        .and_then(|op| op.join())
        .map_err(|_| Error::Unavailable)?;
    if availability != UserConsentVerifierAvailability::Available {
        return Err(Error::Unavailable);
    }
    let verifier = factory::<UserConsentVerifier, IUserConsentVerifierInterop>()
        .map_err(|_| Error::Unavailable)?;
    let mut pid = 0;
    unsafe {
        if GetWindowThreadProcessId(hwnd, &mut pid) == 0
            || pid != GetCurrentProcessId()
            || IsWindowVisible(hwnd) == 0
            || IsIconic(hwnd) != 0
        {
            return Err(Error::Unavailable);
        }
    }
    let operation: IAsyncOperation<Verification> =
        unsafe { verifier.RequestVerificationForWindowAsync(Owner(hwnd), &HSTRING::from(message)) }
            .map_err(|_| Error::Unavailable)?;
    classify(operation.join().map_err(|_| Error::Failed)?)
}

fn classify(value: Verification) -> Result<(), Error> {
    match value {
        Verification::Verified => Ok(()),
        Verification::Canceled => Err(Error::Canceled),
        Verification::DeviceNotPresent
        | Verification::NotConfiguredForUser
        | Verification::DisabledByPolicy => Err(Error::Unavailable),
        _ => Err(Error::Failed),
    }
}

#[derive(Default)]
struct State {
    locked: Cell<bool>,
    pending: Cell<bool>,
    destroyed: Cell<bool>,
}

impl State {
    fn change(&self, event: u32) {
        match event {
            WTS_SESSION_LOCK
            | WTS_SESSION_LOGOFF
            | WTS_CONSOLE_DISCONNECT
            | WTS_REMOTE_DISCONNECT => {
                self.locked.set(true);
                self.pending.set(true);
            }
            WTS_SESSION_UNLOCK | WTS_CONSOLE_CONNECT | WTS_REMOTE_CONNECT => {
                self.locked.set(false);
                self.pending.set(true);
            }
            _ => {}
        }
    }

    fn take(&self) -> bool {
        self.destroyed.get() || self.locked.get() || self.pending.replace(false)
    }
}

// The callback uses a UI-thread registry, never a borrowed plugin pointer.
thread_local! {
    static WATCHES: std::cell::RefCell<HashMap<HWND, Rc<State>>> = std::cell::RefCell::default();
}

const ID: usize = 0x4b574c4b;

unsafe extern "system" fn watch(
    hwnd: HWND,
    msg: u32,
    w: usize,
    l: isize,
    _: usize,
    _: usize,
) -> isize {
    if msg == WM_WTSSESSION_CHANGE {
        let _ = WATCHES.try_with(|all| {
            if let Some(state) = all.borrow().get(&hwnd) {
                state.change(w as u32);
            }
        });
    } else if msg == WM_NCDESTROY {
        unregister(hwnd);
    }
    unsafe { DefSubclassProc(hwnd, msg, w, l) }
}

fn unregister(hwnd: HWND) {
    let _ = WATCHES.try_with(|all| {
        if let Some(state) = all.borrow_mut().remove(&hwnd) {
            state.destroyed.set(true);
        }
    });
    unsafe {
        RemoveWindowSubclass(hwnd, Some(watch), ID);
        WTSUnRegisterSessionNotification(hwnd);
    }
}

/// Create and keep on the owning window thread. A failed registration must
/// leave the viewer locked. Focus changes (including Hello UI) are not locks.
pub struct LockMonitor {
    hwnd: HWND,
    state: Rc<State>,
}

impl LockMonitor {
    pub fn new(hwnd: isize) -> Option<Self> {
        let hwnd = hwnd as HWND;
        if hwnd.is_null() || WATCHES.with(|all| all.borrow().contains_key(&hwnd)) {
            return None;
        }
        unsafe {
            if GetWindowThreadProcessId(hwnd, std::ptr::null_mut()) != GetCurrentThreadId()
                || SetWindowSubclass(hwnd, Some(watch), ID, 0) == 0
            {
                return None;
            }
            if WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION) == 0 {
                RemoveWindowSubclass(hwnd, Some(watch), ID);
                return None;
            }
        }
        let state = Rc::new(State::default());
        WATCHES.with(|all| all.borrow_mut().insert(hwnd, state.clone()));
        Some(Self { hwnd, state })
    }

    /// Also returns true if a lock and unlock both happened between polls.
    pub fn take_locked(&self) -> bool {
        self.state.take() || unsafe { GetWindowSubclass(self.hwnd, Some(watch), ID, &mut 0) == 0 }
    }
}

impl Drop for LockMonitor {
    fn drop(&mut self) {
        if !self.state.destroyed.get() {
            unregister(self.hwnd);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_verified_succeeds() {
        assert_eq!(classify(Verification::Verified), Ok(()));
        assert_eq!(classify(Verification::Canceled), Err(Error::Canceled));
        for denied in [
            Verification::NotConfiguredForUser,
            Verification::DeviceNotPresent,
            Verification::DisabledByPolicy,
            Verification::DeviceBusy,
            Verification::RetriesExhausted,
            Verification(200),
        ] {
            assert!(classify(denied).is_err());
        }
    }

    #[test]
    fn session_lock_survives_an_unlock_between_polls() {
        let state = State::default();
        assert!(!state.take());
        state.change(WTS_SESSION_LOCK);
        state.change(WTS_SESSION_UNLOCK);
        assert!(state.take());
        assert!(!state.take());
        state.change(WTS_REMOTE_DISCONNECT);
        assert!(state.take());
        assert!(state.take());
        state.change(WTS_REMOTE_CONNECT);
        assert!(state.take());
        assert!(!state.take());
        state.destroyed.set(true);
        assert!(state.take());
    }
}
