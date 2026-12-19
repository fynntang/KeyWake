//! Discover plugins without launching them. Only the bundled identity at its
//! designated installation path can opt into built-in privileges.
mod feedback;
mod general;
pub use feedback::{Feedback, public_https_url, public_ip};
mod home;
pub mod metadata;
pub mod permissions;
pub use general::General;
mod preferences;
mod storage;
pub mod workspace;
pub use home::Home;
pub use preferences::{Policy, Preferences};

use std::collections::BTreeMap;
use std::env::consts::EXE_SUFFIX;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use keywake_i18n::Lang;
use serde::Deserialize;

pub const BUNDLED: &str = "fynntang/keywake/scratchpad";
pub const TODO: &str = "fynntang/keywake/todo";
pub const CLIPBOARD: &str = "fynntang/keywake/clipboard";
pub const BUNDLED_IDS: &[&str] = &[
    BUNDLED,
    TODO,
    "fynntang/keywake/markdown",
    CLIPBOARD,
    "fynntang/keywake/polyglot",
    "fynntang/keywake/structured-data",
    "fynntang/keywake/screenshot",
];
const PAD_STORAGE: &str = "scratchpad";

pub fn is_bundled(id: &str) -> bool {
    BUNDLED_IDS.contains(&id)
}

// Existing installations store the built-in page's preferences and pins by slug.
fn storage_id(id: &str) -> &str {
    if id == BUNDLED { PAD_STORAGE } else { id }
}

/// Portable, normalized owner or repository component of a plugin identity.
pub fn valid_segment(s: &str) -> bool {
    if !(1..=80).contains(&s.len())
        || !s.as_bytes()[0].is_ascii_alphanumeric()
        || s.ends_with('.')
        || !s
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-_.".contains(&b))
    {
        return false;
    }
    let stem = s.split('.').next().unwrap_or_default();
    !matches!(stem, "con" | "prn" | "aux" | "nul")
        && !matches!(
            stem.as_bytes(),
            [b'c', b'o', b'm', b'0'..=b'9'] | [b'l', b'p', b't', b'0'..=b'9']
        )
}

#[derive(Clone, Debug)]
pub struct Plugin {
    pub reviewed_hashes: Option<[String; 2]>,
    pub permissions: Vec<permissions::Permission>,
    pub attached_size: Option<keywake_protocol::InitialSize>,
    pub detached_size: Option<keywake_protocol::InitialSize>,
    pub standalone: bool,
    pub default_detached: bool,
    pub content: Vec<String>,
    pub header_search: Option<String>,
    pub unavailable: Option<&'static str>,
    pub id: String,
    pub name: String,
    pub author: String,
    pub version: String,
    pub feedback: Option<Feedback>,
    pub releases: Vec<metadata::Release>,
    pub bytes: Option<u64>,
    pub icon_spec: String,
    pub icon: String,
    pub description: String,
    pub commands: Vec<String>,
    pub languages: Vec<String>,
    pub arithmetic_preview: bool,
    pub background: bool,
    pub background_start: bool,
    pub retain: bool,
    pub system: bool,
    pub path: PathBuf,
    default_pinned: bool,
    terms: Vec<String>,
}

impl Plugin {
    pub fn builtin_panel(&self) -> bool {
        self.id == CLIPBOARD
            && self.system
            && self.standalone
            && self.background
            && self.retain
            && self.background_start
    }
    pub fn matches(&self, query: &str) -> bool {
        if self.unavailable.is_some() {
            return false;
        }
        let query = query.trim().to_lowercase();
        self.id.contains(&query) || self.terms.iter().any(|term| term.contains(&query))
    }
}

fn text(lang: Lang, key: &str) -> &'static str {
    keywake_i18n::embedded_messages!().get(lang, key)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Destination {
    General,
    Installed,
    Discover,
}

pub fn destination(query: &str) -> Option<Destination> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return None;
    }
    // Explicit commands take priority over partial matches in another group.
    let groups = [
        ("market_terms", Destination::Discover),
        ("installed_terms", Destination::Installed),
        ("settings_terms", Destination::General),
    ];
    for exact in [true, false] {
        for (key, to) in groups {
            if [Lang::Zh, Lang::En].into_iter().any(|lang| {
                text(lang, key).split('|').any(|term| {
                    if exact {
                        term == query
                    } else if to == Destination::General {
                        term.contains(&query)
                    } else {
                        query.chars().count() >= 2 && term.starts_with(&query)
                    }
                })
            }) {
                return Some(to);
            }
        }
    }
    None
}

