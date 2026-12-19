use super::{Launcher, panel};
use super::{Plugin, management::text, ui};
use gpui_kit::{Context, Window};
use keywake_i18n::Lang;
use std::{
    fs::{self, File},
    path::Path,
};

fn safe_folder(path: &Path) -> bool {
    path.symlink_metadata().is_ok_and(|m| {
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if m.file_attributes() & 0x400 != 0 {
                return false;
            }
        }
        m.is_dir() && !m.is_symlink()
    })
}

impl Launcher {
    pub(crate) fn change_unpacked(
        &mut self,
        dir: &Path,
        add: bool,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        if !self.dev_enabled || self.market.progress.is_some() {
            return Err("dev_error");
        }
        let mut settings = self.general.clone();
        if add {
            let plugin = unpacked(dir, self.lang)?;
            if self
                .plugins
                .iter()
                .any(|p| p.id == plugin.id || p.path == plugin.path)
                || settings.unpacked.iter().any(|path| path == dir)
            {
                return Err("dev_duplicate");
            }
            settings.unpacked.push(dir.to_owned());
        } else {
            if self.sessions().any(|a| a.plugin.path.parent() == Some(dir)) {
                return Err("dev_error");
            }
            settings.unpacked.retain(|path| path != dir);
        }
        self.save_development(settings, cx)
    }

    pub(super) fn set_dev_enabled(
        &mut self,
        enabled: bool,
        _w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let folder = self.root.join("dev-plugins");
        if enabled {
            if !folder.exists() && fs::create_dir(&folder).is_err() {
                return false;
            }
            if !safe_folder(&folder) {
                return false;
            }
        } else if self.sessions().any(|a| a.plugin.id.starts_with("dev-")) {
            return false;
        }
        let mut settings = self.general.clone();
        settings.dev_plugins = enabled;
        self.save_development(settings, cx).is_ok()
    }

    fn save_development(
        &mut self,
        mut settings: keywake_catalog::General,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        settings.save(&self.general)?;
        self.dev_enabled = settings.dev_plugins;
        self.general = settings;
        self.preview = None;
        self.preview_task = None;
        self.scan_plugins();
        self.refresh_grants();
        self.selected = 0;
        cx.notify();
        Ok(())
    }

    pub(super) fn scan_plugins(&mut self) {
        (self.plugins, self.errors) =
            scan_with_market(&self.root, self.lang, self.market.catalog.as_deref());
    }
}

// A directory selected directly has no publisher. The leading '-' after dev-
// cannot collide with a valid publisher from the dev-plugins tree.
fn unpacked(dir: &Path, lang: Lang) -> Result<Plugin, &'static str> {
    use keywake_locations::{Kind, Provider};
    use sha2::{Digest, Sha256};
    use std::fmt::Write;
    #[cfg(windows)]
    let local = dir
        .to_str()
        .and_then(|s| s.strip_prefix(r"\\?\"))
        .map(Path::new)
        .unwrap_or(dir);
    #[cfg(not(windows))]
    let local = dir;
    if !local.is_absolute()
        || keywake_location_platform::System.inspect(local) != Kind::Folder
        || !safe_folder(dir)
    {
        return Err("market_path");
    }
    let mut p = keywake_catalog::load(dir, false, lang).map_err(|_| "dev_invalid")?;
    keywake_market::compatibility::check(&p)?;
    let path = dir.canonicalize().map_err(|_| "market_path")?;
    let mut digest = String::with_capacity(64);
    for byte in Sha256::digest(path.as_os_str().as_encoded_bytes()) {
        write!(&mut digest, "{byte:02x}").unwrap();
    }
    p.id = format!("dev--path/{digest}/{}", p.id);
    Ok(p)
}

fn verified_file(path: &Path, expected: &str, limit: u64) -> Option<File> {
    let mut options = File::options();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(1);
    }
    let mut f = options.open(path).ok()?;
    if f.metadata().ok()?.len() > limit {
        return None;
    }
    panel::digest(&mut f)?
        .eq_ignore_ascii_case(expected)
        .then_some(f)
}

