//! The system screenshot tool has no launcher-owned window. A grant is not a
//! capture request: only an explicit open can send Activate.
use super::*;
use crate::access::Key;
use keywake_catalog::permissions::Trigger;
use keywake_protocol::PermissionState as State;
use windows_sys::Win32::{
    Graphics::Dwm::DwmFlush,
    UI::WindowsAndMessaging::{AllowSetForegroundWindow, IsIconic, IsWindowVisible},
};

pub(crate) const ID: &str = "fynntang/keywake/screenshot";

fn covered(handles: &[isize]) -> bool {
    handles
        .iter()
        .any(|&id| unsafe { IsWindowVisible(id as _) != 0 && IsIconic(id as _) == 0 })
}

impl Launcher {
    pub(crate) fn open_capture(
        &mut self,
        p: Plugin,
        sheet: isize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = Key(ID.into(), "screen.capture".into(), "interactive".into());
        let Some((installed, rule)) = self.declaration(&key) else {
            return;
        };
        if self.exiting
            || self.active.is_some()
            || self.market.removing.as_deref() == Some(ID)
            || p.id != ID
            || !p.system
            || !p.standalone
            || p.background
            || !p.retain
            || installed.reviewed_hashes.is_none()
            || installed.reviewed_hashes != p.reviewed_hashes
            || rule.trigger != Trigger::Start
        {
            return;
        }
        match self.stored(installed, rule) {
            State::Unknown => {
                // Session generations start at 1. This request precedes process creation.
                if !self.access.pending.iter().any(|(_, k)| k == &key) {
                    self.access.pending.push((0, key));
                }
                self.review_pending(cx);
                cx.notify();
                return;
            }
            State::Allowed => {}
            _ => {
                self.show_page(
                    keywake_catalog::Destination::Installed,
                    Some((p.id, false)),
                    cx,
                );
                return;
            }
        }
        if self.access.sheet.is_some() || self.access.opening || self.first_dialog.is_some() {
            return;
        }
        if let Some(handle) = self.consent_window
            && handle.update(cx, |_, _, _| {}).is_ok()
        {
            return;
        }
        if !self.detached.iter().any(|s| s.plugin.id == ID) {
            let Some(entry) = self.start(p.clone(), w, cx) else {
                cx.notify();
                return;
            };
            self.detached.push(entry);
        }
        let entry = self.detached.iter().find(|s| s.plugin.id == ID).unwrap();
        if entry.plugin.reviewed_hashes != p.reviewed_hashes {
            self.status = Some("market_hash");
            cx.notify();
            return;
        }
        // Grant foreground rights only to this verified process, before hiding.
        unsafe {
            AllowSetForegroundWindow(entry.session.pid);
        }
        let session_id = entry.generation;
        let mut handles = vec![ui::native_id(w), sheet];
        if let Some(manager) = self.manager
            && let Ok(handle) = manager.update(cx, |_, w, _| {
                w.minimize_window();
                ui::native_id(w)
            })
        {
            handles.push(handle);
        }
        self.reset_query(w, cx);
        self.hide_search(w);
        let generation = self.generation;
        cx.spawn(async move |view, cx| {
            // ShowWindowAsync and GPUI sheet removal can both outlive the click.
            let (ready, handles) = cx
                .background_executor()
                .spawn(async move {
                    let until = std::time::Instant::now() + Duration::from_secs(1);
                    while covered(&handles) && std::time::Instant::now() < until {
                        std::thread::sleep(Duration::from_millis(8));
                    }
                    let hidden = !covered(&handles);
                    let flush = unsafe { DwmFlush() };
                    (hidden && flush >= 0, handles)
                })
                .await;
            let _ = view.update(cx, |a, cx| {
                if a.exiting
                    || a.active.is_some()
                    || generation != a.generation
                    || a.market.removing.as_deref() == Some(ID)
                    || a.access.sheet.is_some()
                    || a.access.opening
                    || a.first_dialog.is_some()
                    || !a.declaration(&key).is_some_and(|(installed, r)| {
                        installed.reviewed_hashes == p.reviewed_hashes
                            && a.stored(installed, r) == State::Allowed
                    })
                {
                    return;
                }
                if !ready || covered(&handles) {
                    if a.hidden {
                        let _ = a
                            .main_window
                            .update(cx, |_, w, _| keywake_platform::tray::show(ui::native_id(w)));
                        a.hidden = false;
                    }
                    a.status = Some("failed");
                    cx.notify();
                    return;
                }
                if let Some(entry) = a.detached.iter().find(|s| s.generation == session_id) {
                    a.initialize_grants(&entry.plugin, &entry.session);
                    entry.session.send(Command::Activate);
                }
                cx.notify();
            });
        })
        .detach();
    }
}
