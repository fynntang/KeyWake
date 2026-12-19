use super::LIMIT;
use std::{
    fs::File,
    io::Read,
    path::{Component, Path},
};

pub(super) fn read(dir: &Path, value: &str) -> Option<Vec<u8>> {
    if !dir.is_absolute()
        || dir.components().any(|c| matches!(c, Component::ParentDir))
        || value.len() > 512
        || !value
            .rsplit_once('.')
            .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("png"))
        || !value.split('/').all(valid_part)
    {
        return None;
    }
    let file = open(dir, value)?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > LIMIT as u64 {
        return None;
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(LIMIT as u64 + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() <= LIMIT).then_some(bytes)
}

fn valid_part(name: &str) -> bool {
    if name.is_empty()
        || name.ends_with(['.', ' '])
        || name.contains(['\\', ':', '<', '>', '|', '*', '?', '"', '#'])
        || name.chars().any(char::is_control)
    {
        return false;
    }
    let stem = name
        .split('.')
        .next()
        .unwrap()
        .trim_end()
        .to_ascii_lowercase();
    !matches!(
        stem.as_str(),
        "aux" | "con" | "prn" | "nul" | "conin$" | "conout$"
    ) && !stem
        .strip_prefix("com")
        .or_else(|| stem.strip_prefix("lpt"))
        .is_some_and(|n| n.chars().count() == 1 && "0123456789¹²³".contains(n))
}

#[cfg(windows)]
fn open(dir: &Path, value: &str) -> Option<File> {
    use std::{
        os::windows::{
            fs::{MetadataExt, OpenOptionsExt},
            io::AsRawHandle,
        },
        path::Prefix,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT, GetDriveTypeW,
        GetFinalPathNameByHandleW,
    };
    let Component::Prefix(prefix) = dir.components().next()? else {
        return None;
    };
    let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = prefix.kind() else {
        return None;
    };
    let root = [letter as u16, b':' as u16, b'\\' as u16, 0];
    if !matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3 | 5 | 6) {
        return None;
    }
    let mut path = dir.to_owned();
    path.extend(value.split('/'));
    // Reject links and directory junctions before descending into each child.
    for part in path.ancestors().collect::<Vec<_>>().into_iter().rev() {
        let meta = part.symlink_metadata().ok()?;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return None;
        }
    }
    let file = File::options()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(&path)
        .ok()?;
    if file.metadata().ok()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return None;
    }
    // Recheck the actual handle before reading, including if an ancestor was
    // replaced between the checks above and open().
    let mut buf = vec![0u16; 32768];
    let n = unsafe {
        GetFinalPathNameByHandleW(file.as_raw_handle(), buf.as_mut_ptr(), buf.len() as u32, 0)
    } as usize;
    if n == 0 || n >= buf.len() {
        return None;
    }
    let name = String::from_utf16(&buf[..n]).ok()?;
    let expected = path.to_str()?.replace('/', "\\");
    name.strip_prefix(r"\\?\")?
        .eq_ignore_ascii_case(expected.strip_prefix(r"\\?\").unwrap_or(&expected))
        .then_some(file)
}

#[cfg(unix)]
fn open(dir: &Path, value: &str) -> Option<File> {
    use rustix::fs::{Mode, OFlags, openat};
    use std::os::unix::{ffi::OsStrExt, fs::MetadataExt};
    if dir.as_os_str().as_bytes().starts_with(b"//") {
        return None;
    }
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let mut file = File::open("/").ok()?;
    for component in dir.components() {
        if let Component::Normal(name) = component {
            file = openat(&file, name, flags | OFlags::DIRECTORY, Mode::empty())
                .ok()?
                .into();
        }
    }
    let device = file.metadata().ok()?.dev();
    for name in value.split('/') {
        file = openat(&file, name, flags, Mode::empty()).ok()?.into();
        if file.metadata().ok()?.dev() != device {
            return None;
        }
    }
    Some(file)
}