// Hold both checked files through process creation. Development programs have
// separate paths and identities and are never eligible for bundled privileges.
pub(super) fn guard(root: &Path, p: &Plugin, dev: bool) -> Option<Vec<File>> {
    if dev && p.id.starts_with("dev--path/") && !p.system && p.reviewed_hashes.is_none() {
        let dir = p.path.parent()?;
        let settings = keywake_catalog::General::load(root);
        if !settings.dev_plugins || !settings.unpacked.iter().any(|path| path == dir) {
            return None;
        }
        let checked = unpacked(dir, Lang::En).ok()?;
        return (checked.id == p.id && checked.path == p.path).then(Vec::new);
    }
    let (base, id) = match p.id.strip_prefix("dev-") {
        Some(id) if dev && !p.system && p.reviewed_hashes.is_none() => ("dev-plugins", id),
        Some(_) => return None,
        None => ("plugins", p.id.as_str()),
    };
    let mut dir = root.join(base);
    if !safe_folder(&dir) {
        return None;
    }
    for segment in id.split('/') {
        dir.push(segment);
        if !safe_folder(&dir) {
            return None;
        }
    }
    if p.path.parent() != Some(&dir) {
        return None;
    }
    if base == "dev-plugins" {
        return Some(Vec::new());
    }
    let [binary, manifest] = p.reviewed_hashes.as_ref()?;
    Some(vec![
        verified_file(&dir.join("plugin.json"), manifest, 256 * 1024)?,
        verified_file(&p.path, binary, 128 * 1024 * 1024)?,
    ])
}

#[cfg(all(test, windows, feature = "window-tests"))]
fn fixture(id: &str) -> Option<String> {
    if !std::env::var("KEYWAKE_PRIVATE_DESKTOP")
        .ok()?
        .starts_with("KeyWake-Tests-")
    {
        return None;
    }
    let name = match id {
        keywake_catalog::CLIPBOARD => "panel-fixture.exe",
        "fynntang/keywake/structured-data" => "source-fixture.exe",
        _ => return None,
    };
    panel::digest(
        &mut File::open(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../target/release/examples")
                .join(name),
        )
        .ok()?,
    )
}

pub(super) fn scan(root: &Path, lang: Lang) -> (Vec<Plugin>, Vec<String>) {
    scan_with_market(root, lang, None)
}

fn scan_with_market(
    root: &Path,
    lang: Lang,
    current: Option<&keywake_market::Market>,
) -> (Vec<Plugin>, Vec<String>) {
    let (mut plugins, mut warnings) = keywake_catalog::scan(root, lang);
    let market = keywake_market::Market::load(root, &root.join("data"));
    if let Some(error) = market.sources().first().and_then(|s| s.error) {
        warnings.push(text(lang, error).into());
    }
    // Never pair a manifest from one snapshot with an executable from another.
    let entries = current
        .into_iter()
        .chain([&market])
        .flat_map(|m| m.sources())
        .filter(|s| s.enabled)
        .filter_map(|s| s.index.as_ref())
        .flat_map(|index| &index.plugins)
        .filter_map(|item| Some((item, item.package()?)));
    plugins.retain_mut(|p| {
        let verified = entries.clone().any(|(item, package)| {
            if item.identity != p.id
                || p.id.starts_with("dev-")
                || item.version != p.version
                || p.path.file_stem() != Some(item.id.as_ref())
            {
                return false;
            }
            let binary = &package.executable_sha256;
            #[cfg(all(test, windows, feature = "window-tests"))]
            let binary = &fixture(&p.id).unwrap_or_else(|| binary.clone());
            p.reviewed_hashes = Some([binary.clone(), package.manifest_sha256.clone()]);
            guard(root, p, false).is_some()
        });
        if !verified {
            warnings.push(format!("{} · {}", p.id, text(lang, "market_hash")));
            return false;
        }
        true
    });
    let settings = keywake_catalog::General::load(root);
    if settings.dev_plugins {
        let (mut dev, issues) = keywake_catalog::development(root, lang);
        for dir in settings.unpacked {
            match unpacked(&dir, lang) {
                Ok(p)
                    if !dev
                        .iter()
                        .chain(&plugins)
                        .any(|other| other.id == p.id || other.path == p.path) =>
                {
                    dev.push(p)
                }
                Ok(_) => warnings.push(text(lang, "dev_duplicate").into()),
                Err(key) => warnings.push(format!("{} · {}", dir.display(), text(lang, key))),
            }
        }
        for plugin in &mut dev {
            plugin.name = format!("[{}] {}", text(lang, "dev_short"), plugin.name);
        }
        plugins.append(&mut dev);
        warnings.extend(issues);
    }
    for p in &mut plugins {
        if let Err(reason) = keywake_market::compatibility::check(p) {
            p.unavailable = Some(reason);
            warnings.push(format!("{} · {}", p.id, text(lang, reason)));
        }
        let Some(dir) = p.path.parent() else { continue };
        p.icon = ui::checked_icon(dir, &p.icon_spec).unwrap_or_else(|error| {
            let hint = match error {
                Some((w, h)) => format!("{} × {} · {}", w, h, text(lang, "icon_size")),
                None => text(lang, "icon_invalid").into(),
            };
            warnings.push(format!("{} · {}", p.id, hint));
            "puzzle".into()
        });
    }
    (plugins, warnings)
}
