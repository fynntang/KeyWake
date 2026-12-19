//! Shared options for the launcher and its plugin. No access to history payloads.
//! The supplied path is the plugin's dedicated configuration directory.
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, ErrorKind, Read, Write},
    path::{Component, Path},
    time::{SystemTime, UNIX_EPOCH},
};

const FILE: &str = "history.json";
const LIMIT: u64 = 64 * 1024;

fn invalid() -> io::Error {
    ErrorKind::InvalidData.into()
}
fn blocked() -> io::Error {
    ErrorKind::PermissionDenied.into()
}

/// Absence means never asked, including installations with a legacy enabled flag.
pub fn consent(value: &Value) -> io::Result<Option<bool>> {
    value
        .as_object()
        .ok_or_else(invalid)?
        .get("consent")
        .map(|v| v.as_bool().ok_or_else(invalid))
        .transpose()
}

pub fn recording(value: &Value) -> io::Result<(bool, u8)> {
    let (enabled, days) = panel(value)?;
    Ok((enabled && consent(value)? == Some(true), days))
}

#[test]
fn permission_is_independent_of_pause() {
    for old in [json!({}), json!({"enabled":true}), json!({"enabled":false})] {
        assert_eq!(consent(&old).unwrap(), None);
        assert_eq!(recording(&old).unwrap(), (false, 7));
    }
    for grant in [true, false] {
        for enabled in [true, false] {
            assert_eq!(
                recording(&json!({"consent":grant,"enabled":enabled,"days":14})).unwrap(),
                (grant && enabled, 14)
            );
        }
    }
    for invalid in [json!(null), json!("true"), json!(1)] {
        assert!(panel(&json!({"consent":invalid})).is_err());
    }
}

/// Missing keys are defaults. Explicit nulls, strings and unsupported durations
/// are errors. Never convert a parse error into a fresh, enabled configuration.
pub fn panel(value: &Value) -> io::Result<(bool, u8)> {
    consent(value)?;
    let fields = value.as_object().ok_or_else(invalid)?;
    let enabled = match fields.get("enabled") {
        None => true,
        Some(v) => v.as_bool().ok_or_else(invalid)?,
    };
    let days = match fields.get("days") {
        None => 7,
        Some(v) => v
            .as_u64()
            .filter(|n| matches!(n, 1 | 3 | 7 | 14 | 30))
            .ok_or_else(invalid)? as u8,
    };
    Ok((enabled, days))
}

#[cfg(windows)]
use windows_sys::Win32::Storage::FileSystem::*;

fn link(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes()
            & (FILE_ATTRIBUTE_REPARSE_POINT
                | FILE_ATTRIBUTE_OFFLINE
                | FILE_ATTRIBUTE_RECALL_ON_OPEN
                | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS)
            != 0
    }
    #[cfg(not(windows))]
    meta.is_symlink()
}

// Check from the root down before touching the next component. On Windows
// retain directory handles without delete sharing until the operation ends.
#[doc(hidden)]
pub fn directories(config: &Path, create: bool) -> io::Result<Vec<File>> {
    if !config.is_absolute()
        || config.parent().is_none()
        || config
            .components()
            .any(|c| matches!(c, Component::ParentDir))
    {
        return Err(blocked());
    }
    #[cfg(windows)]
    {
        use std::path::Prefix;
        let Some(Component::Prefix(prefix)) = config.components().next() else {
            return Err(blocked());
        };
        let (Prefix::Disk(drive) | Prefix::VerbatimDisk(drive)) = prefix.kind() else {
            return Err(blocked());
        };
        // components() normalizes embedded "." in ordinary DOS paths. Inspect
        // the original spelling as well, including verbatim path components.
        let raw = config.as_os_str().to_string_lossy();
        if raw.split(['\\', '/']).any(|s| matches!(s, "." | ".."))
            || (matches!(prefix.kind(), Prefix::VerbatimDisk(_)) && raw.contains('/'))
            || config.components().any(|part| {
                let Component::Normal(name) = part else {
                    return false;
                };
                let name = name.to_string_lossy();
                name.contains(':') || name.ends_with([' ', '.'])
            })
        {
            return Err(blocked());
        }
        let root = [drive as u16, b':' as u16, b'\\' as u16, 0];
        if !matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3 | 6) {
            return Err(blocked());
        }
    }
    #[cfg(windows)]
    let mut guards = Vec::new();
    #[cfg(not(windows))]
    let guards = Vec::new();
    for dir in config.ancestors().collect::<Vec<_>>().into_iter().rev() {
        if dir.parent().is_none() {
            continue;
        }
        let meta = match dir.symlink_metadata() {
            Err(e) if create && e.kind() == ErrorKind::NotFound => {
                match fs::create_dir(dir) {
                    Err(e) if e.kind() != ErrorKind::AlreadyExists => return Err(e),
                    _ => {}
                }
                dir.symlink_metadata()?
            }
            other => other?,
        };
        if !meta.is_dir() || link(&meta) {
            return Err(blocked());
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            let file = File::options()
                .access_mode(FILE_READ_ATTRIBUTES)
                .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
                .custom_flags(
                    FILE_FLAG_BACKUP_SEMANTICS
                        | FILE_FLAG_OPEN_REPARSE_POINT
                        | FILE_FLAG_OPEN_NO_RECALL,
                )
                .open(dir)?;
            let meta = file.metadata()?;
            if !meta.is_dir() || link(&meta) {
                return Err(blocked());
            }
            guards.push(file);
        }
    }
    Ok(guards)
}

