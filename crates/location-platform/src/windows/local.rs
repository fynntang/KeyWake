use super::Kind;
use std::{
    fs::File,
    io::{self, ErrorKind},
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle},
    },
    path::{Path, PathBuf},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::INVALID_HANDLE_VALUE,
    Storage::FileSystem::*,
    System::SystemServices::{IO_REPARSE_TAG_CLOUD, IO_REPARSE_TAG_CLOUD_MASK},
};

pub(super) struct Checked {
    pub(super) path: PathBuf,
    pub(super) kind: Kind,
    // Keep ancestors open without FILE_SHARE_DELETE through the final action.
    _handles: Vec<File>,
}

fn safe_part(part: &str) -> bool {
    let stem = part
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    !part.is_empty()
        && !part.ends_with(['.', ' '])
        && !part.contains([':', '?', '*', '"', '<', '>', '|'])
        && !part.chars().any(char::is_control)
        && !matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        )
        && !stem
            .strip_prefix("COM")
            .or_else(|| stem.strip_prefix("LPT"))
            .is_some_and(|n| n.chars().count() == 1 && "0123456789¹²³".contains(n))
}

// Parse before querying even the drive. Device namespaces, UNC paths, ADS,
// traversal and ambiguous DOS names never reach a filesystem API.
fn split(raw: &str) -> Option<(u8, Vec<&str>)> {
    let [drive, b':', b'\\' | b'/', ..] = *raw.as_bytes() else {
        return None;
    };
    if !drive.is_ascii_alphabetic() || raw.len() > 32767 {
        return None;
    }
    let tail = raw[3..].trim_end_matches(['/', '\\']);
    let mut parts = Vec::new();
    if !tail.is_empty() {
        for part in tail.split(['/', '\\']) {
            if !safe_part(part) || parts.len() == 128 {
                return None;
            }
            parts.push(part);
        }
    }
    Some((drive.to_ascii_uppercase(), parts))
}

// Check the DOS mapping first. A mapped share, SUBST path, remote redirector
// or unknown volume type must not be probed by opening its root.
fn disk_mapping(mapping: &str) -> bool {
    [
        r"\Device\HarddiskVolume",
        r"\Device\CdRom",
        r"\Device\Ramdisk",
    ]
    .into_iter()
    .any(|prefix| {
        mapping
            .strip_prefix(prefix)
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    })
}

fn local_drive(drive: u8) -> bool {
    let name = [drive as u16, b':' as u16, 0];
    let mut target = [0u16; 1024];
    let n = unsafe { QueryDosDeviceW(name.as_ptr(), target.as_mut_ptr(), target.len() as u32) };
    let Some(end) = target[..n as usize].iter().position(|&c| c == 0) else {
        return false;
    };
    let root = [name[0], name[1], b'\\' as u16, 0];
    String::from_utf16(&target[..end]).is_ok_and(|s| disk_mapping(&s))
        // Removable, fixed, optical or RAM drive.
        && matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3 | 5 | 6)
}

fn classify(attrs: u32, tag: u32) -> Kind {
    let recall = FILE_ATTRIBUTE_OFFLINE
        | FILE_ATTRIBUTE_RECALL_ON_OPEN
        | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS;
    // Hydrated OneDrive items may still carry a cloud tag. Never traverse
    // name-surrogate points (including junctions) or unknown providers.
    if attrs & (recall | FILE_ATTRIBUTE_DEVICE) != 0
        || (attrs & FILE_ATTRIBUTE_REPARSE_POINT != 0
            && tag & !IO_REPARSE_TAG_CLOUD_MASK != IO_REPARSE_TAG_CLOUD)
    {
        Kind::Blocked
    } else if attrs & FILE_ATTRIBUTE_DIRECTORY != 0 {
        Kind::Folder
    } else {
        Kind::File
    }
}

