mod launch;
mod local;

use keywake_locations::{Action, Kind, Shortcut};
use std::{
    env,
    ffi::{CStr, OsString},
    io,
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
};

fn absolute_env(name: &str) -> Option<PathBuf> {
    env::var_os(name)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute() && !path.as_os_str().as_bytes().starts_with(b"//"))
}

fn home() -> Option<PathBuf> {
    if let Some(path) = absolute_env("HOME")
        && inspect(&path) == Kind::Folder
    {
        return Some(path);
    }
    // env::home_dir also accepts a relative or nonexistent HOME. Ask the
    // account database directly when the override cannot be used.
    let mut storage = vec![0u8; 4096];
    loop {
        let mut entry = std::mem::MaybeUninit::<libc::passwd>::uninit();
        let mut result = std::ptr::null_mut();
        // SAFETY: the caller owns the entry and backing storage until copied.
        let code = unsafe {
            libc::getpwuid_r(
                libc::getuid(),
                entry.as_mut_ptr(),
                storage.as_mut_ptr().cast(),
                storage.len(),
                &mut result,
            )
        };
        if code == libc::ERANGE && storage.len() < 1024 * 1024 {
            storage.resize(storage.len() * 2, 0);
            continue;
        }
        if code != 0 || result.is_null() {
            return None;
        }
        // SAFETY: getpwuid_r succeeded and returned a populated entry.
        let raw = unsafe { (*result).pw_dir };
        if raw.is_null() {
            return None;
        }
        let bytes = unsafe { CStr::from_ptr(raw) }.to_bytes();
        let path = PathBuf::from(OsString::from_vec(bytes.to_vec()));
        return path.is_absolute().then_some(path);
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn system_string(key: libc::c_int) -> Option<OsString> {
    let mut buf = vec![0u8; 4096];
    // SAFETY: confstr writes at most the given capacity, including the NUL.
    let count = unsafe { libc::confstr(key, buf.as_mut_ptr().cast(), buf.len()) };
    if !(2..=buf.len()).contains(&count) {
        return None;
    }
    buf.truncate(count - 1);
    Some(OsString::from_vec(buf))
}

fn temporary() -> PathBuf {
    if let Some(path) = absolute_env("TMPDIR") {
        return path;
    }
    #[cfg(target_os = "macos")]
    if let Some(path) = system_string(libc::_CS_DARWIN_USER_TEMP_DIR) {
        return path.into();
    }
    PathBuf::from("/tmp")
}

#[cfg(target_os = "linux")]
fn user_dir(name: &str) -> Option<PathBuf> {
    use std::{fs::File, io::Read, os::unix::fs::OpenOptionsExt};
    let home = home()?;
    if let Some(path) = absolute_env(name) {
        return (path != home).then_some(path);
    }
    let config = absolute_env("XDG_CONFIG_HOME")
        .unwrap_or_else(|| home.join(".config"))
        .join("user-dirs.dirs");
    let mut text = String::new();
    match local::resolve(&config) {
        Ok((path, Kind::File)) => {
            const LIMIT: u64 = 64 * 1024;
            let file = File::options()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
                .open(path)
                .ok()?;
            if !file.metadata().ok()?.is_file()
                || file.take(LIMIT + 1).read_to_string(&mut text).ok()? > LIMIT as usize
            {
                return None;
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        _ => return None,
    }
    super::xdg::user_dir(&text, name, &home)
}

pub(super) fn known(key: Shortcut) -> Option<PathBuf> {
    match key {
        Shortcut::Home => home(),
        Shortcut::Temp => Some(temporary()),
        Shortcut::Hosts => Some(PathBuf::from("/etc/hosts")),
        Shortcut::Path => None,
        #[cfg(target_os = "linux")]
        Shortcut::Desktop => user_dir("XDG_DESKTOP_DIR"),
        #[cfg(target_os = "linux")]
        Shortcut::Downloads => user_dir("XDG_DOWNLOAD_DIR"),
        #[cfg(target_os = "linux")]
        Shortcut::Documents => user_dir("XDG_DOCUMENTS_DIR"),
        #[cfg(not(target_os = "linux"))]
        Shortcut::Desktop => Some(home()?.join("Desktop")),
        #[cfg(not(target_os = "linux"))]
        Shortcut::Downloads => Some(home()?.join("Downloads")),
        #[cfg(not(target_os = "linux"))]
        Shortcut::Documents => Some(home()?.join("Documents")),
    }
}

pub(super) fn variable(name: &str) -> Option<OsString> {
    let path = match name {
        "HOME" => home(),
        "TMPDIR" => Some(temporary()),
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        "PATH" => return env::var_os("PATH").or_else(|| system_string(libc::_CS_PATH)),
        #[cfg(target_os = "linux")]
        "XDG_DESKTOP_DIR" | "XDG_DOWNLOAD_DIR" | "XDG_DOCUMENTS_DIR" => user_dir(name),
        #[cfg(target_os = "linux")]
        "XDG_RUNTIME_DIR" => absolute_env(name), // No standard fallback.
        #[cfg(target_os = "linux")]
        "XDG_CONFIG_HOME" | "XDG_DATA_HOME" | "XDG_CACHE_HOME" | "XDG_STATE_HOME" => {
            absolute_env(name).or_else(|| {
                Some(home()?.join(match name {
                    "XDG_CONFIG_HOME" => ".config",
                    "XDG_DATA_HOME" => ".local/share",
                    "XDG_CACHE_HOME" => ".cache",
                    _ => ".local/state",
                }))
            })
        }
        _ => None,
    };
    path.map(PathBuf::into_os_string)
}

pub(super) fn inspect(path: &Path) -> Kind {
    match local::resolve(path) {
        Ok((_, kind)) => kind,
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) =>
        {
            Kind::Missing
        }
        Err(_) => Kind::Blocked,
    }
}

pub(super) fn open(path: &Path, action: Action) -> io::Result<()> {
    let (target, kind) = local::resolve(path)?;
    match (kind, action) {
        (Kind::Folder, Action::Folder) | (Kind::File, Action::Reveal) => {}
        (Kind::File, Action::Edit)
            if keywake_locations::editable(path) && keywake_locations::editable(&target) => {}
        _ => return Err(io::ErrorKind::PermissionDenied.into()),
    }
    launch::open(&target, action)
}
