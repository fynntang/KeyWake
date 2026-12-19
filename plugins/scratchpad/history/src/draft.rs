//! One current sheet per SDK data directory. Merely opening a window is read-only.
//! The revision is checked under a stable lock, including after an explicit clear.
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{self, ErrorKind, Read, Write},
    path::{Path, PathBuf},
};
use tempfile::{Builder, NamedTempFile};

const FILE: &str = "draft.json";
const MAX_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Record {
    revision: u64,
    text: String,
    #[serde(default)]
    page: String,
}

// Page identity survives application restarts, but two new blank windows never
// share one. The counter also distinguishes sheets created in the same tick.
fn page_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    format!(
        "{}-{}-{}",
        jiff::Timestamp::now().as_nanosecond(),
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

#[derive(Debug, PartialEq, Eq)]
pub enum Save {
    Current,
    Conflict,
    DamagedOriginalPreserved,
}

pub struct Draft {
    dir: PathBuf,
    revision: Option<u64>,
    private: Option<PathBuf>,
    page: String,
}

fn read(dir: &Path) -> io::Result<Record> {
    let path = dir.join(FILE);
    let file = match File::open(&path) {
        Ok(file) if !path.is_symlink() => file,
        Ok(_) => return Err(ErrorKind::InvalidInput.into()),
        Err(e) if e.kind() == ErrorKind::NotFound && !path.is_symlink() => {
            return Ok(Record::default());
        }
        Err(e) => return Err(e),
    };
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(ErrorKind::FileTooLarge.into());
    }
    serde_json::from_slice(&bytes).map_err(|_| ErrorKind::InvalidData.into())
}

fn write(dir: &Path, path: Option<&Path>, record: &Record) -> io::Result<PathBuf> {
    let mut tmp = Builder::new()
        .prefix("draft-conflict-")
        .suffix(".json")
        .tempfile_in(dir)?;
    if record.text.len() as u64 > MAX_BYTES {
        return Err(ErrorKind::FileTooLarge.into());
    }
    serde_json::to_writer(tmp.as_file_mut(), record)?;
    if tmp.as_file().metadata()?.len() > MAX_BYTES {
        return Err(ErrorKind::FileTooLarge.into());
    }
    tmp.as_file().sync_all()?;
    if let Some(path) = path {
        tmp.persist(path)?;
        Ok(path.to_owned())
    } else {
        Ok(tmp.keep()?.1)
    }
}

impl Draft {
    pub fn open(dir: &Path) -> (Self, io::Result<String>) {
        let record = read(dir);
        (
            Self {
                dir: dir.to_owned(),
                revision: record.as_ref().ok().map(|r| r.revision),
                page: record
                    .as_ref()
                    .ok()
                    .filter(|r| !r.page.is_empty())
                    .map(|r| r.page.clone())
                    .unwrap_or_else(page_id),
                private: None,
            },
            record.map(|r| r.text),
        )
    }

    pub fn page(&self) -> &str {
        &self.page
    }

    pub fn begin_page(&mut self) {
        self.page = page_id();
    }

    pub fn save(&mut self, text: &str) -> io::Result<Save> {
        let _lock = super::acquire(&self.dir, "draft.lock")?;
        let path = self.dir.join(FILE);
        let mut status = Save::Current;
        let mut record = Record {
            revision: self
                .revision
                .unwrap_or_default()
                .checked_add(1)
                .ok_or(ErrorKind::InvalidData)?,
            text: text.to_owned(),
            page: self.page.clone(),
        };
        if self.private.is_none() {
            match read(&self.dir) {
                Ok(latest) if self.revision == Some(latest.revision) => {}
                Ok(latest) if latest.text == text && latest.page == self.page => {
                    self.revision = Some(latest.revision);
                    return Ok(status);
                }
                // A detached editor has a newer sheet. Keep one independent file
                // for this window; never let its next keystroke take ownership.
                Ok(_) => {
                    status = Save::Conflict;
                    record.page = page_id();
                }
                Err(e) if e.kind() == ErrorKind::InvalidData => {
                    let mut bad = Builder::new()
                        .prefix("draft-damaged-")
                        .suffix(".json")
                        .tempfile_in(&self.dir)?;
                    io::copy(&mut File::open(&path)?, &mut bad)?;
                    bad.as_file().sync_all()?;
                    bad.keep()?;
                    status = Save::DamagedOriginalPreserved;
                    record.revision = 1;
                }
                Err(e) => return Err(e),
            }
        } else {
            status = Save::Conflict;
        }
        if status == Save::Conflict {
            self.private = Some(write(&self.dir, self.private.as_deref(), &record)?);
        } else {
            write(&self.dir, Some(&path), &record)?;
        }
        self.revision = Some(record.revision);
        self.page = record.page;
        Ok(status)
    }

    /// Last resort when the primary file cannot be replaced (e.g. external
    /// lock) or the text exceeds the bounded JSON reader. Never truncate it.
    pub fn rescue(&self, text: &str) -> io::Result<PathBuf> {
        fs::create_dir_all(&self.dir)?;
        let mut tmp: NamedTempFile = Builder::new()
            .prefix("draft-recovery-")
            .suffix(".txt")
            .tempfile_in(&self.dir)?;
        tmp.write_all(text.as_bytes())?;
        tmp.as_file().sync_all()?;
        Ok(tmp.keep()?.1)
    }
}
