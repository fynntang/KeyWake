//! Separate launcher processes share only this harness's per-run disposable directory.
use super::*;
use keywake_platform::panel::{logical_size, simulate_resize};
use windows_sys::Win32::{Foundation::RECT, UI::WindowsAndMessaging::*};

pub(crate) async fn run(
    window: AnyWindowHandle,
    app: &Entity<Launcher>,
    root: &Path,
    phase: &str,
    cx: &mut AsyncApp,
) {
    verify_desktop();
    let exec = cx.background_executor().clone();
    let wait = || exec.timer(Duration::from_millis(170));
    let cold = phase == "2";
    let host = window
        .update(cx, |_, w, cx| {
            let a = app.read(cx);
            assert_eq!(a.plugins.len(), usize::from(cold));
            assert!(
                a.sessions().next().is_none() && a.first_dialog.is_none() && !a.needs_permission
            );
            assert!(!root.join("plugins/fynntang/keywake/clipboard").exists());
            eprintln!(
                "Cold start {phase}, PID {}, installed {}, no consent or preload",
                std::process::id(),
                a.plugins.len()
            );
            ui::native_id(w)
        })
        .unwrap();
    if !cold {
        window
            .update(cx, |_, w, cx| {
                w.dispatch_keystroke(Keystroke::parse("f5").unwrap(), cx);
                assert!(app.read(cx).plugins.is_empty());
                assert_eq!(app.read(cx).status, Some("scanned"));
                snapshot(w, cx, "choice-empty");
                w.dispatch_keystroke(Keystroke::parse("enter").unwrap(), cx);
            })
            .unwrap();
        wait().await;
        let manager = window
            .update(cx, |_, _, cx| app.read(cx).manager.unwrap())
            .unwrap();
        if phase == "1" {
            manager
                .update(cx, |_, w, cx| {
                    snapshot(w, cx, "market-compact");
                    press("first-title", w, cx);
                })
                .unwrap();
            wait().await;
            manager
                .update(cx, |v, w, cx| {
                    let root = v.downcast::<gpui_kit::base::Root>().ok().unwrap();
                    let view = root
                        .read(cx)
                        .view()
                        .clone()
                        .downcast::<management::Management>()
                        .ok()
                        .unwrap();
                    assert!(view.read(cx).test_on_listing());
                    assert!(app.read(cx).plugins.is_empty());
                    snapshot(w, cx, "market-compact-detail");
                    view.update(cx, |m, cx| m.test_page("discover", w, cx));
                    w.resize(size(px(680.), px(480.)));
                })
                .unwrap();
            wait().await;
            manager
                .update(cx, |_, w, cx| snapshot(w, cx, "market-compact-narrow"))
                .unwrap();
        }
        manager
            .update(cx, |_, w, _| w.resize(size(px(900.), px(850.))))
            .unwrap();
        wait().await;
        if phase == "1" {
            super::check_development(manager, app, root, cx).await;
        }
        let view = manager
            .update(cx, |root, w, cx| {
                let catalog = app.read(cx).market.catalog.as_ref().unwrap();
                assert_eq!(catalog.search("", None).len(), BUNDLED_IDS.len());
                snapshot(w, cx, "choice-market");
                let root = root.downcast::<gpui_kit::base::Root>().ok().unwrap();
                let view = root
                    .read(cx)
                    .view()
                    .clone()
                    .downcast::<management::Management>()
                    .ok()
                    .unwrap();
                view.update(cx, |m, cx| m.test_query("计算稿纸", w, cx));
                view
            })
            .unwrap();
        wait().await;
        manager.update(cx, |_, w, cx| press("安装", w, cx)).unwrap();
        wait().await;
        if phase == "1" && std::env::var_os("KEYWAKE_PUBLIC_TEST").is_none() {
            let zip = root.join("market/packages/scratchpad.zip");
            let data = fs::read(&zip).unwrap();
            manager
                .update(cx, |_, w, cx| {
                    press("取消", w, cx);
                    assert!(app.read(cx).market.progress.is_none());
                    assert!(!root.join("plugins").join(BUNDLED).exists());
                    // Render the UI for a synthetic partial transfer. Never access the network here.
                    app.update(cx, |a, cx| {
                        a.market.target = Some((0, 0));
                        a.market.advance(keywake_market::Progress::Download {
                            received: data.len() as u64 / 3,
                            total: Some(data.len() as u64),
                        });
                        a.market_change(keywake_market::Change::Install(0, 0), cx);
                        assert_eq!(a.market.progress, Some("market_downloading"));
                        cx.notify();
                    });
                    w.resize(size(px(680.), px(480.)));
                })
                .unwrap();
            wait().await;
            manager
                .update(cx, |_, w, cx| {
                    snapshot(w, cx, "market-transfer");
                    press("first-title", w, cx);
                })
                .unwrap();
            wait().await;
            manager
                .update(cx, |_, w, cx| {
                    assert!(view.read(cx).test_on_listing());
                    let position = point(px(420.), px(270.));
                    w.simulate_mouse_move(position, cx);
                    w.dispatch_event(
                        PlatformInput::Scroll(ScrollEvent {
                            position,
                            delta: ScrollDelta::Pixels(point(px(0.), px(-1200.))),
                            ..Default::default()
                        }),
                        cx,
                    );
                })
                .unwrap();
            wait().await;
            manager
                .update(cx, |_, w, cx| {
                    snapshot(w, cx, "market-transfer-detail");
                    view.update(cx, |m, cx| m.test_page("discover", w, cx));
                    app.update(cx, |a, cx| {
                        a.market.target = None;
                        a.market.progress = None;
                        a.market.transfer = None;
                        cx.notify();
                    });
                    w.resize(size(px(900.), px(690.)));
                })
                .unwrap();
            fs::write(&zip, b"damaged test fixture").unwrap();
            wait().await;
            manager.update(cx, |_, w, cx| press("安装", w, cx)).unwrap();
            wait().await;
            manager
                .update(cx, |_, w, cx| press("确认安装", w, cx))
                .unwrap();
            wait().await;
            manager
                .update(cx, |_, w, cx| {
                    assert_eq!(app.read(cx).market.result, Some(Err("market_hash")));
                    assert!(app.read(cx).plugins.is_empty());
                    snapshot(w, cx, "market-failed");
                    press("重试", w, cx);
                })
                .unwrap();
            fs::write(&zip, data).unwrap();
            wait().await;
        }
        manager
            .update(cx, |_, w, cx| {
                assert!(app.read(cx).plugins.is_empty());
                press("确认安装", w, cx);
                if phase == "1" && std::env::var_os("KEYWAKE_PUBLIC_TEST").is_none() {
                    assert_eq!(app.read(cx).market.progress, Some("market_verifying"));
                    snapshot(w, cx, "market-local-verify");
                }
            })
            .unwrap();
        wait_for_market(window, app, "market_installed", cx).await;
        manager
            .update(cx, |_, w, cx| {
                assert_eq!(app.read(cx).plugins.len(), 1);
                assert!(app.read(cx).sessions().next().is_none());
                if phase == "1" {
                    snapshot(w, cx, "market-complete");
                }
                w.remove_window();
            })
            .unwrap();
        wait().await;
    }
    window
        .update(cx, |_, w, cx| {
            app.update(cx, |a, cx| {
                let pad = a.plugins.iter().find(|p| p.id == BUNDLED).unwrap().clone();
                a.open(pad, w, cx);
            })
        })
        .unwrap();
    for _ in 0..50 {
        wait().await;
        if keywake_platform::test_owned_popup(host).is_some() {
            break;
        }
    }
    wait().await;
    let popup = keywake_platform::test_owned_popup(host).unwrap() as HWND;
    let exe = root.join("plugins").join(BUNDLED).join("scratchpad.exe");
    let pid = test_program(popup, &exe);
    let config = root.join("data/scratchpad/config");
    let saved = |attached| keywake_options::window_size(&config, attached);
    let outer = logical_size(host);
    eprintln!("Phase {phase} attached {outer:?}");
    assert_eq!(outer, if cold { (977., 635.) } else { (900., 600.) });
    if phase == "3" {
        assert_eq!(saved(true), None);
        assert_eq!(saved(false), None);
    } else if cold {
        simulate_resize(host, 995., 655.);
        assert_eq!(saved(true), Some((995, 655)));
    } else {
        keywake_platform::panel::fit_window(host, 910., 612.);
        assert_eq!(saved(true), None);
        simulate_resize(host, 977., 635.);
        assert_eq!(saved(true), Some((977, 635)));
    }
    window
        .update(cx, |_, w, cx| {
            w.dispatch_keystroke(Keystroke::parse("ctrl-d").unwrap(), cx)
        })
        .unwrap();
    for _ in 0..30 {
        wait().await;
        if window
            .update(cx, |_, _, cx| app.read(cx).active.is_none())
            .unwrap()
        {
            break;
        }
    }
    assert_eq!(test_program(popup, &exe), pid);
    let dims = || logical_size(popup as isize);
    eprintln!("Phase {phase} detached {:?}", dims());
    if phase == "3" {
        assert_eq!(dims(), (1060., 720.));
        assert_eq!(saved(false), None);
        return;
    }
    assert_eq!(dims(), if cold { (1110., 745.) } else { (977., 635.) });
    if !cold {
        // The checked child belongs to this test on the private desktop.
        unsafe {
            let mut r = RECT::default();
            assert_ne!(GetWindowRect(popup, &mut r), 0);
            r.right = r.left + 1110;
            r.bottom = r.top + 745;
            SendMessageW(popup, WM_ENTERSIZEMOVE, 0, 0);
            SendMessageW(
                popup,
                WM_SIZING,
                WMSZ_BOTTOMRIGHT as usize,
                (&raw mut r) as isize,
            );
            assert_ne!(
                SetWindowPos(
                    popup,
                    std::ptr::null_mut(),
                    0,
                    0,
                    1110,
                    745,
                    SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE
                ),
                0
            );
            SendMessageW(popup, WM_EXITSIZEMOVE, 0, 0);
        }
        assert_eq!(saved(false), Some((1110, 745)));
        unsafe {
            ShowWindow(popup, SW_MAXIMIZE);
            ShowWindow(popup, SW_MINIMIZE);
            ShowWindow(popup, SW_RESTORE);
        }
        assert_eq!(saved(false), Some((1110, 745)));
        eprintln!("Independent resize and zoom/minimize preserved both preferences");
        return;
    }
    window
        .update(cx, |_, _, cx| {
            app.update(cx, |a, cx| a.end_plugin(BUNDLED, cx))
        })
        .unwrap();
    expect_closed(popup, cx).await;
    wait().await;
    window
        .update(cx, |_, _, cx| {
            app.update(cx, |a, cx| {
                a.show_page(Destination::Installed, Some((BUNDLED.into(), false)), cx)
            })
        })
        .unwrap();
    wait().await;
    let manager = window
        .update(cx, |_, _, cx| app.read(cx).manager.unwrap())
        .unwrap();
    manager.update(cx, |_, w, cx| press("卸载", w, cx)).unwrap();
    wait().await;
    manager
        .update(cx, |_, w, cx| press("卸载并清除", w, cx))
        .unwrap();
    wait_for_market(window, app, "removed", cx).await;
    assert!(!config.exists() && !exe.exists());
    eprintln!("Removed the test plugin and both size records");
}
