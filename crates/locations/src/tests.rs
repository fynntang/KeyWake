//! All paths, environment values and opened targets are virtual, even on Windows.
use super::*;
use std::{collections::BTreeMap, sync::Mutex};

fn normalized(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

#[derive(Default)]
struct Fake {
    folders: Vec<(Shortcut, &'static str)>,
    vars: BTreeMap<&'static str, &'static str>,
    entries: BTreeMap<String, Kind>,
    reads: Mutex<Vec<String>>,
    inspected: Mutex<Vec<String>>,
    opened: Mutex<Vec<(String, Action)>>,
}

impl Fake {
    fn put(&mut self, name: &str, kind: Kind) {
        self.entries.insert(normalized(Path::new(name)), kind);
    }

    fn resolve(&self, input: &str, flavor: Flavor) -> Vec<Hit> {
        Query::parse(input, flavor)
            .unwrap_or_else(|| panic!("expected a path query for {input:?}"))
            .resolve(self)
    }
}

impl Provider for Fake {
    fn known(&self, key: Shortcut) -> Option<PathBuf> {
        self.folders
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, path)| PathBuf::from(*path))
    }

    fn variable(&self, name: &str) -> Option<OsString> {
        self.reads.lock().unwrap().push(name.to_owned());
        self.vars.get(name).copied().map(OsString::from)
    }

    fn inspect(&self, path: &Path) -> Kind {
        let path = normalized(path);
        self.inspected.lock().unwrap().push(path.clone());
        self.entries.get(&path).copied().unwrap_or(Kind::Missing)
    }

    fn open(&self, path: &Path, action: Action) -> io::Result<()> {
        self.opened.lock().unwrap().push((normalized(path), action));
        Ok(())
    }
}

#[test]
fn hosts_offers_both_text_editing_and_reveal_on_each_platform() {
    for (flavor, path) in [
        (Flavor::Windows, "C:/Windows/System32/drivers/etc/hosts"),
        (Flavor::Mac, "/etc/hosts"),
        (Flavor::Linux, "/etc/hosts"),
    ] {
        let mut os = Fake::default();
        os.folders.push((Shortcut::Hosts, path));
        os.put(path, Kind::File);
        let hits = os.resolve("hosts", flavor);
        assert_eq!(hits.len(), 2);
        assert!(os.opened.lock().unwrap().is_empty());
        for (hit, action) in hits.iter().zip([Action::Edit, Action::Reveal]) {
            assert_eq!(hit.shortcut, Some(Shortcut::Hosts));
            assert_eq!(normalized(&hit.path), path);
            assert_eq!(hit.kind, Kind::File);
            assert_eq!(hit.action, Some(action));
            hit.activate(&os).unwrap();
        }
        assert_eq!(
            *os.opened.lock().unwrap(),
            [
                (path.to_owned(), Action::Edit),
                (path.to_owned(), Action::Reveal)
            ]
        );
        assert!(os.reads.lock().unwrap().is_empty());
    }
}

#[test]
fn literal_paths_choose_actions_by_kind_and_final_extension() {
    let mut os = Fake::default();
    for name in [
        "notes.TXT",
        "项目 记录.md",
        "settings.json",
        "app.conf",
        "hosts",
    ] {
        let path = format!("/work/{name}");
        os.put(&path, Kind::File);
        let hits = os.resolve(&path, Flavor::Linux);
        assert_eq!(hits.len(), 2, "{path}");
        assert_eq!(hits[0].action, Some(Action::Edit));
        assert_eq!(hits[1].action, Some(Action::Reveal));
    }
    for name in [
        "notes.txt.exe",
        "build.bat",
        "init.ps1",
        "run.sh",
        "link.lnk",
        "file.bin",
        "README",
    ] {
        let path = format!("C:/Work/{name}");
        os.put(&path, Kind::File);
        let hits = os.resolve(&path, Flavor::Windows);
        assert_eq!(hits.len(), 1, "{path}");
        assert_eq!(hits[0].action, Some(Action::Reveal));
        assert_eq!(normalized(&hits[0].path), path);
        hits[0].activate(&os).unwrap();
    }
    assert!(
        os.opened
            .lock()
            .unwrap()
            .iter()
            .all(|(_, action)| *action == Action::Reveal)
    );
    os.put("/work/folder.txt", Kind::Folder);
    let hits = os.resolve("/work/folder.txt", Flavor::Mac);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].action, Some(Action::Folder));
    assert!(os.reads.lock().unwrap().is_empty());
}

#[test]
fn activation_rechecks_the_target_after_search() {
    for (original, replacement) in [
        (Kind::File, Kind::Folder),
        (Kind::File, Kind::Missing),
        (Kind::File, Kind::Blocked),
        (Kind::Folder, Kind::File),
        (Kind::Folder, Kind::Missing),
        (Kind::Folder, Kind::Blocked),
    ] {
        let mut os = Fake::default();
        let path = "/work/draft.txt";
        os.put(path, original);
        let hits = os.resolve(path, Flavor::Linux);
        assert!(!hits.is_empty());
        os.put(path, replacement);
        for hit in hits {
            assert!(
                hit.activate(&os).is_err(),
                "{original:?} became {replacement:?}"
            );
        }
        assert!(os.opened.lock().unwrap().is_empty());
    }
}

