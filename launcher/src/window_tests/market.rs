//! A real settings window and a private copy of the offline bundle.
//! Both local publishers package the same trusted, locally built test program.
use super::*;
mod capture;
pub(super) mod choice;
pub(super) mod grants;
mod search_input;
use keywake_catalog::{BUNDLED, BUNDLED_IDS, Destination, Policy, Preferences};
use keywake_i18n::Language;
use keywake_market::Market;
use keywake_protocol::Appearance;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    cell::RefCell, collections::HashMap, ffi::OsString, io::Write as _,
    os::windows::ffi::OsStringExt, path::Path,
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HWND},
    System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    },
    UI::WindowsAndMessaging::{GW_OWNER, GetWindow, IsWindowVisible, PostMessageW, WM_CLOSE},
};

const EXAMPLES: [(&str, &str); 2] = [("alice", "alice/tools/hello"), ("bob", "bob/tools/hello")];
const TRUSTED_HELLO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../target/release/hello.exe");
thread_local! {
    static BUTTONS:RefCell<HashMap<&'static str,Bounds<Pixels>>>=RefCell::new(HashMap::new());
}
pub(crate) fn record(label: &'static str, bounds: Bounds<Pixels>) {
    BUTTONS.with_borrow_mut(|map| {
        map.insert(label, bounds);
    });
}
fn press(label: &str, w: &mut Window, cx: &mut App) {
    let _ = w.draw(cx);
    let target = BUTTONS
        .with_borrow(|buttons| buttons.get(label).copied())
        .expect("button not drawn")
        .center();
    eprintln!("Market click {label} {target:?}");
    assert!(target.y + px(16.) < w.viewport_size().height);
    click_at(w, cx, target);
}
pub(super) fn prepare(root: &Path) {
    verify_desktop();
    let official = std::env::var("KEYWAKE_TEST_MARKET").as_deref() == Ok("official");
    let published = official && std::env::var("KEYWAKE_PUBLIC_TEST").as_deref() == Ok("1");
    let test_bundle =
        std::env::var("KEYWAKE_TEST_BUNDLE").unwrap_or_else(|_| "KeyWake-Local".into());
    let folder = if published {
        "public-download"
    } else if official {
        &test_bundle
    } else {
        "KeyWake-ChoiceReview"
    };
    let bundle = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../target")
        .join(folder);
    assert!(!bundle.join("plugins").exists());
    fs::create_dir_all(root.join("market/assets")).unwrap();
    fs::create_dir_all(root.join("market/packages")).unwrap();
    fs::copy(
        bundle.join("market/index.json"),
        root.join("market/index.json"),
    )
    .unwrap();
    for identity in BUNDLED_IDS {
        let id = identity.rsplit('/').next().unwrap();
        for relative in [
            format!("market/assets/{id}.png"),
            format!("market/packages/{id}.zip"),
        ] {
            if !published || relative.ends_with(".png") {
                fs::copy(bundle.join(&relative), root.join(relative)).unwrap();
            }
        }
    }
    if official {
        return;
    }
    for (owner, id) in EXAMPLES {
        for file in [
            format!("market/assets/{id}.png"),
            format!("market/packages/{id}/0.1.0/x86_64-pc-windows-msvc.zip"),
        ] {
            let dst = root.join(&file);
            fs::create_dir_all(dst.parent().unwrap()).unwrap();
            fs::copy(bundle.join(&file), dst).unwrap();
        }
        assert!(!owner.is_empty());
    }
    // Only the separate reviewed-sample regression uses an installed fixture.
    let mut market = Market::load(root, &root.join("data"));
    for i in 0..BUNDLED_IDS.len() {
        market = market
            .apply(keywake_market::Change::Install(0, i), |_| {})
            .unwrap();
    }
    for (id, fixture) in [
        ("clipboard", "panel-fixture"),
        ("structured-data", "source-fixture"),
    ] {
        let exe = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join(format!("../target/release/examples/{fixture}.exe"));
        fs::copy(
            exe,
            root.join(format!("plugins/fynntang/keywake/{id}/{id}.exe")),
        )
        .unwrap();
    }
    for base in ["plugins", "extensions"] {
        let src = root.join("plugins").join(BUNDLED);
        let dir = root.join(base).join("scratchpad");
        copy_locales(&src, &dir);
        for file in ["plugin.json", "scratchpad.exe"] {
            fs::copy(src.join(file), dir.join(file)).unwrap();
        }
    }
}

fn swatch(owner: &str) -> [u8; 4] {
    if owner == "alice" {
        [36, 109, 217, 255]
    } else {
        [220, 103, 29, 255]
    }
}

fn test_icon(owner: &str) -> Vec<u8> {
    let color = swatch(owner);
    let mut pixels = Vec::with_capacity(256 * 256 * 4);
    for y in -128i32..128 {
        for x in -128i32..128 {
            let inside = x * x + y * y <= 112 * 112;
            let mark =
                y.abs() < 12 && x.abs() < 60 || owner == "alice" && x.abs() < 12 && y.abs() < 60;
            pixels.extend(if !inside {
                [0; 4]
            } else if mark {
                [255; 4]
            } else {
                color
            });
        }
    }
    let mut png = Vec::new();
    let mut encoder = png::Encoder::new(&mut png, 256, 256);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&pixels)
        .unwrap();
    png
}

fn snapshot_pair(w: &mut Window, cx: &mut App, name: &str) {
    let _ = w.draw(cx);
    let image = w.render_to_image().unwrap();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/window-tests");
    image.save(dir.join(format!("{name}.png"))).unwrap();
    for (owner, _) in EXAMPLES {
        let color = swatch(owner);
        let count = image
            .pixels()
            .filter(|pixel| (0..3).all(|i| pixel[i].abs_diff(color[i]) < 10))
            .count();
        assert!(
            count >= 24,
            "{name}: missing {owner} icon ({count} matching pixels)"
        );
    }
}

// Refuse to run the editor round trip on an interactive desktop. Only the
// dedicated harness supplies the name of a fresh, never-activated desktop.
fn verify_desktop() {
    use windows_sys::Win32::System::{StationsAndDesktops::*, Threading::GetCurrentThreadId};
    let expected = std::env::var("KEYWAKE_PRIVATE_DESKTOP").expect("use scripts/test-market.ps1");
    assert!(expected.to_ascii_lowercase().starts_with("keywake") && expected.len() > 24);
    let mut name = [0u16; 128];
    let mut len = 0u32;
    unsafe {
        let desktop = GetThreadDesktop(GetCurrentThreadId());
        assert_ne!(
            GetUserObjectInformationW(
                desktop,
                UOI_NAME,
                name.as_mut_ptr().cast(),
                size_of_val(&name) as u32,
                &mut len
            ),
            0
        );
    }
    assert_eq!(
        String::from_utf16_lossy(&name[..name.iter().position(|v| *v == 0).unwrap()]),
        expected
    );
}