#[derive(Deserialize)]
struct WindowMode {
    attached: Option<keywake_protocol::InitialSize>,
    detached: Option<keywake_protocol::InitialSize>,
    #[serde(default)]
    mode: String,
    #[serde(default)]
    default_detached: bool,
}
#[derive(Deserialize)]
struct Manifest {
    #[serde(default, deserialize_with = "permissions::declarations")]
    permissions: Vec<permissions::Permission>,
    #[serde(default)]
    background_start: bool,
    #[serde(default)]
    window: Option<WindowMode>,
    #[serde(default)]
    content: Vec<String>,
    #[serde(default)]
    header_search: BTreeMap<String, String>,
    protocol: u32,
    id: String,
    #[serde(default)]
    author: String,
    #[serde(default)]
    version: String,
    // Optional integration metadata must not invalidate an otherwise usable plugin.
    feedback: Option<serde_json::Value>,
    #[serde(default)]
    releases: Vec<metadata::Release>,
    icon: Option<String>,
    #[serde(default)]
    default_pinned: bool,
    name: BTreeMap<String, String>,
    description: BTreeMap<String, String>,
    #[serde(default)]
    languages: Vec<String>,
    #[serde(default)]
    keywords: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    commands: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    capabilities: Vec<String>,
    executable: String,
    system: bool,
}

/// A plugin ID also names its data folder. Apply the same rules on every OS.
pub fn valid_id(id: &str) -> bool {
    id.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'))
        && !matches!(id, "con" | "prn" | "aux" | "nul")
        && !matches!(
            id.as_bytes(),
            [b'c', b'o', b'm', b'0'..=b'9'] | [b'l', b'p', b't', b'0'..=b'9']
        )
}

// Compare resolved paths to detect junctions as well as symbolic links.
fn direct_child(path: &Path) -> bool {
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return false;
    };
    match (parent.canonicalize(), path.canonicalize()) {
        (Ok(base), Ok(target)) => target == base.join(name),
        _ => false,
    }
}

// Parse the manifest before assigning its installed identity. A manifest can
// request bundled status, but never grants it on its own.
fn read_plugin(dir: &Path, lang: Lang, allow_foreign: bool) -> Result<Plugin, &'static str> {
    if !direct_child(dir) {
        return Err("folder");
    }
    let manifest = dir.join("plugin.json");
    if !direct_child(&manifest) {
        return Err("read");
    }
    if !manifest.is_file() || manifest.metadata().map_err(|_| "read")?.len() > 1024 * 1024 {
        return Err("manifest");
    }
    let data = fs::read_to_string(manifest).map_err(|_| "read")?;
    let m: Manifest =
        serde_json::from_str(data.trim_start_matches('\u{feff}')).map_err(|_| "manifest")?;
    if m.protocol != keywake_protocol::VERSION {
        return Err("protocol");
    }
    if !valid_id(&m.id) {
        return Err("manifest");
    }
    if dir.file_name().and_then(|s| s.to_str()) != Some(m.id.as_str()) {
        return Err("id");
    }
    let exe = &m.executable;
    if exe.trim().is_empty() || exe.contains(['/', '\\', ':', '.']) {
        return Err("executable");
    }
    let mut path = dir.join(format!("{exe}{EXE_SUFFIX}"));
    let mut unavailable = None;
    if allow_foreign
        && path
            .symlink_metadata()
            .is_err_and(|e| e.kind() == ErrorKind::NotFound)
    {
        let foreign = if cfg!(windows) {
            dir.join(exe)
        } else {
            dir.join(format!("{exe}.exe"))
        };
        if foreign.is_file() && direct_child(&foreign) {
            path = foreign;
            unavailable = Some("market_platform");
        }
    }
    if !path.is_file() || !direct_child(&path) {
        return Err("missing");
    }
    let order = if lang == Lang::En {
        ["en", "zh"]
    } else {
        ["zh", "en"]
    };
    let localized = |values: &BTreeMap<String, String>| {
        order
            .into_iter()
            .filter_map(|key| values.get(key))
            .find(|text| !text.trim().is_empty() && !text.contains(['\r', '\n']))
            .cloned()
            .ok_or("manifest")
    };
    let name = localized(&m.name)?;
    let mode = m
        .window
        .as_ref()
        .map(|w| w.mode.as_str())
        .unwrap_or_default();
    if !matches!(mode, "" | "standalone" | "attachable") {
        return Err("manifest");
    }
    let standalone = mode == "standalone";
    let header_search = if standalone || m.header_search.is_empty() {
        None
    } else {
        Some(localized(&m.header_search)?)
    };
    let languages = if m.languages.is_empty() {
        m.name.keys().cloned().collect()
    } else {
        m.languages
    };
    if languages
        .iter()
        .any(|tag| tag.is_empty() || !tag.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-'))
    {
        return Err("manifest");
    }
    let commands = order
        .into_iter()
        .filter_map(|key| m.commands.get(key))
        .find(|commands| !commands.is_empty())
        .cloned()
        .unwrap_or_else(|| vec![name.clone()]);
    let terms = std::iter::once(&m.id)
        .chain(m.name.values())
        .chain(m.commands.values().flatten())
        .chain(m.keywords.values().flatten())
        .map(|term| term.to_lowercase())
        .collect();
    let icon = m
        .icon
        .filter(|icon| !icon.trim().is_empty())
        .unwrap_or_else(|| "puzzle".into());
    Ok(Plugin {
        reviewed_hashes: None,
        permissions: m.permissions,
        standalone,
        content: m.content,
        header_search,
        attached_size: m.window.as_ref().and_then(|x| x.attached),
        detached_size: m.window.as_ref().and_then(|x| x.detached),
        default_detached: m.window.is_some_and(|w| w.default_detached),
        unavailable,
        id: m.id,
        author: m.author,
        version: m.version,
        feedback: m
            .feedback
            .and_then(|v| serde_json::from_value::<Feedback>(v).ok())
            .and_then(|f| f.normalized()),
        releases: m.releases,
        bytes: metadata::size(dir),
        icon_spec: icon.clone(),
        icon,
        default_pinned: m.default_pinned,
        name,
        languages,
        commands,
        arithmetic_preview: m.capabilities.iter().any(|cap| cap == "arithmetic_preview"),
        background: m.capabilities.iter().any(|cap| cap == "background"),
        background_start: m.background_start,
        retain: m.capabilities.iter().any(|cap| cap == "session"),
        description: localized(&m.description)?,
        system: m.system,
        path,
        terms,
    })
}

