//! Runs before the market check in its private desktop and disposable bundle.
//! All location queries and actions use this test's provider, never the OS.
use super::*;
use keywake_catalog::{BUNDLED, Policy, Preferences};
use keywake_locations::{Action, Kind, Provider, Shortcut};
use std::{
    ffi::OsString,
    io,
    path::Path,
    sync::{Arc, Mutex},
};

const HOME: &str = r"C:\KeyWake Test\Home";
const HOSTS: &str = r"C:\KeyWake Test\System\drivers\etc\hosts";
const FOLDERS: [&str; 3] = [
    r"C:\KeyWake Test\Tools",
    r"C:\KeyWake Test\Build Tools",
    r"C:\KeyWake Test\Scripts",
];

#[derive(Default)]
struct Fake {
    known: Mutex<Vec<Shortcut>>,
    variables: Mutex<Vec<String>>,
    opened: Mutex<Vec<(PathBuf, Action)>>,
}

impl Provider for Fake {
    fn known(&self, key: Shortcut) -> Option<PathBuf> {
        self.known.lock().unwrap().push(key);
        match key {
            Shortcut::Home => Some(HOME.into()),
            Shortcut::Hosts => Some(HOSTS.into()),
            _ => None,
        }
    }

    fn variable(&self, name: &str) -> Option<OsString> {
        self.variables.lock().unwrap().push(name.to_owned());
        (name == "PATH").then(|| {
            [
                FOLDERS[0],
                r"C:\KeyWake Test\Missing",
                FOLDERS[1],
                FOLDERS[2],
            ]
            .join(";")
            .into()
        })
    }

    fn inspect(&self, path: &Path) -> Kind {
        if path == Path::new(HOSTS) {
            Kind::File
        } else if path == Path::new(HOME) || FOLDERS.iter().any(|p| path == Path::new(p)) {
            Kind::Folder
        } else {
            Kind::Missing
        }
    }

    fn open(&self, path: &Path, action: Action) -> io::Result<()> {
        self.opened.lock().unwrap().push((path.to_owned(), action));
        // Keep the launcher visible so the next interaction needs no desktop focus change.
        Err(io::ErrorKind::PermissionDenied.into())
    }
}

impl Fake {
    async fn expect_open(&self, path: &str, action: Action, cx: &AsyncApp) {
        for _ in 0..40 {
            cx.background_executor()
                .timer(Duration::from_millis(25))
                .await;
            if !self.opened.lock().unwrap().is_empty() {
                // Let the foreground completion run before the next action.
                cx.background_executor()
                    .timer(Duration::from_millis(60))
                    .await;
                break;
            }
        }
        let calls = std::mem::take(&mut *self.opened.lock().unwrap());
        assert_eq!(calls, [(PathBuf::from(path), action)]);
    }
}

fn key(window: AnyWindowHandle, cx: &mut AsyncApp, name: &'static str) {
    window
        .update(cx, |_, w, cx| {
            w.dispatch_keystroke(Keystroke::parse(name).unwrap(), cx);
        })
        .unwrap();
}

pub(super) async fn query(
    window: AnyWindowHandle,
    app: &Entity<Launcher>,
    cx: &mut AsyncApp,
    input: &str,
    count: usize,
) {
    window
        .update(cx, |_, w, cx| {
            app.read(cx).search.clone().update(cx, |s, cx| {
                // Use the text input path. Programmatic set_value suppresses Change.
                let end = s.value().encode_utf16().count();
                s.replace_text_in_range(Some(0..end), input, w, cx);
            });
        })
        .unwrap();
    for _ in 0..60 {
        cx.background_executor()
            .timer(Duration::from_millis(30))
            .await;
        let ready = window
            .update(cx, |_, _, cx| {
                let a = app.read(cx);
                a.search.read(cx).value().as_ref() == input
                    && a.locations.lookup.is_none()
                    && a.locations.count() == count
                    && a.locations.hits.len() == count
            })
            .unwrap();
        if ready {
            cx.background_executor()
                .timer(Duration::from_millis(70))
                .await;
            return;
        }
    }
    panic!("location results did not settle for {input:?}");
}

