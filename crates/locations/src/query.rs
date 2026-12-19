use super::*;
use std::ffi::OsStr;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flavor {
    Windows,
    Mac,
    Linux,
}
impl Flavor {
    pub const fn current() -> Self {
        if cfg!(windows) {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::Mac
        } else {
            Self::Linux
        }
    }
    fn absolute(self, value: &str) -> bool {
        if self == Self::Windows {
            matches!(
                value.as_bytes(),
                [b'a'..=b'z' | b'A'..=b'Z', b':', b'/' | b'\\', ..]
            ) && !value[2..].contains([':', '*', '?', '"', '<', '>', '|'])
        } else {
            value.starts_with('/') && !value.starts_with("//")
        }
    }
    fn variable(self, name: &str) -> Option<&'static str> {
        let allowed: &[&str] = match self {
            Self::Windows => &[
                "USERPROFILE",
                "APPDATA",
                "LOCALAPPDATA",
                "PROGRAMDATA",
                "SYSTEMROOT",
                "WINDIR",
                "TEMP",
                "TMP",
                "PATH",
            ],
            Self::Mac => &["HOME", "TMPDIR", "PATH"],
            Self::Linux => &[
                "HOME",
                "TMPDIR",
                "PATH",
                "XDG_CONFIG_HOME",
                "XDG_DATA_HOME",
                "XDG_CACHE_HOME",
                "XDG_STATE_HOME",
                "XDG_RUNTIME_DIR",
                "XDG_DESKTOP_DIR",
                "XDG_DOWNLOAD_DIR",
                "XDG_DOCUMENTS_DIR",
            ],
        };
        allowed.iter().copied().find(|key| {
            if self == Self::Windows {
                key.eq_ignore_ascii_case(name)
            } else {
                *key == name
            }
        })
    }
}

#[derive(Debug, Clone)]
enum Base {
    Known(Shortcut),
    Variable(&'static str),
    Absolute,
    Blocked,
}

#[derive(Debug, Clone)]
pub struct Query {
    flavor: Flavor,
    base: Base,
    tail: String,
}

impl Query {
    pub fn parse(input: &str, flavor: Flavor) -> Option<Self> {
        let value = input.trim();
        let value = value
            .strip_prefix('"')
            .and_then(|s| s.strip_suffix('"'))
            .unwrap_or(value);
        if value.is_empty() || value.chars().any(char::is_control) {
            return None;
        }
        let build = |base, tail: &str| {
            Some(Self {
                flavor,
                base,
                tail: tail.to_owned(),
            })
        };
        if value.starts_with("//") || value.starts_with(r"\\") {
            return build(Base::Blocked, "");
        }
        if flavor.absolute(value) {
            return build(Base::Absolute, value);
        }
        if let Some(key) = Shortcut::matching(value) {
            return build(Base::Known(key), "");
        }
        let sep = |c: char| c == '/' || (flavor == Flavor::Windows && c == '\\');
        let (prefix, tail) = value.split_once(sep).unwrap_or((value, ""));
        if prefix == "~" {
            return build(Base::Known(Shortcut::Home), tail);
        }
        let name = if flavor == Flavor::Windows {
            if prefix
                .get(..5)
                .is_some_and(|s| s.eq_ignore_ascii_case("$env:"))
            {
                &prefix[5..]
            } else {
                prefix.strip_prefix('%')?.strip_suffix('%')?
            }
        } else {
            let key = prefix.strip_prefix('$')?;
            key.strip_prefix('{')
                .and_then(|s| s.strip_suffix('}'))
                .unwrap_or(key)
        };
        let variable = flavor.variable(name)?;
        if variable == "PATH" {
            build(Base::Known(Shortcut::Path), tail)
        } else {
            build(Base::Variable(variable), tail)
        }
    }

    pub fn shortcut(&self) -> Option<Shortcut> {
        if let Base::Known(key) = self.base {
            Some(key)
        } else {
            None
        }
    }

