use super::{storage, storage_id};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Policy {
    pub auto_detach: bool,
    pub quit_on_background: bool,
    pub preload: bool,
    pub preview: bool,
}

pub struct Preferences {
    path: Option<PathBuf>,
    plugins: BTreeMap<String, Policy>,
}

impl Preferences {
    pub fn load(root: &Path) -> (Self, bool) {
        let (path, plugins) = storage::load(root.join("keywake-settings.json"), BTreeMap::new);
        let failed = path.is_none();
        (Self { path, plugins }, failed)
    }

    pub fn for_plugin(&self, plugin: &super::Plugin) -> Policy {
        if plugin.standalone {
            let policy = self.plugins.get(storage_id(&plugin.id));
            return Policy {
                auto_detach: true,
                preload: cfg!(windows)
                    && plugin.builtin_panel()
                    && policy.is_none_or(|p| p.preload && !p.quit_on_background),
                quit_on_background: self.get(&plugin.id).quit_on_background,
                ..Policy::default()
            };
        }
        self.plugins
            .get(storage_id(&plugin.id))
            .copied()
            .unwrap_or(Policy {
                auto_detach: plugin.default_detached,
                ..Default::default()
            })
    }
    pub fn get(&self, id: &str) -> Policy {
        self.plugins
            .get(storage_id(id))
            .copied()
            .unwrap_or_default()
    }
    pub fn forget(&mut self, id: &str) -> bool {
        if self.plugins.remove(storage_id(id)).is_none() {
            return true;
        }
        storage::save(self.path.as_deref(), &self.plugins)
    }

    pub fn set(&mut self, id: &str, policy: Policy) -> bool {
        self.plugins.insert(storage_id(id).to_owned(), policy);
        storage::save(self.path.as_deref(), &self.plugins)
    }
}
