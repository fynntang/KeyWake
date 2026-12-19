//! Exercise the production launcher with the release plugin, without touching the user's history.
use super::*;
use std::fs;
mod composite;
mod edges;
mod find;
mod locations;
pub(crate) mod market;
mod pad_resume;

struct FocusTarget;
impl Render for FocusTarget {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().child("Focus test")
    }
}

fn assert_layout(id: isize, scale: f32) -> String {
    let (caption, visible, bounds) = keywake_platform::owned_popup(id).expect("owned GPUI window");
    let mut expected = keywake_platform::owner_client(id);
    expected[1] += (keywake_platform::BAR_HEIGHT * scale).round() as i32;
    assert!(visible);
    assert_eq!(
        bounds, expected,
        "owned popup must meet the bottom of the bar"
    );
    eprintln!("attached {caption}: {bounds:?}");
    caption
}

fn copy_locales(source: &std::path::Path, destination: &std::path::Path) {
    fs::create_dir_all(destination.join("locales")).unwrap();
    for filename in ["locales/zh.json", "locales/en.json"] {
        fs::copy(source.join(filename), destination.join(filename)).unwrap();
    }
}

pub(crate) fn first_frame(w: &Window) {
    let id = ui::native_id(w);
    assert!(w.is_visible());
    assert_ne!(
        unsafe { windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible(id as _) },
        0
    );
    static CAPTURED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if CAPTURED.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let img = w.render_to_image().unwrap();
    assert!(img.width() > 400 && img.height() > 150);
    img.save(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../target/window-tests/welcome-search.png"),
    )
    .unwrap();
    eprintln!("First search frame rendered and HWND visible before consent");
}

fn snapshot(w: &mut Window, cx: &mut App, name: &str) {
    let _ = w.draw(cx);
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../target/window-tests");
    fs::create_dir_all(&dir).unwrap();
    w.render_to_image()
        .unwrap()
        .save(dir.join(format!("{name}.png")))
        .unwrap();
}

fn click(w: &mut Window, cx: &mut App, offset: f32) {
    let position = point(w.viewport_size().width - px(offset), px(28.));
    click_at(w, cx, position);
}

fn click_at(w: &mut Window, cx: &mut App, position: Point<Pixels>) {
    w.simulate_mouse_move(position, cx);
    w.dispatch_event(
        PlatformInput::MouseDown(MouseDownEvent {
            position,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count: 1,
            first_mouse: false,
        }),
        cx,
    );
    w.dispatch_event(
        PlatformInput::MouseUp(MouseUpEvent {
            position,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count: 1,
        }),
        cx,
    );
}

