//! Only the bundled fixture and temporary local sources use the filesystem reader.
//! Every remote transaction receives an in-memory transport.
use super::{Change, Market, PACKAGE_LIMIT, Progress};
use crate::{Index, platform};
use keywake_i18n::Lang;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    cell::RefCell,
    env::{consts::EXE_SUFFIX, current_exe},
    fmt::Write as _,
    fs,
    io::{self, Cursor, Write},
    path::Path,
};
use tempfile::TempDir;
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

const BUILTIN: &[u8] = include_bytes!("../../../../marketplaces/index.json");
const REMOTE: &str = "https://cdn.example.org/hello.zip";

fn digest(bytes: &[u8]) -> String {
    let mut hash = String::new();
    for byte in Sha256::digest(bytes) {
        write!(hash, "{byte:02x}").unwrap();
    }
    hash
}

fn package(target: &str, url: &str, bytes: &[u8]) -> Value {
    json!({"target":target, "url":url, "sha256":digest(bytes), "bytes":bytes.len(),
        "executable_sha256": digest(b"fixture"), "manifest_sha256": digest(b"metadata")})
}

// Catalog-only fixtures get small, real ZIPs with matching metadata. Tests
// which actually install a package use the native hello_zip fixture below.
fn metadata_zip(id: &str) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file(
        "fixture.txt",
        SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
    )
    .unwrap();
    zip.write_all(id.as_bytes()).unwrap();
    zip.finish().unwrap().into_inner()
}

fn fixture() -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    for folder in ["plugins", "data", "market"] {
        fs::create_dir(dir.path().join(folder)).unwrap();
    }
    // The checked-in file is intentionally a template. Model the release
    // build for whichever platform is executing these tests.
    let mut built: Value = serde_json::from_slice(BUILTIN).unwrap();
    for item in built["plugins"].as_array_mut().unwrap() {
        let id = item["id"].as_str().unwrap();
        let archive = metadata_zip(id);
        let name = format!("{id}.zip");
        fs::write(dir.path().join("market").join(&name), &archive).unwrap();
        item["platforms"] = json!([platform()]);
        item["packages"] = json!([package(&platform(), &name, &archive)]);
    }
    fs::write(dir.path().join("market/index.json"), built.to_string()).unwrap();
    dir
}

fn load(dir: &TempDir) -> Market {
    let index = fs::read(dir.path().join("market/index.json")).unwrap();
    Market::pinned(dir.path(), &digest(&index))
}

fn publish(dir: &TempDir, index: &Value) -> Market {
    fs::write(dir.path().join("market/index.json"), index.to_string()).unwrap();
    load(dir)
}

fn catalog(name: &str) -> Value {
    json!({
        "version": 1,
        "name": {"zh": name, "en": "Tiny Workshop"},
        "plugins": [{
            "owner":"sample", "repo":"tools", "id": "hello", "version": "0.1.0", "icon": "hand",
            "feedback":{"page":"https://github.com/fynntang/KeyWake/issues"},
            "name": {"zh": "你好轻唤", "en": "Hello"},
            "description": {"zh": "记录按钮点击次数", "en": "Track button presses"},
            "keywords": ["计数器", "Tally"], "author": "KeyWake",
            "homepage": "https://example.org/hello",
            "platforms": [platform()], "packages": [package(&platform(), "hello.zip", &metadata_zip("hello"))]
        }]
    })
}

fn packaged(url: &str, bytes: &[u8]) -> Value {
    let mut index = catalog("手作集");
    index["plugins"][0]["packages"] = json!([package(&platform(), url, bytes)]);
    index
}

fn reject_read(url: &str, _: usize) -> super::Result<Vec<u8>> {
    panic!("unexpected read of {url}")
}

