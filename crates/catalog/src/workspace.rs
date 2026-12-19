//! A plugin's data, config and cache all live under the same verified leaf.
use super::{BUNDLED, valid_id, valid_segment};
use std::{
    fs,
    io::{self, Write},
    path::{Component, Path, PathBuf},
};

const OWNER: &str = ".keywake-owner";

pub fn path(root: &Path, id: &str) -> Option<PathBuf> {
    match id.split('/').collect::<Vec<_>>().as_slice() {
        [_, _, _] if id == BUNDLED => Some(root.join("scratchpad")),
        [a, b, c] if valid_segment(a) && valid_segment(b) && valid_id(c) => Some(
            root.join(if a.starts_with("dev-") {
                "dev-plugins"
            } else {
                "plugins"
            })
            .join(id),
        ),
        _ => None,
    }
}

pub(crate) fn plain_dir(p: &Path) -> bool {
    let Ok(m) = p.symlink_metadata() else {
        return false;
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    m.is_dir() && !m.is_symlink()
}

pub fn safe_root(root: &Path) -> bool {
    root.is_absolute()
        && root.parent().is_some()
        && !root
            .components()
            .any(|part| matches!(part, Component::ParentDir))
        && root.ancestors().all(plain_dir)
}

pub fn owned(dir: &Path, id: &str) -> bool {
    let tag = dir.join(OWNER);
    let Ok(m) = tag.symlink_metadata() else {
        return false;
    };
    m.is_file()
        && !m.is_symlink()
        && m.len() == id.len() as u64
        && fs::read(tag).is_ok_and(|v| v == id.as_bytes())
}

pub fn prepare(root: &Path, id: &str) -> io::Result<PathBuf> {
    let fail = || io::Error::from(io::ErrorKind::InvalidInput);
    let leaf = path(root, id).ok_or_else(fail)?;
    if !safe_root(root) {
        return Err(fail());
    }
    let mut dir = root.to_owned();
    for part in leaf.strip_prefix(root).map_err(|_| fail())? {
        dir.push(part);
        if !dir.try_exists()? {
            fs::create_dir(&dir)?;
        }
        if !plain_dir(&dir) {
            return Err(fail());
        }
    }
    if dir.join(OWNER).try_exists()? {
        if !owned(&dir, id) {
            return Err(fail());
        }
    } else if fs::read_dir(&dir)?.next().is_none() {
        fs::File::create_new(dir.join(OWNER))?.write_all(id.as_bytes())?;
    }
    // Existing nonempty legacy folders remain readable but are not silently
    // claimed. Their ownership is checked separately before any removal.
    for part in ["config", "cache"] {
        let sub = dir.join(part);
        if sub.try_exists()? && !plain_dir(&sub) {
            return Err(fail());
        }
    }
    Ok(dir)
}
