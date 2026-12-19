use super::*;
use std::{
    fs::{self, File},
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

const MAX_BOOK: u64 = 16 * 1024 * 1024;

fn regular(path: &Path) -> Result<bool> {
    match path.symlink_metadata() {
        Ok(meta) if meta.is_file() && !meta.is_symlink() => {
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if meta.file_attributes() & 0x400 != 0 {
                    return Err(Error::File);
                }
            }
            Ok(true)
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        _ => Err(Error::File),
    }
}

fn read(dir: &Path) -> Result<Option<Book>> {
    let path = dir.join("notes.json");
    if !regular(&path)? {
        return Ok(None);
    }
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_BOOK + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BOOK {
        return Err(Error::Limit);
    }
    let book: Book = serde_json::from_slice(&bytes).map_err(|_| Error::Damaged)?;
    book.validate().map_err(|_| Error::Damaged)?;
    Ok(Some(book))
}

pub struct Store {
    dir: PathBuf,
    base: Book,
    existed: bool,
}

impl Store {
    pub fn open(dir: &Path, initial: Book) -> Result<(Self, Book)> {
        fs::create_dir_all(dir)?;
        let disk = read(dir)?;
        let existed = disk.is_some();
        let base = disk.unwrap_or(initial);
        Ok((
            Self {
                dir: dir.into(),
                base: base.clone(),
                existed,
            },
            base,
        ))
    }

    pub fn save(&mut self, book: &mut Book) -> Result<()> {
        book.validate()?;
        let path = self.dir.join("notes.lock");
        regular(&path)?;
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .read(true)
            .open(path)?;
        lock.try_lock().map_err(|_| Error::Storage)?;
        let mut combined = match read(&self.dir)? {
            Some(disk) => self.merge(book, disk)?,
            None if !self.existed => book.clone(),
            None => return Err(Error::Conflict),
        };
        combined.validate()?;
        let bytes = serde_json::to_vec(&combined).map_err(|_| Error::Storage)?;
        if bytes.len() as u64 > MAX_BOOK {
            return Err(Error::Limit);
        }
        let mut file = NamedTempFile::new_in(&self.dir)?;
        file.write_all(&bytes)?;
        file.as_file().sync_all()?;
        file.persist(self.dir.join("notes.json"))
            .map_err(|_| Error::Storage)?;
        self.existed = true;
        self.base = combined.clone();
        std::mem::swap(book, &mut combined);
        Ok(())
    }

    // Keep independent edits made in another detached instance. For the same
    // note, preserve the newer on-disk version and let the user export theirs.
    fn merge(&self, book: &Book, mut disk: Book) -> Result<Book> {
        for old in &self.base.entries {
            let local = book.entry(old.id);
            let other = disk.entry(old.id);
            if other == local {
                continue;
            }
            if local == Some(old) && book.active != Some(old.id) {
                continue;
            }
            if other != Some(old) {
                return Err(Error::Conflict);
            }
            if let Some(entry) = local {
                *disk.edit(old.id).ok_or(Error::Conflict)? = entry.clone();
            } else {
                disk.entries.retain(|entry| entry.id != old.id);
            }
        }
        for entry in book
            .entries
            .iter()
            .filter(|e| self.base.entry(e.id).is_none())
        {
            if disk.entry(entry.id).is_some() {
                return Err(Error::Conflict);
            }
            disk.entries.push(entry.clone());
        }
        disk.active = book.active;
        disk.preview = book.preview;
        disk.toolbar = book.toolbar;
        disk.font = book.font;
        Ok(disk)
    }

    /// Last-chance copy before a window closes with an unresolved conflict.
    pub fn recover(&self, book: &Book) -> Result<()> {
        let mut file = tempfile::Builder::new()
            .prefix("recovery-")
            .suffix(".json")
            .tempfile_in(&self.dir)?;
        serde_json::to_writer(&mut file, book).map_err(|_| Error::Storage)?;
        file.as_file().sync_all()?;
        file.keep().map_err(|_| Error::Storage)?;
        Ok(())
    }
}

pub fn import(path: &Path) -> Result<(String, String)> {
    if !path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("md"))
        || !regular(path)?
    {
        return Err(Error::File);
    }
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_TEXT as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_TEXT {
        return Err(Error::Limit);
    }
    let source = std::str::from_utf8(bytes.strip_prefix(&[239, 187, 191]).unwrap_or(&bytes))
        .map_err(|_| Error::File)?;
    if source.contains('\0') {
        return Err(Error::File);
    }
    let title = path
        .file_stem()
        .and_then(|name| name.to_str())
        .ok_or(Error::File)?;
    Ok((title.chars().take(160).collect(), source.into()))
}

pub fn file_name(title: &str) -> String {
    let clean: String = title
        .chars()
        .take(60)
        .map(|c| {
            if c.is_control() || r#"\/:*?"<>|"#.contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let clean = clean.trim_matches([' ', '.']);
    if clean.is_empty() {
        "note".into()
    } else {
        clean.to_owned()
    }
}

pub fn export_note(path: &Path, text: &str) -> Result<()> {
    let path = if path.extension().is_none() {
        path.with_extension("md")
    } else {
        path.into()
    };
    if !path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("md"))
    {
        return Err(Error::File);
    }
    let mut file = NamedTempFile::new_in(path.parent().ok_or(Error::File)?)?;
    file.write_all(text.as_bytes())?;
    file.persist_noclobber(path)
        .map_err(|e| Error::from(e.error))?;
    Ok(())
}

pub fn export_folder(base: &Path, book: &Book, id: u64) -> Result<()> {
    let folder = book
        .entry(id)
        .filter(|v| v.body.is_none())
        .ok_or(Error::Folder)?;
    let path = base.join(format!("{}-{}", file_name(&folder.title), id));
    fs::create_dir(&path)?;
    for child in book.entries.iter().filter(|e| e.parent == Some(id)) {
        if let Some(body) = &child.body {
            let name = format!("{}-{}.md", file_name(&child.title), child.id);
            export_note(&path.join(name), body)?;
        } else {
            export_folder(&path, book, child.id)?;
        }
    }
    Ok(())
}