#[test]
fn shortcuts_match_complete_chinese_or_english_aliases_only() {
    for (key, names) in [
        (Shortcut::Home, "home|主目录|用户主目录|个人目录|家目录"),
        (Shortcut::Desktop, "DESKTOP|桌面"),
        (Shortcut::Downloads, "Downloads|下载|下载目录"),
        (Shortcut::Documents, "docs|Documents|文档|我的文档"),
        (Shortcut::Temp, "TEMP|临时目录|临时文件夹"),
        (Shortcut::Hosts, "host|Hosts|主机文件|系统 HOSTS|hosts 文件"),
        (Shortcut::Path, "path|环境变量路径|环境路径"),
    ] {
        for alias in names.split('|') {
            let query = Query::parse(&format!("  {alias}  "), Flavor::Linux).unwrap();
            assert_eq!(query.shortcut(), Some(key), "{alias}");
        }
    }
    for input in [
        "",
        " ",
        "桌",
        "桌面设置",
        "hosted",
        "download",
        "计算",
        "my documents",
        "paths",
        "path/to/file",
    ] {
        assert!(Query::parse(input, Flavor::Windows).is_none(), "{input}");
    }
}

#[test]
fn windows_known_locations_need_no_home_or_environment_scan() {
    let mut os = Fake::default();
    for (query, key, path) in [
        ("~", Shortcut::Home, "C:/People/李"),
        ("desktop", Shortcut::Desktop, "D:/Personal/Desktop"),
        ("下载", Shortcut::Downloads, "D:/Downloads"),
        ("文档", Shortcut::Documents, "E:/资料"),
        ("TEMP", Shortcut::Temp, "D:/Temp"),
    ] {
        os.folders.push((key, path));
        os.put(path, Kind::Folder);
        let hits = os.resolve(query, Flavor::Windows);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].shortcut, Some(key));
        assert_eq!(hits[0].action, Some(Action::Folder));
        assert_eq!(normalized(&hits[0].path), path);
    }
    let path = "C:/People/李/My work/资料";
    os.put(path, Kind::Folder);
    let hits = os.resolve(r#""~\My work\资料""#, Flavor::Windows);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].shortcut, None);
    assert_eq!(normalized(&hits[0].path), path);
    hits[0].activate(&os).unwrap();
    assert_eq!(
        *os.opened.lock().unwrap(),
        [(path.to_owned(), Action::Folder)]
    );
    assert!(os.reads.lock().unwrap().is_empty());
}

#[test]
fn named_variables_are_platform_specific_and_expand_only_the_requested_prefix() {
    for (flavor, input, var, base, expected) in [
        (
            Flavor::Windows,
            r"%userprofile%\Work dir",
            "USERPROFILE",
            "C:/People/Lin",
            "C:/People/Lin/Work dir",
        ),
        (
            Flavor::Windows,
            r"$Env:LOCALAPPDATA\Cache",
            "LOCALAPPDATA",
            "C:/Local",
            "C:/Local/Cache",
        ),
        (
            Flavor::Windows,
            r"%TeMp%\%WINDIR%",
            "TEMP",
            "C:/Temp",
            "C:/Temp/%WINDIR%",
        ),
        (
            Flavor::Mac,
            "$HOME/Library",
            "HOME",
            "/Users/Lin",
            "/Users/Lin/Library",
        ),
        (
            Flavor::Mac,
            "${TMPDIR}/files",
            "TMPDIR",
            "/tmp/",
            "/tmp/files",
        ),
        (
            Flavor::Linux,
            "${XDG_CONFIG_HOME}/app",
            "XDG_CONFIG_HOME",
            "/home/u/.config",
            "/home/u/.config/app",
        ),
        (
            Flavor::Linux,
            "$HOME/$PATH",
            "HOME",
            "/home/u",
            "/home/u/$PATH",
        ),
    ] {
        let mut os = Fake::default();
        os.vars.insert(var, base);
        os.put(expected, Kind::Folder);
        let hits = os.resolve(input, flavor);
        assert_eq!(hits.len(), 1, "{input}");
        assert_eq!(normalized(&hits[0].path), expected);
        assert_eq!(hits[0].action, Some(Action::Folder));
        assert_eq!(*os.reads.lock().unwrap(), [var]);
        assert_eq!(*os.inspected.lock().unwrap(), [expected]);
    }
    let os = Fake::default();
    assert!(os.resolve("$HOME", Flavor::Mac).is_empty());
    assert_eq!(*os.reads.lock().unwrap(), ["HOME"]);
    assert!(os.inspected.lock().unwrap().is_empty());
}