pub(super) async fn run(
    window: AnyWindowHandle,
    app: &Entity<Launcher>,
    root: &Path,
    cx: &mut AsyncApp,
) {
    let official = std::env::var("KEYWAKE_TEST_MARKET").as_deref() == Ok("official");
    let exec = cx.background_executor().clone();
    let wait = || exec.timer(Duration::from_millis(165));
    window
        .update(cx, |_, _, cx| {
            let plugins = &app.read(cx).plugins;
            assert_eq!(plugins.len(), BUNDLED_IDS.len());
            let pad = plugins.iter().find(|p| p.id == BUNDLED).unwrap();
            assert!(
                plugins.iter().all(|p| p.system
                    && BUNDLED_IDS.contains(&p.id.as_str())
                    && p.icon != "puzzle")
            );
            for query in ["待办", "任务", "todo", "TodoList"] {
                assert!(
                    plugins
                        .iter()
                        .any(|p| p.id == keywake_catalog::TODO && p.matches(query))
                );
            }

            assert_eq!(
                pad.path,
                root.join("plugins").join(BUNDLED).join("scratchpad.exe")
            );
        })
        .unwrap();
    window
        .update(cx, |_, w, _| check_brand(ui::native_id(w)))
        .unwrap();
    if !official {
        super::find::run(window, app, root, cx).await;
        retained_json(window, app, root, cx).await;
        pad_resume::run(window, app, root, cx).await;
    }
    wait().await;
    window
        .update(cx, |_, w, cx| {
            assert_eq!(app.read(cx).plugins.len(), BUNDLED_IDS.len());
            app.update(cx, |value, cx| {
                let mut options = value.general.clone();
                options.theme = Appearance::Light;
                options.language = Language::Zh;
                value.save_general(options, cx).unwrap();
            });
            app.read(cx)
                .search
                .clone()
                .update(cx, |s, cx| s.insert("插件市场", w, cx));
        })
        .unwrap();
    wait().await;
    window
        .update(cx, |_, w, cx| {
            w.dispatch_keystroke(Keystroke::parse("enter").unwrap(), cx);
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
    manager
        .update(cx, |_, w, cx| {
            let catalog = app.read(cx).market.catalog.as_deref().unwrap();
            assert_eq!(catalog.sources().len(), 1);
            assert_eq!(catalog.sources()[0].error, None);
            assert_eq!(
                catalog.search("", None).len(),
                BUNDLED_IDS.len() + if official { 0 } else { 2 }
            );
            for (i, key) in BUNDLED_IDS.iter().enumerate() {
                let listing = catalog.listing(0, i).unwrap().1;
                assert_eq!(listing.identity, *key);
                assert!(catalog.available(0, i));
                assert!(listing.bundled_bytes.is_some());
                assert!(listing.preview_png.is_some());
            }
            assert_eq!(catalog.listing(0, 0).unwrap().1.identity, BUNDLED);
            snapshot(
                w,
                cx,
                if official {
                    "official-market"
                } else {
                    "direct-market-light"
                },
            );
            check_brand(ui::native_id(w));
            view.update(cx, |m, cx| m.test_query("计算", w, cx));
        })
        .unwrap();
    wait().await;
    if official {
        manager.update(cx, |_, w, _| w.remove_window()).unwrap();
        return;
    }
    let before = manager
        .update(cx, |_, w, cx| {
            let state = view.read(cx).test_market_state(cx);
            snapshot(w, cx, "brand-market");
            press("开发者模式", w, cx);
            state
        })
        .unwrap();
    wait().await;
    manager
        .update(cx, |_, w, cx| {
            assert!(view.read(cx).test_market_state(cx).0);
            snapshot(w, cx, "official-development");
            assert!(!app.read(cx).dev_enabled);
            w.dispatch_keystroke(Keystroke::parse("escape").unwrap(), cx);
        })
        .unwrap();
    wait().await;
    manager
        .update(cx, |_, w, cx| {
            assert_eq!(view.read(cx).test_market_state(cx), before);
            assert_eq!(before.1, "计算");
            view.update(cx, |m, cx| m.test_query("", w, cx));
            eprintln!("Leaving development preserves the market search");
            press("开发者模式", w, cx);
            press("确认启用", w, cx);
            assert!(app.read(cx).dev_enabled && root.join("dev-plugins").is_dir());
            press("开发者模式", w, cx);
            assert!(!app.read(cx).dev_enabled);
            click_at(w, cx, point(px(87.), px(289.)));
        })
        .unwrap();
    wait().await;
    manager
        .update(cx, |_, w, cx| {
            snapshot(w, cx, "find-sidebar");
            view.update(cx, |m, cx| m.test_page("apps", w, cx));
            w.resize(size(px(860.), px(1024.)));
        })
        .unwrap();
    wait().await;
    manager
        .update(cx, |_, w, cx| {
            snapshot(w, cx, "direct-plugin-folders");
            view.update(cx, |m, cx| m.test_page(keywake_catalog::CLIPBOARD, w, cx));
        })
        .unwrap();
    wait().await;
    manager
        .update(cx, |_, w, cx| {
            assert_eq!(app.read(cx).panel_options, Some((false, 7)));
            snapshot(w, cx, "consent-options");
            press("查看并授权", w, cx);
        })
        .unwrap();
    wait().await;
    let auth = window
        .update(cx, |_, _, cx| app.read(cx).consent_window.unwrap())
        .unwrap();
    auth.update(cx, |_, w, cx| {
        snapshot(w, cx, "welcome-settings-dialog");
        w.dispatch_keystroke(Keystroke::parse("escape").unwrap(), cx);
    })
    .unwrap();
    wait().await;
    manager
        .update(cx, |_, w, cx| {
            assert!(w.is_visible() && w.is_window_active());
            assert_eq!(app.read(cx).panel_consent, Some(false));
            snapshot(w, cx, "welcome-settings-return");
            eprintln!("Clipboard permission returned to the active settings page");
            press("panel-days-3", w, cx);
        })
        .unwrap();
    wait().await;
    manager
        .update(cx, |_, w, cx| {
            assert_eq!(app.read(cx).panel_options, Some((false, 7)));
            press("确认缩短", w, cx);
        })
        .unwrap();
    wait().await;
    manager
        .update(cx, |_, w, cx| {
            assert_eq!(app.read(cx).panel_options, Some((false, 3)));
            press("panel-days-7", w, cx);
        })
        .unwrap();
    wait().await;
    manager
        .update(cx, |_, w, cx| {
            assert_eq!(app.read(cx).panel_options, Some((false, 7)));
            w.resize(size(px(860.), px(590.)));
        })
        .unwrap();
    wait().await;
    manager
        .update(cx, |_, w, cx| {
            for (dest, name) in [
                ("listing", "direct-market-details"),
                ("apps", "direct-installed"),
                (BUNDLED, "paths-plugin-details"),
            ] {
                view.update(cx, |m, cx| m.test_page(dest, w, cx));
                snapshot(w, cx, name);
            }
            view.update(cx, |m, cx| m.open_feedback(BUNDLED.into(), w, cx));
            snapshot(w, cx, "paths-feedback");
            view.update(cx, |m, cx| m.test_feedback_preview(w, cx));
            snapshot(w, cx, "paths-feedback-preview");
            w.dispatch_keystroke(Keystroke::parse("escape").unwrap(), cx);
            view.update(cx, |m, cx| m.navigate(Destination::Discover, w, cx));
        })
        .unwrap();
    wait().await;
    manager
        .update(cx, |_, w, cx| {
            view.update(cx, |m, cx| m.test_query("alice", w, cx));
        })
        .unwrap();
    wait().await;
    manager
        .update(cx, |_, w, cx| {
            snapshot(w, cx, "direct-market-filter");
            w.resize(size(px(860.), px(870.)));
            press("安装", w, cx);
        })
        .unwrap();
    wait().await;
    let installed = root.join("plugins").join(EXAMPLES[0].1);
    assert!(!installed.exists());
    manager
        .update(cx, |_, w, cx| {
            snapshot(w, cx, "direct-market-confirm");
            press("取消", w, cx);
        })
        .unwrap();
    wait().await;
    manager
        .update(cx, |_, w, cx| {
            assert!(!installed.exists());
            assert!(app.read(cx).market.progress.is_none());
            assert_eq!(app.read(cx).plugins.len(), BUNDLED_IDS.len());
            view.update(cx, |m, cx| m.test_query("", w, cx));
        })
        .unwrap();
    for (theme, language, width, name) in [
        (Appearance::Dark, Language::Zh, 860., "dark"),
        (Appearance::Dark, Language::En, 720., "narrow"),
        (Appearance::Light, Language::Zh, 920., "ready"),
    ] {
        window
            .update(cx, |_, _, cx| {
                app.update(cx, |a, cx| {
                    let mut options = a.general.clone();
                    options.theme = theme;
                    options.language = language;
                    a.save_general(options, cx).unwrap();
                })
            })
            .unwrap();
        manager
            .update(cx, |_, w, _| {
                w.resize(size(px(width), px(if width == 720. { 480. } else { 870. })))
            })
            .unwrap();
        wait().await;
        manager
            .update(cx, |_, w, cx| {
                snapshot(w, cx, &format!("direct-market-{name}"));
            })
            .unwrap();
    }
    for (owner, id) in EXAMPLES {
        manager
            .update(cx, |_, w, cx| {
                view.update(cx, |m, cx| m.test_query(owner, w, cx));
            })
            .unwrap();
        wait().await;
        manager.update(cx, |_, w, cx| press("安装", w, cx)).unwrap();
        wait().await;
        manager
            .update(cx, |_, w, cx| press("确认安装", w, cx))
            .unwrap();
        wait_for_market(window, app, "market_installed", cx).await;
        assert!(root.join("plugins").join(id).join("hello.exe").is_file());
    }
    manager
        .update(cx, |_, w, cx| {
            view.update(cx, |m, cx| m.test_query("hello", w, cx));
        })
        .unwrap();
    wait().await;
    manager
        .update(cx, |_, w, cx| {
            snapshot_pair(w, cx, "direct-market-complete");
            let app = app.read(cx);
            assert_eq!(app.plugins.len(), BUNDLED_IDS.len() + 2);
            assert!(app.active.is_none() && app.background.is_empty() && app.detached.is_empty());
            view.update(cx, |m, cx| m.test_page("apps", w, cx));
        })
        .unwrap();
    wait().await;
    manager
        .update(cx, |_, w, cx| {
            snapshot(w, cx, "direct-market-installed");
            for (owner, id) in EXAMPLES {
                view.update(cx, |m, cx| {
                    m.open_feedback(id.into(), w, cx);
                    m.test_feedback_preview(w, cx);
                });
                snapshot(w, cx, &format!("paths-feedback-{owner}"));
                w.dispatch_keystroke(Keystroke::parse("escape").unwrap(), cx);
            }
            view.update(cx, |m, cx| m.test_page(BUNDLED, w, cx));
        })
        .unwrap();
    wait().await;
    let data = root.join("data/scratchpad");
    let before = fs::read(data.join("draft.json")).unwrap();
    manager.update(cx, |_, w, cx| press("卸载", w, cx)).unwrap();
    wait().await;
    manager
        .update(cx, |_, w, cx| {
            snapshot(w, cx, "direct-uninstall");
            press("取消", w, cx);
        })
        .unwrap();
    wait().await;
    manager
        .update(cx, |_, w, cx| {
            assert!(root.join("plugins").join(BUNDLED).is_dir());
            assert_eq!(before, fs::read(data.join("draft.json")).unwrap());
            press("卸载", w, cx);
        })
        .unwrap();
    wait().await;
    manager
        .update(cx, |_, w, cx| press("卸载并清除", w, cx))
        .unwrap();
    wait_for_market(window, app, "removed", cx).await;
    assert!(!root.join("plugins").join(BUNDLED).exists());
    for path in ["plugins/scratchpad", "extensions/scratchpad"] {
        assert!(root.join(path).join("scratchpad.exe").is_file());
        assert!(root.join(path).join("plugin.json").is_file());
    }
    assert!(!root.join("plugins/.scratchpad-uninstalled").exists());
    assert!(!data.exists(), "old workspace must be absent");
    manager
        .update(cx, |_, w, cx| {
            let a = app.read(cx);
            assert!(!a.plugins.iter().any(|p| p.id == BUNDLED));
            assert!(!a.home.is_pinned(BUNDLED));
            assert!(
                !keywake_catalog::scan(root, Lang::Zh)
                    .0
                    .iter()
                    .any(|p| p.id == BUNDLED)
            );
            assert!(
                a.home
                    .group(&a.plugins, false, true)
                    .0
                    .iter()
                    .all(|p| p.id != BUNDLED)
            );
            view.update(cx, |m, cx| {
                m.navigate(Destination::Discover, w, cx);
                m.test_query("计算稿纸", w, cx);
            });
        })
        .unwrap();
    wait().await;
    manager
        .update(cx, |_, w, cx| {
            snapshot(w, cx, "direct-reinstall");
            press("安装", w, cx)
        })
        .unwrap();
    wait().await;
    manager
        .update(cx, |_, w, cx| press("确认安装", w, cx))
        .unwrap();
    wait_for_market(window, app, "market_installed", cx).await;
    manager
        .update(cx, |_, w, cx| {
            assert!(
                app.read(cx)
                    .plugins
                    .iter()
                    .any(|p| p.id == BUNDLED && p.system)
            );
            assert!(!data.exists(), "old workspace must be absent");
            eprintln!("Offline uninstall, restart scan, restore with a fresh workspace OK");
            view.update(cx, |m, cx| m.test_page(keywake_catalog::TODO, w, cx));
        })
        .unwrap();
    wait().await;
    manager
        .update(cx, |_, w, cx| {
            snapshot(w, cx, "paths-todo-installed");
            press("打开", w, cx);
        })
        .unwrap();
    let host = window.update(cx, |_, w, _| ui::native_id(w)).unwrap();
    let file = root
        .join("plugins")
        .join(keywake_catalog::TODO)
        .join("todo.exe");
    for _ in 0..40 {
        wait().await;
        if window
            .update(cx, |_, _, cx| {
                app.read(cx)
                    .active
                    .as_ref()
                    .is_some_and(|p| p.ready && p.plugin.id == keywake_catalog::TODO)
            })
            .unwrap()
        {
            break;
        }
    }
    let hwnd = keywake_platform::test_owned_popup(host).expect("TodoList attached") as HWND;
    frame_size(host, "Todo attached", (960., 640.));
    let pid = test_program(hwnd, &file);
    keywake_platform::verify_taskbar(host, true);
    check_icons(host as HWND, &file);
    assert_ne!(unsafe { IsWindowVisible(hwnd) }, 0);
    assert_eq!(unsafe { GetWindow(hwnd, GW_OWNER) }, host as HWND);
    manager.update(cx, |_, w, cx| press("卸载", w, cx)).unwrap();
    wait().await;
    manager
        .update(cx, |_, w, cx| {
            snapshot(w, cx, "direct-running-guard");
            press("卸载并清除", w, cx);
        })
        .unwrap();
    wait().await;
    assert!(file.exists());
    assert_eq!(test_program(hwnd, &file), pid);
    window
        .update(cx, |_, w, cx| {
            assert!(app.read(cx).market.progress.is_none());
            let field = app
                .read(cx)
                .active
                .as_ref()
                .unwrap()
                .header
                .clone()
                .unwrap();
            field.update(cx, |s, cx| {
                s.focus(w, cx);
                s.insert("22*11", w, cx);
            });
        })
        .unwrap();
    wait().await;
    window
        .update(cx, |_, w, cx| {
            let a = app.read(cx);
            assert!(
                a.search.read(cx).value().is_empty()
                    && a.preview.is_none()
                    && a.locations.count() == 0
            );
            snapshot(w, cx, "panels-header");
            w.dispatch_keystroke(Keystroke::parse("ctrl-d").unwrap(), cx);
        })
        .unwrap();
    for _ in 0..20 {
        wait().await;
        if window
            .update(cx, |_, _, cx| app.read(cx).active.is_none())
            .unwrap()
        {
            break;
        }
    }
    wait().await;
    assert_eq!(test_program(hwnd, &file), pid);
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::{WM_KEYDOWN, WM_KEYUP};
        assert!(GetWindow(hwnd, GW_OWNER).is_null());
        PostMessageW(hwnd, 0x102, 88, 1);
        PostMessageW(hwnd, WM_KEYDOWN, 13, 0x001c0001);
        PostMessageW(hwnd, WM_KEYUP, 13, 0xc01c0001u32 as i32 as isize);
    }
    wait().await;
    wait().await;
    frame_size(hwnd as isize, "Todo detached", (1120., 740.));
    let tasks = root.join("data/plugins/fynntang/keywake/todo/tasks.json");
    let saved = fs::read_to_string(tasks);
    eprintln!("isolated todo result {saved:?}");
    let kept = saved.is_ok_and(|s| s.contains("22*11"));
    unsafe {
        PostMessageW(hwnd, WM_CLOSE, 0, 0);
    }

    manager.update(cx, |_, w, _| w.remove_window()).unwrap();
    wait().await;
    window
        .update(cx, |_, _, cx| {
            app.update(cx, |a, cx| {
                assert_eq!(a.plugin_status(keywake_catalog::TODO), "background");
                a.end_plugin(keywake_catalog::TODO, cx);
            })
        })
        .unwrap();
    expect_closed(hwnd, cx).await;
    check_sizes(window, app, root, cx).await;
    panel(window, app, root, cx).await;
    assert!(kept, "standalone Enter uses retained filter");
    wait().await;
    window
        .update(cx, |_, w, cx| {
            app.read(cx)
                .search
                .clone()
                .update(cx, |s, cx| s.insert("hello", w, cx));
        })
        .unwrap();
    wait().await;
    window
        .update(cx, |_, w, cx| {
            let launcher = app.read(cx);
            let found = launcher.results(cx);
            assert_eq!(found.len(), 2);
            assert_eq!(found[0].name, found[1].name);
            assert_ne!(found[0].icon, found[1].icon);
            assert!(root.join("extensions/scratchpad/scratchpad.exe").is_file());
            assert!(!root.join("plugins/hello").exists());
            let trusted = fs::read(TRUSTED_HELLO).unwrap();
            for (owner, id) in EXAMPLES {
                let plugin = found.iter().find(|p| p.id == id).unwrap();
                let folder = root.join("plugins").join(id);
                assert!(!plugin.system);
                assert_eq!(plugin.path, folder.join("hello.exe"));
                assert!(fs::read(&plugin.path).unwrap() == trusted);
                let metadata: serde_json::Value =
                    serde_json::from_slice(&fs::read(folder.join("plugin.json")).unwrap()).unwrap();
                assert_eq!(metadata["author"], owner);
                assert_eq!(metadata["version"], "0.1.0");
                assert_eq!(
                    metadata["feedback"]["page"],
                    format!("https://{owner}.example.org/issues")
                );
                assert!(folder.join("assets/icon.png").is_file());
                for file in ["plugin.json", "locales/zh.json", "locales/en.json"] {
                    assert!(folder.join(file).is_file());
                }

                // Hello's counter is in memory. Exercise the actual launcher
                // directory resolver with a different test account in each scope.
                let data = launcher.plugin_directory(id);
                assert_eq!(data, root.join("data/plugins").join(id));
                fs::create_dir_all(&data).unwrap();
                fs::File::create_new(data.join("account"))
                    .unwrap()
                    .write_all(owner.as_bytes())
                    .unwrap();
            }
            snapshot_pair(w, cx, "direct-market-search");
        })
        .unwrap();
    for (owner, id) in EXAMPLES {
        launch_and_detach(window, app, root, owner, id, cx).await;
    }
    let [(_, alice), (_, bob)] = EXAMPLES;
    let dev = root.join("dev-plugins").join(alice);
    let program = root.join("plugins").join(alice);
    fs::create_dir_all(&dev).unwrap();
    for name in ["hello.exe", "plugin.json"] {
        fs::copy(program.join(name), dev.join(name)).unwrap();
    }
    window.update(cx, |_,w,cx|app.update(cx,|a,cx|{
        assert!(a.set_dev_enabled(true,w,cx));
        let local="dev-alice/tools/hello";
        assert!(a.plugins.iter().any(|p| p.id==local && !p.system && !p.builtin_panel()));
        assert_ne!(a.plugin_directory(local),a.plugin_directory(alice));
        assert!(a.set_dev_enabled(false,w,cx));
        assert!(!a.plugins.iter().any(|p| p.id==local) && dev.join("hello.exe").exists());
        let official=a.plugins.iter().find(|p|p.id==alice).unwrap();
        for name in ["hello.exe","plugin.json"] {
            let file=program.join(name);
            let original=fs::read(&file).unwrap();
            let mut altered=original.clone();
            altered.push(b' ');
            fs::write(&file,altered).unwrap();
            assert!(resources::guard(root,official,false).is_none());
            assert!(!scan(root,Lang::Zh).0.iter().any(|p|p.id==alice));
            fs::write(file,original).unwrap();
        }
        assert!(resources::guard(root,official,false).is_some());
        eprintln!("Same identity in development isolated, disabling keeps files; replaced binary and manifest rejected");
    })).unwrap();
    window
        .update(cx, |_, w, cx| {
            app.update(cx, |a, cx| {
                a.toggle_pin(alice, w, cx);
                let policy = Policy {
                    auto_detach: true,
                    ..Policy::default()
                };
                assert!(a.update_policy(alice, policy, cx));
                let (prefs, failed) = Preferences::load(&a.data_root);
                assert!(!failed);
                assert_eq!(prefs.get(alice), policy);
                assert_eq!(prefs.get(bob), Policy::default());
                let (home, failed) = Home::load(&a.data_root, &a.plugins);
                assert!(!failed && home.is_pinned(alice) && !home.is_pinned(bob));
                let recent = home.group(&a.plugins, false, true).0;
                assert_eq!([recent[0].id.as_str(), recent[1].id.as_str()], [bob, alice]);
                for (owner, id) in EXAMPLES {
                    let data = a.plugin_directory(id);
                    assert_eq!(fs::read_to_string(data.join("account")).unwrap(), owner);
                }
            });
        })
        .unwrap();
    wait().await;
    window
        .update(cx, |_, w, cx| snapshot(w, cx, "direct-market-home"))
        .unwrap();
    assert_eq!(Market::load(root, &root.join("data")).sources().len(), 1);
    eprintln!("Both local publishers installed, launched and detached with separate state");
    grants::run(window, app, root, cx).await;
}

// Check the executable behind the original popup before closing it after
// detachment. No lookup by title or global input is involved.
async fn retained_json(
    window: AnyWindowHandle,
    app: &Entity<Launcher>,
    root: &Path,
    cx: &mut AsyncApp,
) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SC_CLOSE, WM_SYSCOMMAND};
    const ID: &str = "fynntang/keywake/structured-data";
    let file = root.join("plugins").join(ID).join("structured-data.exe");
    let workspace = root.join("data/plugins").join(ID);
    let exec = cx.background_executor().clone();
    let wait = || exec.timer(Duration::from_millis(220));
    let host = window.update(cx, |_, w, _| ui::native_id(w)).unwrap();
    let open = |cx: &mut AsyncApp| {
        window
            .update(cx, |_, w, cx| {
                app.update(cx, |a, cx| {
                    let p = a.plugins.iter().find(|p| p.id == ID).unwrap().clone();
                    a.open(p, w, cx);
                })
            })
            .unwrap()
    };
    for _ in 0..32 {
        wait().await;
        if workspace.join("cache/verified-1").is_file() {
            break;
        }
    }
    assert!(
        workspace.join("cache/verified-1").is_file(),
        "source text not received"
    );
    let hwnd = keywake_platform::test_owned_popup(host).unwrap() as HWND;
    let pid = test_program(hwnd, &file);
    frame_size(host, "Structured attached", (1120., 720.));
    for key in ["close", "alt-f4", "hotkey"] {
        keywake_platform::verify_taskbar(host, true);
        check_icons(host as HWND, &file);
        window
            .update(cx, |_, w, cx| {
                if key == "hotkey" {
                    app.update(cx, |a, cx| a.return_to_search(w, cx));
                } else if key == "close" {
                    click(w, cx, 28.)
                } else {
                    w.dispatch_keystroke(Keystroke::parse("alt-f4").unwrap(), cx);
                }
            })
            .unwrap();
        wait().await;
        assert_eq!(unsafe { IsWindowVisible(hwnd) }, 0);
        window
            .update(cx, |_, _, cx| {
                app.update(cx, |a, _| {
                    assert_eq!(a.plugin_status(ID), "background");
                    check_brand(host);
                    keywake_platform::tray::hide(host);
                    a.hidden = true;
                })
            })
            .unwrap();
        wait().await;
        window
            .update(cx, |_, w, cx| app.update(cx, |a, cx| a.wake(w, cx)))
            .unwrap();
        wait().await;
        open(cx);
        wait().await;
        assert_eq!(test_program(hwnd, &file), pid);
        assert_ne!(unsafe { IsWindowVisible(hwnd) }, 0);
    }
    check_icons(host as HWND, &file);
    window
        .update(cx, |_, w, cx| {
            w.dispatch_keystroke(Keystroke::parse("ctrl-d").unwrap(), cx);
        })
        .unwrap();
    wait().await;
    wait().await;
    assert!(unsafe { GetWindow(hwnd, GW_OWNER) }.is_null());
    check_brand(host);
    frame_size(hwnd as isize, "Structured detached", (1320., 840.));
    check_icons(hwnd, &file);
    unsafe {
        PostMessageW(hwnd, WM_SYSCOMMAND, SC_CLOSE as usize, 0);
    }
    wait().await;
    assert_eq!(unsafe { IsWindowVisible(hwnd) }, 0);
    open(cx);
    wait().await;
    assert_eq!(test_program(hwnd, &file), pid);
    assert_ne!(unsafe { IsWindowVisible(hwnd) }, 0);
    assert!(
        workspace.join("cache/verified-5").is_file(),
        "source did not survive five shows"
    );
    assert!(!workspace.join("draft.json").exists());
    window
        .update(cx, |_, _, cx| app.update(cx, |a, cx| a.end_plugin(ID, cx)))
        .unwrap();
    expect_closed(hwnd, cx).await;
    window
        .update(cx, |_, w, cx| app.update(cx, |a, cx| a.wake(w, cx)))
        .unwrap();
    wait().await;
    eprintln!(
        "Exact JSON retained across attached close, Alt+F4, detach, SC_CLOSE and reopen; host and independent icons checked"
    );
}