    fn local(&self, path: &Path) -> bool {
        path.to_str()
            .is_some_and(|s| self.flavor.absolute(s) && !s.chars().any(char::is_control))
    }

    // Joining a suffix must never switch drives, become a network path,
    // or interpret more variables. Keep the mocked platform syntax in tests.
    fn join(&self, base: &Path) -> Option<PathBuf> {
        if !self.local(base) {
            return None;
        }
        let mut s = base.to_str()?.to_owned();
        let windows = self.flavor == Flavor::Windows;
        let sep = |c: char| c == '/' || (windows && c == '\\');
        if self.tail.starts_with(sep) {
            return None;
        }
        for component in self.tail.split(sep) {
            if component.is_empty() || component == "." {
                continue;
            }
            if component == ".." || (windows && component.contains(':')) {
                return None;
            }
            if !s.ends_with(sep) {
                s.push(if windows { '\\' } else { '/' });
            }
            s.push_str(component);
        }
        let result = PathBuf::from(s);
        self.local(&result).then_some(result)
    }

    fn list(&self, provider: &dyn Provider) -> Vec<Hit> {
        let Some(paths) = provider.variable("PATH") else {
            return vec![];
        };
        let parts = split(&paths, self.flavor);
        let mut hits = vec![];
        for raw in parts {
            let mut base = raw;
            // PATH from Windows can contain unexpanded standard directory
            // references. A PATH reference may never recursively expand itself.
            if self.flavor == Flavor::Windows
                && let Some(s) = base.to_str()
                && s.starts_with('%')
                && let Some(q) = Self::parse(s, self.flavor)
                && let Base::Variable(name) = q.base
            {
                let Some(expanded) = provider.variable(name).and_then(|v| q.join(Path::new(&v)))
                else {
                    continue;
                };
                base = expanded;
            }
            let Some(path) = self.join(&base) else {
                continue;
            };
            if provider.inspect(&path) == Kind::Folder {
                hits.push(Hit {
                    path,
                    shortcut: Some(Shortcut::Path),
                    kind: Kind::Folder,
                    action: Some(Action::Folder),
                });
            }
        }
        hits
    }

    pub fn resolve(&self, provider: &dyn Provider) -> Vec<Hit> {
        let path = match self.base {
            Base::Known(Shortcut::Path) => return self.list(provider),
            Base::Known(key) => provider.known(key).and_then(|base| self.join(&base)),
            Base::Variable(name) => provider
                .variable(name)
                .and_then(|base| self.join(Path::new(&base))),
            Base::Absolute => Some(PathBuf::from(&self.tail)),
            Base::Blocked => None,
        };
        let Some(path) = path else { return vec![] };
        let kind = provider.inspect(&path);
        let shortcut = if self.tail.is_empty() {
            self.shortcut()
        } else {
            None
        };
        let hit = |action| Hit {
            path: path.clone(),
            shortcut,
            kind,
            action,
        };
        match (shortcut, kind) {
            (Some(Shortcut::Hosts), Kind::Folder) => vec![hit(None)],
            (_, Kind::Folder) => vec![hit(Some(Action::Folder))],
            (None | Some(Shortcut::Hosts), Kind::File) => {
                let mut entries = vec![];
                if editable(&path) {
                    entries.push(hit(Some(Action::Edit)));
                }
                entries.push(hit(Some(Action::Reveal)));
                entries
            }
            _ => vec![hit(None)],
        }
    }
}

// Respect the native separator, quoting and PATH order. A simulated OS in
// parser tests uses its own separator without reading the running OS's PATH.
fn split(raw: &OsStr, flavor: Flavor) -> Vec<PathBuf> {
    if flavor == Flavor::current() {
        return std::env::split_paths(raw).collect();
    }
    let sep = if flavor == Flavor::Windows { ';' } else { ':' };
    raw.to_str()
        .unwrap_or_default()
        .split(sep)
        .map(PathBuf::from)
        .collect()
}