fn identify_bundled(mut plugin: Plugin, identity: &str) -> Result<Plugin, &'static str> {
    if !plugin.system
        || identity.rsplit('/').next() != Some(plugin.id.as_str())
        || plugin.path.file_stem().and_then(|s| s.to_str()) != Some(plugin.id.as_str())
    {
        return Err("system");
    }
    plugin.id = identity.to_owned();
    Ok(plugin)
}

/// Strict single-manifest validation for packages. A staged third-party
/// archive has a slug, but no installed owner or repository yet.
pub fn load(dir: &Path, system: bool, lang: Lang) -> Result<Plugin, &'static str> {
    let plugin = read_plugin(dir, lang, false)?;
    if plugin.system != system {
        return Err("system");
    }
    if !system {
        return Ok(plugin);
    }
    let identity = BUNDLED_IDS
        .iter()
        .copied()
        .find(|id| dir.ends_with(Path::new("plugins").join(id)))
        .ok_or("system")?;
    identify_bundled(plugin, identity)
}

struct Scan {
    root: PathBuf,
    lang: Lang,
    plugins: BTreeMap<String, Plugin>,
    issues: Vec<String>,
}

impl Scan {
    fn report(&mut self, path: &Path, key: &str) {
        let relative = path.strip_prefix(&self.root).unwrap_or(path);
        self.issues
            .push(format!("{} · {}", relative.display(), text(self.lang, key)));
    }

    // Validate each level before traversing it. The walk is always bounded
    // to owner / repository / slug and never descends into plugin resources.
    fn directories(&mut self, base: &Path) -> Vec<PathBuf> {
        if base
            .symlink_metadata()
            .is_err_and(|e| e.kind() == ErrorKind::NotFound)
        {
            return Vec::new();
        }
        if !direct_child(base) {
            self.report(base, "folder");
            return Vec::new();
        }
        let Ok(entries) = fs::read_dir(base) else {
            self.report(base, "folder");
            return Vec::new();
        };
        let mut directories = Vec::new();
        for entry in entries {
            let Ok(entry) = entry else {
                self.report(base, "folder");
                continue;
            };
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            if direct_child(&path) {
                directories.push(path);
            } else {
                self.report(&path, "folder");
            }
        }
        directories
    }

    fn register(&mut self, dir: &Path, prefix: &str) {
        let Some(slug) = dir.file_name().and_then(|name| name.to_str()) else {
            self.report(dir, "id");
            return;
        };
        let identity = format!("{prefix}/{slug}");
        let plugin = read_plugin(dir, self.lang, true).and_then(|mut plugin| {
            if is_bundled(&identity) {
                return identify_bundled(plugin, &identity);
            }
            plugin.id = identity;
            if plugin.system {
                self.report(dir, "downgraded");
                plugin.system = false;
            }
            Ok(plugin)
        });
        match plugin {
            Ok(plugin) => {
                self.plugins.insert(plugin.id.clone(), plugin);
            }
            Err(key) => self.report(dir, key),
        }
    }
}

/// Parse manifests only. Execution additionally requires a verified snapshot entry.
pub fn scan(root: &Path, lang: Lang) -> (Vec<Plugin>, Vec<String>) {
    scan_tree(root, lang, false)
}
pub fn development(root: &Path, lang: Lang) -> (Vec<Plugin>, Vec<String>) {
    scan_tree(root, lang, true)
}
fn scan_tree(root: &Path, lang: Lang, development: bool) -> (Vec<Plugin>, Vec<String>) {
    let Ok(root) = std::path::absolute(root) else {
        return (vec![], vec![text(lang, "root").into()]);
    };
    let mut scan = Scan {
        root,
        lang,
        plugins: BTreeMap::new(),
        issues: Vec::new(),
    };
    for owner in scan.directories(&scan.root.join(if development {
        "dev-plugins"
    } else {
        "plugins"
    })) {
        let Some(owner_name) = segment(&owner) else {
            scan.report(&owner, "segment");
            continue;
        };
        for repo in scan.directories(&owner) {
            let Some(repo_name) = segment(&repo) else {
                scan.report(&repo, "segment");
                continue;
            };
            let prefix = if development {
                if owner_name.len() > 76 {
                    scan.report(&owner, "segment");
                    continue;
                }
                format!("dev-{owner_name}/{repo_name}")
            } else {
                format!("{owner_name}/{repo_name}")
            };
            for dir in scan.directories(&repo) {
                if dir.join("plugin.json").symlink_metadata().is_ok() {
                    scan.register(&dir, &prefix);
                }
            }
        }
    }
    (scan.plugins.into_values().collect(), scan.issues)
}

