use crate::source;
use keywake_i18n::Lang;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

pub(crate) const INDEX_LIMIT: usize = 512 * 1024;
const INVALID: &str = "market_index";
/// The launcher and its plugins share the target of this build, including
/// when the process is running under OS emulation on a different CPU.
pub fn platform() -> String {
    format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(transparent)]
pub struct Localized(BTreeMap<String, String>);

impl Localized {
    pub fn get(&self, lang: Lang) -> &str {
        self.0
            .get(lang.code())
            .or_else(|| self.0.get("zh"))
            .or_else(|| self.0.values().next())
            .map(String::as_str)
            .unwrap_or("")
    }

    fn valid(&self, max: usize) -> bool {
        (1..=32).contains(&self.0.len())
            && self.0.iter().all(|(k, v)| token(k, 30) && plain(v, max))
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Index {
    pub version: u32,
    pub name: Localized,
    pub plugins: Vec<Listing>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Listing {
    pub id: String,
    #[serde(default)]
    pub releases: Vec<keywake_catalog::metadata::Release>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bundled_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feedback: Option<keywake_catalog::Feedback>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    owner: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    repo: Option<String>,
    #[serde(skip)]
    pub identity: String,
    #[serde(skip)]
    pub preview_png: Option<std::sync::Arc<[u8]>>,
    pub version: String,
    pub name: Localized,
    pub description: Localized,
    #[serde(default)]
    pub keywords: Vec<String>,
    pub author: String,
    #[serde(default)]
    pub icon: String,
    pub homepage: String,
    pub platforms: Vec<String>,
    pub packages: Vec<Package>,
    #[serde(skip)]
    terms: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Package {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    pub target: String,
    pub url: String,
    pub sha256: String,
    pub executable_sha256: String,
    pub manifest_sha256: String,
    #[serde(skip)]
    pub location: String,
}

impl Listing {
    fn qualified(&self) -> Result<String, &'static str> {
        let owner = self.owner.as_deref().ok_or(INVALID)?;
        let repo = self.repo.as_deref().ok_or(INVALID)?;
        if !keywake_catalog::valid_segment(owner)
            || owner.starts_with("dev-")
            || !keywake_catalog::valid_segment(repo)
        {
            return Err(INVALID);
        }
        Ok(format!("{owner}/{repo}/{}", self.id))
    }
    pub fn package(&self) -> Option<&Package> {
        self.package_for(&platform())
    }

    pub(super) fn package_for(&self, target: &str) -> Option<&Package> {
        // Validation already requires every package target to be declared in
        // platforms. The converse need not hold (e.g. a source template).
        self.packages.iter().find(|p| p.target == target)
    }

    pub(super) fn contains(&self, term: &str) -> bool {
        self.terms.contains(term)
    }
}

// Index strings can reach the confirmation page. Don't let formatting
// controls visually reverse an address, filename or claimed publisher.
pub(super) fn plain(s: &str, max: usize) -> bool {
    !s.trim().is_empty() && s.len()<=max && !s.chars().any(|c| c.is_control() ||
        matches!(c,'\u{061c}'|'\u{200b}'..='\u{200f}'|'\u{2028}'..='\u{202e}'|'\u{2060}'..='\u{206f}'|'\u{feff}'))
}

fn token(s: &str, max: usize) -> bool {
    plain(s, max)
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._+-".contains(&c))
}

impl Index {
    pub fn parse(bytes: &[u8], location: &str) -> Result<Self, &'static str> {
        if bytes.len() > INDEX_LIMIT {
            return Err("market_limits");
        }
        let mut index: Self =
            serde_json::from_slice(bytes.strip_prefix(&[239, 187, 191]).unwrap_or(bytes))
                .map_err(|_| INVALID)?;
        index.validate(location)?;
        Ok(index)
    }
    pub(super) fn validate(&mut self, location: &str) -> Result<(), &'static str> {
        if self.version != 1 || !self.name.valid(120) || self.plugins.len() > 256 {
            return Err(INVALID);
        }
        let mut ids = HashSet::new();
        let mut budget = 2 * 1024 * 1024;
        for item in &mut self.plugins {
            if !keywake_catalog::valid_id(&item.id)
                || item.id.len() > 64
                || !token(&item.version, 48)
                || !item.name.valid(160)
                || !item.description.valid(1024)
                || !plain(&item.author, 160)
                || !plain(&item.homepage, 2048)
                || item.keywords.len() > 64
                || item.keywords.iter().any(|k| !plain(k, 120))
                || !(1..=16).contains(&item.platforms.len())
                || item.platforms.iter().any(|p| !token(p, 48))
            {
                return Err(INVALID);
            }
            item.homepage = source::web_url(&item.homepage)?;
            item.feedback = item.feedback.as_ref().and_then(|f| f.normalized());
            if !item.packages.is_empty() && item.feedback.is_none() {
                return Err("market_feedback");
            }
            if item.releases.len() > 100
                || item.releases.iter().any(|r| {
                    !token(&r.version, 48)
                        || r.date.as_ref().is_some_and(|d| !plain(d, 40))
                        || r.changes.is_empty()
                        || r.changes
                            .values()
                            .any(|v| !plain(&v.replace(['\r', '\n'], " "), 8192))
                })
            {
                return Err(INVALID);
            }
            item.identity = item.qualified()?;
            if !ids.insert(item.identity.clone()) {
                return Err(INVALID);
            }
            item.preview_png = None;
            if item.icon.to_ascii_lowercase().ends_with(".png") || !token(&item.icon, 48) {
                if budget > 0
                    && let Some(bytes) =
                        source::preview(location, &item.icon, budget.min(1024 * 1024))
                {
                    budget -= bytes.len();
                    item.preview_png = Some(bytes.into());
                }
                if item.preview_png.is_none() {
                    item.icon.clear();
                }
            }
            let mut targets = HashSet::new();
            for package in &mut item.packages {
                if !item.platforms.contains(&package.target)
                    || !targets.insert(&package.target)
                    || !plain(&package.url, 2048)
                {
                    return Err(INVALID);
                }
                for digest in [
                    &mut package.sha256,
                    &mut package.executable_sha256,
                    &mut package.manifest_sha256,
                ] {
                    if digest.len() != 64 || !digest.bytes().all(|c| c.is_ascii_hexdigit()) {
                        return Err(INVALID);
                    }
                    digest.make_ascii_lowercase();
                }
                package.location = source::resolve(location, &package.url)?;
                // Both local ZIPs and public HTTPS URLs are bound to the pinned index.
                if !plain(&package.location, 4096) {
                    return Err(INVALID);
                }
            }
            item.terms = [&item.identity, &item.author, &item.version]
                .into_iter()
                .chain(item.name.0.values())
                .chain(item.description.0.values())
                .chain(&item.keywords)
                .chain(&item.platforms)
                .map(|s| s.to_lowercase())
                .collect::<Vec<_>>()
                .join(" ");
        }
        Ok(())
    }
}
