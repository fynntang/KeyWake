//! Lightweight, read-only checks for an installed plugin. Recheck before
//! launching: files may have been replaced since the last directory scan.
use crate::{install::native, paths::link};
use keywake_catalog::Plugin;
use serde_json::Value;
use std::{env::consts::EXE_SUFFIX, fs, io::Read, path::Path};

const PLATFORM: &str = "market_platform";
const BINARY: &str = "market_binary";
const MANIFEST_LIMIT: u64 = 256 * 1024;

fn regular(path: &Path) -> Result<fs::Metadata, &'static str> {
    let meta = path.symlink_metadata().map_err(|_| BINARY)?;
    if !meta.is_file() || link(&meta) {
        return Err(BINARY);
    }
    Ok(meta)
}

pub(crate) fn check_platforms(spec: &Value) -> Result<(), &'static str> {
    if let Some(value) = spec.get("platforms") {
        let platforms = value.as_array().ok_or(PLATFORM)?;
        let current = crate::platform();
        if !platforms.iter().all(Value::is_string)
            || !platforms
                .iter()
                .any(|v| v.as_str() == Some(current.as_str()))
        {
            return Err(PLATFORM);
        }
    }
    Ok(())
}

/// Absence of platforms is valid for legacy manifests. An explicit list
/// restricts the target but can never override the actual executable headers.
pub fn check(plugin: &Plugin) -> Result<(), &'static str> {
    let dir = plugin.path.parent().ok_or(BINARY)?;
    let folder = dir.symlink_metadata().map_err(|_| BINARY)?;
    if !folder.is_dir() || link(&folder) {
        return Err(BINARY);
    }
    let manifest = dir.join("plugin.json");
    if regular(&manifest)?.len() > MANIFEST_LIMIT {
        return Err(BINARY);
    }
    let mut text = String::new();
    fs::File::open(manifest)
        .and_then(|file| file.take(MANIFEST_LIMIT + 1).read_to_string(&mut text))
        .map_err(|_| BINARY)?;
    if text.len() as u64 > MANIFEST_LIMIT {
        return Err(BINARY);
    }
    let spec: Value =
        serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| BINARY)?;
    check_platforms(&spec)?;
    let executable = spec["executable"].as_str().ok_or(BINARY)?;
    if executable.contains(['/', '\\', ':', '.'])
        || plugin.path != dir.join(format!("{executable}{EXE_SUFFIX}"))
    {
        return Err(BINARY);
    }
    let _meta = regular(&plugin.path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if _meta.permissions().mode() & 0o111 == 0 {
            return Err(BINARY);
        }
    }
    native::inspect(&plugin.path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use keywake_i18n::Lang;
    use serde_json::json;

    fn fixture() -> (tempfile::TempDir, Plugin) {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("demo");
        fs::create_dir(&dir).unwrap();
        let spec = json!({"id":"demo","protocol":1,"system":false,"executable":"demo",
            "name":{"zh":"测试"},"languages":["zh"],"description":{"zh":"本地"}});
        fs::write(dir.join("plugin.json"), spec.to_string()).unwrap();
        fs::copy(
            std::env::current_exe().unwrap(),
            dir.join(format!("demo{EXE_SUFFIX}")),
        )
        .unwrap();
        let plugin = keywake_catalog::load(&dir, false, Lang::Zh).unwrap();
        (temp, plugin)
    }

    #[test]
    fn accepts_legacy_and_rechecks_current_platform_without_touching_program() {
        let (_temp, p) = fixture();
        let meta = fs::metadata(&p.path).unwrap();
        assert_eq!(check(&p), Ok(()));
        let manifest = p.path.parent().unwrap().join("plugin.json");
        let mut spec: Value = serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
        for list in [
            json!(["other-cpu"]),
            json!([]),
            json!(null),
            json!([crate::platform(), 5]),
            json!(crate::platform()),
            json!(["windows-x86_64", "macos-aarch64", "linux-x86_64"]),
        ] {
            spec["platforms"] = list;
            fs::write(&manifest, spec.to_string()).unwrap();
            assert_eq!(check(&p), Err(PLATFORM));
        }
        spec["platforms"] = json!(["other-cpu", crate::platform()]);
        fs::write(&manifest, format!("\u{feff}{spec}")).unwrap();
        assert_eq!(check(&p), Ok(()));
        let after = fs::metadata(&p.path).unwrap();
        assert_eq!(after.modified().unwrap(), meta.modified().unwrap());
        assert_eq!(after.permissions(), meta.permissions());
    }

    #[test]
    fn stale_plugin_handle_cannot_approve_replaced_or_missing_program() {
        let (_temp, p) = fixture();
        assert_eq!(check(&p), Ok(()));
        fs::write(&p.path, b"#!/bin/sh\nexit 0\n").unwrap();
        assert_eq!(check(&p), Err(BINARY));
        fs::remove_file(&p.path).unwrap();
        assert_eq!(check(&p), Err(BINARY));
        fs::create_dir(&p.path).unwrap();
        assert_eq!(check(&p), Err(BINARY));
    }

    #[cfg(windows)]
    #[test]
    fn windows_machine_type_must_match_even_without_manifest_target() {
        use std::io::{Seek, SeekFrom, Write};
        let (_temp, p) = fixture();
        let mut file = fs::File::options()
            .read(true)
            .write(true)
            .open(&p.path)
            .unwrap();
        file.seek(SeekFrom::Start(0x3c)).unwrap();
        let mut pointer = [0; 4];
        file.read_exact(&mut pointer).unwrap();
        file.seek(SeekFrom::Start(u32::from_le_bytes(pointer) as u64 + 4))
            .unwrap();
        let other: u16 = if cfg!(target_arch = "aarch64") {
            0x8664
        } else {
            0xaa64
        };
        file.write_all(&other.to_le_bytes()).unwrap();
        drop(file);
        assert_eq!(check(&p), Err(PLATFORM));
    }

    #[cfg(unix)]
    #[test]
    fn non_executable_manual_copy_is_not_chmodded() {
        use std::os::unix::fs::PermissionsExt;
        let (_temp, p) = fixture();
        let mode = fs::Permissions::from_mode(0o600);
        fs::set_permissions(&p.path, mode.clone()).unwrap();
        assert_eq!(check(&p), Err(BINARY));
        assert_eq!(
            fs::metadata(&p.path).unwrap().permissions().mode() & 0o777,
            mode.mode()
        );
    }
}
