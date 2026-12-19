//! Incremental breadth-first snapshots. Re-read changed directories only.
//! A periodic full pass repairs missed or coarse filesystem timestamps.
use super::*;
use keywake_locations::Shortcut;
use std::{
    collections::{HashMap, VecDeque},
    fs,
    time::{Duration, SystemTime},
};

const MAX_ITEMS: usize = 60_000;
const MAX_CACHE: u64 = 24 * 1024 * 1024;
struct Folder {
    modified: Option<SystemTime>,
    items: Vec<Entry>,
}

fn save(path: &Path, entries: &[Entry]) {
    let Some(parent) = path.parent() else { return };
    if !valid_root(parent) {
        return;
    }
    let Ok(mut temp) = tempfile::NamedTempFile::new_in(parent) else {
        return;
    };
    let hits: Vec<_> = entries.iter().map(|e| &e.hit).collect();
    if serde_json::to_writer(&mut temp, &hits).is_ok() {
        let _ = temp.persist(path);
    }
}

fn load(cache: &Path, roots: &[PathBuf], skip: &[PathBuf]) -> Vec<Entry> {
    if local(cache) != Some(Kind::File) || !cache.metadata().is_ok_and(|m| m.len() <= MAX_CACHE) {
        return vec![];
    }
    fs::read(cache)
        .ok()
        .and_then(|b| serde_json::from_slice::<Vec<Hit>>(&b).ok())
        .unwrap_or_default()
        .into_iter()
        .take(MAX_ITEMS)
        .filter(|h| roots.iter().any(|r| h.path.starts_with(r)) && !excluded(&h.path, skip))
        .map(Entry::new)
        .collect()
}

fn read(dir: &Path, skip: &[PathBuf], budget: usize, stop: &mpsc::Receiver<()>) -> Vec<Entry> {
    let mut items = Vec::new();
    let Ok(list) = fs::read_dir(dir) else {
        return items;
    };
    for child in list.take(budget).flatten() {
        if stop
            .try_recv()
            .is_err_and(|e| e == mpsc::TryRecvError::Disconnected)
        {
            break;
        }
        let path = child.path();
        if excluded(&path, skip) || child.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        let Ok(meta) = child.metadata() else { continue };
        if !safe_metadata(&meta) {
            continue;
        }
        #[cfg(windows)]
        {
            use ::windows::Win32::Storage::FileSystem::{
                FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_SYSTEM,
            };
            use std::os::windows::fs::MetadataExt;
            if meta.file_attributes() & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM).0 != 0 {
                continue;
            }
        }
        items.push(Entry::new(Hit {
            path,
            dir: meta.is_dir(),
        }));
    }
    items
}

pub(super) fn run(
    cache: PathBuf,
    mut roots: Vec<PathBuf>,
    defaults: bool,
    mut skip: Vec<PathBuf>,
    names: Arc<RwLock<Vec<Entry>>>,
    stop: mpsc::Receiver<()>,
) {
    if defaults {
        roots.extend(
            [Shortcut::Desktop, Shortcut::Documents, Shortcut::Downloads]
                .into_iter()
                .filter_map(|s| System.known(s)),
        );
    }
    skip.push(key(&cache));
    roots.retain(|p| !excluded(p, &skip) && valid_root(p));
    let cached = load(&cache, &roots, &skip);
    let mut first = cached.is_empty();
    *names.write().unwrap() = cached;
    let mut previous = HashMap::<PathBuf, Folder>::new();
    let mut round = 0u32;
    loop {
        let mut queue: VecDeque<_> = roots.iter().cloned().map(|p| (p, 0usize)).collect();
        let mut current = HashMap::new();
        let mut count = 0;
        let mut dirty = round == 0;
        while let Some((path, depth)) = queue.pop_front() {
            if stop
                .try_recv()
                .is_err_and(|e| e == mpsc::TryRecvError::Disconnected)
            {
                return;
            }
            if count >= MAX_ITEMS || current.len() >= 5000 {
                break;
            }
            if current.contains_key(&path) || !valid_root(&path) {
                continue;
            }
            let modified = path.metadata().and_then(|m| m.modified()).ok();
            let folder = match previous.remove(&path) {
                Some(f)
                    if !round.is_multiple_of(20)
                        && modified.is_some()
                        && f.modified == modified
                        && f.items.len() < MAX_ITEMS - count =>
                {
                    f
                }
                old => {
                    let items = read(&path, &skip, MAX_ITEMS - count, &stop);
                    dirty |= old.is_none_or(|f| {
                        !f.items
                            .iter()
                            .map(|e| &e.hit)
                            .eq(items.iter().map(|e| &e.hit))
                    });
                    Folder { modified, items }
                }
            };
            if first {
                names.write().unwrap().extend_from_slice(&folder.items);
            }
            count += folder.items.len();
            if depth < 16 {
                queue.extend(
                    folder
                        .items
                        .iter()
                        .filter(|e| {
                            e.hit.dir
                                && !matches!(
                                    e.name.as_str(),
                                    "node_modules" | "target" | "__pycache__"
                                )
                        })
                        .map(|e| (e.hit.path.clone(), depth + 1)),
                );
            }
            current.insert(path, folder);
            if current.len().is_multiple_of(64) {
                std::thread::sleep(Duration::from_millis(8))
            }
        }
        if dirty || !previous.is_empty() {
            let entries: Vec<_> = current
                .values()
                .flat_map(|f| f.items.iter().cloned())
                .collect();
            if stop
                .try_recv()
                .is_err_and(|e| e == mpsc::TryRecvError::Disconnected)
            {
                return;
            }
            *names.write().unwrap() = entries.clone();
            save(&cache, &entries);
        }
        first = false;
        previous = current;
        round = round.wrapping_add(1);
        let delay = if cfg!(test) {
            Duration::from_millis(80)
        } else {
            // Avoid constantly walking thousands of ancestor handles on a large tree.
            Duration::from_secs(3 + previous.len() as u64 / 160)
        };
        if stop.recv_timeout(delay) != Err(mpsc::RecvTimeoutError::Timeout) {
            return;
        }
    }
}
