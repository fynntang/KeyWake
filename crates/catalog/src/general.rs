use super::storage;
use keywake_i18n::Language;
use keywake_protocol::Appearance;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct General {
    pub shortcut: String,
    #[serde(default)]
    pub dev_plugins: bool,
    #[serde(default)]
    pub unpacked: Vec<PathBuf>,
    pub data_dir: PathBuf,
    pub theme: Appearance,
    #[serde(default)]
    pub language: Language,
    #[serde(skip)]
    config: Option<PathBuf>,
    #[serde(default)]
    known: Vec<PathBuf>,
}

impl Default for General {
    fn default() -> Self {
        Self {
            shortcut: "Ctrl+Alt+K".into(),
            dev_plugins: false,
            unpacked: vec![],
            data_dir: PathBuf::new(),
            theme: Appearance::System,
            language: Language::System,
            config: None,
            known: vec![],
        }
    }
}

impl General {
    pub fn data_locations(&self, active: &Path) -> Option<Vec<PathBuf>> {
        self.config.as_ref()?;
        let mut locations = self.known.clone();
        for root in [active, &self.data_dir] {
            if !locations.iter().any(|known| known == root) {
                locations.push(root.to_owned());
            }
        }
        Some(locations)
    }
    pub fn load(root: &Path) -> Self {
        let (path, mut value) = storage::load(root.join("keywake-config.json"), Self::default);
        value.config = path;
        if !value.data_dir.is_absolute() {
            value.data_dir = root.join("data");
        }
        let _ = fs::create_dir_all(&value.data_dir);
        value
    }
    pub fn save(&mut self, previous: &Self) -> Result<(), &'static str> {
        if self.data_dir != previous.data_dir {
            let path = &self.data_dir;
            if !path.is_absolute() {
                return Err("invalid_path");
            }
            fs::create_dir_all(path).map_err(|_| "invalid_path")?;
            if !self.known.contains(path)
                && fs::read_dir(path)
                    .map_err(|_| "invalid_path")?
                    .next()
                    .is_some()
            {
                return Err("path_not_empty");
            }
            let probe = path.join(format!(".keywake-check-{}", std::process::id()));
            fs::File::create_new(&probe).map_err(|_| "invalid_path")?;
            fs::remove_file(&probe).map_err(|_| "invalid_path")?;
            if !self.known.contains(&previous.data_dir) {
                self.known.push(previous.data_dir.clone());
            }
        }
        if storage::save(self.config.as_deref(), self) {
            Ok(())
        } else {
            Err("unsaved")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn existing_config_defaults_to_system_language() {
        let old = r#"{"shortcut":"Ctrl+Alt+K","theme":"dark","data_dir":"data"}"#;
        let general: General = serde_json::from_str(old).unwrap();
        assert_eq!(general.language, Language::System);
        assert_eq!(general.theme, Appearance::Dark);
    }

    #[test]
    fn switching_storage_preserves_existing_files() {
        let root = std::env::temp_dir().join(format!("kw-settings-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let first = General::load(&root);
        fs::write(first.data_dir.join("draft"), "keep").unwrap();
        let mut next = first.clone();
        next.data_dir = root.clone();
        assert_eq!(next.save(&first), Err("path_not_empty"));
        next.data_dir = root.join("new");
        next.theme = Appearance::Dark;
        next.language = Language::En;
        next.shortcut = "Ctrl+Shift+M".into();
        next.save(&first).unwrap();
        assert_eq!(General::load(&root), next);
        assert_eq!(
            fs::read_to_string(first.data_dir.join("draft")).unwrap(),
            "keep"
        );
        fs::remove_dir_all(root).unwrap();
    }
}