#[test]
fn explicit_official_update_is_session_only_and_does_not_install() {
    let dir = fixture();
    let old = load(&dir);
    let mut snapshot: Value = serde_json::from_slice(BUILTIN).unwrap();
    let t = platform();
    let base = "https://github.com/fynntang/KeyWake/releases/download/v0.0.0-alpha.20270101000000";
    let item = &mut snapshot["plugins"][0];
    let next = "9.9.9";
    item["version"] = json!(next);
    item["platforms"] = json!([t]);
    item["packages"] = json!([package(
        &t,
        &format!("{base}/KeyWake-Plugin-scratchpad-{t}.zip"),
        b"verified"
    )]);
    let update = |index: &Value| {
        old.clone().apply_with(
            Change::Update,
            |_| {},
            |url, _| {
                assert_eq!(url, super::PUBLISHED);
                Ok(serde_json::to_vec(index).unwrap())
            },
        )
    };
    let latest = update(&snapshot).unwrap();
    assert_eq!(latest.listing(0, 0).unwrap().1.version, next);
    assert_eq!(fs::read_dir(dir.path().join("plugins")).unwrap().count(), 0);
    assert!(
        old.clone()
            .apply_with(Change::Update, |_| {}, |_, _| Err("market_network"))
            .is_err()
    );
    assert_ne!(load(&dir).listing(0, 0).unwrap().1.version, next);
    snapshot["plugins"][0]["packages"][0]["url"] = json!(REMOTE);
    assert_eq!(update(&snapshot).unwrap_err(), "market_address");
}

#[test]
fn official_https_packages_need_an_explicit_install_and_fail_cleanly() {
    let dir = fixture();
    let mut index: Value =
        serde_json::from_slice(&fs::read(dir.path().join("market/index.json")).unwrap()).unwrap();
    index["plugins"][0]["packages"][0]["url"] = json!(REMOTE);
    let market = publish(&dir, &index);
    assert_eq!(market.search("四则运算", None), [(0, 0)]);
    assert_eq!(market.listing(0, 0).unwrap().1.id, "scratchpad");
    for (reply, error) in [
        (Err("market_network"), "market_network"),
        (Ok(vec![0]), "market_hash"),
    ] {
        let result = load(&dir).apply_with(
            Change::Install(0, 0),
            |_| {},
            |url, _| {
                assert_eq!(url, REMOTE);
                reply.clone()
            },
        );
        assert_eq!(result.err(), Some(error));
        assert_eq!(fs::read_dir(dir.path().join("plugins")).unwrap().count(), 0);
    }
}

#[cfg(windows)]
#[test]
#[ignore = "requires a clean local Windows bundle in KEYWAKE_LOCAL_TEST"]
fn install_local_windows_catalog() {
    let root = std::path::PathBuf::from(std::env::var_os("KEYWAKE_LOCAL_TEST").unwrap());
    assert!(!root.join("plugins").exists());
    let dir = tempfile::tempdir().unwrap();
    let market = dir.path().join("market");
    fs::create_dir_all(market.join("packages")).unwrap();
    fs::copy(root.join("market/index.json"), market.join("index.json")).unwrap();
    for id in keywake_catalog::BUNDLED_IDS {
        let name = format!("{}.zip", id.rsplit('/').next().unwrap());
        fs::copy(
            root.join("market/packages").join(&name),
            market.join("packages").join(name),
        )
        .unwrap();
    }
    let mut catalog = load(&dir);
    let hits = catalog.search("", None);
    assert_eq!(hits.len(), keywake_catalog::BUNDLED_IDS.len());
    assert!(!dir.path().join("plugins").exists());
    for (source, item) in hits {
        let id = catalog.listing(source, item).unwrap().1.identity.clone();
        assert!(keywake_catalog::is_bundled(&id));
        catalog = catalog
            .apply_with(
                Change::Install(source, item),
                |_| {},
                |url, limit| {
                    assert!(!url.starts_with("https:"));
                    crate::source::read(url, limit)
                },
            )
            .unwrap();
        let plugin =
            keywake_catalog::load(&dir.path().join("plugins").join(&id), true, Lang::Zh).unwrap();
        crate::compatibility::check(&plugin).unwrap();
        assert_eq!(plugin.id, id);
        eprintln!("Verified {id}");
    }
}

