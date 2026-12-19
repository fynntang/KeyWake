//! A single editor owns its pending write. Keep the committed text outside the
//! textarea so flushing also works while GPUI releases the window's entities.
use super::*;
use gpui_kit::Task;
use scratchpad_history::{Draft, Save, same_day, timestamp};
use std::{path::PathBuf, time::Duration};

#[cfg(not(test))]
pub(super) fn directory() -> Option<PathBuf> {
    Some(keywake_sdk::paths()?.data)
}

#[cfg(test)]
pub(super) fn directory() -> Option<PathBuf> {
    // Never touch the installed plugin's directory from a window test.
    thread_local! {static TEST:tempfile::TempDir=tempfile::tempdir().unwrap();}
    Some(
        std::env::var_os("SCRATCHPAD_TEST_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| TEST.with(|d| d.path().to_path_buf())),
    )
}

pub(super) struct Session {
    store: Option<Draft>,
    pub text: String,
    pub warning: Option<&'static str>,
    pub language: keywake_sdk::Lang,
    pub edited: bool,
    archive_due: bool,
    edited_at: u64,
    pub composing: bool,
    pub selected_all: bool,
    dirty: bool,
    timer: Option<Task<()>>,
}

impl Session {
    pub fn load() -> Self {
        let (store, text) = match directory() {
            Some(path) => {
                let (store, text) = Draft::open(&path);
                (Some(store), text.ok())
            }
            None => (None, None),
        };
        Self {
            store,
            warning: text.is_none().then_some("draft_read_error"),
            text: text.unwrap_or_default(),
            language: keywake_sdk::Lang::current(),
            edited: false,
            archive_due: false,
            edited_at: 0,
            composing: false,
            selected_all: false,
            dirty: false,
            timer: None,
        }
    }

    pub fn state(&self) -> &'static str {
        if self.dirty || self.archive_due {
            "autosaving"
        } else if self.edited || !self.text.is_empty() {
            "autosaved"
        } else {
            "hint"
        }
    }

    fn write_draft(&mut self) {
        if !self.dirty {
            return;
        }
        let saved = self.store.as_mut().and_then(|d| d.save(&self.text).ok());
        self.dirty = saved.is_none();
        self.warning = match saved {
            Some(Save::Current) => None,
            Some(Save::Conflict) => Some("draft_conflict"),
            Some(Save::DamagedOriginalPreserved) => Some("draft_damaged"),
            None => Some("draft_error"),
        }
    }
}

impl Editor {
    // Preloading can precede edits in a separate window. Only an untouched editor
    // may adopt a different current sheet, never a focused edit or IME session.
    pub(super) fn refresh_if_idle(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.draft.edited
            || !matches!(self.page, Page::Sheet)
            || self.input.read(cx).is_composing()
        {
            return;
        }
        let next = Session::load();
        if next.warning.is_some() {
            self.draft.warning = next.warning;
        } else {
            if self.draft.text != next.text {
                self.input.update(cx, |input, cx| {
                    input.set_value(next.text.clone(), w, cx);
                    let end = input.text().len();
                    input.set_selected_range(end..end, cx);
                });
                keywake_sdk::set_has_draft(!next.text.is_empty());
                self.answers = calculate(&next.text);
            }
            self.draft = next;
        }
        cx.notify();
    }

    pub(super) fn snapshot_results(&self) -> Vec<Option<String>> {
        self.answers
            .iter()
            .map(|a| a.as_ref().map(|r| display(r).to_owned()))
            .collect()
    }

    // A sheet's draft and daily entry have independent failure modes. In
    // particular, a damaged history must not prevent draft recovery.
    pub(super) fn flush(&mut self) -> bool {
        self.draft.write_draft();
        if self.draft.dirty {
            return false;
        }
        if self.draft.archive_due {
            let ok = directory()
                .zip(self.draft.store.as_ref())
                .is_some_and(|(dir, store)| {
                    History::writer(&dir).autosave(
                        store.page(),
                        &self.draft.text,
                        self.snapshot_results(),
                        self.draft.edited_at,
                    )
                });
            if !ok {
                self.draft.warning = Some("archive_error");
                return false;
            }
            if self.draft.warning == Some("archive_error") {
                self.draft.warning = None;
            }
            self.draft.archive_due = false;
        }
        true
    }

    pub(super) fn new_sheet(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.input.read(cx).is_composing() {
            self.status = Some("composing");
        } else if !self.draft.text.is_empty() && self.flush() {
            self.input.update(cx, |s, cx| s.replace_all("", w, cx));
            self.focus(w, cx);
        }
        cx.notify();
    }

    pub(super) fn edited(
        &mut self,
        text: String,
        replaced: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.draft.text == text {
            return;
        }
        let time = timestamp();
        let split = !self.draft.text.is_empty() && (replaced || text.is_empty());
        let day_changed = self.draft.archive_due
            && self.draft.edited_at != time
            && !same_day(self.draft.edited_at, time);
        if (split || day_changed) && !self.flush() {
            // Protect the only unsaved copy. Never advance the page identity
            // or replace a failed sheet with an empty one.
            self.input
                .update(cx, |s, cx| s.set_value(self.draft.text.clone(), w, cx));
            cx.notify();
            return;
        }
        self.status = None;
        self.answers = calculate(&text);
        let draft = &mut self.draft;
        if split && let Some(store) = &mut draft.store {
            store.begin_page();
        }
        draft.text = text;
        draft.edited = true;
        draft.edited_at = time;
        draft.archive_due = !draft.text.is_empty();
        draft.dirty = true;
        draft.timer = None;
        if draft.text.is_empty() {
            self.flush();
        } else {
            draft.timer = Some(cx.spawn(async move |view, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(200))
                    .await;
                let _ = view.update(cx, |this, cx| {
                    this.flush();
                    cx.notify();
                });
            }));
        }
        cx.notify();
    }

    pub(super) fn finish(&mut self) {
        if !self.draft.edited {
            return;
        }
        self.draft.edited = false;
        self.draft.timer = None;
        if self.flush() {
            return;
        }
        if self.draft.dirty {
            if self
                .draft
                .store
                .as_ref()
                .is_some_and(|s| s.rescue(&self.draft.text).is_ok())
            {
                alert("draft_recovery");
            } else {
                alert("draft_error");
            }
        } else {
            alert("archive_error");
        }
    }
}
#[cfg(windows)]
fn alert(key: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONWARNING, MB_OK, MessageBoxW};
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
    // The editor has already been released. Use a local notification with
    // no private text, even on a GUI build with no console attached.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            wide(t(key)).as_ptr(),
            wide(t("title")).as_ptr(),
            MB_OK | MB_ICONWARNING,
        );
    }
}

#[cfg(not(windows))]
fn alert(key: &str) {
    eprintln!("{}", t(key))
}
