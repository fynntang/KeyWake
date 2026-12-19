//! Only remove an identity confirmed against a fresh scan. Check every workspace
//! before detaching any tree. Never follow a junction or a link during cleanup.
use keywake_catalog::{BUNDLED, Home, Plugin, Preferences, workspace};
use keywake_i18n::Lang;
use std::{
    fs, io,
    path::{Path, PathBuf},
};

const BLOCKED: &str = "uninstall_blocked";
const BUSY: &str = "uninstall_busy";
const INCOMPLETE: &str = "uninstall_cleanup";
type Result<T> = std::result::Result<T, &'static str>;

pub fn uninstall(
    root: &Path,
    locations: &[PathBuf],
    selected: &Plugin,
    running: bool,
) -> Result<()> {
    if running {
        return Err(BUSY);
    }
    if locations.is_empty() || !workspace::safe_root(root) {
        return Err(BLOCKED);
    }
    let current = keywake_catalog::scan(root, Lang::En)
        .0
        .into_iter()
        .find(|p| p.id == selected.id)
        .ok_or(BLOCKED)?;
    if current.path != selected.path
        || current.version != selected.version
        || current.author != selected.author
        || current.system != selected.system
        || current.feedback != selected.feedback
    {
        return Err(BLOCKED);
    }
    let dir = current.path.parent().ok_or(BLOCKED)?;
    if !workspace::safe_root(dir) {
        return Err(BLOCKED);
    }
    let base = dir.canonicalize().map_err(|_| BLOCKED)?;
    let root = root.canonicalize().map_err(|_| BLOCKED)?;
    let rel = base.strip_prefix(&root).map_err(|_| BLOCKED)?;
    let owned = Path::new("plugins").join(&selected.id);
    if rel != owned || rel.components().count() != 4 {
        return Err(BLOCKED);
    }
    let mut directories = vec![];
    let mut settings = vec![];
    let mut seen = Vec::<PathBuf>::new();
    for location in locations {
        if !workspace::safe_root(location) {
            return Err(BLOCKED);
        }
        let data = location.canonicalize().map_err(|_| BLOCKED)?;
        if seen.contains(&data) {
            continue;
        }
        if seen
            .iter()
            .any(|dir| data.starts_with(dir) || dir.starts_with(&data))
            || root.starts_with(&data)
            || ["plugins", "market"]
                .iter()
                .any(|suffix| data.starts_with(root.join(suffix)))
        {
            return Err(BLOCKED);
        }
        for file in ["keywake-home.json", "keywake-settings.json"] {
            let path = data.join(file);
            if exists(&path)? {
                regular(&path)?;
            }
        }
        let (home, error) = Home::load(&data, &[]);
        let (preferences, bad) = Preferences::load(&data);
        if error || bad {
            return Err(BLOCKED);
        }
        settings.push((home, preferences));
        let leaf = workspace::path(&data, &selected.id).ok_or(BLOCKED)?;
        seen.push(data.clone());
        let mut walk = data.clone();
        for part in leaf.strip_prefix(&data).map_err(|_| BLOCKED)? {
            walk.push(part);
            if !exists(&walk)? {
                break;
            }
            if !workspace::safe_root(&walk) {
                return Err(BLOCKED);
            }
        }
        if exists(&leaf)? {
            if !workspace::owned(&leaf, &selected.id) && !recognizable_data(&leaf, &selected.id)? {
                return Err(BLOCKED);
            }
            directories.push((leaf, data));
        }
    }
    directories.push((base.clone(), root.clone()));
    for (dir, _) in &directories {
        verify(dir, 0, &mut 65536)?;
    }
    // Each rename is local to its volume. Quarantine paths never belong to the
    // discovery tree. Roll back all completed moves if a later rename fails.
    let mut moves = Vec::new();
    for (dir, parent) in &directories {
        let tmp = tempfile::Builder::new()
            .prefix(".keywake-remove-")
            .tempdir_in(parent)
            .map_err(|_| BLOCKED)?;
        moves.push((dir, tmp));
    }
    for (index, (source, stage)) in moves.iter().enumerate() {
        if fs::rename(source, stage.path().join("contents")).is_err() {
            let mut error = BLOCKED;
            for (dest, prior) in moves.into_iter().take(index).rev() {
                if fs::rename(prior.path().join("contents"), dest).is_err() {
                    let _ = prior.keep();
                    error = INCOMPLETE;
                }
            }
            return Err(error);
        }
    }
    let mut ok = true;
    for (mut home, mut preferences) in settings {
        ok &= home.forget(&selected.id);
        ok &= preferences.forget(&selected.id);
    }
    for (_, stage) in moves {
        ok &= stage.close().is_ok();
    }
    if !ok {
        return Err(INCOMPLETE);
    }
    Ok(())
}

