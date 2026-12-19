use super::*;
use tempfile::tempdir;

#[test]
fn normal_sizes_are_separate_and_only_valid_pairs_restore() {
    let temp = tempdir().unwrap();
    let a = temp.path().join("plugins/alice/tools/example/config");
    let b = temp
        .path()
        .join("dev-plugins/dev-alice/tools/example/config");
    assert_eq!(window_size(&a, true), None);
    assert!(!a.exists());
    save_window_size(&a, true, (835.6, 584.)).unwrap();
    save_window_size(&a, false, (1040., 720.)).unwrap();
    assert_eq!(window_size(&a, true), Some((836, 584)));
    assert_eq!(window_size(&a, false), Some((1040, 720)));
    assert_eq!(window_size(&b, false), None);
    assert!(save_window_size(&a, false, (0., 0.)).is_err());
    for bad in ["[123,450]", "[600,999999]", "broken"] {
        fs::write(a.join(frame_file(true)), bad).unwrap();
        assert_eq!(window_size(&a, true), None);
        assert_eq!(window_size(&a, false), Some((1040, 720)));
    }
    assert_eq!(read(&a).unwrap(), json!({}));
}

#[cfg(windows)]
#[test]
fn local_verbatim_paths_and_unsafe_windows_spellings() {
    let temp = tempdir().unwrap();
    let canonical = temp.path().canonicalize().unwrap();
    let dir = canonical.join("config");
    patch(&dir, json!({"enabled":false})).unwrap();
    assert_eq!(
        read(&temp.path().join("config")).unwrap(),
        json!({"enabled":false})
    );
    for path in [
        Path::new(r"\\server\share\config").to_owned(),
        Path::new(r"\\?\UNC\server\share\config").to_owned(),
        Path::new(r"\\.\pipe\config").to_owned(),
        temp.path().join(r".\config"),
        temp.path().join(r"not-created\config:stream"),
        std::path::PathBuf::from(format!(r"{}\.\config", canonical.display())),
        std::path::PathBuf::from(format!(r"{}\..\config", canonical.display())),
        canonical.join("config:stream"),
    ] {
        assert!(read(&path).is_err());
        assert!(patch(&path, json!({})).is_err());
    }
    assert!(!temp.path().join("not-created").exists());
}

#[test]
fn read_only_defaults_and_reopen() {
    let root = tempdir().unwrap();
    let dir = root.path().join("plugin/config");
    assert_eq!(read(&dir).unwrap(), json!({}));
    assert!(!dir.exists());
    assert_eq!(panel(&json!({})).unwrap(), (true, 7));
    patch(&dir, json!({"enabled":false,"extras":{"test":"示例"}})).unwrap();
    let current = patch(&dir, json!({"days":14})).unwrap();
    assert_eq!(read(&dir).unwrap(), current);
    assert_eq!(panel(&current).unwrap(), (false, 14));
    assert_eq!(current["extras"]["test"], "示例");
    assert_eq!(read(&root.path().join("other/config")).unwrap(), json!({}));
}

#[test]
fn upgrade_preserves_pause_and_never_changes_history() {
    for previous in [true, false] {
        let tmp = tempdir().unwrap();
        let config = tmp.path().join("config");
        let history = tmp.path().join("clips.json");
        fs::write(&history, b"synthetic history").unwrap();
        patch(&config, json!({"enabled":previous,"days":30})).unwrap();
        assert_eq!(recording(&read(&config).unwrap()).unwrap(), (false, 30));
        for grant in [false, true, false, true] {
            patch(&config, json!({"consent":grant})).unwrap();
            let state = read(&config).unwrap();
            assert_eq!(recording(&state).unwrap(), (grant && previous, 30));
            assert_eq!(fs::read(&history).unwrap(), b"synthetic history");
        }
    }
}

#[test]
fn invalid_never_overwrites() {
    let tmp = tempdir().unwrap();
    let file = tmp.path().join(FILE);
    for bad in [
        "{",
        r#"{"enabled":null}"#,
        r#"{"consent":null}"#,
        r#"{"consent":false,"consent":true}"#,
        r#"{"days":0}"#,
        r#"{"enabled":false,"enabled":true}"#,
        "[]",
        "null",
    ] {
        fs::write(&file, bad).unwrap();
        assert!(read(tmp.path()).is_err());
        assert!(patch(tmp.path(), json!({"days":1})).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), bad);
    }
    fs::write(&file, "{}").unwrap();
    for bad in [
        json!({"days":2}),
        json!({"days":"7"}),
        json!({"days":1.5}),
        json!({"enabled":1}),
        json!([]),
    ] {
        assert!(patch(tmp.path(), bad).is_err());
    }
    assert!(patch(tmp.path(), json!({"large":"!".repeat(LIMIT as usize)})).is_err());
    assert_eq!(fs::read_to_string(file).unwrap(), "{}");
    for day in [1, 3, 7, 14, 30] {
        assert_eq!(panel(&json!({"days":day})).unwrap(), (true, day));
    }
}

#[test]
fn traversal_and_links_are_refused() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    for p in [Path::new("relative").to_owned(), root.join("new/../other")] {
        assert!(read(&p).is_err());
        assert!(patch(&p, json!({})).is_err());
    }
    assert!(!root.join("new").exists());
    fs::write(root.join("external"), "{}").unwrap();
    fs::hard_link(root.join("external"), root.join(FILE)).unwrap();
    assert!(read(root).is_err());
    assert!(patch(root, json!({"days":1})).is_err());
    assert_eq!(fs::read_to_string(root.join("external")).unwrap(), "{}");
    let alias = root.join("alias");
    let real = root.join("real");
    fs::create_dir(&real).unwrap();
    #[cfg(windows)]
    let linked = std::os::windows::fs::symlink_dir(&real, &alias);
    #[cfg(unix)]
    let linked = std::os::unix::fs::symlink(&real, &alias);
    if linked.is_ok() {
        assert!(patch(&alias.join("config"), json!({})).is_err());
        assert!(!real.join("config").exists());
    }
}

#[test]
fn independent_processes_merge_fields() {
    const ENV: &str = "KEYWAKE_OPTIONS_TEST_FIXTURE";
    if let Some(dir) = std::env::var_os(ENV) {
        let dir = Path::new(&dir);
        let field = std::env::var("KEYWAKE_OPTIONS_TEST_FIELD").unwrap();
        for i in 1..=12 {
            patch(dir, json!({(field.clone()):i})).unwrap();
        }
        return;
    }
    let root = tempdir().unwrap();
    let dir = root.path().join("config");
    let children: Vec<_> = ["panel", "host"]
        .into_iter()
        .map(|field| {
            std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "tests::independent_processes_merge_fields"])
                .env(ENV, &dir)
                .env("KEYWAKE_OPTIONS_TEST_FIELD", field)
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap()
        })
        .collect();
    for mut child in children {
        assert!(child.wait().unwrap().success())
    }
    assert_eq!(read(&dir).unwrap(), json!({"panel":12,"host":12}));
}
