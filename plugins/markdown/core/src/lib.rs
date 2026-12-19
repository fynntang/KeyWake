//! Markdown notebook storage and small, non-executable preview helpers.
mod files;
pub mod preview;
pub use files::{Store, export_folder, export_note, file_name, import};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    time::{SystemTime, UNIX_EPOCH},
};

pub const MAX_DEPTH: usize = 8;
pub const MAX_TEXT: usize = 512 * 1024;
const MAX_ENTRIES: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Storage,
    Conflict,
    Damaged,
    Limit,
    Folder,
    File,
    Exists,
}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        if error.kind() == std::io::ErrorKind::AlreadyExists {
            Self::Exists
        } else {
            Self::Storage
        }
    }
}

type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Entry {
    pub id: u64,
    pub parent: Option<u64>,
    pub title: String,
    pub body: Option<String>,
    pub folded: bool,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Book {
    pub entries: Vec<Entry>,
    pub active: Option<u64>,
    pub toolbar: bool,
    pub preview: bool,
    pub font: u8,
}

impl Book {
    pub fn welcome(title: &str, body: &str) -> Self {
        Self {
            entries: vec![Entry {
                id: 1,
                title: title.into(),
                body: Some(body.into()),
                parent: None,
                folded: false,
            }],
            active: Some(1),
            toolbar: true,
            preview: true,
            font: 15,
        }
    }

    pub fn entry(&self, id: u64) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.id == id)
    }

    pub fn current(&self) -> Option<&Entry> {
        self.entry(self.active?)
    }

    pub fn edit(&mut self, id: u64) -> Option<&mut Entry> {
        self.entries.iter_mut().find(|entry| entry.id == id)
    }

    fn depth(&self, mut parent: Option<u64>) -> Result<usize> {
        let mut depth = 0;
        while let Some(id) = parent {
            let item = self.entry(id).ok_or(Error::Folder)?;
            depth += 1;
            if item.body.is_some() || depth > MAX_DEPTH {
                return Err(Error::Folder);
            }
            parent = item.parent;
        }
        Ok(depth)
    }

    fn validate(&self) -> Result<()> {
        let mut ids = HashSet::new();
        if self.entries.len() > MAX_ENTRIES || !(12..=24).contains(&self.font) {
            return Err(Error::Limit);
        }
        for entry in &self.entries {
            let depth = self.depth(entry.parent)?;
            if !ids.insert(entry.id) || entry.title.contains(['\n', '\r', '\0']) || entry.id == 0 {
                return Err(Error::Damaged);
            }
            if entry.title.chars().count() > 160
                || entry.body.as_ref().is_some_and(|v| v.len() > MAX_TEXT)
                || (entry.body.is_none() && depth >= MAX_DEPTH)
            {
                return Err(Error::Limit);
            }
        }
        if self.active.is_some()
            && self
                .current()
                .and_then(|entry| entry.body.as_ref())
                .is_none()
        {
            return Err(Error::Damaged);
        }
        Ok(())
    }

    pub fn create(
        &mut self,
        parent: Option<u64>,
        title: &str,
        body: Option<String>,
    ) -> Result<u64> {
        if self.entries.len() >= MAX_ENTRIES
            || title.trim().is_empty()
            || title.chars().count() > 160
            || title.contains(['\n', '\r', '\0'])
            || body.as_ref().is_some_and(|v| v.len() > MAX_TEXT)
        {
            return Err(Error::Limit);
        }
        if self.depth(parent)? >= MAX_DEPTH && body.is_none() {
            return Err(Error::Folder);
        }
        let mut id = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos() as u64;
        while id == 0 || self.entry(id).is_some() {
            id = id.wrapping_add(1);
        }
        let note = body.is_some();
        self.entries.push(Entry {
            id,
            parent,
            title: title.trim().to_string(),
            body,
            folded: false,
        });
        if let Some(folder) = parent.and_then(|id| self.edit(id)) {
            folder.folded = false;
        }
        if note {
            self.select(id);
        }
        Ok(id)
    }

    pub fn select(&mut self, id: u64) {
        let Some(entry) = self.entry(id).filter(|e| e.body.is_some()) else {
            return;
        };
        let mut ancestor = entry.parent;
        self.active = Some(id);
        while let Some(parent) = ancestor.and_then(|n| self.edit(n)) {
            parent.folded = false;
            ancestor = parent.parent;
        }
    }

    /// Nonempty folders must be emptied explicitly. A click on a folder can
    /// never cascade into deleting an entire subtree of notes.
    pub fn delete(&mut self, id: u64) -> Result<()> {
        if self.entries.iter().any(|e| e.parent == Some(id)) {
            return Err(Error::Folder);
        }
        let pos = self
            .entries
            .iter()
            .position(|e| e.id == id)
            .ok_or(Error::Conflict)?;
        self.entries.remove(pos);
        if self.active == Some(id) {
            self.active = self.entries.iter().find(|e| e.body.is_some()).map(|e| e.id);
            if let Some(next) = self.active {
                self.select(next);
            }
        }
        Ok(())
    }

    pub fn rows(&self, query: &str) -> Vec<(u64, usize)> {
        let query = query.trim().to_lowercase();
        if !query.is_empty() {
            return self
                .entries
                .iter()
                .filter(|e| {
                    e.title.to_lowercase().contains(&query)
                        || e.body
                            .as_ref()
                            .is_some_and(|body| body.to_lowercase().contains(&query))
                })
                .map(|e| (e.id, 0))
                .collect();
        }
        let mut rows = vec![];
        self.children(None, 0, &mut rows);
        rows
    }

    fn children(&self, folder: Option<u64>, depth: usize, rows: &mut Vec<(u64, usize)>) {
        for e in self.entries.iter().filter(|e| e.parent == folder) {
            rows.push((e.id, depth));
            if e.body.is_none() && !e.folded && depth < MAX_DEPTH {
                self.children(Some(e.id), depth + 1, rows);
            }
        }
    }
}

#[cfg(test)]
mod tests;
