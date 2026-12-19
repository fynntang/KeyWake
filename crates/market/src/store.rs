use super::{INDEX_LIMIT, Index, Listing, install, source};
use keywake_i18n::Lang;
use std::path::{Path, PathBuf};

pub(crate) const PACKAGE_LIMIT: usize = 64 * 1024 * 1024;
pub(crate) const PUBLISHED: &str =
    "https://raw.githubusercontent.com/fynntang/KeyWake/main/marketplaces/published/index.json";
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Clone, Debug)]
pub struct Source {
    pub location: String,
    pub enabled: bool,
    pub index: Option<Index>,
    pub error: Option<&'static str>,
}

impl Source {
    pub fn name(&self, lang: Lang) -> &str {
        self.index
            .as_ref()
            .map(|idx| idx.name.get(lang))
            .unwrap_or(&self.location)
    }

    fn fetch(
        &mut self,
        expected: &str,
        read: &impl Fn(&str, usize) -> Result<Vec<u8>>,
    ) -> Result<()> {
        if !Path::new(&self.location).is_absolute() {
            return Err("market_path");
        }
        let bytes = read(&self.location, INDEX_LIMIT)?;
        if !install::matches_sha(&bytes, expected) {
            return Err("market_hash");
        }
        self.index = Some(Index::parse(&bytes, &self.location)?);
        self.error = None;
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct Market {
    root: PathBuf,
    pin: String,
    sources: [Source; 1],
    pub cache_error: bool,
}

#[derive(Clone, Debug)]
pub enum Change {
    Update,
    Add(String),
    Refresh(usize),
    Enable(usize, bool),
    Remove(usize),
    Install(usize, usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    Download { received: u64, total: Option<u64> },
    Verifying,
    Installing,
}

impl Market {
    /// No external catalog is loaded, even when the previous version left a cache.
    pub fn load(root: &Path, _data: &Path) -> Self {
        Self::pinned(root, option_env!("KEYWAKE_INDEX_SHA").unwrap_or_default())
    }

    fn pinned(root: &Path, pin: &str) -> Self {
        #[cfg(all(target_os = "macos", not(test)))]
        let resources = std::env::current_exe()
            .expect("current executable")
            .parent()
            .and_then(Path::parent)
            .expect("KeyWake.app/Contents")
            .join("Resources");
        #[cfg(any(not(target_os = "macos"), test))]
        let resources = root;
        let local = resources.join("market").join("index.json");
        let location = local.to_string_lossy();
        // canonicalize() on Windows prepends a verbatim prefix to our own
        // absolute install path. Never normalize a user-entered device path.
        let location = location
            .strip_prefix(r"\\?\")
            .unwrap_or(&location)
            .to_owned();
        let mut builtin = Source {
            location,
            enabled: true,
            index: None,
            error: None,
        };
        if let Err(error) = builtin.fetch(pin, &source::read) {
            builtin.error = Some(error);
        }
        Self {
            root: root.into(),
            pin: pin.to_owned(),
            sources: [builtin],
            cache_error: false,
        }
    }

    fn local_entries(&self) -> impl Iterator<Item = (&Listing, &crate::Package)> {
        self.sources[0]
            .index
            .iter()
            .flat_map(|index| index.plugins.iter())
            .filter_map(|item| Some((item, item.package()?)))
    }

    /// Identity, version, executable stem, executable SHA-256 for this build target.
    pub fn trusted_plugins(&self) -> Vec<(String, String, String, String)> {
        self.local_entries()
            .map(|(item, pkg)| {
                (
                    item.identity.clone(),
                    item.version.clone(),
                    item.id.clone(),
                    pkg.executable_sha256.clone(),
                )
            })
            .collect()
    }

    /// SHA-256 of the exact plugin.json bytes, including permission declarations.
    pub fn trusted_manifests(&self) -> Vec<(String, String)> {
        self.local_entries()
            .map(|(item, pkg)| (item.identity.clone(), pkg.manifest_sha256.clone()))
            .collect()
    }

    pub fn sources(&self) -> &[Source] {
        &self.sources
    }

    pub fn listing(&self, src: usize, item: usize) -> Option<(&Source, &Listing)> {
        let source = self.sources.get(src).filter(|s| s.enabled)?;
        Some((source, source.index.as_ref()?.plugins.get(item)?))
    }

    pub fn search(&self, query: &str, filter: Option<usize>) -> Vec<(usize, usize)> {
        self.search_for(query, filter, &crate::platform())
    }

    fn search_for(&self, query: &str, filter: Option<usize>, target: &str) -> Vec<(usize, usize)> {
        let lower = query.to_lowercase();
        let terms = lower.split_whitespace().take(32).collect::<Vec<_>>();
        let mut hits = Vec::new();
        for (i, s) in self.sources.iter().enumerate() {
            if !s.enabled || filter.is_some_and(|only| only != i) {
                continue;
            }
            let Some(index) = &s.index else { continue };
            let source =
                format!("{} {} {}", s.name(Lang::Zh), s.name(Lang::En), s.location).to_lowercase();
            for (j, item) in index.plugins.iter().enumerate() {
                // Filter after enumeration: details and installation use raw
                // index positions in the reviewed snapshot.
                if item.package_for(target).is_some()
                    && terms
                        .iter()
                        .all(|term| source.contains(term) || item.contains(term))
                {
                    hits.push((i, j));
                }
            }
        }
        hits
    }

    pub fn available(&self, i: usize, j: usize) -> bool {
        self.listing(i, j)
            .is_some_and(|(_, item)| item.package().is_some())
    }

    pub fn apply(self, change: Change, progress: impl Fn(Progress)) -> Result<Self> {
        if !matches!(change, Change::Install(..)) {
            return self.apply_with(change, progress, source::read);
        }
        self.apply_with(change, &progress, |location, limit| {
            source::read_with_progress(location, limit, &progress)
        })
    }

    fn apply_with(
        mut self,
        change: Change,
        progress: impl Fn(Progress),
        read: impl Fn(&str, usize) -> Result<Vec<u8>>,
    ) -> Result<Self> {
        let invalid = "market_address";
        match change {
            Change::Update => {
                let bytes = read(PUBLISHED, INDEX_LIMIT)?;
                let incoming = Index::parse(&bytes, PUBLISHED)?;
                let index = self.sources[0].index.as_mut().ok_or("market_hash")?;
                for mut item in incoming.plugins {
                    let Some(target) = item.package() else {
                        continue;
                    };
                    let Some(slot) = index
                        .plugins
                        .iter_mut()
                        .find(|old| old.identity == item.identity)
                    else {
                        continue;
                    };
                    if !keywake_catalog::is_bundled(&item.identity) {
                        continue;
                    }
                    let tag = target
                        .url
                        .strip_prefix(
                            "https://github.com/fynntang/KeyWake/releases/download/v0.0.0-alpha.",
                        )
                        .and_then(|p| {
                            p.strip_suffix(&format!(
                                "/KeyWake-Plugin-{}-{}.zip",
                                item.id,
                                crate::platform()
                            ))
                        })
                        .ok_or("market_address")?;
                    if tag.len() != 14
                        || !tag.bytes().all(|b| b.is_ascii_digit())
                        || target
                            .bytes
                            .is_none_or(|n| n == 0 || n > PACKAGE_LIMIT as u64)
                        || [
                            &target.sha256,
                            &target.manifest_sha256,
                            &target.executable_sha256,
                        ]
                        .iter()
                        .any(|s| s.bytes().all(|b| b == b'0'))
                    {
                        return Err("market_index");
                    }
                    // Only retain a validated package for this build. Never fetch artwork.
                    item.packages = vec![target.clone()];
                    item.platforms = vec![crate::platform()];
                    item.preview_png = slot.preview_png.clone();
                    item.icon = slot.icon.clone();
                    *slot = item;
                }
            }
            Change::Refresh(0) => self.sources[0].fetch(&self.pin, &read)?,
            Change::Install(i, j) => {
                let (_, item) = self.listing(i, j).ok_or(invalid)?;
                let package = item.package().ok_or("market_platform")?;
                install::check_destination(&self.root, &item.identity)?;
                if source::https(&package.location) {
                    progress(Progress::Download {
                        received: 0,
                        total: package.bytes,
                    });
                }
                let bytes = read(&package.location, PACKAGE_LIMIT)?;
                progress(Progress::Verifying);
                if package.bytes.is_some_and(|n| n != bytes.len() as u64) {
                    return Err("market_hash");
                }
                install::install(&self.root, item, &bytes, || progress(Progress::Installing))?;
            }
            _ => return Err(invalid),
        }
        Ok(self)
    }
}

#[cfg(test)]
mod tests;