async fn expect_closed(hwnd: HWND, cx: &AsyncApp) {
    for _ in 0..30 {
        if unsafe { windows_sys::Win32::UI::WindowsAndMessaging::IsWindow(hwnd) } == 0 {
            return;
        }
        cx.background_executor()
            .timer(std::time::Duration::from_millis(50))
            .await;
    }
    panic!("plugin window did not close");
}

fn check_brand(id: isize) {
    check_icons(id as HWND, Path::new("KeyWake.exe"));
}

fn check_icons(hwnd: HWND, file: &Path) -> [isize; 2] {
    use windows_sys::Win32::{
        Graphics::Gdi::*,
        UI::{HiDpi::*, WindowsAndMessaging::*},
    };
    let brand = file == Path::new("KeyWake.exe");
    let pixels = |handle: HICON, side: i32| unsafe {
        let mut info = ICONINFO::default();
        assert_ne!(GetIconInfo(handle, &mut info), 0);
        let mut bm = BITMAP::default();
        assert_ne!(
            GetObjectW(
                info.hbmColor,
                size_of::<BITMAP>() as i32,
                (&mut bm as *mut BITMAP).cast()
            ),
            0
        );
        assert_eq!((bm.bmWidth, bm.bmHeight, bm.bmBitsPixel), (side, side, 32));
        let mut buf = vec![0u8; (side * side * 4) as usize];
        assert_eq!(
            GetBitmapBits(info.hbmColor, buf.len() as i32, buf.as_mut_ptr().cast()),
            buf.len() as i32
        );
        DeleteObject(info.hbmColor);
        DeleteObject(info.hbmMask);
        buf
    };
    [(ICON_SMALL, SM_CXSMICON), (ICON_BIG, SM_CXICON)].map(|(slot, metric)| unsafe {
        let side = GetSystemMetricsForDpi(metric, GetDpiForWindow(hwnd));
        let actual = SendMessageW(hwnd, WM_GETICON, slot as usize, 0);
        assert_ne!(actual, 0);
        let bytes = pixels(actual as HICON, side);
        let source = if brand {
            let ico = include_bytes!("../../assets/keywake.ico");
            let frames = u16::from_le_bytes([ico[4], ico[5]]) as usize;
            let entry = ico[6..6 + 16 * frames]
                .as_chunks::<16>()
                .0
                .iter()
                .find(|e| i32::from(e[0]) == side)
                .unwrap();
            let offset = u32::from_le_bytes(entry[12..16].try_into().unwrap()) as usize;
            let length = u32::from_le_bytes(entry[8..12].try_into().unwrap()) as usize;
            if slot == ICON_SMALL {
                keywake_platform::tray::inspect_tray_icon(hwnd as isize, BRAND_ICON, |tray| {
                    assert!(pixels(tray, side) == bytes)
                });
            }
            ico[offset..offset + length].to_vec()
        } else {
            fs::read(file.with_file_name("assets").join("icon.png")).unwrap()
        };
        let reference = CreateIconFromResourceEx(
            source.as_ptr(),
            source.len() as u32,
            1,
            0x30000,
            side,
            side,
            0,
        );
        let expected = pixels(reference, side);
        DestroyIcon(reference);
        assert!(bytes == expected);
        assert!(
            bytes.as_chunks::<4>().0.iter().any(|p| p[3] == 0)
                && bytes.as_chunks::<4>().0.iter().any(|p| p[3] == 255)
        );
        eprintln!(
            "WM_GETICON {:?} {side}px {:02x?}",
            file.file_name().unwrap(),
            &Sha256::digest(bytes)[..6]
        );
        actual
    })
}