#[core::prelude::v1::test]
#[ignore = "requires a Windows desktop and a release scratchpad binary"]
fn launcher_smoke() {
    let phase = std::env::var("KEYWAKE_EMPTY_PHASE").ok();
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../target/window-tests")
        .join(format!(
            "{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
    let test_market = std::env::var_os("KEYWAKE_TEST_MARKET").is_some();
    let root = if phase.is_some() {
        let nonce = std::env::var("KEYWAKE_PRIVATE_DESKTOP").unwrap();
        assert!(
            nonce.starts_with("KeyWake-Tests-")
                && nonce
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        );
        root.with_file_name(nonce)
    } else {
        root
    };
    if phase.as_deref() == Some("1") {
        assert!(!root.exists());
    }
    fs::create_dir_all(&root).unwrap();
    let root = root.canonicalize().unwrap();
    let test_dir = root.clone();
    if !test_market {
        let pad = root.join("plugins").join(keywake_catalog::BUNDLED);
        fs::create_dir_all(&pad).unwrap();
        fs::create_dir_all(pad.join("assets")).unwrap();
        fs::write(
            pad.join("assets/icon.png"),
            include_bytes!("../../plugins/scratchpad/assets/icon.png"),
        )
        .unwrap();

        copy_locales(
            &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../plugins/scratchpad"),
            &pad,
        );
        fs::write(
            pad.join("plugin.json"),
            include_bytes!("../../plugins/scratchpad/plugin.json"),
        )
        .unwrap();
        fs::copy(
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../target/release/scratchpad.exe"),
            pad.join("scratchpad.exe"),
        )
        .unwrap();
        if std::env::var_os("KEYWAKE_TEST_EDGES").is_some() {
            edges::run(root);
            return;
        }
    }
    if test_market && phase.as_deref().is_none_or(|s| s == "1") {
        market::prepare(&root);
    }
    gpui_kit::application()
        .with_assets(assets::Assets)
        .run(move |cx| {
            ui::init(cx);
            let (plugins, errors) = scan(&root, Lang::current());
            let state = Home::load(&root.join("data"), &plugins);
            let height = if test_market {
                home::home_height(group_counts(&state.0, &plugins, [false; 2]), 640.)
                    + 94.
                    + home::installed_height(plugins.len().min(16), 640.)
            } else {
                home::home_height([0, 1], 640.) + 94.
            };
            let task = gpui_kit::open_window(
                ui::options(cx, "Launcher test", height),
                cx,
                move |w, cx| cx.new(|cx| Launcher::new(root, plugins, errors, state, w, cx)),
            );
            cx.spawn(async move |cx| {
                let (window, app) = task.await.unwrap();
                let exec = cx.background_executor().clone();
                let wait = || exec.timer(Duration::from_millis(160));
                wait().await;
                let (id, scale) = window
                    .update(cx, |_, w, _| (ui::native_id(w), w.scale_factor()))
                    .unwrap();
                keywake_platform::verify_client_targets(id, scale);
                if test_market {
                    if let Some(phase) = phase {
                        market::choice::run(window, &app, &test_dir, &phase, cx).await;
                        window
                            .update(cx, |_, _, cx| app.update(cx, |a, cx| a.shutdown(cx)))
                            .unwrap();
                        return;
                    }
                    market::welcome(window, &app, cx).await;
                    if std::env::var_os("KEYWAKE_TEST_PERMISSIONS").is_some() {
                        market::grants::run(window, &app, &test_dir, cx).await;
                        window.update(cx, |_, w, _| w.remove_window()).unwrap();
                        return;
                    }
                    locations::run(window, &app, &test_dir, cx).await;
                    market::run(window, &app, &test_dir, cx).await;
                    // The multi-window test may retain a second hidden GPUI surface.
                    // End the isolated application explicitly after all assertions.
                    window
                        .update(cx, |_, _, cx| {
                            cx.defer(|cx| {
                                for win in cx.windows() {
                                    let _ = win.update(cx, |_, w, _| w.remove_window());
                                }
                            })
                        })
                        .unwrap();
                    return;
                }
                let tray = window
                    .update(cx, |_, _, cx| app.read(cx).tray.is_some())
                    .unwrap();
                assert!(tray, "notification area icon was not registered");
                keywake_platform::verify_taskbar(id, false);
                let initial = window.update(cx, |_, w, _| w.bounds().origin).unwrap();
                let width = window
                    .update(cx, |_, w, _| w.viewport_size().width)
                    .unwrap();
                window
                    .update(cx, |_, w, cx| {
                        snapshot(w, cx, "home");
                        let position = point(px(300.), px(26.));
                        w.simulate_mouse_move(position, cx);
                        w.dispatch_event(
                            PlatformInput::MouseDown(MouseDownEvent {
                                position,
                                button: MouseButton::Left,
                                modifiers: Modifiers::default(),
                                click_count: 1,
                                first_mouse: false,
                            }),
                            cx,
                        );
                        assert!(
                            app.read(cx).search_press.is_some(),
                            "empty search captures mouse down"
                        );
                        w.dispatch_event(
                            PlatformInput::MouseMove(MouseMoveEvent {
                                position: point(px(330.), px(46.)),
                                pressed_button: Some(MouseButton::Left),
                                modifiers: Modifiers::default(),
                            }),
                            cx,
                        );
                    })
                    .unwrap();
                wait().await;
                window
                    .update(cx, |_, w, cx| {
                        assert_eq!(w.bounds().origin, initial + point(px(30.), px(20.)));
                        click(w, cx, 320.);
                        app.read(cx).search.clone().update(cx, |s, cx| {
                            s.replace_and_mark_text_in_range(None, "ji", Some(2..2), w, cx);
                        });
                    })
                    .unwrap();
                wait().await;
                window
                    .update(cx, |_, w, cx| {
                        assert!(app.read(cx).search.read(cx).is_composing());
                        snapshot(w, cx, "search-preedit");
                        app.read(cx).search.clone().update(cx, |s, cx| {
                            s.replace_text_in_range(None, "计算", w, cx);
                        });
                    })
                    .unwrap();
                wait().await;
                window
                    .update(cx, |_, w, cx| {
                        assert!(!app.read(cx).search.read(cx).is_composing());
                        assert!(app.read(cx).search.read(cx).value().as_ref() == "计算");
                        snapshot(w, cx, "search-committed");
                        w.dispatch_keystroke(Keystroke::parse("escape").unwrap(), cx);
                    })
                    .unwrap();
                wait().await;
                window
                    .update(cx, |_, w, cx| {
                        assert!(app.read(cx).search.read(cx).value().is_empty());
                        snapshot(w, cx, "search-cleared");
                        let position = point(px(32.), px(28.));
                        w.simulate_mouse_move(position, cx);
                        w.dispatch_event(
                            PlatformInput::MouseDown(MouseDownEvent {
                                position,
                                button: MouseButton::Left,
                                modifiers: Modifiers::default(),
                                click_count: 1,
                                first_mouse: false,
                            }),
                            cx,
                        );
                        assert!(
                            app.read(cx).search_press.is_some(),
                            "cleared placeholder must allow dragging"
                        );
                        w.dispatch_event(
                            PlatformInput::MouseUp(MouseUpEvent {
                                position,
                                button: MouseButton::Left,
                                modifiers: Modifiers::default(),
                                click_count: 1,
                            }),
                            cx,
                        );
                        app.read(cx)
                            .search
                            .clone()
                            .update(cx, |s, cx| s.insert("计算", w, cx));
                    })
                    .unwrap();
                wait().await;
                window
                    .update(cx, |_, w, cx| {
                        snapshot(w, cx, "search");
                        let mut position = point(px(17.), px(27.));
                        w.simulate_mouse_move(position, cx);
                        w.dispatch_event(
                            PlatformInput::MouseDown(MouseDownEvent {
                                position,
                                button: MouseButton::Left,
                                modifiers: Modifiers::default(),
                                click_count: 1,
                                first_mouse: false,
                            }),
                            cx,
                        );
                        assert!(app.read(cx).search_press.is_none());
                        let _ = w.draw(cx);
                        position.x = px(88.);
                        w.dispatch_event(
                            PlatformInput::MouseMove(MouseMoveEvent {
                                position,
                                pressed_button: Some(MouseButton::Left),
                                modifiers: Modifiers::default(),
                            }),
                            cx,
                        );
                        w.dispatch_event(
                            PlatformInput::MouseUp(MouseUpEvent {
                                position,
                                button: MouseButton::Left,
                                click_count: 1,
                                modifiers: Modifiers::default(),
                            }),
                            cx,
                        );
                        assert_eq!(
                            app.read(cx).search.read(cx).selected_value().as_ref(),
                            "计算"
                        );
                        assert_eq!(w.bounds().origin, initial + point(px(30.), px(20.)));
                        w.dispatch_keystroke(Keystroke::parse("enter").unwrap(), cx);
                    })
                    .unwrap();
                for _ in 0..25 {
                    wait().await;
                    if window
                        .update(cx, |_, _, cx| {
                            app.read(cx).active.as_ref().is_some_and(|a| a.ready)
                        })
                        .unwrap()
                    {
                        break;
                    }
                }
                wait().await;
                keywake_platform::verify_client_targets(id, scale);
                assert_layout(id, scale);
                window
                    .update(cx, |_, w, cx| {
                        assert!(app.read(cx).active.as_ref().is_some_and(|a| a.ready));
                        keywake_platform::verify_taskbar(id, true);
                        w.simulate_mouse_move(point(px(468.), px(29.)), cx);
                        snapshot(w, cx, "host-controls");
                        click(w, cx, 64.);
                    })
                    .unwrap();
                wait().await;
                keywake_platform::verify_client_targets(id, scale);
                window
                    .update(cx, |_, w, cx| {
                        assert!(w.is_maximized());
                        click(w, cx, 136.); // Settings
                    })
                    .unwrap();
                wait().await;
                let manager = window
                    .update(cx, |_, _, cx| app.read(cx).manager.unwrap())
                    .unwrap();
                let view = manager
                    .update(cx, |root, _, cx| {
                        let root = root.downcast::<gpui_kit::base::Root>().ok().unwrap();
                        root.read(cx)
                            .view()
                            .clone()
                            .downcast::<management::Management>()
                            .ok()
                            .unwrap()
                    })
                    .unwrap();
                for (theme, language, mode) in [
                    (
                        keywake_protocol::Appearance::Light,
                        keywake_i18n::Language::Zh,
                        "light",
                    ),
                    (
                        keywake_protocol::Appearance::Dark,
                        keywake_i18n::Language::Zh,
                        "dark",
                    ),
                    (
                        keywake_protocol::Appearance::Dark,
                        keywake_i18n::Language::En,
                        "en",
                    ),
                    (
                        keywake_protocol::Appearance::Light,
                        keywake_i18n::Language::En,
                        "narrow",
                    ),
                ] {
                    if mode == "narrow" {
                        manager
                            .update(cx, |_, w, _| w.resize(size(px(720.), px(480.))))
                            .unwrap();
                        wait().await;
                    }
                    window
                        .update(cx, |_, _, cx| {
                            app.update(cx, |this, cx| {
                                let mut settings = this.general.clone();
                                settings.theme = theme;
                                settings.language = language;
                                this.save_general(settings, cx).unwrap();
                            })
                        })
                        .unwrap();
                    for page in ["general", "apps", keywake_catalog::BUNDLED] {
                        manager
                            .update(cx, |_, w, cx| {
                                view.update(cx, |this, cx| this.test_page(page, w, cx))
                            })
                            .unwrap();
                        wait().await;
                        manager
                            .update(cx, |_, w, cx| {
                                snapshot(
                                    w,
                                    cx,
                                    &format!(
                                        "settings-{}-{mode}",
                                        page.rsplit('/').next().unwrap()
                                    ),
                                )
                            })
                            .unwrap();
                    }
                }
                window
                    .update(cx, |_, _, cx| {
                        app.update(cx, |this, cx| {
                            let mut settings = this.general.clone();
                            settings.language = keywake_i18n::Language::Zh;
                            this.save_general(settings, cx).unwrap();
                        })
                    })
                    .unwrap();
                manager.update(cx, |_, w, cx| click(w, cx, 28.)).unwrap();
                wait().await;
                for cycle in 1..=3 {
                    window
                        .update(cx, |_, w, cx| {
                            assert!(!app.read(cx).settings);
                            click(w, cx, 100.);
                        })
                        .unwrap();
                    wait().await;
                    window
                        .update(cx, |_, w, _| assert!(!w.is_visible()))
                        .unwrap();
                    assert!(!keywake_platform::owned_popup(id).unwrap().1);
                    keywake_platform::restore_taskbar(id);
                    wait().await;
                    assert_layout(id, scale);
                    eprintln!("maximize/minimize/restore cycle {cycle} OK");
                }
                window
                    .update(cx, |_, w, cx| {
                        assert!(w.is_visible() && w.is_maximized());
                        click(w, cx, 64.); // Restore
                    })
                    .unwrap();
                wait().await;
                window
                    .update(cx, |_, w, cx| {
                        assert!(!w.is_maximized());
                        click(w, cx, 64.);
                    })
                    .unwrap();
                wait().await;
                window
                    .update(cx, |_, w, cx| {
                        assert!(w.is_maximized());
                        click(w, cx, 28.); // Close tool, not launcher
                    })
                    .unwrap();
                wait().await;
                window
                    .update(cx, |_, w, cx| {
                        assert!(app.read(cx).active.is_none());
                        assert!(!w.is_maximized(), "search should return to normal size");
                        assert_eq!(w.viewport_size().width, width);
                    })
                    .unwrap();
                wait().await;
                window
                    .update(cx, |_, w, cx| {
                        app.update(cx, |this, cx| this.present(w, cx));
                    })
                    .unwrap();
                wait().await;
                window
                    .update(cx, |_, w, cx| {
                        assert_eq!(app.read(cx).results(cx).len(), 2);
                        snapshot(w, cx, "recent");
                        w.dispatch_keystroke(Keystroke::parse("ctrl-,").unwrap(), cx);
                    })
                    .unwrap();
                wait().await;
                let manager = window
                    .update(cx, |_, _, cx| app.read(cx).manager.unwrap())
                    .unwrap();
                manager.update(cx, |_, w, _| w.remove_window()).unwrap();
                wait().await;
                window
                    .update(cx, |_, w, cx| {
                        keywake_platform::verify_taskbar(id, false);
                        app.update(cx, |a, cx| {
                            a.reset_query(w, cx);
                            let item = a.plugins[0].id.clone();
                            assert!(a.update_policy(
                                &item,
                                keywake_catalog::Policy {
                                    preview: true,
                                    ..Default::default()
                                },
                                cx
                            ));
                            a.search.update(cx, |s, cx| s.insert("22×11", w, cx));
                        });
                    })
                    .unwrap();
                for _ in 0..15 {
                    wait().await;
                    if window
                        .update(cx, |_, _, cx| app.read(cx).preview.is_some())
                        .unwrap()
                    {
                        break;
                    }
                }
                window
                    .update(cx, |_, w, cx| {
                        let view = app.read(cx);
                        assert!(
                            view.search.read(cx).value().as_ref() == "22×11",
                            "test input changed"
                        );
                        assert!(
                            view.preview_task.is_some(),
                            "preview task was not scheduled"
                        );
                        assert_eq!(
                            view.preview.as_ref().map(|(_, text)| text.as_str()),
                            Some("242")
                        );
                        snapshot(w, cx, "preview-242");
                        app.update(cx, |a, cx| {
                            let mut general = a.general.clone();
                            general.theme = keywake_protocol::Appearance::Dark;
                            general.language = keywake_i18n::Language::En;
                            if a.hotkey.is_none() {
                                general.shortcut = "Ctrl+Alt+Shift+F9".into();
                            }
                            a.save_general(general, cx).unwrap();
                            a.reset_query(w, cx);
                        });
                    })
                    .unwrap();
                wait().await;
                window
                    .update(cx, |_, w, cx| {
                        assert_eq!(app.read(cx).lang, Lang::En);
                        snapshot(w, cx, "dark-home");
                        w.dispatch_keystroke(Keystroke::parse("escape").unwrap(), cx);
                    })
                    .unwrap();
                wait().await;
                window
                    .update(cx, |_, w, cx| {
                        assert!(!w.is_visible());
                        app.read(cx).hotkey.as_ref().unwrap().test_notification();
                    })
                    .unwrap();
                for _ in 0..12 {
                    wait().await;
                    if window
                        .update(cx, |_, w, _| w.is_visible() && w.is_window_active())
                        .unwrap()
                    {
                        break;
                    }
                }
                window
                    .update(cx, |_, w, _| {
                        assert!(w.is_visible() && w.is_window_active())
                    })
                    .unwrap();
                let other = cx.update(|cx| {
                    gpui_kit::open_window(ui::options(cx, "Focus target", 168.), cx, |_, cx| {
                        cx.new(|_| FocusTarget)
                    })
                });
                let (other, _) = other.await.unwrap();
                other.update(cx, |_, w, _| w.activate_window()).unwrap();
                for _ in 0..12 {
                    wait().await;
                    if window.update(cx, |_, w, _| !w.is_visible()).unwrap() {
                        break;
                    }
                }
                window
                    .update(cx, |_, w, cx| {
                        assert!(
                            app.read(cx).hidden && !w.is_visible(),
                            "pure search must hide on activation loss"
                        );
                        app.read(cx).hotkey.as_ref().unwrap().test_notification();
                    })
                    .unwrap();
                for _ in 0..12 {
                    wait().await;
                    if window
                        .update(cx, |_, w, _| w.is_visible() && w.is_window_active())
                        .unwrap()
                    {
                        break;
                    }
                }
                window
                    .update(cx, |_, w, cx| {
                        assert!(w.is_visible() && w.is_window_active());
                        app.read(cx).hotkey.as_ref().unwrap().test_notification();
                    })
                    .unwrap();
                wait().await;
                window
                    .update(cx, |_, w, cx| {
                        assert!(!w.is_visible());
                        app.read(cx).hotkey.as_ref().unwrap().test_notification();
                    })
                    .unwrap();
                wait().await;
                other.update(cx, |_, w, _| w.remove_window()).unwrap();
                eprintln!("WM_HOTKEY wake, blur and toggle OK");
                if let Some(dir) = std::env::var_os("KEYWAKE_TEST_PROJECT").map(PathBuf::from) {
                    let target = test_dir.join("plugins/local/my-tool/my-tool");
                    copy_locales(&dir, &target);
                    fs::create_dir_all(target.join("assets")).unwrap();
                    fs::copy(dir.join("assets/icon.png"), target.join("assets/icon.png")).unwrap();
                    for file in ["plugin.json", "my-tool.exe"] {
                        fs::copy(dir.join(file), target.join(file)).unwrap();
                    }
                    window
                        .update(cx, |_, w, cx| {
                            assert_eq!(app.read(cx).plugins.len(), 1);
                            w.dispatch_keystroke(Keystroke::parse("f5").unwrap(), cx);
                        })
                        .unwrap();
                    wait().await;
                    window
                        .update(cx, |_, w, cx| {
                            assert_eq!(app.read(cx).plugins.len(), 2);
                            app.read(cx)
                                .search
                                .clone()
                                .update(cx, |field, cx| field.insert("my-tool", w, cx));
                        })
                        .unwrap();
                    wait().await;
                    window
                        .update(cx, |_, w, cx| {
                            let results = app.read(cx).results(cx);
                            assert_eq!(results.len(), 1);
                            assert!(!results[0].system);
                            snapshot(w, cx, "extension");
                            w.dispatch_keystroke(Keystroke::parse("enter").unwrap(), cx);
                        })
                        .unwrap();
                    for _ in 0..25 {
                        wait().await;
                        if keywake_platform::owned_popup(id).is_some_and(|(_, v, _)| v) {
                            break;
                        }
                    }
                    assert_eq!(assert_layout(id, scale), "Hello KeyWake");
                    window
                        .update(cx, |_, _, cx| {
                            app.update(cx, |a, cx| {
                                let mut general = a.general.clone();
                                general.theme = keywake_protocol::Appearance::Light;
                                general.language = keywake_i18n::Language::Zh;
                                a.save_general(general, cx).unwrap();
                            })
                        })
                        .unwrap();
                    wait().await;
                    assert_eq!(assert_layout(id, scale), "你好轻唤");
                    window.update(cx, |_, w, cx| click(w, cx, 28.)).unwrap();
                    wait().await;
                    eprintln!("F5 external my-tool discovered, started, relocalized and closed");
                }
                window.update(cx, |_, w, _| w.remove_window()).unwrap();
            })
            .detach();
        });
}
