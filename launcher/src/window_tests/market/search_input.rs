use super::*;

#[core::prelude::v1::test]
#[ignore = "requires an isolated desktop and synthetic search data"]
fn search_input_smoke() {
    verify_desktop();
    assert!(std::env::var_os("KEYWAKE_TEST_MARKET").is_some());
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../target/window-tests");
    fs::create_dir_all(&root).unwrap();
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = root.join(format!("search-{nonce}"));
    fs::create_dir(&root).unwrap();
    let root = root.canonicalize().unwrap();
    gpui_kit::application()
        .with_assets(assets::Assets)
        .run(move |cx| {
            ui::init(cx);
            ui::apply_theme(Appearance::Dark, cx);
            let state = Home::load(&root.join("data"), &[]);
            let task = gpui_kit::open_window(ui::options(cx, "KeyWake", 320.), cx, move |w, cx| {
                cx.new(|cx| Launcher::new(root, vec![], vec![], state, w, cx))
            });
            cx.spawn(async move |cx| {
                let (window, app) = task.await.unwrap();
                cx.background_executor()
                    .timer(Duration::from_millis(150))
                    .await;
                window
                    .update(cx, |_, w, cx| {
                        snapshot(w, cx, "input-hint");
                        click(w, cx, 320.);
                        assert!(app.read(cx).clicked);
                    })
                    .unwrap();
                let long = format!("> echo {}", "x".repeat(120));
                for (input, label) in [
                    ("> echo gpyj 中文", "input-descenders"),
                    (">", "input-terminal"),
                    (&long, "input-terminal-long"),
                    ("示例 gpyj 404", "input-no-match"),
                ] {
                    locations::query(window, &app, cx, input, 0).await;
                    for _ in 0..50 {
                        if cx.read_entity(&app, |a, _| a.local.lookup.is_none()) {
                            break;
                        }
                        cx.background_executor()
                            .timer(Duration::from_millis(30))
                            .await;
                    }
                    window
                        .update(cx, |_, w, cx| {
                            snapshot(w, cx, label);
                            let search = app.read(cx).search.read(cx);
                            assert!(app.read(cx).local.lookup.is_none());
                            assert!(search.line_height().unwrap() >= px(24.));
                            assert_eq!(search.value().as_ref(), input);
                            assert!(!app.read(cx).terminal_pending);
                            if label == "input-terminal-long" {
                                w.dispatch_keystroke(Keystroke::parse("enter").unwrap(), cx);
                                assert!(!app.read(cx).terminal_pending);
                                assert_eq!(app.read(cx).search.read(cx).value().as_ref(), input);
                            }
                            if label == "input-descenders" {
                                let original = w.scale_factor();
                                for (scale, name) in [(1.25, "input-125"), (1.5, "input-150")] {
                                    w.set_scale_factor(scale);
                                    snapshot(w, cx, name);
                                }
                                w.set_scale_factor(original);
                            }
                        })
                        .unwrap();
                }
                window
                    .update(cx, |_, w, cx| {
                        click_at(w, cx, point(px(18.), px(30.)));
                        assert_eq!(app.read(cx).search.read(cx).cursor_position().character, 0);
                    })
                    .unwrap();
                // Test mode uses a successful fake opener. No shell is spawned.
                for (line, key) in [("> echo sample", true), (">", false)] {
                    locations::query(window, &app, cx, line, 0).await;
                    window
                        .update(cx, |_, w, cx| {
                            assert_eq!(app.read(cx).result_count(cx), 1);
                            if key {
                                w.dispatch_keystroke(Keystroke::parse("enter").unwrap(), cx);
                            } else {
                                click_at(w, cx, point(px(70.), px(86.)));
                            }
                        })
                        .unwrap();
                    for _ in 0..30 {
                        cx.background_executor()
                            .timer(Duration::from_millis(30))
                            .await;
                        if cx.read_entity(&app, |a, cx| a.search.read(cx).value().is_empty()) {
                            break;
                        }
                    }
                    window
                        .update(cx, |_, w, cx| {
                            assert!(
                                app.read(cx).search.read(cx).value().is_empty(),
                                "mock action: {line}"
                            );
                            app.update(cx, |a, cx| a.wake(w, cx));
                        })
                        .unwrap();
                    cx.background_executor()
                        .timer(Duration::from_millis(120))
                        .await;
                }
                super::capture::check(window, &app, cx).await;
                window
                    .update(cx, |_, w, _| {
                        w.remove_window();
                    })
                    .unwrap();
            })
            .detach();
        });
}
