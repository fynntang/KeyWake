//! The registration stays active for the lifetime of the returned guard.
pub const SHORTCUT: &str = "Ctrl+Alt+K";
pub const FALLBACK: &str = "Ctrl+Alt+Shift+K";

#[derive(Debug)]
pub struct Binding {
    mask: u32,
    key: u32,
    pub label: String,
}
pub fn parse(text: &str) -> Option<Binding> {
    let mut parts = text
        .split('+')
        .map(|s| s.trim().to_ascii_uppercase())
        .collect::<Vec<_>>();
    let letter = parts.pop()?;
    let key = match letter.as_bytes() {
        [b'A'..=b'Z'] => letter.as_bytes()[0] as u32,
        _ => {
            0x6f + letter
                .strip_prefix('F')?
                .parse::<u32>()
                .ok()
                .filter(|n| (1..=12).contains(n))?
        }
    };
    let mut mask = 0u32;
    for token in &parts {
        let bit = match token.as_str() {
            "CTRL" => 2,
            "ALT" => 1,
            "SHIFT" => 4,
            _ => return None,
        };
        if mask & bit != 0 {
            return None;
        }
        mask |= bit;
    }
    if mask.count_ones() < 2 {
        return None;
    }
    let mut label = String::new();
    for (bit, name) in [(2, "Ctrl+"), (1, "Alt+"), (4, "Shift+")] {
        if mask & bit != 0 {
            label.push_str(name);
        }
    }
    label.push_str(&letter);
    Some(Binding { mask, key, label })
}

#[cfg(test)]
mod tests {
    #[test]
    fn validates_and_canonicalizes() {
        assert_eq!(
            super::parse(" shift + CTRL + m ").unwrap().label,
            "Ctrl+Shift+M"
        );
        assert_eq!(super::parse("ctrl+alt+F12").unwrap().key, 0x7b);
        for bad in [
            "Ctrl+D",
            "Alt+Alt+K",
            "Ctrl+Alt+F13",
            "Ctrl+Alt+",
            "Shift+Ctrl+你好",
        ] {
            assert!(super::parse(bad).is_none());
        }
    }
}

#[cfg(windows)]
pub use windows::{Hotkey, register};

#[cfg(windows)]
mod windows {
    use std::{io, ptr::null_mut, sync::mpsc, thread};
    use windows_sys::Win32::{
        System::Threading::GetCurrentThreadId,
        UI::{
            Input::KeyboardAndMouse::{MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey},
            WindowsAndMessaging::{
                GetMessageW, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, WM_HOTKEY, WM_QUIT,
            },
        },
    };

    const ID: i32 = 1;

    pub struct Hotkey {
        thread_id: u32,
        label: String,
        worker: Option<thread::JoinHandle<()>>,
    }

    impl Hotkey {
        pub fn shortcut(&self) -> &str {
            &self.label
        }

        /// Exercise only the listener owned by this test, without injecting
        /// keystrokes into other applications or changing keyboard state.
        #[cfg(feature = "window-tests")]
        pub fn test_notification(&self) {
            assert_ne!(
                unsafe { PostThreadMessageW(self.thread_id, WM_HOTKEY, ID as usize, 0) },
                0
            );
        }
    }

    pub fn register(binding: super::Binding) -> io::Result<(Hotkey, async_channel::Receiver<()>)> {
        let (ready, registration) = mpsc::sync_channel(0);
        let (wake, events) = async_channel::bounded(1);

        // A null HWND binds the hotkey to the registering thread's message queue.
        // Create the queue before reporting success so even an immediate Drop works.
        let worker = thread::Builder::new()
            .name("hotkey".into())
            .spawn(move || {
                let mut message = MSG::default();
                let modifiers = binding.mask | MOD_NOREPEAT;
                unsafe {
                    PeekMessageW(&mut message, null_mut(), 0, 0, PM_NOREMOVE);
                    if RegisterHotKey(null_mut(), ID, modifiers, binding.key) == 0 {
                        let _ = ready.send(Err(io::Error::last_os_error()));
                        return;
                    }
                    if ready.send(Ok(GetCurrentThreadId())).is_ok() {
                        while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
                            if message.message == WM_HOTKEY && message.wParam == ID as usize {
                                // One outstanding wake is enough. Never block shutdown on the UI.
                                let _ = wake.try_send(());
                            }
                        }
                    }
                    UnregisterHotKey(null_mut(), ID);
                }
            })?;
        let thread_id = registration.recv().map_err(io::Error::other)??;
        Ok((
            Hotkey {
                thread_id,
                label: binding.label,
                worker: Some(worker),
            },
            events,
        ))
    }

    impl Drop for Hotkey {
        fn drop(&mut self) {
            if let Some(worker) = self.worker.take()
                && (worker.is_finished()
                    || unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0) } != 0)
            {
                // Returning only after UnregisterHotKey allows immediate re-registration.
                let _ = worker.join();
            }
        }
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
pub use desktop::{Hotkey, register};

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod desktop {
    use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState, hotkey::HotKey};
    use std::io;

    pub struct Hotkey(GlobalHotKeyManager, HotKey, String);

    impl Hotkey {
        pub fn shortcut(&self) -> &str {
            &self.2
        }
    }

    impl Drop for Hotkey {
        fn drop(&mut self) {
            let _ = self.0.unregister(self.1);
        }
    }

    pub fn register(binding: super::Binding) -> io::Result<(Hotkey, async_channel::Receiver<()>)> {
        #[cfg(target_os = "linux")]
        if std::env::var_os("DISPLAY").is_none() || std::env::var_os("WAYLAND_DISPLAY").is_some() {
            return Err(io::ErrorKind::Unsupported.into());
        }
        let manager = GlobalHotKeyManager::new().map_err(|e| io::Error::other(e.to_string()))?;
        let key = binding
            .label
            .parse::<HotKey>()
            .map_err(|e| io::Error::other(e.to_string()))?;
        manager
            .register(key)
            .map_err(|e| io::Error::other(e.to_string()))?;
        let (wake, events) = async_channel::bounded(1);
        std::thread::spawn(move || {
            while !wake.is_closed() {
                if let Ok(event) = GlobalHotKeyEvent::receiver()
                    .recv_timeout(std::time::Duration::from_millis(500))
                    && event.id == key.id()
                    && event.state == HotKeyState::Pressed
                {
                    let _ = wake.try_send(());
                }
            }
        });
        Ok((Hotkey(manager, key, binding.label), events))
    }
}
