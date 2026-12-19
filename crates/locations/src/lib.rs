//! Whitelisted path expressions and actions. All OS interaction is provided
//! by a small adapter. Parsing cannot access files or environment values.
mod query;
pub use query::{Flavor, Query};
use std::{
    ffi::OsString,
    io,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shortcut {
    Home,
    Desktop,
    Downloads,
    Documents,
    Temp,
    Hosts,
    Path,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Folder,
    File,
    Missing,
    Blocked,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Folder,
    Edit,
    Reveal,
}

pub trait Provider: Send + Sync {
    fn known(&self, key: Shortcut) -> Option<PathBuf>;
    fn variable(&self, name: &str) -> Option<OsString>;
    fn inspect(&self, path: &Path) -> Kind;
    fn open(&self, path: &Path, action: Action) -> io::Result<()>;
}

pub fn editable(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|s| s.eq_ignore_ascii_case("hosts"))
        || path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
            matches!(
                e.to_ascii_lowercase().as_str(),
                "txt"
                    | "md"
                    | "log"
                    | "json"
                    | "yaml"
                    | "yml"
                    | "toml"
                    | "ini"
                    | "conf"
                    | "csv"
                    | "xml"
                    | "rs"
                    | "css"
            )
        })
}

pub fn text(lang: keywake_i18n::Lang, key: &str) -> &'static str {
    keywake_i18n::embedded_messages!().get(lang, key)
}

impl Shortcut {
    pub fn key(self) -> &'static str {
        match self {
            Self::Home => "home",
            Self::Desktop => "desktop",
            Self::Downloads => "downloads",
            Self::Documents => "docs",
            Self::Temp => "temp",
            Self::Hosts => "hosts",
            Self::Path => "path",
        }
    }

    fn matching(value: &str) -> Option<Self> {
        use keywake_i18n::Lang;
        [
            Self::Home,
            Self::Desktop,
            Self::Downloads,
            Self::Documents,
            Self::Temp,
            Self::Hosts,
            Self::Path,
        ]
        .into_iter()
        .find(|key| {
            let terms = format!("{}_terms", key.key());
            [Lang::Zh, Lang::En].into_iter().any(|lang| {
                text(lang, &terms)
                    .split('|')
                    .any(|s| s.eq_ignore_ascii_case(value))
            })
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub path: PathBuf,
    pub shortcut: Option<Shortcut>,
    pub kind: Kind,
    pub action: Option<Action>,
}

impl Hit {
    pub fn activate(&self, provider: &dyn Provider) -> io::Result<()> {
        let action = self.action.ok_or(io::ErrorKind::InvalidInput)?;
        match (action, provider.inspect(&self.path)) {
            (Action::Folder, Kind::Folder) | (Action::Reveal, Kind::File) => {}
            (Action::Edit, Kind::File) if editable(&self.path) => {}
            _ => return Err(io::ErrorKind::NotFound.into()),
        }
        provider.open(&self.path, action)
    }
}

#[cfg(test)]
mod tests;