#[doc(hidden)]
pub fn regular(path: &Path, lock: bool) -> io::Result<File> {
    match path.symlink_metadata() {
        Ok(m) if !m.is_file() || link(&m) => return Err(blocked()),
        Err(e) if !lock || e.kind() != ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let mut options = OpenOptions::new();
    options.read(true).write(lock).create(lock).truncate(false);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_OPEN_NO_RECALL);
        if lock {
            options.share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE);
        }
    }
    let file = options.open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || link(&meta) {
        return Err(blocked());
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
            return Err(io::Error::last_os_error());
        }
        if info.nNumberOfLinks != 1 {
            return Err(blocked());
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.nlink() != 1 {
            return Err(blocked());
        }
    }
    Ok(file)
}

fn load(config: &Path) -> io::Result<Value> {
    let file = match regular(&config.join(FILE), false) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(json!({})),
        result => result?,
    };
    let mut bytes = vec![];
    file.take(LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LIMIT {
        return Err(invalid());
    }
    // A JSON map normally keeps the last duplicate key. Don't allow a second
    // enabled flag to silently override a previous explicit opt-out.
    #[derive(Deserialize)]
    struct Known {
        #[serde(rename = "consent")]
        _consent: Option<bool>,
        #[serde(rename = "enabled")]
        _enabled: Option<bool>,
        #[serde(rename = "days")]
        _days: Option<u8>,
    }
    serde_json::from_slice::<Known>(&bytes).map_err(|_| invalid())?;
    let value = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
    panel(&value)?;
    Ok(value)
}

/// Read an atomic snapshot without creating the directory or a lock file.
pub fn read(config: &Path) -> io::Result<Value> {
    let _guards = match directories(config, false) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(json!({})),
        result => result?,
    };
    load(config)
}

/// Merge top-level fields under a stable sidecar lock. Readers see either
/// complete version because the temporary file lives in the same directory.
pub fn patch(config: &Path, fields: Value) -> io::Result<Value> {
    panel(&fields)?;
    let _guards = directories(config, true)?;
    let lock = regular(&config.join("history.lock"), true)?;
    lock.lock()?;
    let mut value = load(config)?;
    let Value::Object(changes) = fields else {
        return Err(invalid());
    };
    value.as_object_mut().ok_or_else(invalid)?.extend(changes);
    let bytes = serde_json::to_vec_pretty(&value).map_err(|_| invalid())?;
    if bytes.len() as u64 > LIMIT {
        return Err(invalid());
    }
    replace(config, FILE, &bytes)?;
    Ok(value)
}

fn replace(config: &Path, name: &str, bytes: &[u8]) -> io::Result<()> {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let temp = config.join(format!(".history-{}-{stamp}.tmp", std::process::id()));
    let mut output = File::create_new(&temp)?;
    let result = (|| {
        output.write_all(bytes)?;
        output.sync_all()?;
        drop(output);
        fs::rename(&temp, config.join(name))
    })();
    if let Err(e) = result {
        let _ = fs::remove_file(&temp);
        return Err(e);
    }
    Ok(())
}

fn frame_file(attached: bool) -> &'static str {
    if attached {
        "window-attached.json"
    } else {
        "window-detached.json"
    }
}

fn valid_frame(attached: bool, (w, h): (u32, u32)) -> bool {
    ((if attached { 480 } else { 312 })..=4096).contains(&w) && (214..=4096).contains(&h)
}

/// Normal outer size in logical pixels. A corrupt preference must not affect other settings.
pub fn window_size(config: &Path, attached: bool) -> Option<(u32, u32)> {
    let _guards = directories(config, false).ok()?;
    let file = regular(&config.join(frame_file(attached)), false).ok()?;
    if file.metadata().ok()?.len() > 64 {
        return None;
    }
    let size = serde_json::from_reader(file.take(65)).ok()?;
    valid_frame(attached, size).then_some(size)
}
pub fn save_window_size(config: &Path, attached: bool, (w, h): (f32, f32)) -> io::Result<()> {
    let size = (w.round() as u32, h.round() as u32);
    if !valid_frame(attached, size) {
        return Err(invalid());
    }
    let _guards = directories(config, true)?;
    let name = frame_file(attached);
    match regular(&config.join(name), false) {
        Err(e) if e.kind() != ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    replace(config, name, &serde_json::to_vec(&size)?)
}

#[cfg(test)]
mod tests;
