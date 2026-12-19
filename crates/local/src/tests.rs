use super::*;
use std::{
    fs,
    time::{Duration, Instant},
};
use tempfile::tempdir;

fn wait(mut check: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(6);
    while !check() {
        assert!(Instant::now() < end, "catalog refresh timeout");
        std::thread::sleep(Duration::from_millis(25));
    }
}

#[test]
fn isolated_tree_is_searchable_without_a_service() {
    let tmp = tempdir().unwrap();
    let root = tmp.path().join("资料");
    let sub = root.join("测试 目录");
    let skip = root.join("excluded");
    fs::create_dir_all(&sub).unwrap();
    fs::create_dir_all(&skip).unwrap();
    fs::write(skip.join("项目 保密.md"), "private").unwrap();
    let file = sub.join("项目 ALpha.md");
    fs::write(&file, "最初正文").unwrap();
    assert!(valid_root(&root));
    assert!(!valid_root(&file));
    assert!(!valid_root(&root.join("..")));
    let scope = Scope {
        include: vec![root.clone(), sub.clone()],
        exclude: vec![skip],
    };
    let cache = tmp.path().join("cache.json");
    let index = Index::new(cache.clone(), scope.clone(), false);
    wait(|| index.search("项目").len() == 1 && cache.is_file());
    assert_eq!(index.search("目 alP")[0].path, file);
    assert!(index.search("试 目")[0].dir);
    assert!(index.search("最初正文").is_empty());
    let json = fs::read_to_string(&cache).unwrap();
    assert!(!json.contains("保密") && !json.contains("最初正文"));
    assert!(index.search("  ").is_empty());
    let new = sub.join("new.tmp");
    fs::write(&new, "a").unwrap();
    wait(|| index.search("new.tmp").len() == 1);
    fs::rename(&new, sub.join("other.tmp")).unwrap();
    wait(|| index.search("other.tmp").len() == 1);
    assert!(index.search("new.tmp").is_empty());
    fs::remove_file(&file).unwrap();
    assert!(index.search("项目").is_empty());
    drop(index);
    let index = Index::new(
        cache,
        Scope {
            include: vec![root],
            exclude: vec![sub],
        },
        false,
    );
    assert!(index.search("other.tmp").is_empty());
}

#[test]
fn bounded_results_prioritize_exact_names() {
    let tmp = tempdir().unwrap();
    let root = tmp.path().join("root");
    fs::create_dir(&root).unwrap();
    for n in 0..120 {
        fs::write(root.join(format!("file{n}")), "").unwrap()
    }
    fs::write(root.join("file"), "").unwrap();
    let index = Index::new(
        tmp.path().join("cache.json"),
        Scope {
            include: vec![root.clone()],
            exclude: vec![],
        },
        false,
    );
    wait(|| index.search("file").len() == 20);
    assert_eq!(index.search("file")[0].path, root.join("file"));
}

#[test]
fn preview_is_explicit_and_bounded() {
    let tmp = tempdir().unwrap();
    let make = |name: &str| Hit {
        path: tmp.path().join(name),
        dir: false,
    };
    let text = make("test.txt");
    fs::write(&text.path, "验证".repeat(5000)).unwrap();
    assert!(matches!(text.preview(),Preview::Text(s) if s.starts_with("验证")&&s.ends_with('…')));
    let img = make("photo.png");
    image::RgbaImage::new(800, 500).save(&img.path).unwrap();
    assert!(
        matches!(img.preview(),Preview::Image(b) if image::load_from_memory(&b).unwrap().width()<=720)
    );
    fs::write(img.path.as_path(), "broken").unwrap();
    assert!(matches!(img.preview(),Preview::Info(s) if s=="6 B"));
    let dir = Hit {
        path: tmp.path().to_owned(),
        dir: true,
    };
    assert!(matches!(dir.preview(),Preview::Text(s) if s.contains("photo.png")));
}

#[cfg(windows)]
#[test]
fn refuse_network_and_device_paths() {
    for path in [r"\\invalid\share", r"\\?\C:\", r"C:\", r"\\.\pipe\test"] {
        assert!(!valid_root(Path::new(path)));
    }
}

#[test]
fn skip_symlinked_folder_when_available() {
    let tmp = tempdir().unwrap();
    let real = tmp.path().join("source");
    let link = tmp.path().join("link");
    fs::create_dir(&real).unwrap();
    #[cfg(windows)]
    let linked = std::os::windows::fs::symlink_dir(&real, &link);
    #[cfg(unix)]
    let linked = std::os::unix::fs::symlink(&real, &link);
    if linked.is_ok() {
        assert!(!valid_root(&link))
    }
}
