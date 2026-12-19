//! Session-scoped permissions. Only host responses change a grant.
use keywake_protocol::Event;
pub use keywake_protocol::PermissionState;
use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex, mpsc},
};

type Key = (String, String);
#[derive(Default)]
struct Entry {
    state: PermissionState,
    listeners: Vec<async_channel::Sender<()>>,
}

impl Entry {
    fn set(&mut self, state: PermissionState) {
        if self.state != state {
            self.state = state;
            // Coalesce notifications, never queue a stale grant for a slow UI.
            self.listeners.retain(|tx| {
                !matches!(tx.try_send(()), Err(async_channel::TrySendError::Closed(_)))
            });
        }
    }
}

#[derive(Default)]
struct Session {
    connected: bool,
    entries: HashMap<Key, Entry>,
}

impl Session {
    fn disconnect(&mut self) {
        self.connected = false;
        for entry in self.entries.values_mut() {
            entry.set(PermissionState::Unavailable);
            entry.listeners.clear();
        }
    }

    fn update(&mut self, key: Key, state: PermissionState) {
        if self.connected {
            self.entries.entry(key).or_default().set(state);
        }
    }

    fn lookup(
        &mut self,
        key: &Key,
        request: bool,
        listener: Option<async_channel::Sender<()>>,
        send: impl FnOnce(Event) -> bool,
    ) -> PermissionState {
        let (permission, scope) = key;
        if !self.connected || permission.is_empty() || permission.len() > 256 || scope.len() > 256 {
            return PermissionState::Unavailable;
        }
        let query = !self.entries.contains_key(key);
        let entry = self.entries.entry(key.clone()).or_default();
        if let Some(tx) = listener {
            entry.listeners.retain(|old| !old.is_closed());
            entry.listeners.push(tx);
        }
        if (request || query)
            && !send(Event::Permission {
                permission: permission.clone(),
                scope: scope.clone(),
                request,
            })
        {
            entry.set(PermissionState::Unavailable);
        }
        entry.state
    }
}

static SESSION: LazyLock<Mutex<Session>> = LazyLock::new(Mutex::default);
// Keep a stalled host pipe off the GPUI thread. Plugins that never use this
// API need neither a writer thread nor additional messages.
static WRITER: LazyLock<mpsc::SyncSender<Event>> = LazyLock::new(|| {
    let (tx, rx) = mpsc::sync_channel(64);
    std::thread::spawn(move || {
        for event in rx {
            if super::send(std::io::stdout().lock(), event).is_err() {
                disconnect();
                break;
            }
        }
    });
    tx
});

pub(super) fn connect() {
    SESSION.lock().unwrap().connected = true;
}
pub(super) fn disconnect() {
    SESSION.lock().unwrap().disconnect();
}
pub(super) fn update(permission: String, scope: String, state: PermissionState) {
    SESSION.lock().unwrap().update((permission, scope), state);
}

fn lookup(
    key: &Key,
    request: bool,
    listener: Option<async_channel::Sender<()>>,
) -> PermissionState {
    SESSION
        .lock()
        .unwrap()
        .lookup(key, request, listener, |event| {
            WRITER.try_send(event).is_ok()
        })
}

/// Read the cached state. A cache miss starts a non-interactive query.
pub fn state(permission: &str, scope: &str) -> PermissionState {
    lookup(&(permission.into(), scope.into()), false, None)
}

/// Ask the host for a decision without blocking. Calling this never grants access.
pub fn request(permission: &str, scope: &str) {
    lookup(&(permission.into(), scope.into()), true, None);
}

pub struct Subscription {
    key: Key,
    changed: async_channel::Receiver<()>,
}
impl Subscription {
    /// Initial snapshot followed by the latest state after each change.
    /// A closed session ends the stream. Stop any protected work on None.
    pub async fn recv(&self) -> Option<PermissionState> {
        self.changed.recv().await.ok()?;
        Some(lookup(&self.key, false, None))
    }
}

/// Listen without prompting. Drop the subscription to unsubscribe.
pub fn subscribe(permission: &str, scope: &str) -> Subscription {
    let key = (permission.into(), scope.into());
    let (tx, changed) = async_channel::bounded(1);
    let _ = tx.try_send(());
    lookup(&key, false, Some(tx));
    Subscription { key, changed }
}

#[cfg(test)]
mod tests {
    use super::*;
    use PermissionState::*;

    #[test]
    fn query_is_cached_requests_never_grant_and_disconnect_revokes() {
        let mut s = Session::default();
        let key = ("demo.annotate".into(), "local".into());
        assert_eq!(s.lookup(&key, true, None, |_| panic!()), Unavailable);
        s.connected = true;
        let (tx, rx) = async_channel::bounded(1);
        assert_eq!(
            s.lookup(&key, false, Some(tx), |e| matches!(
                e,
                Event::Permission { request: false, .. }
            )),
            Unknown
        );
        assert_eq!(s.lookup(&key, false, None, |_| panic!()), Unknown);
        assert_eq!(
            s.lookup(&key, true, None, |e| matches!(
                e,
                Event::Permission { request: true, .. }
            )),
            Unknown
        );
        s.update((key.0.clone(), "other".into()), Allowed);
        assert!(rx.is_empty());
        s.update(key.clone(), Allowed);
        s.update(key.clone(), Denied);
        rx.try_recv().unwrap();
        assert_eq!(s.entries[&key].state, Denied);
        s.update(key.clone(), Allowed);
        s.disconnect();
        s.update(key.clone(), Allowed);
        assert_eq!(s.entries[&key].state, Unavailable);
        assert!(rx.is_closed());
    }

    #[test]
    fn failed_dispatch_cannot_grant() {
        let mut s = Session {
            connected: true,
            ..Default::default()
        };
        let key = ("demo.annotate".into(), "local".into());
        assert_eq!(s.lookup(&key, true, None, |_| false), Unavailable);
    }
}
