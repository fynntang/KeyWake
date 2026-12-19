use super::{LIMIT, PATH, READ};
use crate::paths::{link, valid_part};
use std::{
    fs::File,
    io::{ErrorKind, Read},
    path::{Component, Path, PathBuf},
};

#[cfg(windows)]
fn local_drive(path: &Path) -> bool {
    use std::path::Prefix;
    use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return false;
    };
    let Prefix::Disk(drive) = prefix.kind() else {
        return false;
    };
    let root = [drive as u16, b':' as u16, b'\\' as u16, 0];
    // Removable, fixed, optical or RAM disk. Excludes mapped shares and unknown drives.
    matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3 | 5 | 6)
}

// Check all path components before opening either a source or its index.
pub(super) fn checked(path: &Path) -> Result<PathBuf, &'static str> {
    let raw = path.to_str().ok_or(PATH)?;
    if raw.starts_with("//")
        || raw.starts_with('\\')
        || raw.starts_with("/\\")
        || (cfg!(windows) && !path.is_absolute() && (path.has_root() || raw.contains(':')))
    {
        return Err(PATH);
    }
    for part in path.components() {
        match part {
            Component::ParentDir => return Err(PATH),
            Component::Normal(name) if !valid_part(name.to_str().ok_or(PATH)?) => return Err(PATH),
            _ => {}
        }
    }
    let path = std::path::absolute(path).map_err(|_| PATH)?;
    #[cfg(windows)]
    if !local_drive(&path) {
        return Err(PATH);
    }
    let mut current = PathBuf::new();
    for part in path.components() {
        current.push(part.as_os_str());
        if !matches!(part, Component::Normal(_)) {
            continue;
        }
        match current.symlink_metadata() {
            Ok(meta) if link(&meta) || !(meta.is_dir() || meta.is_file()) => return Err(PATH),
            Ok(_) => {}
            Err(e) if e.kind() == ErrorKind::NotFound => break,
            Err(_) => return Err(READ),
        }
    }
    Ok(path)
}

#[cfg(windows)]
fn open(path: &Path) -> Result<File, &'static str> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_OPEN_REPARSE_POINT, GetFinalPathNameByHandleW,
    };
    let file = File::options()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|_| READ)?;
    // Verify the opened handle, even if an ancestor was replaced after checked().
    let mut name = vec![0; 32768];
    let len = unsafe {
        GetFinalPathNameByHandleW(
            file.as_raw_handle(),
            name.as_mut_ptr(),
            name.len() as u32,
            0,
        )
    } as usize;
    if len == 0 || len >= name.len() {
        return Err(PATH);
    }
    let actual = String::from_utf16(&name[..len]).map_err(|_| PATH)?;
    let disk = actual.strip_prefix(r"\\?\").ok_or(PATH)?;
    if !disk.eq_ignore_ascii_case(path.to_str().ok_or(PATH)?) {
        return Err(PATH);
    }
    Ok(file)
}

#[cfg(unix)]
fn open(path: &Path) -> Result<File, &'static str> {
    use rustix::fs::{Mode, OFlags, openat};
    let mut current = File::open("/").map_err(|_| READ)?;
    for part in path.components() {
        if let Component::Normal(name) = part {
            current = openat(
                &current,
                name,
                OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK,
                Mode::empty(),
            )
            .map(File::from)
            .map_err(|_| READ)?;
        }
    }
    Ok(current)
}

pub(super) fn read(path: &Path, limit: usize) -> Result<Vec<u8>, &'static str> {
    if !path.is_absolute() {
        return Err(PATH);
    }
    let file = open(&checked(path)?)?;
    let meta = file.metadata().map_err(|_| READ)?;
    if !meta.is_file() || link(&meta) {
        return Err(PATH);
    }
    if meta.len() > limit as u64 {
        return Err(LIMIT);
    }
    let mut bytes = Vec::new();
    file.take((limit as u64).saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|_| READ)?;
    if bytes.len() > limit {
        return Err(LIMIT);
    }
    Ok(bytes)
}