fn exists(p: &Path) -> Result<bool> {
    match p.symlink_metadata() {
        Ok(m) if !crate::paths::link(&m) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        _ => Err(BLOCKED),
    }
}
fn regular(p: &Path) -> Result<()> {
    let m = p.symlink_metadata().map_err(|_| BLOCKED)?;
    if !m.is_file() || crate::paths::link(&m) || m.permissions().readonly() {
        return Err(BLOCKED);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(p)
            .map_err(|_| BUSY)?;
    }
    Ok(())
}

fn verify(dir: &Path, depth: usize, remaining: &mut usize) -> Result<()> {
    if depth > 48 {
        return Err(BLOCKED);
    }
    for entry in fs::read_dir(dir).map_err(|_| BLOCKED)? {
        *remaining = remaining.checked_sub(1).ok_or(BLOCKED)?;
        let file = entry.map_err(|_| BLOCKED)?.path();
        let meta = file.symlink_metadata().map_err(|_| BLOCKED)?;
        if crate::paths::link(&meta) {
            return Err(BLOCKED);
        }
        if meta.is_dir() {
            if file.join("plugin.json").exists() {
                return Err(BLOCKED);
            }
            verify(&file, depth + 1, remaining)?;
        } else {
            regular(&file)?;
        }
    }
    Ok(())
}

