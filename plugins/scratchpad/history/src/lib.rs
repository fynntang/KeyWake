//! Daily page revisions and manual snapshots share a bounded local history.
mod draft;
pub use draft::{Draft, Save};
use jiff::{Timestamp, civil::DateTime, tz::TimeZone};
use serde::{Deserialize, Serialize};
use std::{
    cmp::Reverse,
    fs::{self, File, TryLockError},
    io::{self, ErrorKind, Read, Write},
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};
use tempfile::NamedTempFile;

const LIMIT: usize = 50;
const ENTRY_BYTES: usize = 128 * 1024;
const MAX_BYTES: usize = LIMIT * (ENTRY_BYTES + 1) + 2;
const FILE: &str = "history.json";

pub fn timestamp() -> u64 {
    Timestamp::now().as_second().max(0) as u64
}

fn instant(seconds: u64) -> Option<Timestamp> {
    Timestamp::from_second(seconds.try_into().ok()?).ok()
}

fn local(seconds: u64, zone: &TimeZone) -> Option<DateTime> {
    Some(zone.to_datetime(instant(seconds)?))
}

pub fn same_day(a: u64, b: u64) -> bool {
    let zone = TimeZone::system();
    local(a, &zone)
        .zip(local(b, &zone))
        .is_some_and(|(a, b)| a.date() == b.date())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub text: String,
    pub results: Vec<Option<String>>,
    pub saved_at: u64,
    // Existing records have no page ID and remain independent snapshots.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    page: Option<String>,
}

impl Entry {
    pub fn automatic(&self) -> bool {
        self.page.is_some()
    }

    pub fn day(&self) -> String {
        self.format("%Y-%m-%d")
    }

    pub fn clock(&self) -> String {
        self.format("%H:%M")
    }

    pub fn label(&self) -> String {
        self.format("%Y-%m-%d %H:%M")
    }

    fn format(&self, format: &str) -> String {
        local(self.saved_at, &TimeZone::system())
            .map(|dt| dt.strftime(format).to_string())
            .unwrap_or_default()
    }

    fn valid(&self) -> bool {
        if self.text.is_empty()
            || self.page.as_ref().is_some_and(String::is_empty)
            || self.results.len() != self.text.split('\n').count()
            || instant(self.saved_at).is_none()
        {
            return false;
        }
        let raw = self.text.len()
            + self.page.as_ref().map_or(0, String::len)
            + self
                .results
                .iter()
                .flatten()
                .map(String::len)
                .sum::<usize>();
        // Small entries fit even if every byte is escaped as \uXXXX. Avoid
        // serializing them again just to measure them on every autosave.
        raw <= ENTRY_BYTES
            && (raw * 6 + self.results.len() * 5 + 128 <= ENTRY_BYTES
                || serde_json::to_vec(self).is_ok_and(|data| data.len() <= ENTRY_BYTES))
    }
}

pub struct History {
    dir: PathBuf,
    entries: Vec<Entry>,
}

impl History {
    /// For writes only. edit() reads the current file once under its lock.
    pub fn writer(dir: &Path) -> Self {
        Self {
            dir: dir.to_owned(),
            entries: Vec::new(),
        }
    }

    pub fn load(dir: &Path) -> (Self, bool) {
        let result = read(dir, &TimeZone::system());
        let failed = result.is_err();
        (
            Self {
                dir: dir.to_owned(),
                entries: result.unwrap_or_default(),
            },
            failed,
        )
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn save(&mut self, text: &str, results: Vec<Option<String>>) -> bool {
        self.record(None, text, results, timestamp())
    }

    /// edited_at is the time of the edit, even when flushing after midnight.
    pub fn autosave(
        &mut self,
        page: &str,
        text: &str,
        results: Vec<Option<String>>,
        edited_at: u64,
    ) -> bool {
        self.record(Some(page), text, results, edited_at)
    }

    fn record(
        &mut self,
        page: Option<&str>,
        text: &str,
        results: Vec<Option<String>>,
        saved_at: u64,
    ) -> bool {
        if text.len() > ENTRY_BYTES || page.is_some_and(|p| p.len() > ENTRY_BYTES) {
            return false;
        }
        let entry = Entry {
            text: text.into(),
            results,
            saved_at,
            page: page.map(str::to_owned),
        };
        if !entry.valid() {
            return false;
        }
        self.edit(|entries, zone| {
            let day = local(saved_at, zone).map(|dt| dt.date());
            let matches = |e: &Entry| {
                e.page == entry.page
                    && (entry.automatic() || (e.text == entry.text && e.results == entry.results))
                    && local(e.saved_at, zone).map(|dt| dt.date()) == day
            };
            // A delayed flush cannot overwrite a newer revision of this page.
            if entry.automatic() && entries.iter().any(|e| e.saved_at > saved_at && matches(e)) {
                return false;
            }
            entries.retain(|e| !matches(e));
            // Insert before ties, so two saves within a second keep edit order.
            let index = entries.partition_point(|e| {
                (local(e.saved_at, zone).map(|dt| dt.date()), e.saved_at) > (day, saved_at)
            });
            entries.insert(index, entry);
            entries.truncate(LIMIT);
            true
        })
        .is_ok()
    }

    pub fn clear(&mut self) -> bool {
        self.edit(|entries, _| {
            entries.clear();
            true
        })
        .is_ok()
    }

    fn edit(&mut self, change: impl FnOnce(&mut Vec<Entry>, &TimeZone) -> bool) -> io::Result<()> {
        let zone = TimeZone::system();
        let _lock = acquire(&self.dir, "history.lock")?;
        let mut entries = read(&self.dir, &zone)?;
        if change(&mut entries, &zone) {
            let mut temp = NamedTempFile::new_in(&self.dir)?;
            temp.write_all(&serde_json::to_vec(&entries)?)?;
            temp.persist(self.dir.join(FILE))?;
        }
        self.entries = entries;
        Ok(())
    }
}

fn read(dir: &Path, zone: &TimeZone) -> io::Result<Vec<Entry>> {
    let file = match File::open(dir.join(FILE)) {
        Ok(file) => file,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut data = Vec::new();
    file.take(MAX_BYTES as u64 + 1).read_to_end(&mut data)?;
    if data.len() > MAX_BYTES {
        return Err(ErrorKind::InvalidData.into());
    }
    let mut entries: Vec<Entry> = serde_json::from_slice(&data)?;
    if entries.len() > LIMIT || !entries.iter().all(Entry::valid) {
        return Err(ErrorKind::InvalidData.into());
    }
    // Legacy files can be out of order. Keep ties stable across reloads.
    entries
        .sort_by_cached_key(|e| Reverse((local(e.saved_at, zone).map(|dt| dt.date()), e.saved_at)));
    Ok(entries)
}

fn acquire(dir: &Path, name: &str) -> io::Result<File> {
    fs::create_dir_all(dir)?;
    // The lock file is stable across atomic replacements of the data file.
    // Detached processes reread the latest history before each edit.
    let lock = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join(name))?;
    // Allow concurrent detached saves to finish, but never wait indefinitely
    // on a suspended window while the editor is flushing synchronously.
    let start = Instant::now();
    loop {
        match lock.try_lock() {
            Ok(()) => break,
            Err(TryLockError::WouldBlock) if start.elapsed() < Duration::from_millis(200) => {
                thread::sleep(Duration::from_millis(2))
            }
            Err(e) => return Err(e.into()),
        }
    }
    Ok(lock)
}
