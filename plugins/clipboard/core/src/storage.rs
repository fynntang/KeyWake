use super::*;
use keywake_options::{directories, regular};
use sha2::{Digest, Sha256};
use std::io::{ErrorKind, Read, Seek, Write};
use tempfile::NamedTempFile;
use zeroize::Zeroizing;

const MAX_DISK: u64 = 24 * 1024 * 1024;
const MAX_SEALED: u64 = MAX_DISK + 64 * 1024;
const HEADER: &[u8; 8] = b"KWCLIP\x02\0";
const HISTORY: &str = "clips.json";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Document {
    version: u8,
    pub next_id: u64,
    pub items: Vec<Clip>,
}

impl From<std::io::Error> for Error {
    fn from(_: std::io::Error) -> Self {
        Error::Storage
    }
}

pub(super) fn lock(dir: &Path, name: &str) -> Result<File> {
    let _guards = directories(dir, true)?;
    let f = regular(&dir.join(name), true)?;
    f.try_lock().map_err(|_| Error::InUse)?;
    Ok(f)
}

fn existing(dir: &Path) -> Result<Option<File>> {
    match regular(&dir.join(HISTORY), false) {
        Ok(f) => Ok(Some(f)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(_) => Err(Error::Storage),
    }
}

/// Recognize the old JSON object without decoding any records. A positive
/// result is only a prompt to offer migration. It never enables collection.
pub fn legacy(dir: &Path) -> Result<bool> {
    protection::available()?;
    let _guards = directories(dir, true)?;
    let Some(mut f) = existing(dir)? else {
        return Ok(false);
    };
    let mut prefix = [0; HEADER.len()];
    let n = f.read(&mut prefix)?;
    if &prefix[..n] == HEADER {
        return Ok(false);
    }
    match prefix[..n].iter().find(|b| !b.is_ascii_whitespace()) {
        Some(b'{') => Ok(true),
        _ => Err(Error::Damaged),
    }
}

fn bounded(reader: impl Read, limit: u64) -> Result<Zeroizing<Vec<u8>>> {
    let mut raw = Zeroizing::new(vec![]);
    reader.take(limit + 1).read_to_end(&mut raw)?;
    if raw.len() as u64 > limit {
        return Err(Error::Damaged);
    }
    Ok(raw)
}

fn parse(raw: &[u8]) -> Result<Document> {
    if raw.len() as u64 > MAX_DISK {
        return Err(Error::Damaged);
    }
    let doc: Document = serde_json::from_slice(raw).map_err(|_| Error::Damaged)?;
    let mut seen = HashSet::new();
    if doc.version != 1
        || doc.next_id == 0
        || doc.items.len() > MAX_COUNT
        || doc.items.iter().any(|c| {
            c.id == 0 || c.id >= doc.next_id || !seen.insert(c.id) || c.content.validate().is_err()
        })
        || doc.items.iter().map(|r| r.content.size()).sum::<usize>() > MAX_BYTES
    {
        return Err(Error::Damaged);
    }
    Ok(doc)
}

fn unseal(mut reader: impl Read) -> Result<Zeroizing<Vec<u8>>> {
    let mut header = [0; HEADER.len()];
    reader.read_exact(&mut header).map_err(|_| Error::Damaged)?;
    if &header != HEADER {
        return Err(Error::Damaged);
    }
    // The outer checksum detects truncated/appended bytes before calling
    // DPAPI, which authenticates and decrypts its own protected blob.
    let mut digest = [0; 32];
    reader.read_exact(&mut digest).map_err(|_| Error::Damaged)?;
    let sealed = bounded(reader, MAX_SEALED)?;
    if sealed.is_empty() || Sha256::digest(&sealed)[..] != digest {
        return Err(Error::Damaged);
    }
    protection::unprotect(&sealed)
}

pub(super) fn read(dir: &Path) -> Result<Document> {
    protection::available()?;
    let _guards = directories(dir, true)?;
    if let Some(f) = existing(dir)? {
        return parse(&unseal(f)?);
    }
    // Before allowing the recorder to take even a baseline on a fresh
    // profile, check that both current-user operations are available.
    if protection::unprotect(&protection::protect(HEADER)?)?.as_slice() != HEADER {
        return Err(Error::Unavailable);
    }
    Ok(Document {
        version: 1,
        next_id: 1,
        items: vec![],
    })
}

fn save(dir: &Path, bytes: &[u8], verify: bool) -> Result<()> {
    if bytes.len() as u64 > MAX_DISK {
        return Err(Error::TooLarge);
    }
    let sealed = protection::protect(bytes)?;
    if sealed.is_empty() || sealed.len() as u64 > MAX_SEALED {
        return Err(Error::Storage);
    }
    let mut tmp = NamedTempFile::new_in(dir)?;
    tmp.write_all(HEADER)?;
    tmp.write_all(&Sha256::digest(&sealed))?;
    tmp.write_all(&sealed)?;
    tmp.as_file().sync_all()?;
    if verify {
        tmp.as_file_mut().rewind()?;
        if unseal(tmp.as_file_mut())?.as_slice() != bytes {
            return Err(Error::Damaged);
        }
    }
    tmp.persist(dir.join(HISTORY)).map_err(|_| Error::Storage)?;
    Ok(())
}

/// Only call after the user has consented, verified their identity and
/// explicitly requested migration. Do not start a recorder on failure.
pub fn migrate(dir: &Path) -> Result<()> {
    protection::available()?;
    let _guards = directories(dir, false)?;
    let _recorder = lock(dir, "record.lock")?;
    let _writer = lock(dir, "clips.lock")?;
    let original = existing(dir)?.ok_or(Error::Storage)?;
    let raw = bounded(original, MAX_DISK)?;
    parse(&raw)?;
    save(dir, &raw, true)
}

impl History {
    pub(super) fn commit(
        &mut self,
        change: impl FnOnce(&mut Document) -> Result<()>,
    ) -> Result<()> {
        let result = (|| {
            let _guards = directories(&self.dir, true)?;
            let _lock = lock(&self.dir, "clips.lock")?;
            let mut doc = read(&self.dir)?;
            change(&mut doc)?;
            let bytes = Zeroizing::new(serde_json::to_vec(&doc).map_err(|_| Error::Storage)?);
            save(&self.dir, &bytes, false)?;
            Ok(doc.items)
        })();
        self.items = self.check_storage(result)?;
        Ok(())
    }
}
