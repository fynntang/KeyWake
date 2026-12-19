use super::*;
fn install(root: &Path, id: &str, hash: &str, bytes: &[u8]) -> Check {
    super::stage_and_publish(root, id, hash, bytes, || {}, |_| Ok(()))
}
use std::{
    fmt::Write as _,
    io::{Cursor, Write},
};
use zip::{ZipWriter, write::SimpleFileOptions};

const SPEC: &str = r#"{"id":"demo","protocol":1,"system":false,"executable":"demo",
    "author":"Test","version":"1.0.0","feedback":{"page":"https://example.org/issues"},
    "languages":["zh"],"name":{"zh":"示例"},"description":{"zh":"插件示例"}}"#;

fn digest(bytes: &[u8]) -> String {
    let mut hex = String::new();
    for byte in Sha256::digest(bytes) {
        write!(&mut hex, "{byte:02x}").unwrap();
    }
    hex
}

fn package(spec: &str, program: &[u8], extra: &[&str]) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    zip.start_file("plugin.json", opts).unwrap();
    zip.write_all(spec.as_bytes()).unwrap();
    zip.start_file(format!("demo{EXE_SUFFIX}"), opts).unwrap();
    zip.write_all(program).unwrap();
    zip.add_directory("locales/", opts).unwrap();
    zip.start_file("locales/zh.json", opts).unwrap();
    zip.write_all(br#"{"hi":"Hello"}"#).unwrap();
    for name in extra {
        zip.start_file(name, opts).unwrap();
        zip.write_all(b"x").unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn reject(bytes: &[u8], key: &str) {
    let root = tempfile::tempdir().unwrap();
    assert_eq!(
        install(root.path(), "acme/tools/demo", &digest(bytes), bytes),
        Err(key)
    );
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 0);
}

#[test]
fn installs_native_binary_and_resources_once_without_running_them() {
    let root = tempfile::tempdir().unwrap();
    fs::create_dir(root.path().join("plugins")).unwrap();
    let program = fs::read(std::env::current_exe().unwrap()).unwrap();
    let bytes = package(SPEC, &program, &["assets/icons/badge.svg"]);
    let hash = digest(&bytes).to_uppercase();
    install(root.path(), "acme/tools/demo", &hash, &bytes).unwrap();
    let (plugins, errors) = keywake_catalog::scan(root.path(), Lang::Zh);
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(plugins.len(), 1);
    let plugin = &plugins[0];
    assert_eq!(plugin.id, "acme/tools/demo");
    assert!(!plugin.system);
    assert_eq!(fs::read(&plugin.path).unwrap(), program);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_ne!(
            plugin.path.metadata().unwrap().permissions().mode() & 0o100,
            0
        );
    }
    let assets = root
        .path()
        .join("plugins/acme/tools/demo/assets/icons/badge.svg");
    fs::write(&assets, b"keep").unwrap();
    assert_eq!(
        install(root.path(), "acme/tools/demo", &hash, &bytes),
        Err(CONFLICT)
    );
    assert_eq!(fs::read(assets).unwrap(), b"keep");
}

#[test]
fn fails_closed_on_bad_hash_zip_manifest_or_program() {
    let root = tempfile::tempdir().unwrap();
    assert_eq!(
        install(root.path(), "acme/tools/demo", &"0".repeat(64), b"bad"),
        Err("market_hash")
    );
    assert_eq!(install(root.path(), "../demo", "", b""), Err(MANIFEST));
    reject(b"not a zip", ZIP);
    for spec in [
        SPEC.replace("false", "true"),
        SPEC.replace("demo", "other"),
        SPEC.replace("protocol\":1", "protocol\":999"),
        SPEC.replace("executable\":\"demo", "executable\":\"other"),
    ] {
        let other = format!("other{EXE_SUFFIX}");
        reject(&package(&spec, b"bad", &[&other]), MANIFEST);
    }
    let foreign = SPEC.replace(
        r#""protocol":1"#,
        r#""protocol":1,"platforms":["another-os"]"#,
    );
    reject(&package(&foreign, b"MZ", &[]), "market_platform");
    reject(&package(SPEC, b"MZ", &[]), BINARY);
    reject(&package(&" ".repeat(256 * 1024 + 1), b"x", &[]), LIMITS);
}