#[test]
fn unknown_variables_relative_paths_and_commands_are_not_queries() {
    for flavor in [Flavor::Windows, Flavor::Mac, Flavor::Linux] {
        for input in [
            "projects/note.txt",
            "./local",
            "../notes",
            "~other",
            "https://example.org/",
            "file:///tmp",
            "$SECRET",
            "${SECRET}/file",
            "%API_KEY%",
            "$env:SECRET",
            "echo $HOME",
            "cmd /c echo test",
            "$(pwd)",
            "`pwd`",
            "home && echo test",
            "Desktop\nDownloads",
        ] {
            assert!(Query::parse(input, flavor).is_none(), "{flavor:?} {input}");
        }
    }
    for input in [
        "%HOME%",
        "$HOME",
        "$env:HOME",
        "C:relative",
        r"\rooted",
        "C:/a:b",
        "/tmp",
    ] {
        assert!(Query::parse(input, Flavor::Windows).is_none(), "{input}");
    }
    for flavor in [Flavor::Mac, Flavor::Linux] {
        for input in ["$home", "%TEMP%", "$env:PATH", "C:/Windows"] {
            assert!(Query::parse(input, flavor).is_none(), "{input}");
        }
    }
    assert!(Query::parse("$XDG_RUNTIME_DIR", Flavor::Mac).is_none());
}

#[test]
fn network_and_invalid_expansions_are_not_inspected() {
    let mut os = Fake::default();
    os.vars.insert("HOME", "//server/share");
    os.vars.insert("TEMP", "relative");
    os.folders.push((Shortcut::Home, "C:/People/Lin"));
    for (input, flavor) in [
        (r"\\host\share\file", Flavor::Windows),
        (r"\\?\C:\file", Flavor::Windows),
        ("//host/share", Flavor::Linux),
        ("$HOME/file", Flavor::Mac),
        ("%TEMP%/work", Flavor::Windows),
        (r"~\D:\other", Flavor::Windows),
        ("~//host/share", Flavor::Windows),
        ("~/../other", Flavor::Windows),
    ] {
        if let Some(query) = Query::parse(input, flavor) {
            assert!(query.resolve(&os).is_empty(), "{input}");
        }
    }
    assert!(os.inspected.lock().unwrap().is_empty());
    assert!(os.opened.lock().unwrap().is_empty());
}

#[test]
fn path_keeps_available_directories_in_original_order_with_duplicates() {
    for (flavor, query, value, first, second) in [
        (
            Flavor::Windows,
            "%PATH%",
            r"C:\Z;;D:\missing;D:\file;D:\blocked;relative;%SYSTEMROOT%\bin;%PATH%;%SECRET%;C:\Z",
            "C:/Z",
            "C:/Windows/bin",
        ),
        (
            Flavor::Mac,
            "${PATH}",
            "/z::/missing:/file:/blocked:relative:/a:/z",
            "/z",
            "/a",
        ),
        (
            Flavor::Linux,
            "环境路径",
            "/z::/missing:/file:/blocked:relative:/a:/z",
            "/z",
            "/a",
        ),
    ] {
        let mut os = Fake::default();
        os.vars.insert("PATH", value);
        os.vars.insert("SYSTEMROOT", "C:/Windows");
        for path in [first, second, "relative"] {
            os.put(path, Kind::Folder);
        }
        for (name, kind) in [("file", Kind::File), ("blocked", Kind::Blocked)] {
            os.put(&format!("/{name}"), kind);
            os.put(&format!("D:/{name}"), kind);
        }
        let hits = os.resolve(query, flavor);
        let paths: Vec<_> = hits.iter().map(|hit| normalized(&hit.path)).collect();
        assert_eq!(paths, [first, second, first], "{query}");
        for hit in hits {
            assert_eq!(hit.kind, Kind::Folder);
            assert_eq!(hit.shortcut, Some(Shortcut::Path));
            assert_eq!(hit.action, Some(Action::Folder));
        }
        let expected = if flavor == Flavor::Windows {
            vec!["PATH", "SYSTEMROOT"]
        } else {
            vec!["PATH"]
        };
        assert_eq!(*os.reads.lock().unwrap(), expected);
    }
    assert!(Fake::default().resolve("PATH", Flavor::Windows).is_empty());
}

#[test]
fn unavailable_targets_and_wrong_shortcut_types_have_no_action() {
    let mut os = Fake::default();
    os.folders.push((Shortcut::Hosts, "/etc/hosts"));
    os.folders.push((Shortcut::Desktop, "/user/Desktop"));
    os.put("/etc/hosts", Kind::Folder);
    os.put("/user/Desktop", Kind::File);
    os.put("/private", Kind::Blocked);
    for (input, kind) in [
        ("hosts", Kind::Folder),
        ("桌面", Kind::File),
        ("/private", Kind::Blocked),
        ("/missing.txt", Kind::Missing),
    ] {
        let hits = os.resolve(input, Flavor::Linux);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].kind, kind);
        assert!(hits[0].action.is_none());
        assert!(hits[0].activate(&os).is_err());
    }
    assert!(os.opened.lock().unwrap().is_empty());
}
