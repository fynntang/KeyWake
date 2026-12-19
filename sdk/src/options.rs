//! Both sides edit the same document. IPC conveys invalidation, never the data.
pub use keywake_options::{consent, panel, read, recording};
use std::sync::atomic::{AtomicBool, Ordering};
static RELOAD: AtomicBool = AtomicBool::new(false);
pub(super) fn changed() {
    RELOAD.store(true, Ordering::Release);
}
pub fn take_reload() -> bool {
    RELOAD.swap(false, Ordering::AcqRel)
}
pub fn patch(
    config: &std::path::Path,
    fields: serde_json::Value,
) -> std::io::Result<serde_json::Value> {
    let next = keywake_options::patch(config, fields)?;
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new(super::HOSTED)) {
        super::emit(super::Event::OptionsChanged);
    }
    Ok(next)
}
