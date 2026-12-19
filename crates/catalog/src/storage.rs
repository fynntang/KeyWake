use serde::{Serialize, de::DeserializeOwned};
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

/// An unreadable or damaged file leaves the session without a write target.
pub(super) fn load<T: DeserializeOwned + Default>(
    path: PathBuf,
    initial: impl FnOnce() -> T,
) -> (Option<PathBuf>, T) {
    let state = match fs::read(&path) {
        Ok(bytes) => serde_json::from_slice(&bytes).ok(),
        Err(error) if error.kind() == ErrorKind::NotFound => Some(initial()),
        Err(_) => None,
    };
    match state {
        Some(data) => (Some(path), data),
        None => (None, T::default()),
    }
}

pub(super) fn save(path: Option<&Path>, state: &impl Serialize) -> bool {
    let (Some(path), Ok(data)) = (path, serde_json::to_vec_pretty(state)) else {
        return false;
    };
    // Replace the previous file only once the new contents have been written.
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    let Ok(mut output) = fs::File::create_new(&temp) else {
        return false;
    };
    let written = output.write_all(&data);
    drop(output);
    if written.is_err() || fs::rename(&temp, path).is_err() {
        let _ = fs::remove_file(&temp);
        return false;
    }
    true
}
