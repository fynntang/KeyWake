//! Filesystem invalidation only. Watchers do not enumerate filenames or track
//! launches. The host owns the refresh schedule and the Watch lifetime.
use std::{
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::{Path, PathBuf},
    ptr::null,
    thread::{self, JoinHandle},
};
use windows_sys::Win32::{
    Foundation::{HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0},
    Storage::FileSystem::*,
    System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects},
};

pub struct Watch {
    stop: OwnedHandle,
    worker: Option<JoinHandle<()>>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        // The stop handle must remain open until the active wait returns.
        unsafe {
            SetEvent(self.stop.as_raw_handle());
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

// Kernel notifications need FindCloseChangeNotification, not CloseHandle.
struct Subscription(usize);

impl Subscription {
    fn new(path: &Path) -> Option<Self> {
        let name: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
        let mask = FILE_NOTIFY_CHANGE_FILE_NAME
            | FILE_NOTIFY_CHANGE_DIR_NAME
            | FILE_NOTIFY_CHANGE_LAST_WRITE;
        let handle = unsafe { FindFirstChangeNotificationW(name.as_ptr(), 1, mask) };
        if handle.is_null() || handle == INVALID_HANDLE_VALUE {
            return None;
        }
        Some(Self(handle as usize))
    }
}
impl Drop for Subscription {
    fn drop(&mut self) {
        unsafe {
            FindCloseChangeNotification(self.0 as HANDLE);
        }
    }
}

pub fn watch() -> Option<(Watch, async_channel::Receiver<()>)> {
    start(&super::native::menu_roots())
}

fn start(roots: &[PathBuf]) -> Option<(Watch, async_channel::Receiver<()>)> {
    let mut subscriptions: Vec<_> = roots
        .iter()
        .filter_map(|root| Subscription::new(root))
        .collect();
    if subscriptions.is_empty() {
        return None;
    }
    let event = unsafe { CreateEventW(null(), 1, 0, null()) };
    if event.is_null() {
        return None;
    }
    let stop = unsafe { OwnedHandle::from_raw_handle(event) };
    let event = event as usize;
    let (tx, rx) = async_channel::bounded(1);
    let worker = thread::Builder::new()
        .name("start-menu-watch".into())
        .spawn(move || {
            // The stop event has priority when the folder is changing continuously.
            let mut handles = vec![event as HANDLE];
            handles.extend(subscriptions.iter().map(|s| s.0 as HANDLE));
            while handles.len() > 1 {
                let result = unsafe {
                    WaitForMultipleObjects(handles.len() as u32, handles.as_ptr(), 0, INFINITE)
                };
                let index = result as usize;
                if result == WAIT_OBJECT_0 || index >= handles.len() || tx.is_closed() {
                    break;
                }
                // Re-arm before signalling, so an edit during refresh isn't lost.
                if unsafe { FindNextChangeNotification(handles[index]) } == 0 {
                    subscriptions.remove(index - 1);
                    handles.remove(index);
                }
                let _ = tx.try_send(());
            }
        })
        .ok()?;
    Some((
        Watch {
            stop,
            worker: Some(worker),
        },
        rx,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        time::{Duration, Instant},
    };
    fn changed(events: &async_channel::Receiver<()>) {
        let until = Instant::now() + Duration::from_secs(4);
        while events.try_recv().is_err() {
            assert!(Instant::now() < until, "missing directory event");
            thread::sleep(Duration::from_millis(10));
        }
    }
    #[test]
    fn recursive_changes_and_shutdown() {
        let tmp = tempfile::tempdir().unwrap();
        let nested = tmp.path().join("测试");
        fs::create_dir(&nested).unwrap();
        let old = nested.join("old.fixture");
        let new = nested.join("new.fixture");
        let (watch, rx) = start(&[tmp.path().to_owned()]).unwrap();
        fs::File::create(&old).unwrap();
        changed(&rx);
        fs::rename(old, &new).unwrap();
        changed(&rx);
        fs::remove_file(new).unwrap();
        changed(&rx);
        drop(watch);
        assert!(rx.is_closed());
        tmp.close().unwrap();
    }
    #[test]
    fn empty_roots_disable_watch() {
        assert!(start(&[]).is_none());
        let tmp = tempfile::tempdir().unwrap();
        assert!(start(&[tmp.path().join("missing")]).is_none());
    }
}
