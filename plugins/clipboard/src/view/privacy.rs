use super::*;
use keywake_identity::Error as VerificationError;

// Query exists only during a verified viewing session. Recording has a
// separate grant, and may continue while this UI is locked.
pub(super) struct Privacy {
    #[cfg(not(test))]
    monitor: Option<keywake_identity::LockMonitor>,
    #[cfg(test)]
    pub(super) simulated_lock: bool,
    generation: u64,
    pub(super) pending: bool,
    pub(super) problem: Option<&'static str>,
}

impl Privacy {
    pub(super) fn new(_w: &Window) -> Self {
        Self {
            #[cfg(not(test))]
            monitor: keywake_identity::LockMonitor::new(keywake_ui::native_id(_w)),
            #[cfg(test)]
            simulated_lock: false,
            generation: 0,
            pending: false,
            problem: None,
        }
    }

    pub(super) fn available(&self) -> bool {
        #[cfg(not(test))]
        {
            self.monitor.is_some()
        }
        #[cfg(test)]
        {
            true
        }
    }

    fn take_locked(&mut self) -> bool {
        #[cfg(not(test))]
        {
            self.monitor.as_ref().is_none_or(|m| m.take_locked())
        }
        #[cfg(test)]
        {
            std::mem::take(&mut self.simulated_lock)
        }
    }
}

impl Board {
    pub(super) fn lock(&mut self, cx: &mut Context<Self>) {
        self.privacy.generation = self.privacy.generation.wrapping_add(1);
        self.privacy.pending = false;
        self.privacy.problem = None;
        self.query = None;
        self.filter = Filter::All;
        self.pictures.clear();
        self.expanded.clear();
        self.reset(cx);
    }

    pub(super) fn check_lock(&mut self, cx: &mut Context<Self>) -> bool {
        let hidden = keywake_sdk::take_hidden();
        let locked = self.privacy.take_locked();
        #[cfg(not(test))]
        if self.authorized && !Self::has_grant() {
            self.authorized = false;
            if let Ok(history) = &mut self.history {
                history.pause();
            }
            keywake_sdk::report_recording(false);
            self.lock(cx);
            return true;
        }
        if (hidden || locked) && (self.query.is_some() || self.privacy.pending) {
            self.lock(cx);
        }
        hidden || locked
    }

    pub(super) fn storage_failure(&mut self, e: Error, cx: &mut Context<Self>) {
        if matches!(e, Error::Damaged | Error::Storage | Error::Unavailable) {
            self.lock(cx);
            self.history = Err(e);
            keywake_sdk::report_recording(false);
        }
        self.notice = Some(error(e));
        cx.notify();
    }

    pub(super) fn begin_verification(&mut self, cx: &mut Context<Self>) -> Option<u64> {
        if self.check_lock(cx)
            || self.privacy.pending
            || self.query.is_some()
            || !self.privacy.available()
            || (self.legacy && !self.authorized)
            || (!self.legacy && self.history.is_err())
        {
            return None;
        }
        self.privacy.generation = self.privacy.generation.wrapping_add(1);
        self.privacy.pending = true;
        self.privacy.problem = None;
        cx.notify();
        Some(self.privacy.generation)
    }

    pub(super) fn unlock(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(ticket) = self.begin_verification(cx) else {
            return;
        };
        #[cfg(not(test))]
        let verify = {
            let hwnd = keywake_ui::native_id(w);
            let message = t(if self.legacy {
                "verify_migration"
            } else {
                "verify_view"
            });
            async move { keywake_identity::verify(hwnd, message) }
        };
        #[cfg(test)]
        let verify = async { Err(VerificationError::Canceled) };
        cx.spawn_in(w, async move |view, cx| {
            let result = cx.background_executor().spawn(verify).await;
            let _ = view.update_in(cx, |board, w, cx| {
                board.complete_verification(ticket, result, w, cx);
            });
        })
        .detach();
    }

    pub(super) fn complete_verification(
        &mut self,
        ticket: u64,
        result: Result<(), VerificationError>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.check_lock(cx) || !self.privacy.pending || ticket != self.privacy.generation {
            return;
        }
        self.privacy.pending = false;
        cx.notify();
        if let Err(e) = result {
            self.privacy.problem = Some(match e {
                VerificationError::Unavailable => "no_identity",
                VerificationError::Canceled => "canceled",
                VerificationError::Failed => "failed",
            });
            return;
        }
        let prefs = Self::preferences(self.config.as_deref(), None);
        let Ok((options, grant)) = prefs else {
            self.storage_failure(Error::Storage, cx);
            return;
        };
        if self.legacy {
            if !grant || !self.authorized {
                self.lock(cx);
                return;
            }
            let Some(data) = self.data.as_deref() else {
                return;
            };
            if let Err(e) = keywake_clipboard_core::migrate(data) {
                self.privacy.problem = Some(error(e));
                return;
            }
            self.legacy = false;
            self.history = History::with_days(data, options.days);
            self.apply_options(prefs, cx);
        } else {
            self.refresh(cx);
        }
        if self.history.is_err() || self.check_lock(cx) || ticket != self.privacy.generation {
            return;
        }
        let query = cx.new(|cx| InputState::new(w, cx).placeholder(t("short_search")));
        cx.subscribe_in(&query, w, |this, _, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change) {
                this.reset(cx);
            }
        })
        .detach();
        self.query = Some(query);
        self.focus(w, cx);
    }
}
