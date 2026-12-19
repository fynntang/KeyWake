//! Metadata shared by locally installed plugins and market listings.
use keywake_i18n::Lang;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, path::Path};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Release {
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    pub changes: BTreeMap<String, String>,
}

impl Release {
    /// Prefer the selected locale, then another nonempty supplied note.
    pub fn notes(&self, lang: Lang) -> &str {
        [lang.code(), "zh", "en"]
            .into_iter()
            .filter_map(|code| self.changes.get(code))
            .chain(self.changes.values())
            .map(|note| note.trim())
            .find(|note| !note.is_empty())
            .unwrap_or_default()
    }
}

// A supported ZIP contains at most 512 entries, each up to 16 components.
// Manual installations get the same bound even with implicit directories.
const DEPTH: usize = 16;
const ENTRIES: usize = 512 * DEPTH;

fn linked(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    metadata.is_symlink()
}

/// Sum the logical lengths of installed runtime files at scan time. A failed
/// or incomplete scan has no known size, so never display a partial total.
pub fn size(dir: &Path) -> Option<u64> {
    let root = dir.symlink_metadata().ok()?;
    if !root.is_dir() || linked(&root) {
        return None;
    }
    let mut remaining = ENTRIES;
    sum(dir, DEPTH, &mut remaining)
}

fn sum(dir: &Path, depth: usize, remaining: &mut usize) -> Option<u64> {
    let mut bytes = 0u64;
    for entry in fs::read_dir(dir).ok()? {
        *remaining = remaining.checked_sub(1)?;
        let entry = entry.ok()?;
        let name = entry.file_name();
        if ["data", "cache", "history", "history.json", "draft.json"]
            .into_iter()
            .any(|skip| name.eq_ignore_ascii_case(skip))
        {
            continue;
        }
        // DirEntry::metadata does not follow symlinks. Junctions and other
        // Windows reparse points are excluded explicitly as well.
        let meta = entry.metadata().ok()?;
        if linked(&meta) {
            continue;
        }
        let next = depth.checked_sub(1)?;
        if meta.is_file() {
            bytes = bytes.checked_add(meta.len())?;
        } else if meta.is_dir() {
            bytes = bytes.checked_add(sum(&entry.path(), next, remaining)?)?;
        }
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_keep_locales_and_allow_undated_entries() {
        let raw = r#"{"version":"0.2","changes":{"en":"Open files","zh":"打开文件"}}"#;
        let mut item: Release = serde_json::from_str(raw).unwrap();
        assert_eq!(item.notes(Lang::Zh), "打开文件");
        assert_eq!(item.notes(Lang::En), "Open files");
        assert_eq!(item.date, None);
        item.changes.insert("en".into(), "  ".into());
        assert_eq!(item.notes(Lang::En), "打开文件");
        item.changes.clear();
        assert!(item.notes(Lang::Zh).is_empty());
        item.date = Some("2026-01-02".into());
        let value = serde_json::to_value(&item).unwrap();
        assert_eq!(serde_json::from_value::<Release>(value).unwrap(), item);
    }

    #[test]
    fn size_counts_runtime_files_without_links_or_user_data() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("kw-size-{}-{nonce}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let dir = root.join("sample");
        fs::create_dir(&dir).unwrap();
        for folder in ["assets", "data", "CACHE", "history"] {
            let sub = dir.join(folder);
            fs::create_dir(&sub).unwrap();
            fs::write(sub.join("file"), b"four").unwrap();
        }
        fs::write(dir.join("sample.exe"), b"one").unwrap();
        fs::write(dir.join("history.json"), b"ignored").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            symlink("sample.exe", dir.join("link")).unwrap();
            symlink("..", dir.join("loop")).unwrap();
            assert_eq!(size(&dir.join("loop")), None);
        }
        assert_eq!(size(&dir), Some(7));
        assert_eq!(size(&dir.join("sample.exe")), None);
        assert_eq!(size(&dir.join("missing")), None);
        let mut few = 1;
        assert_eq!(sum(&dir, DEPTH, &mut few), None);
        let mut entries = ENTRIES;
        assert_eq!(sum(&dir, 1, &mut entries), None);
        fs::remove_dir_all(root).unwrap();
    }
}
