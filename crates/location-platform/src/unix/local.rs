//! Inspect one component at a time. Canonicalizing the whole input first
//! could already have followed a link through an automounter or network mount.
use keywake_locations::Kind;
use std::{
    ffi::OsString,
    fs, io,
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::{Component, Path, PathBuf},
};

pub(super) fn resolve(path: &Path) -> io::Result<(PathBuf, Kind)> {
    if !path.is_absolute() || path.as_os_str().as_bytes().starts_with(b"//") {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let blocked = blocked_mounts()?;
    walk(path, &blocked, 0)
}

fn walk(path: &Path, blocked: &[PathBuf], links: usize) -> io::Result<(PathBuf, Kind)> {
    if links > 32 || path.as_os_str().as_bytes().starts_with(b"//") {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let mut parts = path.components();
    let mut current = PathBuf::from("/");
    if blocked.contains(&current) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    while let Some(part) = parts.next() {
        match part {
            Component::RootDir | Component::CurDir => continue,
            Component::ParentDir => {
                current.pop();
                continue;
            }
            Component::Normal(name) => current.push(name),
            Component::Prefix(_) => return Err(io::ErrorKind::InvalidInput.into()),
        }
        if blocked.iter().any(|mount| matches_mount(&current, mount)) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let meta = current.symlink_metadata()?;
        if meta.is_symlink() {
            let target = fs::read_link(&current)?;
            current.pop();
            current.push(target);
            if !parts.as_path().as_os_str().is_empty() {
                current.push(parts.as_path());
            }
            return walk(&current, blocked, links + 1);
        }
        if meta.is_file() {
            if !parts.as_path().as_os_str().is_empty()
                || path.as_os_str().as_bytes().ends_with(b"/")
            {
                return Err(io::ErrorKind::NotADirectory.into());
            }
            return Ok((current, Kind::File));
        }
        if !meta.is_dir() {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
    }
    Ok((current, Kind::Folder))
}

fn matches_mount(path: &Path, mount: &Path) -> bool {
    // Every component is visited. On typical macOS volumes /volumes and
    // /Volumes identify the same directory.
    if cfg!(target_os = "macos") {
        path.as_os_str().eq_ignore_ascii_case(mount.as_os_str())
    } else {
        path == mount
    }
}

#[cfg(target_os = "linux")]
fn blocked_mounts() -> io::Result<Vec<PathBuf>> {
    let maps = fs::read("/proc/self/mountinfo")?;
    let mut blocked = Vec::new();
    let mut local_root = false;
    for line in maps.split(|&b| b == b'\n').filter(|row| !row.is_empty()) {
        let mut fields = line.split(|&b| b == b' ');
        let mount = fields.nth(4).ok_or(io::ErrorKind::InvalidData)?;
        fields
            .find(|&s| s == b"-")
            .ok_or(io::ErrorKind::InvalidData)?;
        let fs = fields.next().ok_or(io::ErrorKind::InvalidData)?;
        // Network filesystems, autofs, arbitrary FUSE and pseudo-filesystems
        // like procfs are deliberately outside the local search surface.
        if matches!(
            fs,
            b"ext2"
                | b"ext3"
                | b"ext4"
                | b"xfs"
                | b"btrfs"
                | b"zfs"
                | b"f2fs"
                | b"tmpfs"
                | b"ramfs"
                | b"rootfs"
                | b"overlay"
                | b"squashfs"
                | b"erofs"
                | b"vfat"
                | b"exfat"
                | b"ntfs3"
                | b"iso9660"
                | b"udf"
                | b"bcachefs"
        ) {
            local_root |= mount == b"/";
        } else {
            blocked.push(mount_name(mount)?);
        }
    }
    if !local_root {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(blocked)
}

#[cfg(target_os = "linux")]
fn mount_name(raw: &[u8]) -> io::Result<PathBuf> {
    // mountinfo uses octal escapes for space, tab, newline and backslash.
    let mut name = Vec::with_capacity(raw.len());
    let mut bytes = raw.iter().copied();
    while let Some(c) = bytes.next() {
        name.push(if c == b'\\' {
            match [bytes.next(), bytes.next(), bytes.next()] {
                [Some(b'0'), Some(b'4'), Some(b'0')] => b' ',
                [Some(b'0'), Some(b'1'), Some(b'1')] => b'\t',
                [Some(b'0'), Some(b'1'), Some(b'2')] => b'\n',
                [Some(b'1'), Some(b'3'), Some(b'4')] => b'\\',
                _ => return Err(io::ErrorKind::InvalidData.into()),
            }
        } else {
            c
        });
    }
    Ok(OsString::from_vec(name).into())
}

#[cfg(target_os = "macos")]
fn blocked_mounts() -> io::Result<Vec<PathBuf>> {
    // Use the kernel's cached table (MNT_NOWAIT), never statfs on a user path.
    let count = unsafe { libc::getfsstat(std::ptr::null_mut(), 0, libc::MNT_NOWAIT) };
    if count <= 0 {
        return Err(io::Error::last_os_error());
    }
    let mut mounts = Vec::<libc::statfs>::with_capacity(count as usize + 8);
    let bytes = (mounts.capacity() * size_of::<libc::statfs>())
        .try_into()
        .map_err(|_| io::ErrorKind::InvalidData)?;
    // SAFETY: the buffer holds 'bytes' writable bytes of properly aligned records.
    let count = unsafe { libc::getfsstat(mounts.as_mut_ptr(), bytes, libc::MNT_NOWAIT) };
    if count <= 0 || count as usize >= mounts.capacity() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    // SAFETY: getfsstat initialized exactly this many records.
    unsafe { mounts.set_len(count as usize) };
    let mut blocked = vec![PathBuf::from("/net"), PathBuf::from("/Network/Servers")];
    for mount in mounts {
        if !mount.f_fstypename.map(|c| c as u8).starts_with(b"autofs\0")
            && mount.f_flags & libc::MNT_LOCAL as u32 != 0
            && mount.f_flags & libc::MNT_AUTOMOUNTED as u32 == 0
        {
            continue;
        }
        let bytes = mount.f_mntonname.map(|c| c as u8);
        let name =
            std::ffi::CStr::from_bytes_until_nul(&bytes).map_err(|_| io::ErrorKind::InvalidData)?;
        blocked.push(OsString::from_vec(name.to_bytes().to_vec()).into());
    }
    Ok(blocked)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn blocked_mounts() -> io::Result<Vec<PathBuf>> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn a_symlink_cannot_bypass_an_excluded_mount() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().canonicalize().unwrap();
        let fake_mount = dir.join("unreachable");
        symlink("unreachable", dir.join("alias")).unwrap();
        let result = walk(&dir.join("alias/file.txt"), &[fake_mount], 0);
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
    }

    #[test]
    fn local_links_and_loops() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().canonicalize().unwrap();
        fs::create_dir(dir.join("private")).unwrap();
        fs::write(dir.join("private/test.txt"), b"ok").unwrap();
        symlink("private", dir.join("alias")).unwrap();
        symlink("loop", dir.join("loop")).unwrap();
        assert_eq!(
            walk(&dir.join("alias/test.txt"), &[], 0).unwrap(),
            (dir.join("private/test.txt"), Kind::File)
        );
        assert!(walk(&dir.join("loop"), &[], 0).is_err());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn mount_table_preserves_literal_escapes() {
        assert_eq!(
            mount_name(br"/mnt/My\040Share\134040").unwrap(),
            Path::new(r"/mnt/My Share\040")
        );
    }
}
