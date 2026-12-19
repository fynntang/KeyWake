//! Local, filename-only search. All IO takes place on worker threads.
mod action;
mod scan;
#[cfg(windows)]
mod windows;
use keywake_location_platform::System;
use keywake_locations::{Kind, Provider};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{Arc, RwLock, mpsc},
};

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Scope {
    pub include: Vec<PathBuf>,
    pub exclude: Vec<PathBuf>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
pub struct Hit {
    pub path: PathBuf,
    pub dir: bool,
}

#[derive(Debug)]
pub enum Preview {
    Text(String),
    Image(Vec<u8>),
    Info(String),
}

pub struct Index {
    names: Arc<RwLock<Vec<Entry>>>,
    excluded: Vec<PathBuf>,
    native: bool,
    // Dropping the sender wakes the worker immediately.
    _stop: mpsc::Sender<()>,
}

#[derive(Clone)]
struct Entry {
    hit: Hit,
    name: String,
}
impl Entry {
    fn new(hit: Hit) -> Self {
        let name = hit
            .path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();
        Self { hit, name }
    }
}

fn key(path: &Path) -> PathBuf {
    if cfg!(windows) || cfg!(target_os = "macos") {
        PathBuf::from(path.to_string_lossy().to_lowercase())
    } else {
        path.to_owned()
    }
}

fn excluded(path: &Path, exclude: &[PathBuf]) -> bool {
    !exclude.is_empty() && {
        let normalized = key(path);
        exclude.iter().any(|root| normalized.starts_with(root))
    }
}

// System.inspect validates drive mappings, recall attributes and each ancestor.
// Also refuse local symlinks (including hydrated reparse points on Windows).
fn local(path: &Path) -> Option<Kind> {
    let kind = System.inspect(path);
    if !matches!(kind, Kind::Folder | Kind::File)
        || path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return None;
    }
    for ancestor in path.ancestors() {
        if !safe_metadata(&ancestor.symlink_metadata().ok()?) {
            return None;
        }
    }
    Some(kind)
}
fn safe_metadata(m: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use ::windows::Win32::Storage::FileSystem::*;
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes()
            & (FILE_ATTRIBUTE_REPARSE_POINT
                | FILE_ATTRIBUTE_OFFLINE
                | FILE_ATTRIBUTE_RECALL_ON_OPEN
                | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS)
                .0
            != 0
        {
            return false;
        }
    }
    m.is_dir() || m.is_file()
}

pub fn valid_root(path: &Path) -> bool {
    path.parent().is_some() && local(path) == Some(Kind::Folder)
}

impl Index {
    /// `cache` is a private JSON file. With defaults disabled the OS search
    /// catalog and user folders are never consulted, including on cache load.
    pub fn new(cache: PathBuf, scope: Scope, defaults: bool) -> Self {
        let names = Arc::new(RwLock::new(Vec::new()));
        let (stop, rx) = mpsc::channel();
        let excluded: Vec<_> = scope.exclude.iter().map(|p| key(p)).collect();
        let thread_names = names.clone();
        let skip = excluded.clone();
        let _ = std::thread::Builder::new()
            .name("file-catalog".into())
            .spawn(move || scan::run(cache, scope.include, defaults, skip, thread_names, rx));
        Self {
            names,
            excluded,
            native: defaults,
            _stop: stop,
        }
    }

    /// Run on a worker. Validate only the best matches, never read file content.
    pub fn search(&self, query: &str) -> Vec<Hit> {
        let q = query.trim().to_lowercase();
        if q.is_empty() || q.len() > 512 || q.contains(['/', '\\', '\0']) {
            return vec![];
        }
        let mut candidates = Vec::new();
        if self.native {
            for path in native_paths(&q) {
                if !excluded(&path, &self.excluded) {
                    let item = Entry::new(Hit { path, dir: false });
                    if item.name.contains(&q) {
                        candidates.push(item);
                    }
                }
            }
        }
        let names = self.names.read().unwrap();
        let mut best: Vec<_> = candidates
            .iter()
            .chain(names.iter())
            .filter(|e| e.name.contains(&q))
            .map(|e| {
                (
                    (
                        e.name != q,
                        !e.name.starts_with(&q),
                        e.name.len(),
                        &e.name,
                        &e.hit.path,
                    ),
                    e,
                )
            })
            .collect();
        if best.len() > 96 {
            best.select_nth_unstable_by_key(96, |(rank, _)| *rank);
            best.truncate(96);
        }
        best.sort_unstable_by_key(|(rank, _)| *rank);
        let paths: Vec<_> = best.into_iter().map(|(_, e)| e.hit.path.clone()).collect();
        drop(names);
        let mut seen = HashSet::new();
        paths
            .into_iter()
            .filter(|p| seen.insert(key(p)))
            .filter_map(|path| {
                let dir = local(&path)? == Kind::Folder;
                Some(Hit { path, dir })
            })
            .take(20)
            .collect()
    }
}

#[cfg(windows)]
fn native_paths(q: &str) -> Vec<PathBuf> {
    windows::find(q).unwrap_or_default()
}

#[cfg(target_os = "macos")]
fn native_paths(q: &str) -> Vec<PathBuf> {
    use std::{
        io::{BufRead, BufReader},
        os::unix::ffi::OsStringExt,
        process::{Command, Stdio},
    };
    if !q.chars().all(|c| c.is_alphanumeric() || " -_.".contains(c)) {
        return vec![];
    }
    let Ok(mut child) = Command::new("/usr/bin/mdfind")
        .arg("-0")
        .arg(format!("kMDItemFSName == '*{q}*'cd"))
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return vec![];
    };
    let paths = BufReader::new(child.stdout.take().unwrap())
        .split(0)
        .take(64)
        .map_while(Result::ok)
        .map(|s| PathBuf::from(std::ffi::OsString::from_vec(s)))
        .collect();
    let _ = child.kill();
    let _ = child.wait();
    paths
}
#[cfg(not(any(windows, target_os = "macos")))]
fn native_paths(_: &str) -> Vec<PathBuf> {
    vec![]
}

#[cfg(test)]
mod tests;