#[test]
#[ignore = "requires the split build for this Rust target in KEYWAKE_RELEASE_TEST"]
fn install_split_release_with_mock_downloads() {
    let bundle = std::env::var("KEYWAKE_RELEASE_TEST").unwrap();
    let root = Path::new(&bundle);
    assert!(!root.join("market/packages").exists() && !root.join("plugins").exists());
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("market")).unwrap();
    fs::copy(
        root.join("market/index.json"),
        dir.path().join("market/index.json"),
    )
    .unwrap();
    let mut market = load(&dir);
    let hits = market.search("", None);
    assert_eq!(hits.len(), keywake_catalog::BUNDLED_IDS.len());
    assert!(!dir.path().join("plugins").exists());
    for (source, item) in hits {
        let entry = market.listing(source, item).unwrap().1;
        let target = dir.path().join("plugins").join(&entry.identity);
        let file = format!("KeyWake-Plugin-{}-{}.zip", entry.id, platform());
        let calls = std::cell::Cell::new(0);
        market = market
            .apply_with(
                Change::Install(source, item),
                |_| {},
                |url, _| {
                    assert_eq!(
                        url,
                        format!(
                            "{}/{file}",
                            std::env::var("KEYWAKE_TEST_BASE").unwrap_or_else(|_| {
                                "https://packages.example.org/keywake/v1/packages".into()
                            })
                        )
                    );
                    calls.set(calls.get() + 1);
                    Ok(fs::read(format!("{bundle}-packages/{file}")).unwrap())
                },
            )
            .unwrap();
        assert_eq!(calls.get(), 1);
        assert!(target.join("plugin.json").is_file());
    }
}

#[test]
fn package_selection_and_search_match_exact_process_targets_without_renumbering() {
    assert_eq!(platform(), env!("KEYWAKE_TARGET"));
    let dir = fixture();
    let targets = [
        "x86_64-pc-windows-msvc",
        "aarch64-pc-windows-msvc",
        "i686-pc-windows-msvc",
        "x86_64-apple-darwin",
        "aarch64-apple-darwin",
        "x86_64-unknown-linux-gnu",
        "aarch64-unknown-linux-gnu",
        "x86_64-pc-windows-gnu",
        "x86_64-unknown-linux-musl",
        "i686-unknown-linux-gnu",
    ];
    let mut index = catalog("跨平台");
    let mut all = index["plugins"][0].clone();
    all["platforms"] = json!(targets);
    all["packages"] = Value::Array(
        targets
            .iter()
            .rev()
            .map(|target| package(target, &format!("packages/{target}.zip"), target.as_bytes()))
            .collect(),
    );
    let mut empty = all.clone();
    empty["id"] = json!("unpublished");
    empty["packages"] = json!([]);
    let mut rows = vec![empty, all.clone()];
    for (n, target) in targets.iter().enumerate() {
        let mut single = all.clone();
        single["id"] = json!(format!("single{n}"));
        // Listing every supported OS alone must not make this package
        // visible on any process target other than its own.
        single["packages"] = json!([package(target, "only.zip", target.as_bytes())]);
        rows.push(single);
    }
    index["plugins"] = Value::Array(rows);
    let market = publish(&dir, &index);
    assert_eq!(
        market.sources()[0].index.as_ref().unwrap().plugins.len(),
        targets.len() + 2
    );
    assert!(market.listing(0, 0).unwrap().1.packages.is_empty());
    assert_eq!(
        market
            .clone()
            .apply_with(Change::Install(0, 0), |_| {}, reject_read)
            .unwrap_err(),
        "market_platform"
    );
    for (n, target) in targets.iter().enumerate() {
        let expected = [(0, 1), (0, n + 2)];
        assert_eq!(market.search_for("", Some(0), target), expected);
        assert_eq!(market.search_for("Tally 跨平台", None, target), expected);
        let listing = market.listing(0, 1).unwrap().1;
        assert_eq!(listing.id, "hello");
        let selected = listing.package_for(target).unwrap();
        assert_eq!(selected.target, *target);
        assert_eq!(selected.url, format!("packages/{target}.zip"));
        assert_eq!(market.listing(0, n + 2).unwrap().1.id, format!("single{n}"));
        if *target == platform() {
            assert_eq!(market.search("", Some(0)), expected);
            assert_eq!(listing.package().unwrap().url, selected.url);
        }
    }
    for target in ["windows-x86_64", "linux-x86", "windows", "macos-arm64"] {
        assert!(market.search_for("", Some(0), target).is_empty());
    }
    // Official snapshots preserve all packages, not only the one used on load.
    let reloaded = load(&dir);
    assert_eq!(
        reloaded.search_for("", Some(0), "i686-pc-windows-msvc"),
        [(0, 1), (0, 4)]
    );
}