fn test_program(hwnd: HWND, expected: &Path) -> u32 {
    let pid = composite::pid(hwnd).unwrap();
    let mut path = vec![0u16; 32768];
    let mut len = path.len() as u32;
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        assert!(!handle.is_null());
        let read = QueryFullProcessImageNameW(handle, 0, path.as_mut_ptr(), &mut len);
        CloseHandle(handle);
        assert_ne!(read, 0);
    }
    let actual = PathBuf::from(OsString::from_wide(&path[..len as usize]));
    assert_eq!(actual.canonicalize().unwrap(), expected);
    pid
}

async fn launch_and_detach(
    window: AnyWindowHandle,
    app: &Entity<Launcher>,
    root: &Path,
    owner: &str,
    id: &str,
    cx: &mut AsyncApp,
) {
    let exec = cx.background_executor().clone();
    let wait = || exec.timer(Duration::from_millis(120));
    let expected = root.join("plugins").join(id).join("hello.exe");
    let host = window
        .update(cx, |_, w, cx| {
            app.read(cx)
                .search
                .clone()
                .update(cx, |s, cx| s.set_value(owner, w, cx));
            ui::native_id(w)
        })
        .unwrap();
    wait().await;
    window
        .update(cx, |_, w, cx| {
            let found = app.read(cx).results(cx);
            assert_eq!(found.len(), 1);
            assert_eq!(found[0].id, id);
            assert_eq!(found[0].path, expected);
            w.dispatch_keystroke(Keystroke::parse("enter").unwrap(), cx);
        })
        .unwrap();
    for _ in 0..60 {
        wait().await;
        if keywake_platform::test_owned_popup(host).is_some() {
            break;
        }
    }
    let hwnd = keywake_platform::test_owned_popup(host).expect("Hello not hosted") as HWND;
    let pid = test_program(hwnd, &expected);
    wait().await;
    window
        .update(cx, |_, w, cx| {
            let active = app.read(cx).active.as_ref().unwrap();
            assert!(active.ready && active.plugin.id == id);
            assert_eq!(assert_layout(host, w.scale_factor()), "你好轻唤");
            snapshot(w, cx, &format!("direct-market-hosted-{owner}"));
            click(w, cx, 172.);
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
    window
        .update(cx, |_, _, cx| {
            let a = app.read(cx);
            assert!(a.active.is_none());
            assert_eq!(a.detached.len(), 1);
            assert_eq!(a.detached[0].plugin.id, id);
        })
        .unwrap();
    assert_eq!(test_program(hwnd, &expected), pid);
    unsafe {
        assert!(GetWindow(hwnd, GW_OWNER).is_null());
        assert_ne!(IsWindowVisible(hwnd), 0);
        assert_ne!(PostMessageW(hwnd, WM_CLOSE, 0, 0), 0);
    }
    for _ in 0..30 {
        wait().await;
        if window
            .update(cx, |_, _, cx| app.read(cx).detached.is_empty())
            .unwrap()
        {
            break;
        }
    }
    window
        .update(cx, |_, w, cx| {
            assert!(app.read(cx).detached.is_empty(), "Hello did not close");
            app.update(cx, |a, cx| a.wake(w, cx));
        })
        .unwrap();
    wait().await;
}

async fn wait_for_market(
    window: AnyWindowHandle,
    app: &Entity<Launcher>,
    expected: &'static str,
    cx: &mut AsyncApp,
) {
    for _ in 0..600 {
        cx.background_executor()
            .timer(Duration::from_millis(165))
            .await;
        if window
            .update(cx, |_, _, cx| {
                let market = &app.read(cx).market;
                if market.progress.is_some() {
                    return false;
                }
                assert_eq!(market.result, Some(Ok(expected)));
                true
            })
            .unwrap()
        {
            return;
        }
    }
    panic!("market operation did not finish: {expected}");
}

pub(super) async fn welcome(window: AnyWindowHandle, app: &Entity<Launcher>, cx: &mut AsyncApp) {
    let clock = cx.background_executor().clone();
    let wait = || clock.timer(Duration::from_millis(100));
    let root = window
        .update(cx, |_, _, cx| app.read(cx).data_root.clone())
        .unwrap();
    for (index, action) in ["暂不允许", "escape", "close", "允许记录"]
        .into_iter()
        .enumerate()
    {
        if index > 0 {
            window
                .update(cx, |_, w, cx| {
                    app.update(cx, |a, cx| {
                        a.data_root = root.join(format!("fresh-{index}"));
                        fs::create_dir_all(&a.data_root).unwrap();
                        a.read_panel_options();
                        a.preload(w, cx);
                    })
                })
                .unwrap();
        }
        for _ in 0..20 {
            if window
                .update(cx, |_, _, cx| app.read(cx).first_dialog.is_some())
                .unwrap()
            {
                break;
            }
            wait().await;
        }
        wait().await;
        window
            .update(cx, |_, w, cx| {
                let a = app.read(cx);
                assert!(a.first_dialog.is_some() && !a.hidden && w.is_visible());
                assert!(a.launching_panel.is_none() && a.detached.is_empty());
                assert_eq!(a.panel_consent, Some(false));
                snapshot(w, cx, "welcome-prompt");
                w.dispatch_keystroke(Keystroke::parse("enter").unwrap(), cx);
                assert!(app.read(cx).first_dialog.is_some());
                if index == 3 {
                    management::consent::MOCK_REJECT
                        .store(true, std::sync::atomic::Ordering::Relaxed);
                    press("允许记录", w, cx);
                    assert_eq!(app.read(cx).panel_consent, Some(false));
                    assert!(app.read(cx).launching_panel.is_none());
                    snapshot(w, cx, "secure-canceled");
                }
                match action {
                    "escape" => {
                        w.dispatch_keystroke(Keystroke::parse("escape").unwrap(), cx);
                    }
                    "close" => click_at(w, cx, point(w.viewport_size().width - px(28.), px(84.))),
                    label => press(label, w, cx),
                }
                let a = app.read(cx);
                assert!(
                    a.first_dialog.is_none() && !a.hidden && w.is_visible(),
                    "dismiss {action}"
                );
                assert!(a.search.read(cx).focus_handle(cx).is_focused(w));
                assert_eq!(a.panel_consent, Some(index == 3));
                assert!(a.search.read(cx).value().is_empty());
                w.dispatch_keystroke(Keystroke::parse("w").unwrap(), cx);
            })
            .unwrap();
        wait().await;
        window
            .update(cx, |_, w, cx| {
                assert_eq!(app.read(cx).search.read(cx).value().as_ref(), "w");
                snapshot(w, cx, "welcome-typed");
                app.update(cx, |a, cx| {
                    a.reset_query(w, cx);
                    a.present(w, cx);
                    a.preload(w, cx);
                });
            })
            .unwrap();
        wait().await;
        window
            .update(cx, |_, w, cx| {
                assert!(app.read(cx).first_dialog.is_none());
                assert_eq!(w.viewport_size().height, px(378.));
                snapshot(w, cx, "welcome-return");
            })
            .unwrap();
        eprintln!("Immediate input and no repeat on {action}");
    }
    for _ in 0..40 {
        if window
            .update(cx, |_, _, cx| app.read(cx).panel_recording)
            .unwrap()
        {
            break;
        }
        wait().await;
    }
    window
        .update(cx, |_, _, cx| {
            app.update(cx, |a, cx| {
                assert!(a.panel_recording);
                a.end_plugin(keywake_catalog::CLIPBOARD, cx);
            })
        })
        .unwrap();
    for _ in 0..40 {
        if window
            .update(cx, |_, _, cx| app.read(cx).detached.is_empty())
            .unwrap()
        {
            break;
        }
        wait().await;
    }
    window
        .update(cx, |_, _, cx| {
            app.update(cx, |a, _| {
                assert!(a.detached.is_empty());
                a.data_root = root;
                a.read_panel_options();
            })
        })
        .unwrap();
    let (subscription, id) = window
        .update(cx, |_, w, cx| {
            app.update(cx, |a, cx| (a.observe_search_blur(w, cx), ui::native_id(w)))
        })
        .unwrap();
    let task = cx.update(|cx| {
        gpui_kit::open_window(ui::options(cx, "Synthetic focus", 180.), cx, |_, cx| {
            cx.new(|_| FocusTarget)
        })
    });
    let (other, _) = task.await.unwrap();
    other.update(cx, |_, w, _| w.activate_window()).unwrap();
    for _ in 0..12 {
        if unsafe { windows_sys::Win32::UI::WindowsAndMessaging::IsIconic(id as _) } != 0 {
            break;
        }
        wait().await;
    }
    let minimized = unsafe { windows_sys::Win32::UI::WindowsAndMessaging::IsIconic(id as _) } != 0;
    assert!(minimized);
    eprintln!("Blur test with no tray: minimized={minimized}");
    drop(subscription);
    other.update(cx, |_, w, _| w.remove_window()).unwrap();
    keywake_platform::panel::activate_panel(id);
    wait().await;
    window
        .update(cx, |_, w, cx| app.update(cx, |a, cx| a.present(w, cx)))
        .unwrap();
}

async fn panel(window: AnyWindowHandle, app: &Entity<Launcher>, root: &Path, cx: &mut AsyncApp) {
    use windows_sys::Win32::{
        Foundation::RECT,
        UI::WindowsAndMessaging::{FindWindowW, GetWindowRect},
    };
    let exec = cx.background_executor().clone();
    let wait = || exec.timer(Duration::from_millis(150));
    let file = root.join("plugins/fynntang/keywake/clipboard/clipboard.exe");
    let launch = |cx: &mut AsyncApp| {
        window
            .update(cx, |_, w, cx| {
                app.update(cx, |a, cx| {
                    assert!(a.active.is_none() && a.search.read(cx).value().is_empty());
                    let p = a.plugins.iter().find(|p| p.path == file).unwrap().clone();
                    assert!(p.standalone);
                    a.open(p, w, cx);
                    assert!(a.active.is_none());
                })
            })
            .unwrap();
    };
    let config = root.join("data/plugins/fynntang/keywake/clipboard/config");
    fs::create_dir_all(&config).unwrap();
    fs::write(config.join("window-pin"), "1").unwrap();
    let data = config.parent().unwrap();
    let count = || {
        let path = data.join("clips.json");
        let Ok(bytes) = fs::read(&path) else { return 0 };
        assert!(bytes.starts_with(b"KWCLIP\x02\0"));
        assert!(!bytes.windows(14).any(|v| v == b"Synthetic clip"));
        fs::metadata(&path)
            .unwrap()
            .modified()
            .unwrap()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    };
    let preload = |cx: &mut AsyncApp| {
        window
            .update(cx, |_, w, cx| app.update(cx, |a, cx| a.preload(w, cx)))
            .unwrap()
    };
    let dialog = |cx: &mut AsyncApp| {
        window
            .update(cx, |_, _, cx| app.read(cx).consent_window.unwrap())
            .unwrap()
    };
    preload(cx);
    wait().await;
    wait().await;
    window
        .update(cx, |_, _, cx| app.update(cx, |a, cx| a.ask_permission(cx)))
        .unwrap();
    wait().await;
    let initial = dialog(cx);
    initial
        .update(cx, |_, w, cx| {
            assert_eq!(app.read(cx).panel_consent, Some(false));
            assert!(app.read(cx).launching_panel.is_none());
            assert_eq!(count(), 0);
            snapshot(w, cx, "consent-first");
            press("暂不允许", w, cx);
        })
        .unwrap();
    wait().await;
    for closed in [true, false] {
        window
            .update(cx, |_, _, cx| app.update(cx, |a, _| a.read_panel_options()))
            .unwrap();
        preload(cx);
        wait().await;
        assert!(dialog(cx).update(cx, |_, _, _| {}).is_err());
        window
            .update(cx, |_, _, cx| {
                app.update(cx, |a, cx| {
                    assert_eq!(a.panel_consent, Some(false));
                    assert!(a.launching_panel.is_none() && a.detached.is_empty());
                    assert_eq!(count(), 0);
                    a.ask_permission(cx);
                })
            })
            .unwrap();
        wait().await;
        wait().await;
        dialog(cx)
            .update(cx, |_, w, cx| {
                if closed {
                    w.remove_window()
                } else {
                    press("允许记录", w, cx)
                }
            })
            .unwrap();
        wait().await;
    }
    preload(cx);
    preload(cx);
    let title: Vec<u16> = "剪贴板".encode_utf16().chain([0]).collect();
    let mut hwnd = std::ptr::null_mut();
    for _ in 0..40 {
        wait().await;
        hwnd = unsafe { FindWindowW(std::ptr::null(), title.as_ptr()) };
        if !hwnd.is_null()
            && window
                .update(cx, |_, _, cx| app.read(cx).panel_recording)
                .unwrap()
        {
            break;
        }
    }
    assert!(!hwnd.is_null(), "missing panel");
    let pid = test_program(hwnd, &file);
    assert_eq!(
        unsafe { IsWindowVisible(hwnd) },
        0,
        "startup must not present a panel"
    );
    for _ in 0..17 {
        wait().await;
        if count() > 0 {
            break;
        }
    }
    assert!(
        count() > 0,
        "hidden panel should record new synthetic entries"
    );
    window
        .update(cx, |_, w, cx| {
            assert_eq!(app.read(cx).detached.len(), 1);
            assert!(app.read(cx).panel_recording);
            snapshot(w, cx, "consent-home");
        })
        .unwrap();
    launch(cx);
    wait().await;
    wait().await;
    assert_ne!(unsafe { IsWindowVisible(hwnd) }, 0);
    let icons = check_icons(hwnd, &file);
    let mut rect = RECT::default();
    unsafe {
        assert!(GetWindow(hwnd, GW_OWNER).is_null());
        GetWindowRect(hwnd, &mut rect);
    }
    let pinned = keywake_platform::is_pinned(hwnd as isize);
    let (x, y, width, height) = keywake_platform::panel::panel_bounds(460., 720.);
    launch(cx);
    wait().await;
    wait().await;
    wait().await;
    assert_eq!(test_program(hwnd, &file), pid);
    assert_eq!(check_icons(hwnd, &file), icons);
    window
        .update(cx, |_, _, cx| assert_eq!(app.read(cx).detached.len(), 1))
        .unwrap();
    unsafe {
        PostMessageW(hwnd, WM_CLOSE, 0, 0);
    }
    let bounds = [
        rect.left,
        rect.top,
        rect.right - rect.left,
        rect.bottom - rect.top,
    ];
    assert!(pinned, "remembered panel pin");
    wait().await;
    assert_eq!(unsafe { IsWindowVisible(hwnd) }, 0);
    let before = count();
    for _ in 0..18 {
        wait().await;
        if count() > before {
            break;
        }
    }
    assert!(count() > before, "recording continues after close");
    // Recreate a running panel from the persisted grant before testing pause.
    window
        .update(cx, |_, _, cx| {
            app.update(cx, |a, cx| a.end_plugin(keywake_catalog::CLIPBOARD, cx))
        })
        .unwrap();
    expect_closed(hwnd, cx).await;
    wait().await;
    let persisted = count();
    window
        .update(cx, |_, _, cx| {
            app.update(cx, |a, _| {
                a.read_panel_options();
                assert_eq!(a.panel_consent, Some(true));
            })
        })
        .unwrap();
    preload(cx);
    for _ in 0..24 {
        wait().await;
        if count() > persisted {
            break;
        }
    }
    assert!(count() > persisted);
    hwnd = unsafe { FindWindowW(std::ptr::null(), title.as_ptr()) };
    assert!(!hwnd.is_null());
    test_program(hwnd, &file);
    assert_eq!(unsafe { IsWindowVisible(hwnd) }, 0);
    fs::write(data.join("pause.flag"), []).unwrap();
    for _ in 0..20 {
        wait().await;
        if window
            .update(cx, |_, _, cx| !app.read(cx).panel_recording)
            .unwrap()
        {
            break;
        }
    }
    window
        .update(cx, |_, _, cx| {
            app.update(cx, |a, cx| {
                assert_eq!(a.panel_options, Some((false, 7)));
                assert!(!a.panel_recording);
                a.end_plugin(keywake_catalog::CLIPBOARD, cx);
            })
        })
        .unwrap();
    expect_closed(hwnd, cx).await;
    wait().await;
    fs::remove_file(data.join("pause.flag")).unwrap();
    let paused_count = count();
    preload(cx);
    for _ in 0..15 {
        wait().await;
    }
    hwnd = unsafe { FindWindowW(std::ptr::null(), title.as_ptr()) };
    let pid = test_program(hwnd, &file);
    assert_eq!(unsafe { IsWindowVisible(hwnd) }, 0);
    assert_eq!(paused_count, count());
    window
        .update(cx, |_, _, cx| {
            app.update(cx, |a, cx| {
                assert!(!a.panel_recording);
                assert!(a.set_panel_options(Some(true), Some(14), cx));
            })
        })
        .unwrap();
    for _ in 0..18 {
        wait().await;
        if count() > paused_count {
            break;
        }
    }
    assert!(count() > paused_count);
    window
        .update(cx, |_, _, cx| {
            assert_eq!(app.read(cx).panel_options, Some((true, 14)));
            assert!(app.read(cx).panel_recording);
        })
        .unwrap();
    let grant = |yes, cx: &mut AsyncApp| {
        window
            .update(cx, |_, _, cx| {
                app.update(cx, |a, cx| assert!(a.set_permission(yes, cx)))
            })
            .unwrap()
    };
    grant(false, cx);
    for _ in 0..6 {
        wait().await;
    }
    let stopped = count();
    for _ in 0..9 {
        wait().await;
    }
    assert_eq!(count(), stopped);
    window
        .update(cx, |_, _, cx| assert!(!app.read(cx).panel_recording))
        .unwrap();
    grant(true, cx);
    for _ in 0..16 {
        wait().await;
        if count() > stopped {
            break;
        }
    }
    assert!(count() > stopped);
    eprintln!(
        "Synthetic panel: decline, dismiss, grant, hidden preload, close and continue, pause and restart, host resume passed"
    );
    launch(cx);
    wait().await;
    assert_eq!(test_program(hwnd, &file), pid);
    assert_ne!(unsafe { IsWindowVisible(hwnd) }, 0);
    unsafe {
        PostMessageW(hwnd, WM_CLOSE, 0, 0);
    }
    wait().await;
    let stopped = window
        .update(cx, |_, _, cx| {
            let a = app.read(cx);
            assert_eq!(a.plugin_status("fynntang/keywake/clipboard"), "background");
            a.stop_sessions()
        })
        .unwrap();
    expect_closed(hwnd, cx).await;
    for _ in 0..20 {
        if stopped.iter().all(Session::has_exited) {
            break;
        }
        wait().await;
    }
    assert!(stopped.iter().all(Session::has_exited));
    // Revocation survives an ended session and never consumes an automatic prompt.
    for (label, enabled) in [("暂不允许", true), ("允许记录", false), ("允许记录", true)]
    {
        wait().await;
        window
            .update(cx, |_, w, cx| {
                app.update(cx, |a, cx| {
                    if label == "允许记录" {
                        assert!(a.set_permission(true, cx));
                        assert!(a.set_panel_options(Some(enabled), None, cx));
                    }
                    assert!(a.revoke_panel(cx));
                    a.read_panel_options();
                    assert!(a.panel_revoked && a.panel_consent.is_none());
                    a.preload(w, cx);
                    a.wake(w, cx);
                })
            })
            .unwrap();
        wait().await;
        window
            .update(cx, |_, _, cx| {
                let a = app.read(cx);
                assert!(a.first_dialog.is_none() && !a.panel_recording && a.detached.is_empty());
            })
            .unwrap();
        let previous = count();
        launch(cx);
        wait().await;
        window
            .update(cx, |_, w, cx| {
                let a = app.read(cx);
                assert!(a.first_dialog.is_some() && a.detached.is_empty());
                assert_eq!(count(), previous);
                snapshot(w, cx, "access-reauthorize");
                press(label, w, cx);
            })
            .unwrap();
        for _ in 0..32 {
            wait().await;
            if window
                .update(cx, |_, _, cx| app.read(cx).detached.iter().any(|p| p.ready))
                .unwrap()
            {
                break;
            }
        }
        let panel = unsafe { FindWindowW(std::ptr::null(), title.as_ptr()) };
        test_program(panel, &file);
        assert_ne!(unsafe { IsWindowVisible(panel) }, 0);
        window
            .update(cx, |_, _, cx| assert_eq!(app.read(cx).detached.len(), 1))
            .unwrap();
        unsafe {
            PostMessageW(panel, WM_CLOSE, 0, 0);
        }
        wait().await;
        if label == "暂不允许" {
            launch(cx);
            wait().await;
            window
                .update(cx, |_, _, cx| {
                    assert!(app.read(cx).first_dialog.is_none());
                    assert!(!app.read(cx).panel_recording);
                })
                .unwrap();
            assert_eq!(count(), previous);
        } else if !enabled {
            for _ in 0..6 {
                wait().await;
            }
            window
                .update(cx, |_, _, cx| {
                    app.update(cx, |a, _| {
                        a.read_panel_options();
                        assert_eq!(a.panel_consent, Some(true));
                        assert!(!a.panel_options.unwrap().0 && !a.panel_recording);
                    })
                })
                .unwrap();
            assert_eq!(count(), previous);
        } else {
            for _ in 0..15 {
                wait().await;
                if count() > previous {
                    break;
                }
            }
            assert!(count() > previous);
        }
        window
            .update(cx, |_, _, cx| {
                app.update(cx, |a, cx| {
                    assert!(a.revoke_panel(cx));
                    a.end_plugin(keywake_catalog::CLIPBOARD, cx);
                })
            })
            .unwrap();
        expect_closed(panel, cx).await;
    }
    eprintln!("Revocation, end, no preload, explicit reopen, denial and re-authorization passed");
    eprintln!("panel {bounds:?} expected {x} {y} {width} {height}");
    for (a, b) in bounds.into_iter().zip([x, y, width, height]) {
        assert!((a as f32 - b).abs() < 3.);
    }
    wait().await;
    window
        .update(cx, |_, w, cx| app.update(cx, |a, cx| a.wake(w, cx)))
        .unwrap();
}

fn frame_size(id: isize, mode: &str, expected: (f32, f32)) {
    let actual = keywake_platform::panel::logical_size(id);
    eprintln!("{mode}: {actual:?}");
    assert_eq!(actual, expected);
}

async fn check_sizes(
    window: AnyWindowHandle,
    app: &Entity<Launcher>,
    root: &Path,
    cx: &mut AsyncApp,
) {
    let exec = cx.background_executor().clone();
    let wait = || exec.timer(Duration::from_millis(140));
    let file = root.join("plugins/fynntang/keywake/markdown/markdown.exe");
    let host = window.update(cx, |_, w, _| ui::native_id(w)).unwrap();
    let dims = keywake_platform::panel::logical_size;
    keywake_platform::panel::activate_panel(host);
    wait().await;
    let width = dims(host).0;
    for manual in [false, true] {
        window
            .update(cx, |_, w, cx| {
                app.update(cx, |a, cx| {
                    let p = a.plugins.iter().find(|p| p.path == file).unwrap().clone();
                    a.open(p, w, cx);
                })
            })
            .unwrap();
        for _ in 0..30 {
            wait().await;
            if keywake_platform::test_owned_popup(host).is_some() {
                break;
            }
        }
        wait().await;
        let hwnd = keywake_platform::test_owned_popup(host).expect("notes attached") as HWND;
        let pid = test_program(hwnd, &file);
        eprintln!("notes attached {:?}", dims(host));
        assert_eq!(dims(host), (1000., 680.));
        window
            .update(cx, |_, w, cx| {
                let input = app
                    .read(cx)
                    .active
                    .as_ref()
                    .unwrap()
                    .header
                    .clone()
                    .unwrap();
                assert!(input.read(cx).value().is_empty());
                snapshot(w, cx, "panels-notes");
                input.update(cx, |s, cx| {
                    s.focus(w, cx);
                    s.insert("hosts", w, cx);
                });
                if manual {
                    keywake_platform::panel::simulate_resize(host, 1080., 710.);
                }
            })
            .unwrap();
        wait().await;
        wait().await;
        let before_detach = dims(host);
        if manual {
            assert!(before_detach == (1080., 710.));
        }
        window
            .update(cx, |_, w, cx| {
                let a = app.read(cx);
                assert!(
                    a.locations.count() == 0
                        && a.search.read(cx).value().is_empty()
                        && a.preview.is_none()
                );
                w.dispatch_keystroke(Keystroke::parse("ctrl-d").unwrap(), cx);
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
        wait().await;
        assert_eq!(pid, test_program(hwnd, &file));
        check_icons(hwnd, &file);
        let actual = dims(hwnd as isize);
        eprintln!(
            "notes detached {actual:?}, manual={manual}, search width {}",
            dims(host).0
        );
        unsafe {
            assert!(GetWindow(hwnd, GW_OWNER).is_null());
            PostMessageW(hwnd, WM_CLOSE, 0, 0);
        }
        wait().await;
        assert_eq!(unsafe { IsWindowVisible(hwnd) }, 0);
        window
            .update(cx, |_, _, cx| {
                app.update(cx, |a, cx| a.end_plugin("fynntang/keywake/markdown", cx))
            })
            .unwrap();
        expect_closed(hwnd, cx).await;
        assert_eq!(actual, if manual { before_detach } else { (1200., 800.) });
        window
            .update(cx, |_, w, cx| app.update(cx, |a, cx| a.wake(w, cx)))
            .unwrap();
        wait().await;
        keywake_platform::panel::activate_panel(host);
        wait().await;
        assert_eq!(dims(host).0, width);
    }
}

pub(super) async fn check_development(
    manager: AnyWindowHandle,
    app: &Entity<Launcher>,
    root: &Path,
    cx: &mut AsyncApp,
) {
    let exec = cx.background_executor().clone();
    let wait = || exec.timer(Duration::from_millis(150));
    let dir = root.join("unpacked/hello");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("plugin.json"),
        include_str!("../../../examples/hello/plugin.json"),
    )
    .unwrap();
    let binary = dir.join("hello.exe");
    if !binary.exists() {
        fs::copy(std::env::current_exe().unwrap(), &binary).unwrap();
    }
    manager
        .update(cx, |_, w, cx| {
            assert!(!app.read(cx).dev_enabled);
            press("开发者模式", w, cx);
        })
        .unwrap();
    wait().await;
    manager
        .update(cx, |_, w, cx| {
            snapshot(w, cx, "official-development");
            press("取消", w, cx);
            assert!(!app.read(cx).dev_enabled);
        })
        .unwrap();
    wait().await;
    manager
        .update(cx, |_, w, cx| {
            press("开发者模式", w, cx);
            press("确认启用", w, cx);
            assert!(app.read(cx).dev_enabled);
            app.update(cx, |a, cx| {
                assert!(a.change_unpacked(root, true, cx).is_err());
                a.change_unpacked(&dir, true, cx).unwrap();
                assert_eq!(a.change_unpacked(&dir, true, cx), Err("dev_duplicate"));
                let p = &a.plugins[0];
                assert!(p.id.starts_with("dev--path/") && !p.system && p.reviewed_hashes.is_none());
                assert!(resources::guard(root, p, true).is_some());
                assert!(resources::guard(root, p, false).is_none());
                assert_ne!(
                    a.plugin_directory(&p.id),
                    a.plugin_directory("alice/tools/hello")
                );
            });
        })
        .unwrap();
    wait().await;
    manager
        .update(cx, |_, w, cx| {
            snapshot(w, cx, "official-dev-enabled");
            press("开发者模式", w, cx);
            assert!(app.read(cx).plugins.is_empty());
            assert!(binary.is_file());
            let saved = keywake_catalog::General::load(root);
            assert!(!saved.dev_plugins && saved.unpacked.contains(&dir));
        })
        .unwrap();
    wait().await;
    manager
        .update(cx, |_, w, cx| {
            press("开发者模式", w, cx);
            press("确认启用", w, cx);
            assert_eq!(app.read(cx).plugins.len(), 1);
            press("移除目录", w, cx);
            assert!(app.read(cx).plugins.is_empty() && binary.is_file());
            press("开发者模式", w, cx);
            assert!(!keywake_catalog::General::load(root).dev_plugins);
        })
        .unwrap();
    wait().await;
}
