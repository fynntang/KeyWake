use super::*;
use crate::{access::Key, capture::ID};

pub(super) async fn check(window: AnyWindowHandle, app: &Entity<Launcher>, cx: &mut AsyncApp) {
    verify_desktop();
    let executor = cx.background_executor().clone();
    let pause = || executor.timer(Duration::from_millis(50));
    let dir = cx.read_entity(app, |a, _| a.root.join("plugins").join(ID));
    fs::create_dir_all(&dir).unwrap();
    let manifest = dir.join("plugin.json");
    let binary = dir.join("screenshot.exe");
    fs::write(
        &manifest,
        include_bytes!("../../../../plugins/screenshot/plugin.json"),
    )
    .unwrap();
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/capture-probe.exe"),
        &binary,
    )
    .unwrap();
    let mut p = keywake_catalog::load(&dir, true, Lang::Zh).unwrap();
    p.reviewed_hashes = Some(
        [&binary, &manifest]
            .map(|path| crate::panel::digest(&mut fs::File::open(path).unwrap()).unwrap()),
    );
    fs::create_dir(dir.join("assets")).unwrap();
    fs::write(
        dir.join("assets/icon.png"),
        include_bytes!("../../../../plugins/screenshot/assets/icon.png"),
    )
    .unwrap();
    p.icon = ui::checked_icon(&dir, &p.icon_spec).unwrap();
    let key = Key::new(&p, &p.permissions[0]);
    let trace = || fs::read_to_string(dir.join("events.txt")).unwrap_or_default();
    window
        .update(cx, |_, w, cx| {
            app.update(cx, |a, cx| {
                a.plugins.push(p.clone());
                a.refresh_grants();
                a.open(p.clone(), w, cx);
                assert!(a.detached.is_empty());
            })
        })
        .unwrap();
    for _ in 0..60 {
        if cx.read_entity(app, |a, _| a.access.sheet.is_some()) {
            break;
        }
        pause().await;
    }
    let sheet = cx.read_entity(app, |a, _| a.access.sheet.unwrap());
    pause().await;
    assert_eq!(trace(), "");
    sheet
        .update(cx, |_, w, cx| {
            snapshot(w, cx, "capture-grant");
            press("允许", w, cx);
        })
        .unwrap();
    for count in 1..=2 {
        for _ in 0..80 {
            if trace().matches("activate").count() == count {
                break;
            }
            pause().await;
        }
        let events = trace();
        assert!(events.contains("grant=true"), "{events:?}");
        assert_eq!(events.matches("activate").count(), count);
        window
            .update(cx, |_, w, cx| {
                app.update(cx, |a, cx| {
                    assert_eq!(a.detached.len(), 1);
                    assert!(a.access.sheet.is_none());
                    if count == 1 {
                        a.wake(w, cx);
                    } else {
                        assert!(a.decide(&key, false, cx));
                    }
                })
            })
            .unwrap();
        if count == 1 {
            // A real second activation follows the restore/resize messages.
            pause().await;
            pause().await;
            window
                .update(cx, |_, w, cx| {
                    app.update(cx, |a, cx| a.open(p.clone(), w, cx))
                })
                .unwrap();
        }
    }
    for _ in 0..40 {
        if trace().contains("grant=false") {
            break;
        }
        pause().await;
    }
    assert!(trace().contains("grant=false"));
    assert_eq!(trace().matches("activate").count(), 2);
    window
        .update(cx, |_, _, cx| app.update(cx, |a, cx| a.end_plugin(ID, cx)))
        .unwrap();
}