#[test]
fn rejects_escape_links_and_case_insensitive_file_or_parent_collisions() {
    for names in [
        &["../outside"][..],
        &["folder/../test"],
        &[r"a\b"],
        &["/abs"],
        &["C:/abs"],
        &["a//b"],
        &["a:b"],
        &["file. "],
        &["LPT1.txt"],
        &["CON"],
        &["PLUGIN.JSON"],
        &["Locales/en.json"],
        &["x", "x/file"],
        &["Images/x", "images/y"],
    ] {
        reject(&package(SPEC, b"bad", names), PATH);
    }
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    zip.add_symlink("link", "../outside", SimpleFileOptions::default())
        .unwrap();
    reject(&zip.finish().unwrap().into_inner(), PATH);
}

#[test]
fn rejects_existing_files_and_directories_in_both_roots() {
    for file in ["demo", "Demo"] {
        let root = tempfile::tempdir().unwrap();
        let base = root.path().join("plugins/acme/tools");
        fs::create_dir_all(&base).unwrap();
        fs::write(base.join(file), b"keep").unwrap();
        assert_eq!(
            install(root.path(), "acme/tools/demo", &digest(b""), b""),
            Err(CONFLICT)
        );
        assert_eq!(fs::read(base.join(file)).unwrap(), b"keep");
    }
    let root = tempfile::tempdir().unwrap();
    let (from, to) = (root.path().join("source"), root.path().join("target"));
    fs::create_dir(&from).unwrap();
    fs::create_dir(&to).unwrap();
    assert!(native::publish(&from, &to).is_err());
    assert!(from.is_dir() && to.is_dir());
}

#[cfg(unix)]
#[test]
fn refuses_redirected_plugin_root() {
    let root = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(outside.path(), root.path().join("plugins")).unwrap();
    assert_eq!(
        install(root.path(), "acme/tools/demo", &digest(b""), b""),
        Err(PATH)
    );
}

#[cfg(windows)]
#[test]
fn rejects_foreign_machine_and_dll_even_with_exe_suffix() {
    let mut program = fs::read(std::env::current_exe().unwrap()).unwrap();
    let pe = u32::from_le_bytes(program[60..64].try_into().unwrap()) as usize;
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("demo.exe");
    program[pe + 23] |= 0x20; // IMAGE_FILE_DLL
    fs::write(&path, &program).unwrap();
    assert_eq!(native::check(&path), Err(BINARY));
    program[pe + 23] &= !0x20;
    program[pe + 4..pe + 6].fill(0);
    fs::write(&path, program).unwrap();
    assert_eq!(native::check(&path), Err(BINARY));
}

#[test]
fn old_manifests_and_real_programs_do_not_register_or_claim_new_namespaces() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let program = fs::read(std::env::current_exe().unwrap()).unwrap();
    let exe = format!("demo{EXE_SUFFIX}");
    let ignored = ["extensions/demo", "plugins/demo"];
    for folder in ignored {
        let dir = root.join(folder);
        fs::create_dir_all(dir.join("locales")).unwrap();
        fs::write(dir.join("locales/zh.json"), b"{}").unwrap();
        fs::write(dir.join("plugin.json"), SPEC).unwrap();
        fs::write(dir.join(&exe), &program).unwrap();
        assert!(keywake_catalog::load(&dir, false, Lang::Zh).is_ok());
    }
    let data = root.join("data");
    fs::create_dir_all(data.join("demo")).unwrap();
    fs::write(data.join("demo/notes"), "untouched").unwrap();
    let scan = || keywake_catalog::scan(root, Lang::Zh);
    let (programs, issues) = scan();
    assert!(programs.is_empty() && issues.is_empty());
    let bundle = package(SPEC, &program, &[]);
    install(root, "demo/tools/demo", &digest(&bundle), &bundle).unwrap();
    let programs = scan().0;
    assert_eq!(programs.len(), 1);
    let p = &programs[0];
    assert_eq!(p.id, "demo/tools/demo");
    crate::compatibility::check(p).unwrap();
    assert_eq!(p.path, root.join("plugins/demo/tools/demo").join(&exe));
    crate::uninstall(root, std::slice::from_ref(&data), p, false).unwrap();
    assert!(scan().0.is_empty());
    assert_eq!(fs::read(data.join("demo/notes")).unwrap(), b"untouched");
    for folder in ignored {
        let dir = root.join(folder);
        assert_eq!(fs::read_to_string(dir.join("plugin.json")).unwrap(), SPEC);
        assert!(fs::read(dir.join(&exe)).unwrap() == program);
    }
}