pub(super) async fn run(
    window: AnyWindowHandle,
    app: &Entity<Launcher>,
    root: &Path,
    cx: &mut AsyncApp,
) {
    let fake = Arc::new(Fake::default());
    let (original, installed) = window
        .update(cx, |_, _, cx| {
            app.update(cx, |a, cx| {
                assert_eq!(a.root, root);
                assert_eq!(a.data_root, root.join("data"));
                assert!(a.tray.is_none() && a.hotkey.is_none());
                assert!(a.active.is_none() && a.search.read(cx).value().is_empty());
                let pad = a.plugins.iter().find(|p| p.id == BUNDLED).unwrap();
                assert!(pad.system && pad.arithmetic_preview);
                assert_eq!(
                    pad.path,
                    root.join("plugins").join(BUNDLED).join("scratchpad.exe")
                );
                let original = std::mem::replace(&mut a.locations.provider, fake.clone());
                (original, a.plugins.len())
            })
        })
        .unwrap();

    query(window, app, cx, "home", 1).await;
    window
        .update(cx, |_, w, cx| {
            let hit = &app.read(cx).locations.hits[0];
            assert_eq!(hit.shortcut, Some(Shortcut::Home));
            assert_eq!(hit.action, Some(Action::Folder));
            assert_eq!(hit.path, Path::new(HOME));
            snapshot(w, cx, "paths-home");
        })
        .unwrap();

    query(window, app, cx, "hosts", 2).await;
    window
        .update(cx, |_, w, cx| {
            let hits = &app.read(cx).locations.hits;
            assert_eq!(hits[0].action, Some(Action::Edit));
            assert_eq!(hits[1].action, Some(Action::Reveal));
            assert!(hits.iter().all(|hit| hit.path == Path::new(HOSTS)));
            assert!(fake.opened.lock().unwrap().is_empty());
            snapshot(w, cx, "paths-hosts");
        })
        .unwrap();
    key(window, cx, "enter");
    fake.expect_open(HOSTS, Action::Edit, cx).await;
    window
        .update(cx, |_, w, cx| click_at(w, cx, point(px(112.), px(160.))))
        .unwrap();
    fake.expect_open(HOSTS, Action::Reveal, cx).await;

    query(window, app, cx, "%PATH%", 3).await;
    key(window, cx, "down");
    window
        .update(cx, |_, w, cx| {
            let a = app.read(cx);
            assert_eq!(a.selected, 1);
            for (hit, folder) in a.locations.hits.iter().zip(FOLDERS) {
                assert_eq!(hit.path, Path::new(folder));
                assert_eq!(hit.action, Some(Action::Folder));
            }
            snapshot(w, cx, "paths-list");
        })
        .unwrap();
    key(window, cx, "enter");
    fake.expect_open(FOLDERS[1], Action::Folder, cx).await;
    window
        .update(cx, |_, w, cx| click_at(w, cx, point(px(112.), px(224.))))
        .unwrap();
    fake.expect_open(FOLDERS[2], Action::Folder, cx).await;

    let requests = std::mem::take(&mut *fake.variables.lock().unwrap());
    assert!(!requests.is_empty() && requests.iter().all(|name| name == "PATH"));
    query(window, app, cx, "%KEYWAKE_UNKNOWN%", 0).await;
    assert!(fake.variables.lock().unwrap().is_empty());
    key(window, cx, "escape");
    window
        .update(cx, |_, w, cx| {
            let a = app.read(cx);
            assert!(a.search.read(cx).value().is_empty() && a.locations.count() == 0);
            a.search.clone().update(cx, |s, cx| {
                s.replace_and_mark_text_in_range(None, "桌面", Some(2..2), w, cx);
            });
        })
        .unwrap();
    cx.background_executor()
        .timer(Duration::from_millis(140))
        .await;
    window
        .update(cx, |_, w, cx| {
            let a = app.read(cx);
            assert!(a.search.read(cx).is_composing());
            assert!(a.locations.lookup.is_none() && a.locations.count() == 0);
            assert!(!fake.known.lock().unwrap().contains(&Shortcut::Desktop));
            a.search
                .clone()
                .update(cx, |s, cx| s.replace_text_in_range(None, "计算", w, cx));
        })
        .unwrap();
    window
        .update(cx, |_, _, cx| {
            let a = app.read(cx);
            assert!(!a.search.read(cx).is_composing());
            assert_eq!(a.locations.count(), 0);
            assert_eq!(a.results(cx)[0].id, BUNDLED);
        })
        .unwrap();

    // Add a real manifest, but use the locally built Hello executable.
    // Select the colliding plugin, never activate it.
    let owner = root.join("plugins/location-test");
    fs::create_dir(&owner).unwrap();
    let plugin = owner.join("fixtures/host");
    fs::create_dir_all(&plugin).unwrap();
    fs::write(
        plugin.join("plugin.json"),
        serde_json::to_vec(&serde_json::json!({
            "protocol": keywake_protocol::VERSION, "id":"host", "executable":"host", "system":false,
            "name":{"zh":"主机示例","en":"Host example"},
            "description":{"zh":"同名搜索测试","en":"Fixture for search collisions"},
            "commands":{"zh":["host"],"en":["host"]}
        }))
        .unwrap(),
    )
    .unwrap();
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/release/hello.exe"),
        plugin.join("host.exe"),
    )
    .unwrap();
    key(window, cx, "f5");
    window
        .update(cx, |_, w, cx| {
            app.update(cx, |a, cx| {
                assert_eq!(a.plugins.len(), installed);
                assert!(plugin.join("host.exe").exists());
                assert!(a.set_dev_enabled(true, w, cx));
                assert_eq!(a.plugins.len(), installed);
            })
        })
        .unwrap();
    let dev = root.join("dev-plugins/location-test");
    fs::rename(&owner, &dev).unwrap();
    key(window, cx, "f5");
    query(window, app, cx, "host", 2).await;
    window
        .update(cx, |_, _, cx| {
            let a = app.read(cx);
            assert_eq!(a.plugins.len(), installed + 1);
            assert_eq!(a.result_count(cx), 3);
            assert_eq!(a.results(cx)[0].id, "dev-location-test/fixtures/host");
        })
        .unwrap();
    key(window, cx, "down");
    key(window, cx, "down");
    window
        .update(cx, |_, w, cx| {
            let a = app.read(cx);
            assert_eq!(a.selected, 2);
            assert!(a.active.is_none());
            snapshot(w, cx, "paths-host-collision");
        })
        .unwrap();
    let isolated = root.join("location-fixture");
    window
        .update(cx, |_, w, cx| {
            app.update(cx, |a, cx| assert!(a.set_dev_enabled(false, w, cx)))
        })
        .unwrap();
    fs::rename(&dev, &isolated).unwrap();
    key(window, cx, "f5");

    // The only preview program allowed here is this test's bundled scratchpad.
    // Keep the preference change outside the data used by the next test.
    let (mut prefs, failed) = Preferences::load(&isolated);
    assert!(!failed);
    assert!(prefs.set(
        BUNDLED,
        Policy {
            preview: true,
            ..Policy::default()
        }
    ));
    let saved = window
        .update(cx, |_, _, cx| {
            app.update(cx, |a, _| {
                assert_eq!(a.plugins.len(), installed);
                assert!(
                    !a.plugins
                        .iter()
                        .any(|p| p.id == "dev-location-test/fixtures/host")
                );
                std::mem::replace(&mut a.preferences, prefs)
            })
        })
        .unwrap();
    query(window, app, cx, "22×11", 0).await;
    for _ in 0..60 {
        if window
            .update(cx, |_, _, cx| app.read(cx).preview.is_some())
            .unwrap()
        {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(50))
            .await;
    }
    window
        .update(cx, |_, w, cx| {
            let a = app.read(cx);
            assert_eq!(
                a.preview.as_ref(),
                Some(&(BUNDLED.to_owned(), "242".to_owned()))
            );
            assert_eq!(a.locations.count(), 0);
            snapshot(w, cx, "paths-calculation");
        })
        .unwrap();
    key(window, cx, "escape");
    window
        .update(cx, |_, _, cx| {
            app.update(cx, |a, cx| {
                assert!(a.active.is_none() && a.search.read(cx).value().is_empty());
                assert!(a.locations.hits.is_empty() && a.preview.is_none());
                a.preferences = saved;
                a.locations.provider = original;
            })
        })
        .unwrap();
    assert!(fake.opened.lock().unwrap().is_empty());
    assert!(!root.join("data/scratchpad/draft.json").exists());
    assert!(!root.join("data/scratchpad/history.json").exists());
}