// The current test executable is a native binary for this exact target.
// The installer copies the bytes into a temporary extension; nothing runs it.
fn hello_zip() -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .compression_level(Some(1));
    for name in [
        "plugin.json",
        "locales/zh.json",
        "locales/en.json",
        "assets/icon.png",
    ] {
        zip.start_file(name, options).unwrap();
        let source = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/hello")
            .join(name);
        zip.write_all(&fs::read(source).unwrap()).unwrap();
    }
    zip.start_file(format!("hello{EXE_SUFFIX}"), options)
        .unwrap();
    let mut exe = fs::File::open(current_exe().unwrap()).unwrap();
    io::copy(&mut exe, &mut zip).unwrap();
    zip.finish().unwrap().into_inner()
}

#[test]
fn ignores_old_sources_and_rejects_source_changes_before_io() {
    let dir = fixture();
    let cache = dir.path().join("data/keywake-markets.json");
    let old = json!({"version":1,"sources":[{"location":REMOTE,"enabled":true,"index":catalog("External")}]});
    fs::write(&cache, old.to_string()).unwrap();
    let market = load(&dir);
    assert_eq!(market.sources().len(), 1);
    assert_eq!(market.sources()[0].name(Lang::Zh), "轻唤官方");
    assert_eq!(market.sources()[0].name(Lang::En), "KeyWake");
    assert_eq!(
        market.search("", None).len(),
        keywake_catalog::BUNDLED_IDS.len()
    );
    assert_eq!(market.search("官方 四则运算", None), [(0, 0)]);
    assert_eq!(market.search("待办", None), [(0, 1)]);
    assert_eq!(
        market.trusted_plugins().len(),
        keywake_catalog::BUNDLED_IDS.len()
    );
    assert!(market.search("Tally", None).is_empty());
    assert!(
        market
            .trusted_plugins()
            .iter()
            .all(|(id, _, _, _)| keywake_catalog::is_bundled(id))
    );
    for change in [
        Change::Add(REMOTE.into()),
        Change::Add(dir.path().display().to_string()),
        Change::Add("owner/project".into()),
        Change::Enable(1, true),
        Change::Remove(1),
        Change::Refresh(1),
        Change::Install(1, 0),
    ] {
        assert_eq!(
            market
                .clone()
                .apply_with(change, |_| panic!(), reject_read)
                .unwrap_err(),
            "market_address"
        );
    }
    assert_eq!(fs::read_to_string(cache).unwrap(), old.to_string());
}

#[test]
fn missing_pin_tampered_snapshot_and_failed_refresh_never_grant_trust() {
    let dir = fixture();
    let market = load(&dir).apply(Change::Refresh(0), |_| {}).unwrap();
    let path = dir.path().join("market/index.json");
    let pin = digest(&fs::read(&path).unwrap());
    for missing in ["", "abc"] {
        assert!(
            Market::pinned(dir.path(), missing)
                .trusted_plugins()
                .is_empty()
        );
    }
    fs::write(&path, catalog("Replaced").to_string()).unwrap();
    let rejected = Market::pinned(dir.path(), &pin);
    assert_eq!(rejected.sources()[0].error, Some("market_hash"));
    assert!(rejected.trusted_manifests().is_empty());
    assert!(rejected.search("", None).is_empty());
    assert_eq!(
        market.apply(Change::Refresh(0), |_| {}).unwrap_err(),
        "market_hash"
    );
}

