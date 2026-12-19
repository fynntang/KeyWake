use super::*;
use crate::paths::valid_part;
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    io::{Cursor, Read},
};
use zip::ZipArchive;

const MIB: u64 = 1024 * 1024;

pub(super) fn extract(bytes: &[u8], dir: &Path, executable: &str) -> Check {
    let mut archive = ZipArchive::new(Cursor::new(bytes)).map_err(|_| ZIP)?;
    if archive.len() > 512 {
        return Err(LIMITS);
    }
    if archive.has_duplicate_names() {
        return Err(PATH);
    }
    archive.validate_header_consistency().map_err(|_| ZIP)?;

    let mut remaining = 128 * MIB;
    let mut dirs = BTreeSet::new();
    let mut files = BTreeMap::new();
    let mut explicit = HashSet::new();
    for index in 0..archive.len() {
        let item = archive.by_index_data(index).map_err(|_| ZIP)?;
        let name = item.name().map_err(|_| PATH)?;
        let folder = item.is_dir();
        let mode = item.unix_mode().unwrap_or_default() & 0o170000;
        if name.as_bytes() != item.name_raw()
            || item.is_symlink()
            || item.external_attributes() & 0x400 != 0 // FILE_ATTRIBUTE_REPARSE_POINT
            || (mode != 0 && mode != if folder { 0o040000 } else { 0o100000 })
        {
            return Err(PATH);
        }
        if item.encrypted() || (folder && item.size() != 0) {
            return Err(ZIP);
        }
        let path = name.strip_suffix('/').unwrap_or(&name);
        if path.len() > 512 || path.split('/').count() > 16 {
            return Err(LIMITS);
        }
        if !path.split('/').all(valid_part) || !explicit.insert(path.to_uppercase()) {
            return Err(PATH);
        }
        // Count bytes even for resources that aren't referenced by the manifest.
        remaining = remaining.checked_sub(item.size()).ok_or(LIMITS)?;
        if (path == "plugin.json" && item.size() > MIB / 4)
            || (path.starts_with("locales/") && item.size() > MIB)
        {
            return Err(LIMITS);
        }
        for (i, _) in path.match_indices('/') {
            dirs.insert(path[..i].to_owned());
        }
        if folder {
            dirs.insert(path.to_owned());
        } else {
            files.insert(path.to_owned(), index);
        }
    }
    // Include implicit directories, e.g. X/a and x/b cannot share a parent,
    // and a file must never become another entry's parent.
    let mut names = HashSet::new();
    if !dirs
        .iter()
        .chain(files.keys())
        .all(|p| names.insert(p.to_uppercase()))
    {
        return Err(PATH);
    }
    if !files.contains_key("plugin.json") || !files.contains_key(executable) {
        return Err(MANIFEST);
    }
    for folder in dirs {
        fs::create_dir(dir.join(folder)).map_err(|_| WRITE)?;
    }
    for (name, index) in files {
        let item = archive.by_index(index).map_err(|_| ZIP)?;
        let size = item.size();
        let path = dir.join(&name);
        let mut output = fs::File::create_new(&path).map_err(|_| WRITE)?;
        // Never trust uncompressed sizes, including when a header reports zero.
        let count = io::copy(&mut item.take(size + 1), &mut output).map_err(|err| {
            if err.raw_os_error().is_some() {
                WRITE
            } else {
                ZIP
            }
        })?;
        if count != size {
            return Err(ZIP);
        }
        if name.starts_with("locales/") && name.ends_with(".json") {
            let text = fs::read_to_string(path).map_err(|_| MANIFEST)?;
            serde_json::from_str::<BTreeMap<String, String>>(text.trim_start_matches('\u{feff}'))
                .map_err(|_| MANIFEST)?;
        }
    }
    Ok(())
}
