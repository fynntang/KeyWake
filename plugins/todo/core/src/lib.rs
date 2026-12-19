//! Local task list and atomic storage, independent of GPUI.
pub mod report;
pub mod timer;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

const MAX_TASKS: usize = 1000;
const MAX_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    pub id: u64,
    pub title: String,
    pub note: String,
    pub done: bool,
    pub group: Option<u64>,
    pub created_at: u64,
    pub completed_at: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Group {
    pub id: u64,
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bucket {
    Pending,
    Done,
    Group(u64),
}

impl Bucket {
    pub fn group(self) -> Option<u64> {
        match self {
            Self::Group(id) => Some(id),
            _ => None,
        }
    }

    pub fn contains(self, item: &Item) -> bool {
        match self {
            Self::Pending => !item.done,
            Self::Done => item.done,
            Self::Group(id) => item.group == Some(id),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Split {
    Lines,
    Paragraphs,
}

/// Paragraph mode takes the first line as the title and keeps subsequent
/// lines as a note. Both the preview and the transaction use this parser.
pub fn parse(input: &str, split: Split) -> Vec<(&str, String)> {
    let mut tasks: Vec<(&str, String)> = Vec::new();
    let mut new_task = true;
    for line in input.lines() {
        if line.trim().is_empty() {
            new_task = true;
        } else if new_task || split == Split::Lines {
            tasks.push((line.trim(), String::new()));
            new_task = false;
        } else if let Some((_, note)) = tasks.last_mut() {
            if !note.is_empty() {
                note.push('\n');
            }
            note.push_str(line);
        }
    }
    tasks
}

fn now() -> u64 {
    jiff::Timestamp::now().as_second().max(0) as u64
}

impl Item {
    pub fn matches(&self, query: &str) -> bool {
        let query = query.trim().to_lowercase();
        query.is_empty()
            || self.title.to_lowercase().contains(&query)
            || self.note.to_lowercase().contains(&query)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Empty,
    Limit,
    Group,
    Conflict,
    Damaged,
    Storage,
}

impl From<std::io::Error> for Error {
    fn from(_: std::io::Error) -> Self {
        Self::Storage
    }
}

type Result<T> = std::result::Result<T, Error>;

fn validate(title: &str, note: &str) -> Result<()> {
    if title.trim().is_empty() {
        return Err(Error::Empty);
    }
    if title.contains(['\r', '\n']) || title.chars().count() > 200 || note.chars().count() > 4000 {
        return Err(Error::Limit);
    }
    Ok(())
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    next_id: u64,
    items: Vec<Item>,
    groups: Vec<Group>,
}

impl Document {
    fn check_group(&self, id: Option<u64>) -> Result<()> {
        if id.is_some_and(|id| !self.groups.iter().any(|g| g.id == id)) {
            return Err(Error::Conflict);
        }
        Ok(())
    }
}

fn path(dir: &Path, file: &str) -> Result<PathBuf> {
    let path = dir.join(file);
    match path.symlink_metadata() {
        Ok(meta) if meta.is_file() => Ok(path),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(path),
        _ => Err(Error::Storage),
    }
}

fn read(dir: &Path) -> Result<Document> {
    let file = match File::open(path(dir, "tasks.json")?) {
        Ok(file) => file,
        Err(e) if e.kind() == ErrorKind::NotFound => {
            return Ok(Document {
                next_id: 1,
                items: vec![],
                groups: vec![],
            });
        }
        Err(_) => return Err(Error::Storage),
    };
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(Error::Damaged);
    }
    let doc: Document = serde_json::from_slice(&bytes).map_err(|_| Error::Damaged)?;
    let mut ids = HashSet::new();
    if doc.next_id == 0
        || doc.groups.len() > 50
        || doc.groups.iter().any(|g| {
            g.id == 0
                || g.id >= doc.next_id
                || !ids.insert(g.id)
                || g.name.trim().is_empty()
                || g.name.chars().count() > 40
        })
        || doc.items.len() > MAX_TASKS
        || doc.items.iter().any(|item| {
            item.id == 0
                || item.id >= doc.next_id
                || !ids.insert(item.id)
                || doc.check_group(item.group).is_err()
                || item.done != item.completed_at.is_some()
                || validate(&item.title, &item.note).is_err()
        })
    {
        return Err(Error::Damaged);
    }
    Ok(doc)
}

pub struct List {
    dir: PathBuf,
    items: Vec<Item>,
    groups: Vec<Group>,
}

impl List {
    pub fn load(dir: &Path) -> Result<Self> {
        let doc = read(dir)?;
        Ok(Self {
            dir: dir.to_owned(),
            items: doc.items,
            groups: doc.groups,
        })
    }

    pub fn items(&self) -> &[Item] {
        &self.items
    }

    pub fn groups(&self) -> &[Group] {
        &self.groups
    }

    pub fn save_group(&mut self, original: Option<&Group>, name: &str) -> Result<()> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 40 || name.contains(['\r', '\n']) {
            return Err(Error::Group);
        }
        self.commit(|doc| {
            if doc
                .groups
                .iter()
                .any(|g| g.name.to_lowercase() == name.to_lowercase() && Some(g) != original)
            {
                return Err(Error::Group);
            }
            if let Some(group) = original {
                let current = doc
                    .groups
                    .iter_mut()
                    .find(|g| *g == group)
                    .ok_or(Error::Conflict)?;
                current.name = name.into();
            } else {
                if doc.groups.len() >= 50 {
                    return Err(Error::Group);
                }
                let id = doc.next_id;
                doc.next_id = id.checked_add(1).ok_or(Error::Limit)?;
                doc.groups.push(Group {
                    id,
                    name: name.into(),
                });
            }
            Ok(())
        })
    }

    pub fn remove_group(&mut self, group: &Group) -> Result<()> {
        self.commit(|doc| {
            let index = doc
                .groups
                .iter()
                .position(|g| g == group)
                .ok_or(Error::Conflict)?;
            doc.groups.remove(index);
            for item in &mut doc.items {
                if item.group == Some(group.id) {
                    item.group = None;
                }
            }
            Ok(())
        })
    }

    pub fn add(&mut self, input: &str, bucket: Bucket, split: Split) -> Result<()> {
        let tasks = parse(input, split);
        if tasks.is_empty() {
            return Err(Error::Empty);
        }
        for (title, note) in &tasks {
            validate(title, note)?;
        }
        self.commit(|doc| {
            doc.check_group(bucket.group())?;
            if doc.items.len() + tasks.len() > MAX_TASKS {
                return Err(Error::Limit);
            }
            let created_at = now();
            let done = bucket == Bucket::Done;
            let first = doc.next_id;
            doc.next_id = first.checked_add(tasks.len() as u64).ok_or(Error::Limit)?;
            doc.items.splice(
                0..0,
                tasks
                    .into_iter()
                    .enumerate()
                    .map(|(n, (title, note))| Item {
                        id: first + n as u64,
                        title: title.into(),
                        note,
                        done,
                        group: bucket.group(),
                        created_at,
                        completed_at: done.then_some(created_at),
                    }),
            );
            Ok(())
        })
    }

    pub fn toggle(&mut self, original: &Item) -> Result<()> {
        let mut updated = original.clone();
        updated.done = !updated.done;
        updated.completed_at = updated.done.then(now);
        self.replace(original, Some(updated))
    }

    pub fn edit(
        &mut self,
        original: &Item,
        title: &str,
        note: &str,
        group: Option<u64>,
    ) -> Result<()> {
        let title = title.trim();
        validate(title, note)?;
        let updated = Item {
            title: title.into(),
            note: note.into(),
            group,
            ..original.clone()
        };
        self.replace(original, Some(updated))
    }

    pub fn remove(&mut self, original: &Item) -> Result<()> {
        self.replace(original, None)
    }

    fn replace(&mut self, original: &Item, replacement: Option<Item>) -> Result<()> {
        self.commit(|doc| {
            // Never apply a stale edit or deletion to a changed item.
            let index = doc
                .items
                .iter()
                .position(|item| item == original)
                .ok_or(Error::Conflict)?;
            if let Some(item) = replacement {
                doc.check_group(item.group)?;
                doc.items[index] = item;
            } else {
                doc.items.remove(index);
            }
            Ok(())
        })
    }

    fn commit(&mut self, change: impl FnOnce(&mut Document) -> Result<()>) -> Result<()> {
        fs::create_dir_all(&self.dir)?;
        let lock = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path(&self.dir, "tasks.lock")?)?;
        lock.try_lock().map_err(|_| Error::Storage)?;
        // A detached window and a new hosted instance may coexist.
        let mut doc = read(&self.dir)?;
        if let Err(error) = change(&mut doc) {
            self.items = doc.items;
            self.groups = doc.groups;
            return Err(error);
        }
        let bytes = serde_json::to_vec(&doc).map_err(|_| Error::Storage)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(Error::Limit);
        }
        let mut tmp = NamedTempFile::new_in(&self.dir)?;
        tmp.write_all(&bytes)?;
        tmp.as_file().sync_all()?;
        tmp.persist(path(&self.dir, "tasks.json")?)
            .map_err(|_| Error::Storage)?;
        self.items = doc.items;
        self.groups = doc.groups;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