// Before ownership markers, only the original scratchpad had a known file
// layout. Unknown old folders require manual review, never automatic erasure.
fn recognizable_data(leaf: &Path, id: &str) -> Result<bool> {
    for entry in fs::read_dir(leaf).map_err(|_| BLOCKED)? {
        if id != BUNDLED {
            return Ok(false);
        }
        let path = entry.map_err(|_| BLOCKED)?.path();
        let meta = path.symlink_metadata().map_err(|_| BLOCKED)?;
        if crate::paths::link(&meta) {
            return Err(BLOCKED);
        }
        let name = path.file_name().and_then(|v| v.to_str()).ok_or(BLOCKED)?;
        if name == "config" && meta.is_dir() {
            for file in fs::read_dir(path).map_err(|_| BLOCKED)? {
                let file = file.map_err(|_| BLOCKED)?;
                if file.file_name() != "results.conf"
                    || !file.file_type().map_err(|_| BLOCKED)?.is_file()
                {
                    return Ok(false);
                }
            }
        } else if !meta.is_file()
            || !(matches!(
                name,
                "draft.json" | "history.json" | "history.lock" | "draft.lock"
            ) || (name.starts_with("draft-conflict-") && name.ends_with(".json")))
        {
            return Ok(false);
        }
    }
    Ok(true)
}
#[cfg(test)]
mod tests {
    use super::*;
    use keywake_catalog::scan;
    fn add(root: &Path, id: &str) {
        let dir = root.join("plugins").join(id);
        fs::create_dir_all(&dir).unwrap();
        let name = id.rsplit('/').next().unwrap();
        let mut manifest: serde_json::Value =
            serde_json::from_str(include_str!("../../../examples/hello/plugin.json")).unwrap();
        manifest["system"] = serde_json::json!(id == BUNDLED || id == "scratchpad");
        manifest["id"] = name.into();
        manifest["executable"] = name.into();
        fs::write(dir.join("plugin.json"), manifest.to_string()).unwrap();
        fs::write(
            dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX)),
            b"test",
        )
        .unwrap();
    }

    #[test]
    fn two_roots_same_slug_cancel_busy_unknown_and_fresh_reinstall() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let roots = [root.join("data"), root.join("previous")];
        let a = "alpha/widgets/hello";
        let b = "beta/widgets/hello";
        for id in [a, b, "scratchpad", BUNDLED] {
            add(root, id);
        }
        let all = scan(root, Lang::Zh).0;
        assert_eq!(all.len(), 3);
        let alpha = &all[0];
        for data in &roots {
            fs::create_dir(data).unwrap();
            for id in [a, b] {
                let leaf = workspace::prepare(data, id).unwrap();
                for name in ["config", "cache"] {
                    fs::create_dir(leaf.join(name)).unwrap();
                    fs::write(leaf.join(name).join("test"), id).unwrap();
                }
                fs::write(leaf.join("notes"), id).unwrap();
                let mut prefs = Preferences::load(data).0;
                assert!(prefs.set(
                    id,
                    keywake_catalog::Policy {
                        auto_detach: true,
                        ..Default::default()
                    }
                ));
                let mut home = Home::load(data, &all).0;
                assert!(home.toggle(id));
                assert!(home.used(id));
            }
        }
        let leaf = workspace::path(&roots[0], a).unwrap();
        fs::write(root.join("export.md"), "keep").unwrap();
        assert_eq!(uninstall(root, &roots, alpha, true), Err(BUSY));
        assert_eq!(
            uninstall(root, &[leaf.clone(), roots[0].clone()], alpha, false),
            Err(BLOCKED)
        );
        fs::write(leaf.join(".keywake-owner"), "unrelated").unwrap();
        assert_eq!(uninstall(root, &roots, alpha, false), Err(BLOCKED));
        fs::write(leaf.join(".keywake-owner"), a).unwrap();
        #[cfg(windows)]
        {
            let held = fs::File::open(leaf.join("notes")).unwrap();
            assert_eq!(uninstall(root, &roots, alpha, false), Err(BUSY));
            drop(held);
            if std::os::windows::fs::symlink_dir(root.join("previous"), leaf.join("link")).is_ok() {
                assert_eq!(uninstall(root, &roots, alpha, false), Err(BLOCKED));
                fs::remove_dir(leaf.join("link")).unwrap();
            }
        }
        assert!(alpha.path.exists() && leaf.join("notes").exists());
        uninstall(root, &roots, alpha, false).unwrap();
        assert!(!alpha.path.exists() && all[1].path.exists());
        assert_eq!(fs::read(root.join("export.md")).unwrap(), b"keep");
        add(root, a);
        for data in &roots {
            let prefs = Preferences::load(data).0;
            let home = Home::load(data, &all).0;
            assert!(prefs.get(b).auto_detach && home.is_pinned(b));
            assert!(!prefs.get(a).auto_detach && !home.is_pinned(a));
            assert_eq!(home.group(&all, false, true).0.len(), 1);
            assert!(workspace::path(data, b).unwrap().join("notes").is_file());
            assert!(!workspace::path(data, a).unwrap().exists());
            let fresh = workspace::prepare(data, a).unwrap();
            assert_eq!(fs::read_dir(fresh).unwrap().count(), 1);
        }
        let pad = all.iter().find(|p| p.id == BUNDLED).unwrap();
        fs::create_dir(roots[0].join("scratchpad")).unwrap();
        fs::write(roots[0].join("scratchpad/draft.json"), "fixture").unwrap();
        uninstall(root, &roots, pad, false).unwrap();
        assert!(!roots[0].join("scratchpad").exists());
        assert_eq!(scan(root, Lang::Zh).0.len(), 2);
        assert!(root.join("plugins/scratchpad/plugin.json").exists());
        add(root, BUNDLED);
        assert_eq!(scan(root, Lang::Zh).0.len(), 3);
    }
}
