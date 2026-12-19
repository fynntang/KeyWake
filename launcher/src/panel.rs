//! A background request is a capability of the packaged panel, not a permission
//! a downloaded manifest can grant itself. Verify the actual binary before spawn.
use super::*;
use keywake_catalog::{CLIPBOARD, workspace};
use std::{fs::File, io::Read, path::Path};

fn verified(path: &Path) -> Option<File> {
    #[cfg(not(test))]
    let expected = option_env!("KEYWAKE_PANEL_SHA")?.to_owned();
    #[cfg(test)]
    let expected = fixture_hash()?;
    let mut options = File::options();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Hold the verified file against replacement until CreateProcess returns.
        options.share_mode(1);
    }
    let mut file = options.open(path).ok()?;
    if file.metadata().ok()?.len() > 128 * 1024 * 1024 {
        return None;
    }
    (digest(&mut file)?.eq_ignore_ascii_case(&expected)).then_some(file)
}

pub(super) fn digest(file: &mut File) -> Option<String> {
    use sha2::{Digest, Sha256};
    use std::fmt::Write;
    let mut sha = Sha256::new();
    let mut buf = [0; 65536];
    loop {
        let n = file.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        sha.update(&buf[..n]);
    }
    let mut out = String::new();
    for byte in sha.finalize() {
        write!(&mut out, "{byte:02x}").ok()?;
    }
    Some(out)
}

#[cfg(test)]
fn fixture_hash() -> Option<String> {
    std::env::var_os("KEYWAKE_PRIVATE_DESKTOP")?;
    digest(
        &mut File::open(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../target/release/examples/panel-fixture.exe"),
        )
        .ok()?,
    )
}

impl Launcher {
    pub(super) fn panel_config(&self) -> Option<PathBuf> {
        self.plugins.iter().find(|p| p.builtin_panel())?;
        Some(workspace::path(&self.data_root, CLIPBOARD)?.join("config"))
    }
    pub(super) fn read_panel_options(&mut self) {
        let value = self
            .panel_config()
            .and_then(|p| keywake_options::read(&p).ok());
        self.panel_consent = None;
        self.panel_revoked = false;
        self.panel_options = None;
        let Some(v) = value else { return };
        let Some((_, r)) = self.history_declaration() else {
            return;
        };
        let Ok((enabled, days)) = keywake_options::panel(&v) else {
            return;
        };
        let Ok(mut grant) = keywake_catalog::permissions::read(&self.data_root, CLIPBOARD, r)
        else {
            return;
        };
        let Ok(revoked) = keywake_catalog::permissions::revoked(&self.data_root, CLIPBOARD, r)
        else {
            return;
        };
        // A legacy refusal stays denied. Old grants lack the Windows verification required for encrypted history.
        if !revoked
            && grant.is_none()
            && let Ok(Some(old @ false)) = keywake_options::consent(&v)
        {
            if keywake_catalog::permissions::write(&self.data_root, CLIPBOARD, r, old).is_err() {
                return;
            }
            grant = Some(old);
        }
        self.panel_revoked = revoked;
        self.panel_consent = grant;
        self.panel_options = Some((enabled && grant == Some(true), days));
    }
    fn history_declaration(&self) -> Option<(&Plugin, &keywake_catalog::permissions::Permission)> {
        let p = self.plugins.iter().find(|p| p.builtin_panel())?;
        Some((p, p.permissions.iter().find(|r| access::history(p, r))?))
    }
    pub(super) fn set_panel_options(
        &mut self,
        enabled: Option<bool>,
        days: Option<u8>,
        cx: &mut Context<Self>,
    ) -> bool {
        if enabled.is_some() && self.panel_consent != Some(true) {
            return false;
        }
        let mut fields = serde_json::json!({});
        if let Some(on) = enabled {
            fields["enabled"] = on.into();
        }
        if let Some(n) = days {
            fields["days"] = n.into();
        }
        let ok = self.patch_panel(fields, cx);
        if ok && enabled == Some(true) {
            self.launch_panel(false, true, cx);
        }
        ok
    }