fn segment(dir: &Path) -> Option<&str> {
    dir.file_name()?.to_str().filter(|name| valid_segment(name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    const PAD: &str = include_str!("../../../plugins/scratchpad/plugin.json");

    #[test]
    fn window_capabilities_are_independent_and_user_choice_overrides_defaults() {
        let root = fixture("window-options");
        let mut spec: Value = serde_json::from_str(HELLO).unwrap();
        let base = "plugins/team/repo";
        add(&root, base, "hello", HELLO);
        let read = || scan(&root, Lang::En).0.remove(0);
        let plain = read();
        assert!(
            plain.header_search.is_none() && plain.attached_size.is_none() && !plain.standalone
        );
        let update = |v: &Value| {
            fs::write(root.join(base).join("hello/plugin.json"), v.to_string()).unwrap()
        };
        spec["window"] = json!({"mode":"attachable","default_detached":true,"attached":{"width":800,"height":500},"detached":{"width":960,"height":660}});
        spec["header_search"] = json!({"zh":"查询","en":"Filter"});
        update(&spec);
        let p = read();
        assert_eq!(p.header_search.as_deref(), Some("Filter"));
        assert_eq!(p.attached_size.unwrap().logical(true), (800., 500.));
        assert_eq!(p.detached_size.unwrap().logical(false), (960., 660.));
        let mut prefs = Preferences::load(&root).0;
        assert!(prefs.for_plugin(&p).auto_detach);
        assert!(prefs.set(&p.id, Policy::default()));
        assert!(!prefs.for_plugin(&p).auto_detach);
        spec["window"]["mode"] = json!("standalone");
        update(&spec);
        let independent = read();
        assert!(
            independent.standalone
                && independent.header_search.is_none()
                && prefs.for_plugin(&independent).auto_detach
        );
        fs::remove_dir_all(root).unwrap();
    }
    const HELLO: &str = include_str!("../../../examples/hello/plugin.json");

    #[test]
    fn scans_bundled_plugins_and_searches_both_languages() {
        let root = fixture("bundled");
        add(&root, "plugins/fynntang/keywake", "scratchpad", PAD);
        let (plugins, errors) = scan(&root, Lang::Zh);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(plugins.len(), 1);
        assert_eq!(plugins[0].id, BUNDLED);
        assert_eq!(plugins[0].name, "计算稿纸");
        assert_eq!(plugins[0].languages, ["zh", "en"]);
        assert_eq!(
            plugins[0].icon,
            serde_json::from_str::<Value>(PAD).unwrap()["icon"]
        );
        assert!(plugins[0].arithmetic_preview && plugins[0].background);
        assert!(plugins[0].commands.iter().any(|term| term == "计算"));
        assert!(plugins[0].matches(" Calc ") && plugins[0].matches(""));
        assert!(plugins[0].matches("FynnTang/KeyWake"));
        assert!(plugins.iter().all(|p| p.system && p.path.is_absolute()));

        add(&root, "plugins/acme/examples", "hello", HELLO);
        let (plugins, errors) = scan(&root, Lang::En);
        fs::remove_dir_all(root).unwrap();
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(plugins.len(), 2);
        assert_eq!(plugins[0].id, "acme/examples/hello");
        assert!(!plugins[0].system && plugins[0].matches("示例"));
        assert_eq!(
            plugins[0].icon_spec,
            serde_json::from_str::<Value>(HELLO).unwrap()["icon"]
        );
        assert_eq!(plugins[0].icon, plugins[0].icon_spec);
        assert!(!plugins[0].background && !plugins[0].arithmetic_preview);
        assert!(
            plugins[0]
                .commands
                .iter()
                .any(|term| term == "click counter")
        );
        assert!(plugins[0].matches("点击计数"));
        assert!(plugins[1].matches("计算"));
    }

    #[test]
    fn optional_metadata_is_compatible_with_old_or_invalid_feedback_records() {
        let root = fixture("feedback");
        let mut manifest: Value = serde_json::from_str(HELLO).unwrap();
        for field in ["author", "version", "releases", "feedback"] {
            manifest.as_object_mut().unwrap().remove(field);
        }
        let folder = root.join("plugins/team/repo/hello");
        add(&root, "plugins/team/repo", "hello", &manifest.to_string());
        let old = load(&folder, false, Lang::Zh).unwrap();
        assert!(old.author.is_empty() && old.version.is_empty());
        assert!(old.releases.is_empty() && old.feedback.is_none());

        manifest["author"] = json!("Team");
        manifest["version"] = json!("1.2.3");
        for invalid in [
            json!("https://example.org/"),
            json!({"page": false}),
            json!({"endpoint": "https://api.example.org/"}),
            json!({"page":"https://example.org/", "endpoint":"https://10.0.0.3/"}),
        ] {
            manifest["feedback"] = invalid;
            add(&root, "plugins/team/repo", "hello", &manifest.to_string());
            assert!(load(&folder, false, Lang::Zh).unwrap().feedback.is_none());
        }
        manifest["feedback"] = json!({"page":"https://EXAMPLE.org"});
        manifest["releases"] = json!([{
            "version":"1.2.3", "changes":{"en":"Updated"}
        }]);
        add(&root, "plugins/team/repo", "hello", &manifest.to_string());
        let (plugins, issues) = scan(&root, Lang::En);
        assert!(issues.is_empty());
        let plugin = &plugins[0];
        assert_eq!(plugin.author, "Team");
        assert_eq!(plugin.version, "1.2.3");
        assert_eq!(
            plugin.feedback.as_ref().unwrap().page,
            "https://example.org/"
        );
        assert_eq!(plugin.releases[0].version, "1.2.3");
        assert!(plugin.bytes.is_some_and(|bytes| bytes > 0));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn owner_and_repository_names_are_single_portable_components() {
        for name in ["org.key", "repo-x", "a_b", "12", "0.abc", "com10"] {
            assert!(valid_segment(name), "{name}");
        }
        assert!(valid_segment(&"a".repeat(80)));
        assert!(!valid_segment(&"a".repeat(81)));
        for name in [
            "", ".hidden", "..", "a.", "-a", "_a", "a/b", "a\\b", "A", "中文", "con", "lpt1.doc",
            "aux.log", "com9", "nul", "prn", "b:c",
        ] {
            assert!(!valid_segment(name), "{name}");
        }
    }

    #[test]
    fn repositories_keep_same_slug_independent_from_legacy_installations() {
        let root = fixture("repositories");
        for folder in ["plugins", "extensions"] {
            add(&root, folder, "hello", HELLO);
        }
        let (plugins, issues) = scan(&root, Lang::En);
        assert!(issues.is_empty() && plugins.is_empty());
        let (mut home, _) = Home::load(&root, &plugins);
        assert!(home.used("hello") && home.toggle("hello"));
        let history = root.join("keywake-home.json");
        let before = fs::read(&history).unwrap();
        for folder in ["plugins/team/repo", "plugins/team/other"] {
            add(&root, folder, "hello", HELLO);
        }
        let (plugins, issues) = scan(&root, Lang::En);
        assert!(issues.is_empty(), "{issues:?}");
        assert_eq!(
            plugins.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
            ["team/other/hello", "team/repo/hello"]
        );
        assert!(plugins[1].matches("TEAM/REPO") && plugins[1].matches("hello"));
        assert!(plugins.iter().all(|p| !p.system));
        for folder in ["plugins/hello", "extensions/hello"] {
            let path = root.join(folder);
            assert_eq!(fs::read_to_string(path.join("plugin.json")).unwrap(), HELLO);
            assert!(path.join(format!("hello{EXE_SUFFIX}")).is_file());
        }

        let (mut home, _) = Home::load(&root, &plugins);
        assert!(home.group(&plugins, true, true).0.is_empty());
        assert!(home.group(&plugins, false, true).0.is_empty());
        assert_eq!(fs::read(history).unwrap(), before);
        let (mut prefs, _) = Preferences::load(&root);
        let custom = Policy {
            auto_detach: true,
            ..Default::default()
        };
        assert!(prefs.set(&plugins[0].id, custom));
        assert!(home.toggle(&plugins[1].id));
        let (home, _) = Home::load(&root, &plugins);
        let (prefs, _) = Preferences::load(&root);
        assert_eq!(prefs.get(&plugins[0].id), custom);
        assert_eq!(prefs.get(&plugins[1].id), Policy::default());
        assert_eq!(prefs.get("hello"), Policy::default());
        assert_eq!(home.group(&plugins, true, false).0[0].id, plugins[1].id);
        assert!(home.is_pinned("hello"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn bundled_upgrade_prefers_new_layout_and_retains_legacy_storage_keys() {
        let root = fixture("upgrade");
        add(&root, "plugins", "scratchpad", PAD);
        let (old, issues) = scan(&root, Lang::Zh);
        assert!(issues.is_empty() && old.is_empty());
        assert_eq!(storage_id(BUNDLED), "scratchpad");
        let (mut home, _) = Home::load(&root, &old);
        assert!(home.toggle("scratchpad"));
        assert!(home.used("scratchpad"));
        let (mut prefs, _) = Preferences::load(&root);
        let preloaded = Policy {
            preload: true,
            ..Default::default()
        };
        assert!(prefs.set("scratchpad", preloaded));

        add(&root, "plugins/fynntang/keywake", "scratchpad", PAD);
        add(&root, "plugins/other/plugins", "scratchpad", PAD);
        let (plugins, issues) = scan(&root, Lang::Zh);
        assert_eq!(issues.len(), 1, "{issues:?}");
        assert_eq!(plugins.len(), 2);
        assert!(plugins[0].system && !plugins[1].system);
        assert_eq!(plugins[0].id, BUNDLED);
        assert!(
            plugins[0]
                .path
                .starts_with(root.join("plugins").join(BUNDLED))
        );
        assert_eq!(plugins[1].id, "other/plugins/scratchpad");
        assert!(root.join("plugins/scratchpad/plugin.json").is_file());
        let (mut home, _) = Home::load(&root, &plugins);
        let (mut prefs, _) = Preferences::load(&root);
        assert!(home.is_pinned(BUNDLED));
        assert_eq!(home.group(&plugins, false, false).0[0].id, BUNDLED);
        assert_eq!(prefs.get(BUNDLED), preloaded);
        assert_eq!(prefs.get(&plugins[1].id), Policy::default());
        assert!(home.used(BUNDLED));
        assert!(prefs.set(BUNDLED, Policy::default()));
        for filename in ["keywake-home.json", "keywake-settings.json"] {
            let contents = fs::read_to_string(root.join(filename)).unwrap();
            assert!(contents.contains("\"scratchpad\"") && !contents.contains(BUNDLED));
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn third_party_system_claims_are_downgraded_on_scan_but_rejected_in_archives() {
        let root = fixture("untrusted");
        let mut m: Value = serde_json::from_str(HELLO).unwrap();
        m["system"] = json!(true);
        m["default_pinned"] = json!(true);
        m["icon"] = json!("assets/icon.png");
        add(&root, "plugins/team/other", "hello", &m.to_string());
        add(&root, "plugins/team/tools", "hello", &m.to_string());
        let (plugins, issues) = scan(&root, Lang::En);
        assert_eq!((plugins.len(), issues.len()), (2, 2));
        assert!(issues.iter().all(|s| s.contains("third-party")));
        assert!(
            plugins
                .iter()
                .all(|p| !p.system && p.icon == p.icon_spec && p.icon == "assets/icon.png")
        );
        let (home, _) = Home::load(&root, &plugins);
        assert!(home.group(&plugins, true, false).0.is_empty());
        assert!(load(&root.join("plugins/team/other/hello"), false, Lang::En).is_err());
        assert!(load(&root.join("plugins/team/tools/hello"), true, Lang::En).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn bundled_todo_does_not_inherit_flat_todo_privileges_or_preferences() {
        let root = fixture("todo-identities");
        let mut todo: Value = serde_json::from_str(HELLO).unwrap();
        todo["id"] = json!("todo");
        todo["executable"] = json!("todo");
        todo["system"] = json!(true);
        add(&root, "plugins", "todo", &todo.to_string());
        add(&root, "plugins/fynntang/keywake", "todo", &todo.to_string());
        add(&root, "plugins/other/keywake", "todo", &todo.to_string());
        assert!(is_bundled(TODO) && is_bundled(BUNDLED));
        assert!(!is_bundled("todo") && !is_bundled("other/keywake/todo"));
        let (plugins, issues) = scan(&root, Lang::Zh);
        assert_eq!((plugins.len(), issues.len()), (2, 1));
        assert!(plugins.iter().all(|p| p.system == (p.id == TODO)));
        assert!(plugins.iter().any(|p| p.id == TODO));
        assert!(plugins.iter().all(|p| p.id != "todo"));

        let (mut prefs, _) = Preferences::load(&root);
        let (mut home, _) = Home::load(&root, &plugins);
        assert!(home.toggle("todo"));
        assert!(home.used(TODO));
        assert!(prefs.set(
            "todo",
            Policy {
                preview: true,
                ..Policy::default()
            }
        ));
        assert!(prefs.set(
            TODO,
            Policy {
                preload: true,
                ..Policy::default()
            }
        ));
        let (prefs, _) = Preferences::load(&root);
        let (home, _) = Home::load(&root, &plugins);
        assert!(home.is_pinned("todo") && !home.is_pinned(TODO));
        assert_eq!(home.group(&plugins, false, false).0[0].id, TODO);
        assert!(prefs.get("todo").preview && !prefs.get("todo").preload);
        assert!(prefs.get(TODO).preload && !prefs.get(TODO).preview);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn designated_bundled_path_requires_a_matching_system_manifest() {
        let root = fixture("reserved");
        let mut m: Value = serde_json::from_str(PAD).unwrap();
        m["system"] = json!(false);
        add(
            &root,
            "plugins/fynntang/keywake",
            "scratchpad",
            &m.to_string(),
        );
        let (plugins, issues) = scan(&root, Lang::Zh);
        assert!(plugins.is_empty() && issues.len() == 1);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn plugin_ids_are_portable_directory_names() {
        for id in ["hello", "unit-price_2", "plugin123", "com10"] {
            assert!(valid_id(id));
        }
        for id in [
            "", "-start", "_", "1x", "Hello", "中文", "foo.bar", ".", "..", "../x", "a\\b", "con",
            "prn", "aux", "nul", "com1", "lpt9", "bad ",
        ] {
            assert!(!valid_id(id), "{id}");
        }
    }

    #[test]
    fn plugin_languages_and_fallbacks_are_independent_of_ui_language() {
        let root = fixture("languages");
        fs::create_dir(root.join("plugins")).unwrap();
        let mut m: Value = serde_json::from_str(HELLO).unwrap();
        m["name"] = json!({"zh":"计数器"});
        m["description"] = json!({"en":"Click counter"});
        m["keywords"] = json!({"zh":["次数"]});
        m["commands"] = json!({"zh":["点击计数"]});
        m.as_object_mut().unwrap().remove("languages");
        add(&root, "plugins/team/repo", "hello", &m.to_string());
        for lang in [Lang::Zh, Lang::En] {
            let (plugins, errors) = scan(&root, lang);
            assert!(errors.is_empty(), "{errors:?}");
            assert_eq!(plugins[0].languages, ["zh"]);
            assert_eq!(plugins[0].name, "计数器");
            assert_eq!(plugins[0].description, "Click counter");
            assert_eq!(plugins[0].commands, ["点击计数"]);
            assert!(plugins[0].matches("次数"));
        }
        m["languages"] = json!(["zh", "bad\ntag"]);
        add(&root, "plugins/team/repo", "hello", &m.to_string());
        assert!(scan(&root, Lang::Zh).0.is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(any(windows, unix))]
    #[test]
    fn discovery_rejects_a_link_to_an_external_plugin() {
        #[cfg(unix)]
        use std::os::unix::fs::symlink as link_dir;
        #[cfg(windows)]
        use std::os::windows::fs::symlink_dir as link_dir;
        let root = fixture("links");
        add(&root, "plugins/fynntang/keywake", "scratchpad", PAD);
        add(&root, "outside", "hello", HELLO);
        let repo = root.join("plugins/team/repo");
        fs::create_dir_all(&repo).unwrap();
        let linked = link_dir(root.join("outside/hello"), repo.join("hello"));
        #[cfg(windows)]
        if linked
            .as_ref()
            .is_err_and(|e| e.raw_os_error() == Some(1314))
        {
            // Creating links requires Developer Mode or the symlink privilege.
            fs::remove_dir_all(root).unwrap();
            return;
        }
        linked.unwrap();
        let (plugins, errors) = scan(&root, Lang::En);
        fs::remove_dir_all(root).unwrap();
        assert_eq!(plugins.len(), 1);
        assert_eq!(plugins[0].id, BUNDLED);
        assert_eq!(errors.len(), 1);
    }

    #[test]
    fn settings_match_both_languages_but_never_empty_input() {
        for query in [
            "设置",
            "管理中心",
            "  SETTINGS ",
            "plugin manager",
            "Preferences",
        ] {
            assert!(destination(query).is_some());
        }
        for query in ["", "   ", "计算", "2+3"] {
            assert!(destination(query).is_none());
        }
        for term in ["市场", "插件市场", "插件", "  pLugins  ", "marketplace"] {
            assert_eq!(destination(term), Some(Destination::Discover));
        }
        assert_eq!(destination("已安装"), Some(Destination::Installed));
        assert_eq!(destination("管理来源"), None);
    }

    #[test]
    fn preferences_persist_per_plugin_without_modifying_home() {
        let root = fixture("settings");
        let (mut preferences, failed) = Preferences::load(&root);
        assert!(!failed);
        assert_eq!(preferences.get("one"), Policy::default());
        assert!(!root.join("keywake-settings.json").exists());
        let first = Policy {
            auto_detach: true,
            preview: true,
            ..Policy::default()
        };
        let second = Policy {
            quit_on_background: true,
            ..Policy::default()
        };
        assert!(preferences.set("one", first));
        assert!(preferences.set("two", second));
        let (mut preferences, failed) = Preferences::load(&root);
        assert!(!failed);
        assert_eq!(preferences.get("one"), first);
        assert_eq!(preferences.get("two"), second);
        assert!(preferences.set("one", Policy::default()));
        let (preferences, failed) = Preferences::load(&root);
        assert!(!failed);
        assert_eq!(preferences.get("one"), Policy::default());
        assert_eq!(preferences.get("two"), second);
        assert!(!root.join("keywake-home.json").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn invalid_preferences_keep_original_file() {
        let root = fixture("settings-invalid");
        let path = root.join("keywake-settings.json");
        let invalid = r#"{"one":{"preload":"invalid"}}"#;
        fs::write(&path, invalid).unwrap();
        let (mut preferences, failed) = Preferences::load(&root);
        assert!(failed);
        assert_eq!(preferences.get("one"), Policy::default());
        let updated = Policy {
            preload: true,
            ..Policy::default()
        };
        assert!(!preferences.set("one", updated));
        assert_eq!(preferences.get("one"), updated);
        assert_eq!(fs::read_to_string(path).unwrap(), invalid);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn home_persists_unpinning_and_orders_recent_plugins_by_last_use() {
        let root = fixture("history");
        add(&root, "plugins/fynntang/keywake", "scratchpad", PAD);
        add(&root, "plugins/team/repo", "hello", HELLO);
        let (plugins, _) = scan(&root, Lang::Zh);
        let (mut home, failed) = Home::load(&root, &plugins);
        assert!(!failed);
        assert!(home.group(&plugins, false, false).0.is_empty());
        assert_eq!(home.group(&plugins, true, false).0.len(), 1);
        assert!(home.is_pinned(BUNDLED));
        assert!(home.toggle(BUNDLED));
        let (mut home, failed) = Home::load(&root, &plugins);
        assert!(!failed && !home.is_pinned("scratchpad"));
        for id in ["team/repo/hello", BUNDLED, "team/repo/hello"] {
            assert!(home.used(id));
        }
        let (home, failed) = Home::load(&root, &plugins);
        fs::remove_dir_all(root).unwrap();
        assert!(!failed);
        let (recent, more) = home.group(&plugins, false, true);
        assert!(!more);
        assert_eq!(recent.len(), 2);
        assert_eq!(recent[0].id, "team/repo/hello");
        assert_eq!(recent[1].id, BUNDLED);
        assert!(home.group(&plugins, true, true).0.is_empty());
    }

    #[test]
    fn home_expands_only_above_sixteen_installed_items_per_group() {
        let root = fixture("groups");
        let mut manifest: Value = serde_json::from_str(HELLO).unwrap();
        manifest.as_object_mut().unwrap().remove("icon");
        manifest.as_object_mut().unwrap().remove("commands");
        manifest["default_pinned"] = json!(true);
        for index in 0..17 {
            let id = format!("item{index:02}");
            manifest["id"] = json!(id);
            manifest["executable"] = json!(id);
            add(&root, "plugins/team/repo", &id, &manifest.to_string());
        }
        let (plugins, _) = scan(&root, Lang::En);
        assert_eq!(plugins.len(), 17);
        assert_eq!(plugins[0].icon, "puzzle");
        assert_eq!(plugins[0].commands, [plugins[0].name.as_str()]);
        let (mut home, failed) = Home::load(&root, &plugins);
        assert!(!failed && home.group(&plugins, true, false).0.is_empty());
        for plugin in &plugins {
            assert!(home.toggle(&plugin.id));
            assert!(home.used(&plugin.id));
        }
        let (home, failed) = Home::load(&root, &plugins);
        fs::remove_dir_all(root).unwrap();
        assert!(!failed);
        for pinned in [false, true] {
            let (sixteen, more) = home.group(&plugins[..16], pinned, false);
            assert_eq!((sixteen.len(), more), (16, false));
            let (collapsed, more) = home.group(&plugins, pinned, false);
            assert_eq!((collapsed.len(), more), (16, true));
            let (all, more) = home.group(&plugins, pinned, true);
            assert_eq!((all.len(), more), (17, true));
        }
    }

    #[test]
    fn home_never_overwrites_damaged_data() {
        let root = fixture("damaged");
        let path = root.join("keywake-home.json");
        fs::write(&path, "{").unwrap();
        let (mut home, failed) = Home::load(&root, &[]);
        assert!(failed);
        assert!(!home.used("a") && !home.toggle("b"));
        assert!(home.is_pinned("b"));
        assert_eq!(fs::read_to_string(path).unwrap(), "{");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn skips_bad_entries_and_falls_back_to_available_language() {
        let root = fixture("invalid");
        add(&root, "plugins/fynntang/keywake", "scratchpad", PAD);
        add(&root, "plugins/team/repo", "broken", "{");
        add(&root, "plugins/team/repo", "other", HELLO);
        for (id, key, value) in [
            ("future", "protocol", json!(keywake_protocol::VERSION + 1)),
            ("escape", "executable", json!("../hello/hello")),
            ("absent", "executable", json!("missing")),
            ("hello", "name", json!({"zh":"你好"})),
        ] {
            let mut manifest: Value = serde_json::from_str(HELLO).unwrap();
            manifest["id"] = json!(id);
            manifest["executable"] = json!(id);
            manifest[key] = value;
            add(&root, "plugins/team/repo", id, &manifest.to_string());
        }
        let (plugins, errors) = scan(&root, Lang::En);
        fs::remove_dir_all(root).unwrap();
        assert_eq!(errors.len(), 5, "{errors:?}");
        assert_eq!(plugins.len(), 2);
        assert_eq!(plugins[1].name, "你好");
        assert!(plugins[0].system);
    }

    fn fixture(label: &str) -> PathBuf {
        let root =
            std::env::temp_dir().join(format!("keywake-catalog-{label}-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        root
    }

    fn add(root: &Path, folder: &str, id: &str, data: &str) {
        let dir = root.join(folder).join(id);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("plugin.json"), data).unwrap();
        fs::write(dir.join(format!("{id}{EXE_SUFFIX}")), []).unwrap();
    }
}
