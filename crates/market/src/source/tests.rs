use super::*;
use std::fs;
use tempfile::tempdir;

#[test]
fn rejects_credentials_and_internal_destinations() {
    for bad in [
        "http://example.org/index.json",
        "https://user:pass@example.org",
        "https://example.org/?token=abc",
        "https://host.local",
        "https://localhost.",
        "https://127.1",
        "https://0x7f000001",
        "https://10.5.4.3",
        "https://100.64.0.1",
        "https://169.254.169.254",
        "https://192.168.1.1",
        "https://[::1]",
        "https://[::ffff:127.0.0.1]",
        "https://[fd00::1]",
        "https://[fe80::1]",
        "file:///etc/index.json",
    ] {
        assert!(web_url(bad).is_err(), "{bad}");
    }
    for path in [
        "../elsewhere.zip",
        "file:///index.zip",
        "//host/x.zip",
        "/tmp/file.zip",
        r"C:\data\file.zip",
        "dist/%2e%2e/x.zip",
    ] {
        assert!(
            resolve("https://example.org/index.json", path).is_err(),
            "{path}"
        );
    }
}

#[test]
fn local_directory_and_packages_are_bounded() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("index.json"), b"{}").unwrap();
    fs::create_dir(dir.path().join("dist")).unwrap();
    fs::write(dir.path().join("dist/tally.zip"), b"abcd").unwrap();
    let index = dir.path().join("index.json").to_str().unwrap().to_owned();
    assert!(Path::new(&index).is_absolute());
    assert_eq!(read(&index, 2).unwrap(), b"{}");
    let package = resolve(&index, "./dist/tally.zip").unwrap();
    assert_eq!(read(&package, 4).unwrap(), b"abcd");
    assert_eq!(read(&package, 3), Err(LIMIT));
    for bad in [
        "../elsewhere.zip",
        "./../file.zip",
        "/tmp/pkg.zip",
        "file.txt",
        "dist/../pkg.zip",
        "dist/%2e%2e/pkg.zip",
        r"\\server\dir\pkg.zip",
        "dist/CON.zip",
        "dist/tally.zip:stream.zip",
    ] {
        assert!(resolve(&index, bad).is_err(), "{bad}");
    }
    for bad in [
        r"\\server\share\index.json",
        r"\\?\C:\index.json",
        "//host/share",
        r"\\.\nul",
        "CON.json",
    ] {
        assert!(local::checked(Path::new(bad)).is_err(), "{bad}");
    }
}

#[cfg(unix)]
#[test]
fn replacing_a_folder_by_a_symlink_after_resolve_is_rejected() {
    let dir = tempdir().unwrap();
    let outside = tempdir().unwrap();
    let index = dir.path().join("index.json").to_str().unwrap().to_owned();
    let package = resolve(&index, "dist/file.zip").unwrap();
    fs::write(outside.path().join("file.zip"), b"not local").unwrap();
    std::os::unix::fs::symlink(outside.path(), dir.path().join("dist")).unwrap();
    assert_eq!(read(&package, 4096), Err(PATH));
    assert_eq!(resolve(&index, "dist/file.zip"), Err(PATH));
}