#[test]
fn malformed_duplicate_unqualified_or_development_entries_are_not_reviewed() {
    let dir = fixture();
    let location = dir.path().join("market/index.json");
    let valid = catalog("Official");
    let reject = |index: Value| {
        assert_eq!(
            Index::parse(index.to_string().as_bytes(), location.to_str().unwrap()).unwrap_err(),
            "market_index"
        )
    };
    for key in ["owner", "repo", "version"] {
        let mut index = valid.clone();
        index["plugins"][0].as_object_mut().unwrap().remove(key);
        reject(index);
    }
    for key in ["sha256", "executable_sha256", "manifest_sha256"] {
        let mut index = valid.clone();
        index["plugins"][0]["packages"][0]
            .as_object_mut()
            .unwrap()
            .remove(key);
        reject(index.clone());
        index["plugins"][0]["packages"][0][key] = json!("invalid");
        reject(index);
    }
    for owner in ["dev-abc", "Sample", "../x"] {
        let mut index = valid.clone();
        index["plugins"][0]["owner"] = json!(owner);
        reject(index);
    }
    let mut index = valid.clone();
    index["plugins"]
        .as_array_mut()
        .unwrap()
        .push(valid["plugins"][0].clone());
    reject(index);
    let mut index = valid.clone();
    index["plugins"][0]["packages"]
        .as_array_mut()
        .unwrap()
        .push(valid["plugins"][0]["packages"][0].clone());
    reject(index);
}

#[test]
fn reviewed_third_party_installs_from_local_or_mock_https_with_separate_fingerprints() {
    let zip = hello_zip();
    let exe = digest(&fs::read(current_exe().unwrap()).unwrap());
    let manifest = digest(include_bytes!("../../../../examples/hello/plugin.json"));
    let mut index = packaged(REMOTE, &zip);
    index["plugins"][0]["packages"][0]["executable_sha256"] = json!(exe);
    index["plugins"][0]["packages"][0]["manifest_sha256"] = json!(manifest);
    let dir = fixture();
    for (field, value, error) in [
        ("version", json!("0.2.0"), "market_manifest"),
        ("sha256", json!(digest(b"wrong zip")), "market_hash"),
        (
            "executable_sha256",
            json!(digest(b"wrong binary")),
            "market_hash",
        ),
        (
            "manifest_sha256",
            json!(digest(b"wrong permissions")),
            "market_hash",
        ),
    ] {
        let mut invalid = index.clone();
        let row = &mut invalid["plugins"][0];
        if field == "version" {
            row[field] = value;
        } else {
            row["packages"][0][field] = value;
        }
        assert_eq!(
            publish(&dir, &invalid)
                .apply_with(Change::Install(0, 0), |_| {}, |_, _| Ok(zip.clone()))
                .unwrap_err(),
            error
        );
        assert_eq!(fs::read_dir(dir.path().join("plugins")).unwrap().count(), 0);
        assert!(
            !dir.path()
                .read_dir()
                .unwrap()
                .flatten()
                .any(|entry| entry.file_name().to_string_lossy().starts_with(".keywake-"))
        );
    }
    for url in [REMOTE, "hello.zip"] {
        let dir = fixture();
        index["plugins"][0]["packages"][0]["url"] = json!(url);
        let market = publish(&dir, &index);
        assert_eq!(market.search("Tally", None), [(0, 0)]);
        let id = "sample/tools/hello";
        assert_eq!(
            market.trusted_plugins(),
            [(id.into(), "0.1.0".into(), "hello".into(), exe.clone())]
        );
        assert_eq!(market.trusted_manifests(), [(id.into(), manifest.clone())]);
        let stages = RefCell::new(Vec::new());
        let progress = |stage| stages.borrow_mut().push(stage);
        let installed = if url == REMOTE {
            market.apply_with(Change::Install(0, 0), progress, |location, limit| {
                assert_eq!((location, limit), (REMOTE, PACKAGE_LIMIT));
                Ok(zip.clone())
            })
        } else {
            fs::write(dir.path().join("market/hello.zip"), &zip).unwrap();
            market.apply(Change::Install(0, 0), progress)
        }
        .unwrap();
        let stages = stages.into_inner();
        let mut steps = stages.as_slice();
        if url == REMOTE {
            assert!(matches!(steps[0], Progress::Download { received: 0, .. }));
            steps = &steps[1..];
        }
        assert_eq!(steps, [Progress::Verifying, Progress::Installing]);
        let (plugins, errors) = keywake_catalog::scan(dir.path(), Lang::En);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(plugins.len(), 1);
        assert_eq!(plugins[0].id, id);
        assert!(!plugins[0].system);
        assert_eq!(
            installed
                .apply_with(Change::Install(0, 0), |_| {}, reject_read)
                .unwrap_err(),
            "market_conflict"
        );
    }
}
