use super::{Plugin, storage, storage_id};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const COLLAPSED: usize = 16;

/// Store IDs only. A temporarily missing plugin keeps its place when reinstalled.
#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Home {
    recent: Vec<String>,
    pinned: Vec<String>,
    #[serde(skip)]
    path: Option<PathBuf>,
}

impl Home {
    pub fn ids(&self, pinned: bool) -> &[String] {
        if pinned { &self.pinned } else { &self.recent }
    }
    pub fn key(id: &str) -> &str {
        storage_id(id)
    }
    pub const LIMIT: usize = COLLAPSED;
    pub fn load(root: &Path, plugins: &[Plugin]) -> (Self, bool) {
        let (path, mut home) = storage::load(root.join("keywake-home.json"), || {
            let mut home = Self::default();
            for plugin in plugins
                .iter()
                .filter(|p| p.system && p.default_pinned && p.unavailable.is_none())
            {
                home.pinned.push(storage_id(&plugin.id).to_owned());
            }
            home
        });
        let failed = path.is_none();
        home.path = path;
        (home, failed)
    }

    pub fn used(&mut self, id: &str) -> bool {
        let id = storage_id(id);
        self.recent.retain(|item| item != id);
        self.recent.insert(0, id.to_owned());
        storage::save(self.path.as_deref(), self)
    }

    pub fn forget(&mut self, id: &str) -> bool {
        let id = storage_id(id);
        if !self.recent.iter().chain(&self.pinned).any(|s| s == id) {
            return true;
        }
        self.recent.retain(|item| item != id);
        self.pinned.retain(|item| item != id);
        storage::save(self.path.as_deref(), self)
    }
    pub fn is_pinned(&self, id: &str) -> bool {
        let id = storage_id(id);
        self.pinned.iter().any(|item| item == id)
    }

    pub fn toggle(&mut self, id: &str) -> bool {
        let id = storage_id(id);
        if self.is_pinned(id) {
            self.pinned.retain(|item| item != id);
        } else {
            self.pinned.push(id.to_owned());
        }
        storage::save(self.path.as_deref(), self)
    }

    pub fn group<'a>(
        &self,
        plugins: &'a [Plugin],
        pinned: bool,
        expanded: bool,
    ) -> (Vec<&'a Plugin>, bool) {
        let ids = if pinned { &self.pinned } else { &self.recent };
        let mut available = ids.iter().filter_map(|id| {
            plugins
                .iter()
                .find(|p| p.unavailable.is_none() && storage_id(&p.id) == id)
        });
        if expanded {
            let items: Vec<_> = available.collect();
            let more = items.len() > COLLAPSED;
            (items, more)
        } else {
            let items = available.by_ref().take(COLLAPSED).collect();
            (items, available.next().is_some())
        }
    }
}
