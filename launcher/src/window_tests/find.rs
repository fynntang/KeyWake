use super::*;
use locations::query;
use std::path::Path;

pub(super) async fn run(
    window: AnyWindowHandle,
    app: &Entity<Launcher>,
    root: &Path,
    cx: &mut AsyncApp,
) {
    let exec = cx.background_executor().clone();
    let wait = || exec.timer(Duration::from_millis(250));
    let normal = PathBuf::from(root.to_string_lossy().trim_start_matches(r"\\?\"));
    let dir = normal.join("samples");
    fs::create_dir_all(dir.join("项目 资料")).unwrap();
    fs::write(
        dir.join("项目 资料.txt"),
        "KeyWake · 本地预览\n仅使用合成样例。",
    )
    .unwrap();
    fs::write(dir.join("Zed.txt"), "fixture").unwrap();
    let exe = root.join("probe.exe");
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/find-probe.exe"),
        &exe,
    )
    .unwrap();
    let original = window
        .update(cx, |_, w, cx| {
            app.update(cx, |a, cx| a.present(w, cx));
            app.update(cx, |a, cx| {
                let mut apps = keywake_apps::pages::entries(false);
                apps.push(keywake_apps::fixture(&exe, "Zed"));
                a.local.apps = apps;
                assert!(a.set_file_scope(
                    keywake_local::Scope {
                        include: vec![dir],
                        exclude: vec![]
                    },
                    cx
                ));
                let old = std::mem::take(&mut a.home);
                a.present(w, cx);
                old
            })
        })
        .unwrap();
    wait().await;
    window
        .update(cx, |_, w, cx| snapshot(w, cx, "find-empty"))
        .unwrap();
    let url = "https://example.org/guide?q=demo#part";
    query(window, app, cx, url, 0).await;
    window
        .update(cx, |_, w, cx| {
            let a = app.read(cx);
            assert_eq!(a.url(cx).unwrap(), (url.into(), "example.org".into()));
            assert_eq!(a.result_count(cx), 1);
            snapshot(w, cx, "find-url");
        })
        .unwrap();
    for input in ["wn", "更新", "win"] {
        query(window, app, cx, input, 0).await;
        window
            .update(cx, |_, w, cx| {
                let a = app.read(cx);
                assert!(
                    a.local
                        .matched
                        .iter()
                        .any(|&i| a.local.apps[i].id == "page:windowsupdate")
                );
                if input == "win" {
                    snapshot(w, cx, "find-win");
                }
            })
            .unwrap();
    }
    dense(window, app, cx).await;
    query(window, app, cx, "Zed", 0).await;
    query(window, app, cx, "项目 资料", 0).await;
    wait().await;
    window
        .update(cx, |_, w, cx| {
            snapshot(w, cx, "find-files");
            let a = app.read(cx);
            assert_eq!(a.local.files.len(), 2);
            assert!(a.local.files.iter().all(|h| h.path.starts_with(&normal)));
            let i = a.local.files.iter().position(|h| !h.dir).unwrap();
            click_at(
                w,
                cx,
                point(w.viewport_size().width - px(42.), px(120. + 48. * i as f32)),
            );
        })
        .unwrap();
    wait().await;
    window
        .update(cx, |_, w, cx| {
            let a = app.read(cx);
            assert_eq!(
                a.local.peek.as_ref().unwrap().0,
                a.selected_file(cx).unwrap().path
            );
            assert!(!a.selected_file(cx).unwrap().dir);
            snapshot(w, cx, "find-preview");
            app.update(cx, |a, cx| a.reset_query(w, cx));
        })
        .unwrap();
    for click in [false, true] {
        query(window, app, cx, "Zed", 0).await;
        wait().await;
        window
            .update(cx, |_, w, cx| {
                let a = app.read(cx);
                assert_eq!(a.local.apps[a.local.matched[0]].name, "Zed");
                assert_eq!(a.local.files.len(), 1);
                snapshot(w, cx, "find-zed");
                if click {
                    click_at(w, cx, point(px(44.), px(128.)))
                } else {
                    w.dispatch_keystroke(Keystroke::parse("enter").unwrap(), cx);
                }
            })
            .unwrap();
        let marker = exe.with_extension("opened");
        for _ in 0..12 {
            wait().await;
            if marker.exists() {
                break;
            }
        }
        assert!(marker.is_file(), "probe failed click={click}");
        fs::remove_file(marker).unwrap();
        window
            .update(cx, |_, w, cx| {
                app.update(cx, |a, cx| {
                    assert!(a.home.ids(false)[0].starts_with("app:"));
                    a.wake(w, cx);
                })
            })
            .unwrap();
        wait().await;
    }
    inventory(window, app, cx).await;
    window
        .update(cx, |_, w, cx| {
            app.update(cx, |a, cx| {
                a.home = original;
                assert!(a.accept_text("Markdown".into(), true, w, cx));
                assert!(a.handlers(cx).iter().any(|p| p.id.ends_with("/polyglot")));
            })
        })
        .unwrap();
    wait().await;
    window
        .update(cx, |_, w, cx| {
            snapshot(w, cx, "find-english");
            app.update(cx, |a, cx| {
                let raw =
                    "{\r\n  \"items\": [{\"name\":\"中文\\nvalue\",\"id\":9007199254740993}]\r\n}";
                assert!(a.accept_text(raw.into(), false, w, cx));
                assert_eq!(a.content.text.as_deref(), Some(raw));
                assert_eq!(a.handlers(cx).len(), 1);
                assert!(a.handlers(cx)[0].id.ends_with("/structured-data"));
            });
        })
        .unwrap();
    wait().await;
    window
        .update(cx, |_, w, cx| {
            snapshot(w, cx, "find-json");
            w.dispatch_keystroke(Keystroke::parse("enter").unwrap(), cx);
        })
        .unwrap();
    eprintln!("Local app click + Enter, file search, preview, JSON and English routing OK");
}

fn dense_samples(
    a: &mut Launcher,
    w: &mut Window,
    cx: &mut Context<Launcher>,
) -> Vec<keywake_apps::Application> {
    let old = std::mem::take(&mut a.local.apps);
    a.local.clear();
    let names = [
        "Windows 备份",
        "Windows 工具",
        "Windows 更新",
        "Windows 激活",
        "Windows Sandbox",
        "Windows PowerShell",
        "Windows App Cert Kit",
        "Windows 内存诊断",
        "Windows 安全中心",
        "Windows 安全中心",
        "Windows PowerShell (x86)",
        "Windows PowerShell ISE",
        "Windows Media Player Legacy",
        "Windows Performance Analyzer",
        "Windows Performance Recorder",
        "Windows PowerShell ISE (x86)",
        "Win超级长中文名称测试窗口管理配置",
        "WinSuperLongUnbrokenName",
        "Win32开发工具DeveloperToolkit",
        "Windows 数据管理",
    ];
    for (i, name) in names.into_iter().enumerate() {
        let page = matches!(i, 2 | 3 | 9);
        a.local.apps.push(keywake_apps::Application {
            id: if page {
                format!("page:demo{i}")
            } else {
                format!("{i:032x}")
            },
            name: name.into(),
            source: if page {
                "Windows 设置"
            } else {
                "示例应用"
            }
            .into(),
        });
    }
    a.local.find("win");
    assert_eq!((a.local.total, a.local.matched.len()), (20, 16));
    for i in 1..=12 {
        let name = if i == 2 {
            "Windows Samples"
        } else {
            "window-notes.md"
        };
        let base = r"C:\KeyWake Test\Windows Samples\Project Library\Research and documentation";
        let middle =
            r"Example workspace\Reference documentation\Long folder for testing path layout";
        let path = Path::new(base)
            .join(middle)
            .join("Demo material")
            .join(format!("Group {i:02}"))
            .join(name);
        a.local.files.push(keywake_local::Hit { dir: i == 2, path });
    }
    ui::apply_theme(keywake_protocol::Appearance::Dark, cx);
    w.resize(size(px(960.), px(640.)));
    cx.notify();
    old
}

async fn dense(window: AnyWindowHandle, app: &Entity<Launcher>, cx: &mut AsyncApp) {
    let exec = cx.background_executor().clone();
    let wait = || exec.timer(Duration::from_millis(180));
    wait().await;
    let old = window
        .update(cx, |_, w, cx| {
            app.update(cx, |a, cx| dense_samples(a, w, cx))
        })
        .unwrap();
    wait().await;
    window
        .update(cx, |_, w, cx| {
            snapshot(w, cx, "grid-dark");
            click_at(w, cx, point(px(900.), px(77.)));
        })
        .unwrap();
    wait().await;
    window
        .update(cx, |_, w, cx| {
            assert_eq!(app.read(cx).local.matched.len(), 20);
            snapshot(w, cx, "grid-expanded");
            click_at(w, cx, point(px(900.), px(77.)));
        })
        .unwrap();
    wait().await;
    window
        .update(cx, |_, w, cx| {
            assert_eq!(app.read(cx).local.matched.len(), 16);
            ui::apply_theme(keywake_protocol::Appearance::Light, cx);
            w.resize(size(px(488.), px(588.)));
        })
        .unwrap();
    wait().await;
    window
        .update(cx, |_, w, cx| {
            snapshot(w, cx, "grid-narrow");
            let a = app.read(cx);
            let n = a.local.matched.len();
            let rows = n.div_ceil(home::columns(w.viewport_size().width.into()));
            for _ in 0..rows + 11 {
                w.dispatch_keystroke(Keystroke::parse("down").unwrap(), cx);
            }
        })
        .unwrap();
    wait().await;
    window
        .update(cx, |_, w, cx| {
            let a = app.read(cx);
            assert_eq!(
                a.selected_file(cx).unwrap().path,
                a.local.files.last().unwrap().path
            );
            snapshot(w, cx, "grid-scroll");
            w.dispatch_keystroke(Keystroke::parse("down").unwrap(), cx);
        })
        .unwrap();
    wait().await;
    window
        .update(cx, |_, w, cx| {
            let a = app.read(cx);
            assert_eq!(a.selected, 28);
            snapshot(w, cx, "grid-last");
        })
        .unwrap();
    window
        .update(cx, |_, w, cx| {
            app.update(cx, |a, cx| {
                a.local.clear();
                a.local.apps = old;
                ui::apply_theme(keywake_protocol::Appearance::Light, cx);
                w.resize(size(px(640.), px(390.)));
                cx.notify();
            })
        })
        .unwrap();
    wait().await;
}

async fn inventory(window: AnyWindowHandle, app: &Entity<Launcher>, cx: &mut AsyncApp) {
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    };
    let make = |n, name: &str| keywake_apps::Application {
        id: format!("{n:032x}"),
        name: name.to_owned(),
        source: "Fixture".into(),
    };
    let list = Arc::new(Mutex::new(vec![make(1, "Probe B"), make(2, "Probe C")]));
    let reads = Arc::new(AtomicUsize::new(0));
    let (tx, rx) = async_channel::unbounded();
    let next = list.clone();
    let calls = reads.clone();
    window
        .update(cx, |_, _, cx| {
            app.update(cx, |a, cx| {
                a.listen_inventory(rx, cx);
                a.start_inventory(
                    window,
                    Arc::new(move || {
                        calls.fetch_add(1, Ordering::SeqCst);
                        next.lock().unwrap().clone()
                    }),
                    cx,
                );
            })
        })
        .unwrap();
    let exec = cx.background_executor().clone();
    let tick = || exec.timer(Duration::from_millis(70));
    for _ in 0..30 {
        tick().await;
        if reads.load(Ordering::SeqCst) > 0 {
            break;
        }
    }
    query(window, app, cx, "Probe", 0).await;
    window
        .update(cx, |_, w, cx| {
            w.dispatch_keystroke(Keystroke::parse("right").unwrap(), cx);
        })
        .unwrap();
    list.lock().unwrap().insert(0, make(3, "Probe A"));
    for _ in 0..8 {
        tx.try_send(()).unwrap()
    }
    for _ in 0..36 {
        tick().await;
        if reads.load(Ordering::SeqCst) >= 2 {
            break;
        }
    }
    tick().await;
    window
        .update(cx, |_, w, cx| {
            let a = app.read(cx);
            assert_eq!(a.local.matched.len(), 3);
            assert_eq!(a.local.apps[a.local.matched[a.selected]].name, "Probe C");
            assert_eq!(reads.load(Ordering::SeqCst), 2);
            *list.lock().unwrap() = vec![make(3, "Probe X")];
            w.dispatch_keystroke(Keystroke::parse("f5").unwrap(), cx);
        })
        .unwrap();
    for _ in 0..25 {
        tick().await;
        if reads.load(Ordering::SeqCst) >= 3 {
            break;
        }
    }
    tick().await;
    window
        .update(cx, |_, _, cx| {
            app.update(cx, |a, cx| {
                assert_eq!(a.local.matched.len(), 1);
                assert_eq!(a.local.apps[0].name, "Probe X");
                list.lock().unwrap().clear();
                a.management_action(management::Action::Rescan, cx);
            })
        })
        .unwrap();
    for _ in 0..25 {
        tick().await;
        if reads.load(Ordering::SeqCst) >= 4 {
            break;
        }
    }
    tick().await;
    window
        .update(cx, |_, w, cx| {
            app.update(cx, |a, cx| {
                assert!(a.local.apps.is_empty() && a.local.matched.is_empty());
                a.reset_query(w, cx);
                a.present(w, cx);
            })
        })
        .unwrap();
    eprintln!("Inventory changes coalesced; selection, F5 and settings rescan verified");
}
