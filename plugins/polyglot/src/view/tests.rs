//! Runs against the offline browser double, on an isolated desktop only.
use super::*;
use std::{fs, path::PathBuf};

fn private_desktop() {
    use windows_sys::Win32::System::{StationsAndDesktops::*, Threading::GetCurrentThreadId};
    let expected =
        std::env::var("KEYWAKE_PRIVATE_DESKTOP").expect("requires a private test desktop");
    assert!(expected.to_ascii_lowercase().starts_with("keywake") && expected.len() > 24);
    let mut name = [0; 128];
    let mut len = 0;
    unsafe {
        assert_ne!(
            GetUserObjectInformationW(
                GetThreadDesktop(GetCurrentThreadId()),
                UOI_NAME,
                name.as_mut_ptr().cast(),
                size_of_val(&name) as u32,
                &mut len,
            ),
            0
        );
    }
    let end = name.iter().position(|v| *v == 0).unwrap();
    assert_eq!(String::from_utf16(&name[..end]).unwrap(), expected);
}

fn snapshot(name: &str, w: &mut Window, cx: &mut App) {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/window-tests");
    fs::create_dir_all(&dir).unwrap();
    let _ = w.draw(cx);
    w.render_to_image()
        .unwrap()
        .save(dir.join(format!("{name}.png")))
        .unwrap();
}

#[core::prelude::v1::test]
#[ignore = "requires a private Windows test desktop"]
fn polyglot_smoke() {
    private_desktop();
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().to_owned();
    let paths = PluginPaths {
        config: data.join("config"),
        cache: data.join("cache"),
        data,
    };
    let finished = dir.path().join("finished");
    gpui_kit::application()
        .with_assets(assets::Assets)
        .run(move |cx| {
            ui::init(cx);
            ui::configure_language(keywake_sdk::Language::Zh);
            let setup = paths.clone();
            let mut options = ui::options(cx, "Polyglot test", 420.);
            options.window_min_size = Some(size(px(420.), px(214.)));
            let task = gpui_kit::open_window(options, cx, move |w, cx| {
                ui::configure_surface(w, cx);
                cx.new(|cx| Panel::start(Some(setup), w, cx))
            });
            cx.spawn(async move |cx| {
                let (window, panel) = task.await.unwrap();
                let executor = cx.background_executor().clone();
                let wait = || executor.timer(Duration::from_millis(150));
                wait().await;
                window
                    .update(cx, |_, w, cx| {
                        assert_eq!(panel.read(cx).tabs.len(), 1);
                        assert_eq!(panel.read(cx).tabs[&Site::Youdao].status, Status::Ready);
                        assert_eq!(panel.read(cx).active(), Some(Site::Youdao));
                        w.resize(size(px(1366.), px(800.)));
                    })
                    .unwrap();
                wait().await;
                window
                    .update(cx, |_, w, cx| {
                        assert!(panel.read(cx).area.get().height > 0);
                        assert!(panel.read(cx).area.get().y > 0);
                        snapshot("polyglot", w, cx);
                        panel.update(cx, |this, cx| {
                            this.receive("Test text".into(), w, cx);
                            assert_eq!(
                                this.local.as_ref().unwrap().read(cx).value().as_ref(),
                                "Test text"
                            );
                            let first = this.tabs[&Site::Youdao].token;
                            this.focus(w, cx);
                            assert_eq!(this.tabs.len(), 1);
                            assert_eq!(this.tabs[&Site::Youdao].token, first);
                            assert_eq!(this.selected, Some(Site::Youdao));
                            this.local = None;
                            this.gear(cx);
                            this.toggle(Site::Deepl, cx);
                            assert_eq!(this.tabs.len(), 1);
                        });
                    })
                    .unwrap();
                wait().await;
                assert!(
                    Settings::load(&paths.config)
                        .unwrap()
                        .enabled
                        .contains(&Site::Deepl)
                );
                window
                    .update(cx, |_, w, cx| {
                        snapshot("polyglot-settings", w, cx);
                        w.resize(size(px(420.), px(440.)));
                        panel.update(cx, |this, cx| this.select(Site::Deepl, cx));
                    })
                    .unwrap();
                wait().await;
                window
                    .update(cx, |_, w, cx| {
                        assert_eq!(panel.read(cx).tabs[&Site::Deepl].status, Status::Ready);
                        snapshot("polyglot-offline", w, cx);
                        panel.update(cx, |this, cx| this.select(Site::Youdao, cx));
                    })
                    .unwrap();
                wait().await;
                window
                    .update(cx, |_, _, cx| {
                        panel.update(cx, |this, cx| {
                            assert_eq!(this.tabs[&Site::Youdao].status, Status::Ready);
                            let first = this.tabs[&Site::Deepl].token;
                            this.select(Site::Deepl, cx);
                            assert_eq!(this.tabs[&Site::Deepl].token, first);
                            this.gear(cx);
                            this.toggle(Site::Deepl, cx);
                            this.select(Site::Deepl, cx);
                            assert!(this.active().is_none());
                            assert!(!this.tabs.contains_key(&Site::Deepl));
                            this.select(Site::Youdao, cx);
                            let token = this.tabs[&Site::Youdao].token;
                            this.status(Site::Youdao, token, Status::Failed, cx);
                            this.status(Site::Youdao, token, Status::Ready, cx);
                            assert_eq!(this.tabs[&Site::Youdao].status, Status::Failed);
                            this.select(Site::Sogou, cx);
                        });
                    })
                    .unwrap();
                wait().await;
                window
                    .update(cx, |_, w, cx| {
                        panel.update(cx, |this, cx| {
                            let token = this.tabs[&Site::Sogou].token;
                            assert!(this.loading(Site::Sogou, token));
                            this.select(Site::Sogou, cx);
                            this.focus(w, cx);
                            assert!(this.loading(Site::Sogou, token));
                            this.events
                                .try_send(PageEvent::Timeout(Site::Sogou, token))
                                .unwrap();
                        });
                    })
                    .unwrap();
                wait().await;
                window
                    .update(cx, |_, w, cx| {
                        assert_eq!(panel.read(cx).tabs[&Site::Sogou].status, Status::Failed);
                        snapshot("polyglot-fallback", w, cx);
                        panel.update(cx, |this, cx| {
                            let token = this.tabs[&Site::Sogou].token;
                            this.select(Site::Sogou, cx);
                            let retry = this.tabs[&Site::Sogou].token;
                            assert_ne!(retry, token);
                            this.status(Site::Sogou, token, Status::Ready, cx);
                            assert!(this.loading(Site::Sogou, retry));
                            this.gear(cx);
                            for site in Settings::default().enabled {
                                this.toggle(site, cx);
                            }
                            this.gear(cx);
                            assert!(this.tabs.is_empty() && this.active().is_none());
                        });
                        snapshot("polyglot-no-sites", w, cx);
                        panel.update(cx, |this, cx| {
                            this.gear(cx);
                            for site in Settings::default().enabled {
                                this.toggle(site, cx);
                            }
                            this.gear(cx);
                            assert_eq!(this.active(), Some(Site::Youdao));
                        });
                        w.remove_window();
                    })
                    .unwrap();
                fs::write(paths.data.join("finished"), "ok").unwrap();
            })
            .detach();
        });
    assert!(finished.is_file());
    assert!(!dir.path().join("cache").exists());
    assert_eq!(
        Settings::load(&dir.path().join("config")).unwrap().enabled,
        Settings::default().enabled
    );
}