fn metadata(path: &Path) -> io::Result<(File, Kind)> {
    let wide: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut info = FILE_ATTRIBUTE_TAG_INFO::default();
    unsafe {
        let handle = CreateFileW(
            wide.as_ptr(),
            FILE_READ_ATTRIBUTES,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            null(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_OPEN_NO_RECALL,
            null_mut(),
        );
        if handle == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        let file = File::from_raw_handle(handle);
        if GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileAttributeTagInfo,
            (&raw mut info).cast(),
            size_of::<FILE_ATTRIBUTE_TAG_INFO>() as u32,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok((file, classify(info.FileAttributes, info.ReparseTag)))
    }
}

pub(super) fn check(path: &Path) -> io::Result<Checked> {
    let raw = path.to_str().ok_or(ErrorKind::InvalidInput)?;
    let (drive, parts) = split(raw).ok_or(ErrorKind::InvalidInput)?;
    if !local_drive(drive) {
        return Err(ErrorKind::PermissionDenied.into());
    }
    let mut current = PathBuf::from(format!("{}:\\", drive as char));
    let mut handles = Vec::new();
    let mut kind = Kind::Folder;
    for part in std::iter::once("").chain(parts) {
        if kind != Kind::Folder {
            return Err(ErrorKind::NotFound.into());
        }
        current.push(part);
        let (file, next) = metadata(&current)?;
        if next == Kind::Blocked {
            return Err(ErrorKind::PermissionDenied.into());
        }
        kind = next;
        handles.push(file);
    }
    if kind == Kind::File && raw.ends_with(['/', '\\']) {
        return Err(ErrorKind::NotFound.into());
    }
    Ok(Checked {
        path: current,
        kind,
        _handles: handles,
    })
}

#[cfg(test)]
mod tests {
    use super::super::inspect;
    use super::*;

    #[test]
    fn unsafe_names_and_mappings_fail_before_any_open() {
        for raw in [
            r"\\host\share",
            r"\\?\C:\file",
            r"\\.\pipe\x",
            r"\??\C:\file",
            r"C:relative",
            r"C:\a\..\b",
            r"C:\a.txt:stream",
            r"C:\con.txt",
            r"C:\LPT²",
            r"C:\name. ",
            r#"C:\a" /select,"#,
            "C:\\a\0b",
        ] {
            assert!(split(raw).is_none(), "{raw:?}");
        }
        assert!(split(r"C:\中文 资料\a,b & c.txt").is_some());
        assert!(disk_mapping(r"\Device\HarddiskVolume2"));
        for remote in [
            r"\Device\Mup\host",
            r"\Device\LanmanRedirector\share",
            r"\??\UNC\host",
            r"\??\C:\alias",
            r"\Device\HarddiskVolume1\path",
        ] {
            assert!(!disk_mapping(remote));
        }
    }

    #[test]
    fn only_hydrated_cloud_items_may_have_a_reparse_tag() {
        use windows_sys::Win32::System::SystemServices::{
            IO_REPARSE_TAG_CLOUD_1, IO_REPARSE_TAG_MOUNT_POINT, IO_REPARSE_TAG_SYMLINK,
        };
        let folder = FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT;
        assert_eq!(classify(folder, IO_REPARSE_TAG_CLOUD_1), Kind::Folder);
        for tag in [IO_REPARSE_TAG_MOUNT_POINT, IO_REPARSE_TAG_SYMLINK, 0] {
            assert_eq!(classify(folder, tag), Kind::Blocked);
        }
        for flag in [
            FILE_ATTRIBUTE_OFFLINE,
            FILE_ATTRIBUTE_RECALL_ON_OPEN,
            FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS,
        ] {
            assert_eq!(classify(folder | flag, IO_REPARSE_TAG_CLOUD), Kind::Blocked);
            assert_eq!(classify(flag, 0), Kind::Blocked);
        }
    }

    #[test]
    fn checks_only_temporary_items_and_never_launches() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("示例, a & b.txt");
        assert_eq!(inspect(tmp.path()), Kind::Folder);
        assert_eq!(inspect(&path), Kind::Missing);
        std::fs::write(&path, b"fixture").unwrap();
        assert_eq!(inspect(&path), Kind::File);
        let link = tmp.path().join("alias");
        if std::os::windows::fs::symlink_file(&path, &link).is_ok() {
            assert_eq!(inspect(&link), Kind::Blocked);
        }
    }
}
