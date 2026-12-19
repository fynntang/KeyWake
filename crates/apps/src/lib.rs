pub mod pages;
#[cfg(windows)]
mod watcher;
#[cfg(windows)]
pub use watcher::{Watch, watch};

#[cfg(not(windows))]
pub struct Watch;
#[cfg(not(windows))]
pub fn watch() -> Option<(Watch, async_channel::Receiver<()>)> {
    None
}
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    sync::{LazyLock, RwLock},
};

#[cfg(windows)]
#[path = "win.rs"]
mod native;
#[cfg(not(windows))]
#[path = "unix.rs"]
mod native;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Application {
    pub id: String,
    pub name: String,
    pub source: String,
}

// Never deserialize an executable path or a command from a user-writable cache.
type Inventory = HashMap<String, (String, native::Target)>;
static ENTRIES: LazyLock<RwLock<Inventory>> = LazyLock::new(Default::default);

fn record(name: String, source: String, identity: &str) -> Application {
    let digest = Sha256::digest(identity.as_bytes());
    let id = format!(
        "{:032x}",
        u128::from_be_bytes(digest[..16].try_into().unwrap())
    );
    Application { id, name, source }
}

pub fn discover() -> Vec<Application> {
    static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let mut entries = Inventory::new();
    let mut apps = Vec::new();
    for (app, target) in native::collect() {
        if entries
            .insert(app.id.clone(), (app.name.clone(), target))
            .is_none()
        {
            apps.push(app)
        }
    }
    apps.sort_by_cached_key(|app| (app.name.to_lowercase(), app.id.clone()));
    *ENTRIES.write().unwrap() = entries;
    apps
}

impl Application {
    fn target(&self) -> Option<native::Target> {
        ENTRIES
            .read()
            .unwrap()
            .get(&self.id)
            .filter(|(name, _)| name == &self.name)
            .map(|(_, t)| t.clone())
    }
    pub fn launch(&self) -> bool {
        #[cfg(feature = "window-tests")]
        if let Some(path) = FIXTURES.read().unwrap().get(&self.id) {
            return std::process::Command::new(path).spawn().is_ok();
        }
        if self.target().is_none() {
            discover();
        }
        self.target().is_some_and(|target| native::launch(&target))
    }
    pub fn icon(&self) -> Option<Vec<u8>> {
        native::icon(&self.target()?)
    }
}

#[cfg(feature = "window-tests")]
static FIXTURES: LazyLock<RwLock<HashMap<String, std::path::PathBuf>>> =
    LazyLock::new(Default::default);
#[cfg(feature = "window-tests")]
pub fn fixture(path: &std::path::Path, name: &str) -> Application {
    let app = record(
        name.into(),
        "KeyWake Test".into(),
        &format!("test:{}", path.display()),
    );
    FIXTURES
        .write()
        .unwrap()
        .insert(app.id.clone(), path.into());
    app
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ids_are_stable_and_scoped() {
        let app = |key| record("Viewer".into(), "Apps".into(), key);
        assert_eq!(app("a").id, app("a").id);
        assert_ne!(app("a").id, app("b").id);
        assert!(app("fake").target().is_none());
    }
    #[cfg(windows)]
    #[test]
    #[ignore = "read-only local inventory check"]
    fn known_apps() {
        let apps = discover();
        for name in [
            "Zed",
            "ChatGPT",
            "Qoder CN",
            "Windows PowerShell",
            "Windows 工具",
            "Windows Tools",
            "PowerShell",
        ] {
            let found: Vec<_> = apps
                .iter()
                .filter(|a| a.name.eq_ignore_ascii_case(name))
                .collect();
            eprintln!(
                "{}: present={}, unique={}, icon={}",
                name,
                !found.is_empty(),
                found.len() == 1,
                found.first().is_some_and(|a| a.icon().is_some())
            );
        }
    }
}