    pub(super) fn revoke_panel(&mut self, cx: &mut Context<Self>) -> bool {
        if self.market.removing.as_deref() == Some(CLIPBOARD) || self.exiting {
            return false;
        }
        let Some((p, r)) = self.history_declaration() else {
            return false;
        };
        let key = access::Key::new(p, r);
        if keywake_catalog::permissions::revoke(&self.data_root, CLIPBOARD, r).is_err() {
            return false;
        }
        self.read_panel_options();
        self.panel_recording = false;
        self.publish_grant(&key, keywake_protocol::PermissionState::Unknown, cx);
        self.panel_revoked
    }
    pub(super) fn set_permission(&mut self, grant: bool, cx: &mut Context<Self>) -> bool {
        if self.market.removing.as_deref() == Some(CLIPBOARD) || self.exiting {
            return false;
        }
        let Some((p, r)) = self.history_declaration() else {
            return false;
        };
        let key = access::Key::new(p, r);
        if keywake_catalog::permissions::write(&self.data_root, CLIPBOARD, r, grant).is_err() {
            return false;
        }
        self.read_panel_options();
        let ok = self.panel_consent == Some(grant);
        use keywake_protocol::PermissionState as State;
        self.publish_grant(
            &key,
            if !ok {
                State::Unavailable
            } else if grant {
                State::Allowed
            } else {
                State::Denied
            },
            cx,
        );
        if ok && grant {
            self.launch_panel(false, true, cx);
        }
        ok
    }

    fn patch_panel(&mut self, fields: serde_json::Value, cx: &mut Context<Self>) -> bool {
        if self.market.removing.as_deref() == Some(CLIPBOARD) || self.panel_config().is_none() {
            return false;
        }
        let Ok(root) = workspace::prepare(&self.data_root, CLIPBOARD) else {
            return false;
        };
        let ok = keywake_options::patch(&root.join("config"), fields).is_ok();
        self.read_panel_options();
        for s in self.detached.iter().filter(|s| s.plugin.builtin_panel()) {
            s.session.send(Command::ReloadOptions);
        }
        cx.notify();
        ok && self.panel_options.is_some()
    }
    pub(super) fn request_panel(&mut self, show: bool, cx: &mut Context<Self>) {
        self.launch_panel(show, false, cx)
    }
    // Explicit authorization or resume starts this session immediately without
    // changing a user override for future automatic launches.
    fn launch_panel(&mut self, show: bool, explicit: bool, cx: &mut Context<Self>) {
        if !cfg!(windows)
            || self.exiting
            || self.market.removing.as_deref() == Some(CLIPBOARD)
            || self.sessions().any(|s| s.plugin.id == CLIPBOARD)
        {
            return;
        }
        let Some(p) = self
            .plugins
            .iter()
            .find(|p| p.builtin_panel() && p.unavailable.is_none())
        else {
            return;
        };
        if !show && self.panel_consent != Some(true) {
            if !self.panel_revoked
                && self.panel_consent.is_none()
                && self.panel_options.is_some()
                && self.set_permission(false, cx)
            {
                self.ask_permission(cx);
            }
            return;
        }
        if !show && !explicit && !self.preferences.for_plugin(p).preload {
            return;
        }
        if let Some(showing) = &mut self.launching_panel {
            *showing |= show;
            return;
        }
        let path = p.path.clone();
        self.launching_panel = Some(show);
        let window = self.main_window;
        cx.spawn(async move |view, cx| {
            let target = path.clone();
            let guard = cx
                .background_executor()
                .spawn(async move { verified(&target) })
                .await;
            let _ = window.update(cx, |_, w, cx| {
                let _ = view.update(cx, |a, cx| {
                    let show = a.launching_panel.take().unwrap_or(false);
                    if a.exiting
                        || a.market.removing.as_deref() == Some(CLIPBOARD)
                        || a.sessions().any(|s| s.plugin.id == CLIPBOARD)
                    {
                        return;
                    }
                    let Some(plugin) = a
                        .plugins
                        .iter()
                        .find(|p| p.path == path && p.builtin_panel())
                        .cloned()
                    else {
                        return;
                    };
                    if !show
                        && (a.panel_consent != Some(true)
                            || (!explicit && !a.preferences.for_plugin(&plugin).preload))
                    {
                        return;
                    }
                    let Some(_guard) = guard else {
                        a.status = Some("unverified_panel");
                        cx.notify();
                        return;
                    };
                    if let Some(mut panel) = a.start_mode(
                        plugin,
                        w,
                        cx,
                        keywake_runtime::WindowLaunch::OfficialPanel { hidden: !show },
                    ) {
                        panel.parked = !show;
                        a.detached.push(panel);
                        if show && a.active.is_none() {
                            a.reset_query(w, cx);
                            a.hide_search(w);
                        }
                    }
                    cx.notify();
                });
            });
        })
        .detach();
    }
}
