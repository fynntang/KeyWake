//! On-device clipboard history. No clipboard APIs are called by this crate.
mod picture;
mod protection;
mod storage;
pub use picture::Picture;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs::File,
    path::{Path, PathBuf},
    time::SystemTime,
};
pub use storage::{legacy, migrate};

pub const MAX_TEXT: usize = 64 * 1024;
pub const MAX_FILES: usize = 64;
pub const MAX_COUNT: usize = 500;
pub const RETENTION_DAYS: [u8; 5] = [1, 3, 7, 14, 30];
const MAX_BYTES: usize = 12 * 1024 * 1024;

fn now() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Preferences {
    pub enabled: bool,
    pub days: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Invalid,
    TooLarge,
    Incompatible,
    Busy,
    InUse,
    Storage,
    Damaged,
    Unavailable,
}

pub type Result<T> = std::result::Result<T, Error>;

/// Ask about exclusions before requesting the actual payload, including for
/// delayed-rendered clipboard formats. Malformed opt-in flags fail closed.
pub fn permitted(exclude: bool, history: Option<u32>, cloud: Option<u32>) -> bool {
    !exclude && history.is_none_or(|v| v == 1) && cloud.is_none_or(|v| v == 1)
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Content {
    Text(String),
    Files(Vec<String>),
    Image(Picture),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    All,
    Text,
    Images,
    Files,
    Favorites,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Clip {
    pub id: u64,
    pub content: Content,
    pub favorite: bool,
    pub time: u64,
}

impl Clip {
    pub fn matches(&self, filter: Filter, query: &str) -> bool {
        let matches = match filter {
            Filter::All => true,
            Filter::Favorites => self.favorite,
            Filter::Text => matches!(self.content, Content::Text(_)),
            Filter::Images => matches!(self.content, Content::Image(_)),
            Filter::Files => matches!(self.content, Content::Files(_)),
        };
        let q = query.trim();
        matches
            && (q.is_empty()
                || match &self.content {
                    Content::Text(s) => s.to_lowercase().contains(&q.to_lowercase()),
                    Content::Files(paths) => paths
                        .iter()
                        .any(|s| s.to_lowercase().contains(&q.to_lowercase())),
                    Content::Image(img) => format!("{}×{}", img.width, img.height).contains(q),
                })
    }
}

impl Content {
    fn size(&self) -> usize {
        match self {
            Self::Text(s) => s.len(),
            Self::Files(paths) => paths.iter().map(String::len).sum(),
            Self::Image(img) => img.png.len(),
        }
    }

    fn validate(&self) -> Result<()> {
        match self {
            Self::Text(s) if s.trim().is_empty() || s.contains('\0') => Err(Error::Invalid),
            Self::Files(p)
                if p.is_empty()
                    || p.iter()
                        .any(|s| s.is_empty() || s.contains(['\0', '\r', '\n'])) =>
            {
                Err(Error::Invalid)
            }
            Self::Files(p) if p.len() > MAX_FILES => Err(Error::TooLarge),
            Self::Image(img) => img.validate(),
            _ if self.size() > MAX_TEXT => Err(Error::TooLarge),
            _ => Ok(()),
        }
    }
}

/// Implementations must check privacy flags while holding the clipboard lock,
/// before materializing any clipboard payload. A busy board may be retried.
pub trait Backend {
    fn sequence(&self) -> Result<u32>;
    fn read(&self) -> Result<Option<Content>>;
    fn write(&self, content: &Content) -> Result<()>;
}

pub struct History {
    dir: PathBuf,
    days: u8,
    items: Vec<Clip>,
    recording: Option<(File, u32)>,
}

impl History {
    pub fn load(dir: &Path) -> Result<Self> {
        Self::with_days(dir, 7)
    }

    pub fn with_days(dir: &Path, days: u8) -> Result<Self> {
        Self::load_at(dir, days, now())
    }

    fn load_at(dir: &Path, days: u8, timestamp: u64) -> Result<Self> {
        if !RETENTION_DAYS.contains(&days) {
            return Err(Error::Invalid);
        }
        let mut history = Self {
            dir: dir.to_path_buf(),
            days,
            items: storage::read(dir)?.items,
            recording: None,
        };
        history.expire_at(timestamp)?;
        Ok(history)
    }

    pub fn apply(&mut self, prefs: Preferences, backend: Option<&dyn Backend>) -> Result<()> {
        if !prefs.enabled {
            self.pause();
        }
        self.set_days_at(prefs.days, now())?;
        if prefs.enabled {
            self.start(backend.ok_or(Error::Unavailable)?)?;
        }
        Ok(())
    }

    pub fn days(&self) -> u8 {
        self.days
    }

    fn set_days_at(&mut self, days: u8, timestamp: u64) -> Result<()> {
        if !RETENTION_DAYS.contains(&days) {
            return Err(Error::Invalid);
        }
        self.expire_at(timestamp)?;
        self.days = days;
        self.expire_at(timestamp)?;
        Ok(())
    }

    pub fn expire(&mut self) -> Result<bool> {
        self.expire_at(now())
    }

    fn expire_at(&mut self, timestamp: u64) -> Result<bool> {
        let ttl = u64::from(self.days()) * 86_400;
        let expired = |item: &Clip| timestamp.saturating_sub(item.time) >= ttl;
        if !self.items.iter().any(expired) {
            return Ok(false);
        }
        self.commit(|doc| {
            doc.items.retain(|item| !expired(item));
            Ok(())
        })?;
        Ok(true)
    }

    pub fn items(&self) -> &[Clip] {
        &self.items
    }

    pub fn refresh(&mut self) -> Result<()> {
        let read = storage::read(&self.dir);
        self.items = self.check_storage(read)?.items;
        self.expire()?;
        Ok(())
    }

    fn check_storage<T>(&mut self, result: Result<T>) -> Result<T> {
        if matches!(
            result,
            Err(Error::Damaged | Error::Storage | Error::Unavailable)
        ) {
            self.pause();
            self.items.clear();
        }
        result
    }

    pub fn recording(&self) -> bool {
        self.recording.is_some()
    }

    /// Starting or resuming takes only a sequence baseline, never the old value.
    pub fn start(&mut self, backend: &dyn Backend) -> Result<()> {
        if !self.recording() {
            let handle = storage::lock(&self.dir, "record.lock")?;
            // A prior disk failure may have paused this instance. Validate
            // the current file again before accessing the sequence counter.
            self.refresh()?;
            self.recording = Some((handle, backend.sequence()?));
        }
        Ok(())
    }

    pub fn pause(&mut self) {
        self.recording = None;
    }

    pub fn poll(&mut self, backend: &dyn Backend) -> Result<bool> {
        let Some((_, last)) = &mut self.recording else {
            return Ok(false);
        };
        let seq = backend.sequence()?;
        if seq == *last {
            return Ok(false);
        }
        let value = backend.read();
        if matches!(value, Err(Error::Busy)) {
            return Ok(false);
        }
        *last = seq;
        let Some(content) = value? else {
            return Ok(false);
        };
        content.validate()?;
        self.commit(|doc| {
            let mut item = if let Some(i) = doc.items.iter().position(|r| r.content == content) {
                doc.items.remove(i)
            } else {
                let id = doc.next_id;
                doc.next_id = id.checked_add(1).ok_or(Error::TooLarge)?;
                Clip {
                    id,
                    content,
                    favorite: false,
                    time: 0,
                }
            };
            item.time = now();
            doc.items.insert(0, item);
            let mut bytes: usize = doc.items.iter().map(|r| r.content.size()).sum();
            while doc.items.len() > MAX_COUNT || bytes > MAX_BYTES {
                let i = doc
                    .items
                    .iter()
                    .rposition(|c| !c.favorite)
                    .filter(|&i| i != 0)
                    .ok_or(Error::TooLarge)?;
                bytes -= doc.items.remove(i).content.size();
            }
            Ok(())
        })?;
        Ok(true)
    }

    pub fn favorite(&mut self, id: u64) -> Result<()> {
        self.commit(|doc| {
            let item = doc
                .items
                .iter_mut()
                .find(|c| c.id == id)
                .ok_or(Error::Invalid)?;
            item.favorite = !item.favorite;
            Ok(())
        })
    }

    pub fn delete(&mut self, ids: &[u64]) -> Result<()> {
        self.commit(|doc| {
            doc.items.retain(|c| !ids.contains(&c.id));
            Ok(())
        })
    }

    pub fn clear(&mut self, include_favorites: bool) -> Result<()> {
        self.commit(|doc| {
            doc.items.retain(|c| !include_favorites && c.favorite);
            Ok(())
        })
    }

    /// Order follows the user's selection, even when a new clip arrives.
    pub fn copy(&mut self, ids: &[u64], backend: &dyn Backend) -> Result<()> {
        if ids.is_empty() || ids.len() > MAX_COUNT {
            return Err(Error::Invalid);
        }
        let rows = ids
            .iter()
            .map(|id| {
                self.items
                    .iter()
                    .find(|c| c.id == *id)
                    .map(|c| &c.content)
                    .ok_or(Error::Invalid)
            })
            .collect::<Result<Vec<_>>>()?;
        let combined;
        let content = if rows.len() == 1 {
            rows[0]
        } else if rows.iter().all(|r| matches!(r, Content::Files(_))) {
            let mut paths = vec![];
            let mut seen = HashSet::new();
            for row in rows {
                if let Content::Files(files) = row {
                    for p in files {
                        if seen.insert(p) {
                            paths.push(p.clone());
                        }
                    }
                }
            }
            combined = Content::Files(paths);
            combined.validate()?;
            &combined
        } else {
            let mut lines = vec![];
            for row in rows {
                match row {
                    Content::Text(s) => lines.push(s.as_str()),
                    Content::Files(paths) => lines.extend(paths.iter().map(String::as_str)),
                    Content::Image(_) => return Err(Error::Incompatible),
                }
            }
            combined = Content::Text(lines.join("\r\n"));
            &combined
        };
        backend.write(content)?;
        if let Some((_, last)) = &mut self.recording {
            *last = backend.sequence()?;
        }
        Ok(())
    }
}

#[cfg(all(test, windows))]
mod tests;

#[cfg(all(test, not(windows)))]
#[test]
fn no_plaintext_fallback_on_platforms_without_protection() {
    let dir = tempfile::tempdir().unwrap();
    assert!(matches!(History::load(dir.path()), Err(Error::Unavailable)));
    assert_eq!(migrate(dir.path()), Err(Error::Unavailable));
    assert_eq!(dir.path().read_dir().unwrap().count(), 0);
}
