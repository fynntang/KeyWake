//! Package a local SDK plugin without running its code or walking its tree.
use crate::{compatibility, paths::link, store::PACKAGE_LIMIT};
use keywake_catalog::workspace::safe_root;
use std::{
    env::consts::EXE_SUFFIX,
    fs,
    io::{self, Read},
    path::Path,
};
use zip::{ZipWriter, write::SimpleFileOptions};

const INVALID: &str = "market_manifest";
const WRITE: &str = "market_write";
const LIMIT: &str = "market_limits";
const UNSAFE: &str = "market_path";
const EXISTS: &str = "dev_pack_exists";
const MIB: u64 = 1024 * 1024;

pub fn pack_development(dir: &Path, dest: &Path) -> Result<(), &'static str> {
    let parent = dest.parent().filter(|p| safe_root(p)).ok_or(UNSAFE)?;
    if !safe_root(dir)
        || !dest
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"))
        || !dest
            .file_name()
            .and_then(|s| s.to_str())
            .is_some_and(crate::paths::valid_part)
    {
        return Err(UNSAFE);
    }
    if dest.symlink_metadata().is_ok() {
        return Err(EXISTS);
    }
    let plugin = keywake_catalog::load(dir, false, keywake_i18n::Lang::Zh).map_err(|_| INVALID)?;
    compatibility::check(&plugin)?;
    let exe = format!("{}{EXE_SUFFIX}", plugin.id);
    if plugin.path != dir.join(&exe) {
        return Err(INVALID);
    }
    let mut names = vec!["plugin.json".to_owned(), exe];
    if plugin.icon_spec.contains(['/', '\\', '.']) {
        if plugin.icon_spec != "assets/icon.png" {
            return Err(INVALID);
        }
        names.push(plugin.icon_spec);
    }
    let locales = match dir.join("locales").symlink_metadata() {
        Ok(m) if m.is_dir() && !link(&m) => true,
        Err(e) if e.kind() == io::ErrorKind::NotFound => false,
        _ => return Err(UNSAFE),
    };
    for lang in plugin.languages {
        if !matches!(lang.as_str(), "zh" | "en") {
            return Err(INVALID);
        }
        let name = format!("locales/{lang}.json");
        if locales && !names.contains(&name) {
            names.push(name);
        }
    }
    let mut temp = tempfile::NamedTempFile::new_in(parent).map_err(|_| WRITE)?;
    let mut zip = ZipWriter::new(temp.as_file_mut());
    let mut remaining = 128 * MIB;
    for name in names {
        let path = dir.join(&name);
        if !safe_root(path.parent().ok_or(UNSAFE)?) {
            return Err(UNSAFE);
        }
        let meta = path.symlink_metadata().map_err(|_| INVALID)?;
        if !meta.is_file() || link(&meta) {
            return Err(UNSAFE);
        }
        let bound = remaining.min(if name == "plugin.json" {
            MIB / 4
        } else if name.contains('/') {
            MIB
        } else {
            128 * MIB
        });
        if meta.len() > bound {
            return Err(LIMIT);
        }
        zip.start_file(&name, SimpleFileOptions::default())
            .map_err(|_| "market_zip")?;
        let copied = io::copy(
            &mut fs::File::open(path).map_err(|_| INVALID)?.take(bound + 1),
            &mut zip,
        )
        .map_err(|_| WRITE)?;
        if copied > bound || copied != meta.len() {
            return Err(LIMIT);
        }
        remaining -= copied;
    }
    let file = zip.finish().map_err(|_| WRITE)?;
    if file.metadata().map_err(|_| WRITE)?.len() > PACKAGE_LIMIT as u64 {
        return Err(LIMIT);
    }
    file.sync_all().map_err(|_| WRITE)?;
    temp.persist_noclobber(dest).map_err(|e| {
        if e.error.kind() == io::ErrorKind::AlreadyExists {
            EXISTS
        } else {
            WRITE
        }
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packs_only_explicit_runtime_files_without_replacing_anything() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("hello");
        let sample = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/hello");
        for d in ["assets", "locales", "cache"] {
            fs::create_dir_all(dir.join(d)).unwrap();
        }
        for f in [
            "plugin.json",
            "assets/icon.png",
            "locales/zh.json",
            "locales/en.json",
        ] {
            fs::copy(sample.join(f), dir.join(f)).unwrap();
        }
        for f in [
            ".env",
            "cache/secret",
            "assets/key.pem",
            "locales/config.json",
            "run.cmd",
        ] {
            fs::write(dir.join(f), "never include").unwrap();
        }
        let exe = format!("hello{EXE_SUFFIX}");
        fs::copy(std::env::current_exe().unwrap(), dir.join(&exe)).unwrap();
        let out = temp.path().join("hello.zip");
        pack_development(&dir, &out).unwrap();
        assert_eq!(pack_development(&dir, &out), Err(EXISTS));
        let zip = zip::ZipArchive::new(fs::File::open(out).unwrap()).unwrap();
        assert_eq!(zip.len(), 5);
        for name in [
            "plugin.json",
            &exe,
            "assets/icon.png",
            "locales/zh.json",
            "locales/en.json",
        ] {
            assert!(zip.file_names().any(|n| n.unwrap() == name));
        }
        fs::write(dir.join(exe), "invalid").unwrap();
        let bad = temp.path().join("bad.zip");
        assert!(pack_development(&dir, &bad).is_err());
        assert!(!bad.exists());
    }
}
