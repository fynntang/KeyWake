//! Authority is always the pipe's session + its validated startup manifest.
//! A request never supplies the publisher, purpose or an authorization result.
use super::*;
use keywake_catalog::permissions::{self, Permission, Trigger};
use keywake_protocol::PermissionState as State;
use std::collections::{HashMap, HashSet};

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub(crate) struct Key(pub String, pub String, pub String);
impl Key {
    pub fn new(p: &Plugin, r: &Permission) -> Self {
        Self(p.id.clone(), r.id.clone(), r.scope.clone())
    }
    pub fn command(&self, state: State) -> Command {
        Command::Permission {
            permission: self.1.clone(),
            scope: self.2.clone(),
            state,
        }
    }
}
pub(crate) fn history(p: &Plugin, r: &Permission) -> bool {
    p.builtin_panel()
        && r.id == "clipboard.history"
        && r.scope == "local.encrypted"
        && r.trigger == Trigger::Start
}
#[derive(Default)]
pub(crate) struct Access {
    pub pending: Vec<(u64, Key)>,
    asked: HashSet<(u64, Key)>,
    pub sheet: Option<AnyWindowHandle>,
    pub opening: bool,
    pub states: HashMap<Key, State>,
    pub error: Option<Key>,
}
impl Access {
    pub fn retire(&mut self, g: u64) {
        self.pending.retain(|(n, _)| *n != g);
        self.asked.retain(|(n, _)| *n != g);
    }
}
impl Launcher {
    pub(crate) fn declaration(&self, key: &Key) -> Option<(&Plugin, &Permission)> {
        let plugin = self
            .plugins
            .iter()
            .find(|p| p.id == key.0 && p.unavailable.is_none())?;
        let r = plugin
            .permissions
            .iter()
            .find(|r| r.id == key.1 && r.scope == key.2)?;
        Some((plugin, r))
    }
    pub(super) fn stored(&self, p: &Plugin, r: &Permission) -> State {
        if p.unavailable.is_some() {
            return State::Unavailable;
        }
        if r.id == "clipboard.history" && (!history(p, r) || self.panel_options.is_none()) {
            return State::Unavailable;
        }
        match permissions::read(&self.data_root, &p.id, r) {
            Ok(Some(true)) => State::Allowed,
            Ok(Some(false)) => State::Denied,
            Ok(None) => State::Unknown,
            Err(_) => State::Unavailable,
        }
    }
    pub(crate) fn refresh_grants(&mut self) {
        self.access.states = self
            .plugins
            .iter()
            .flat_map(|p| p.permissions.iter().map(move |r| (p, r)))
            .map(|(p, r)| (Key::new(p, r), self.stored(p, r)))
            .collect();
        let valid = self.access.states.keys().collect::<HashSet<_>>();
        self.access.pending.retain(|(_, key)| valid.contains(key));
        for s in self.sessions() {
            self.initialize_grants(&s.plugin, &s.session);
        }
    }
    pub(crate) fn initialize_grants(&self, p: &Plugin, s: &Session) {
        for r in &p.permissions {
            let k = Key::new(p, r);
            let state = if self
                .declaration(&k)
                .is_some_and(|(_, current)| current == r)
            {
                self.stored(p, r)
            } else {
                State::Unavailable
            };
            s.send(k.command(state));
        }
    }
    pub(crate) fn publish_grant(&mut self, key: &Key, state: State, cx: &mut Context<Self>) {
        self.access.states.insert(key.clone(), state);
        self.access.pending.retain(|(_, k)| k != key);
        for session in self.sessions().filter(|a| a.plugin.id == key.0) {
            if let Some((_, current)) = self.declaration(key)
                && session.plugin.permissions.contains(current)
            {
                session.session.send(key.command(state));
            }
        }
        cx.notify();
    }
    pub(crate) fn decide(&mut self, key: &Key, allow: bool, cx: &mut Context<Self>) -> bool {
        if self.exiting || self.market.removing.as_ref() == Some(&key.0) {
            return false;
        }
        let Some((p, r)) = self.declaration(key) else {
            return false;
        };
        if r.id == "clipboard.history" {
            return history(p, r) && !allow && self.revoke_panel(cx);
        }
        if permissions::write(&self.data_root, &p.id, r, allow).is_err() {
            self.access.error = Some(key.clone());
            cx.notify();
            return false;
        }
        self.access.error = None;
        self.publish_grant(key, if allow { State::Allowed } else { State::Denied }, cx);
        true
    }
    pub(crate) fn on_permission_start(&mut self, g: u64, w: &Window, cx: &mut Context<Self>) {
        let Some(session) = self.sessions().find(|a| a.generation == g && !a.ready) else {
            return;
        };
        let requests = session
            .plugin
            .permissions
            .iter()
            .filter(|r| r.trigger == Trigger::Start && !history(&session.plugin, r))
            .cloned()
            .collect::<Vec<_>>();
        for r in requests {
            self.permission_event(g, &r.id, &r.scope, true, w, cx);
        }
    }
    pub(crate) fn permission_event(
        &mut self,
        g: u64,
        id: &str,
        scope: &str,
        request: bool,
        w: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self
            .sessions()
            .find(|a| a.generation == g && !a.session.has_exited())
        else {
            return;
        };
        if id.len() > 256 || scope.len() > 256 {
            return;
        }
        let key = Key(session.plugin.id.clone(), id.into(), scope.into());
        let declaration = self
            .declaration(&key)
            .filter(|(_, r)| session.plugin.permissions.contains(r));
        let state = declaration
            .map(|(p, r)| self.stored(p, r))
            .unwrap_or(State::Unavailable);
        session.session.send(key.command(state));
        if !request || state != State::Unknown || declaration.is_some_and(|(p, r)| history(p, r)) {
            return;
        }
        let mut foreground = self
            .active
            .as_ref()
            .is_some_and(|a| a.generation == g && !a.suspending)
            && !self.hidden
            && w.is_window_active();
        #[cfg(windows)]
        {
            foreground |= keywake_platform::foreground_process(session.session.pid);
        }
        if !self.access.asked.insert((g, key.clone())) {
            return;
        }
        if !self.access.pending.iter().any(|(_, k)| *k == key) {
            self.access.pending.push((g, key));
        }
        if foreground
            || (!self.hidden
                && self.active.is_none()
                && w.is_window_active()
                && !self.background.iter().any(|s| s.generation == g))
        {
            self.review_pending(cx);
        }
        cx.notify();
    }
}
