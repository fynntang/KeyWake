use super::*;
use crate::access::Key;
use keywake_protocol::PermissionState as State;

const IDS: [&str; 2] = ["dev-alice/demo/permission", "dev-bob/demo/permission"];
fn prepare_probes(root: &Path) {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let example = repo.join("examples/hello");
    for id in IDS {
        let leaf = root
            .join("dev-plugins")
            .join(id.strip_prefix("dev-").unwrap());
        fs::create_dir_all(leaf.join("locales")).unwrap();
        fs::create_dir(leaf.join("assets")).unwrap();
        let mut spec: serde_json::Value =
            serde_json::from_slice(&fs::read(example.join("permission.json")).unwrap()).unwrap();
        let owner = id.split('/').next().unwrap();
        spec["author"] = json!(owner);
        spec["capabilities"] = json!(["session", "background"]);
        spec["window"] = json!({"mode":"standalone"});
        spec["icon"] = json!("assets/icon.png");
        spec["permissions"].as_array_mut().unwrap().push(json!({
            "id":"demo.label","scope":"local","trigger":"start",
            "purpose":{"zh":"为本次计数显示本地分组标签。","en":"Display a local group label for this counter."}
        }));
        fs::write(leaf.join("assets/icon.png"), test_icon(owner)).unwrap();
        fs::write(leaf.join("plugin.json"), serde_json::to_vec(&spec).unwrap()).unwrap();
        for locale in ["en.json", "zh.json"] {
            fs::copy(
                example.join("permission-locales").join(locale),
                leaf.join("locales").join(locale),
            )
            .unwrap();
        }
        fs::copy(
            repo.join("target/release/examples/permission_probe.exe"),
            leaf.join("permission.exe"),
        )
        .unwrap();
    }
}
pub(crate) async fn run(
    window: AnyWindowHandle,
    app: &Entity<Launcher>,
    root: &Path,
    cx: &mut AsyncApp,
) {
    prepare_probes(root);
    let clock = cx.background_executor().clone();
    let wait = || clock.timer(Duration::from_millis(160));
    let launch = |cx: &mut AsyncApp| {
        window
            .update(cx, |_, w, cx| {
                app.update(cx, |a, cx| {
                    if !a.dev_enabled {
                        assert!(!a.plugins.iter().any(|p| IDS.contains(&p.id.as_str())));
                        assert!(a.set_dev_enabled(true, w, cx));
                    }
                    a.rescan(w, cx);
                    for id in IDS {
                        let p = a.plugins.iter().find(|p| p.id == id).unwrap().clone();
                        let child = a
                            .start_mode(p, w, cx, keywake_runtime::WindowLaunch::Foreground(0))
                            .unwrap();
                        a.detached.push(child);
                    }
                })
            })
            .unwrap()
    };
    let end = |cx: &mut AsyncApp| {
        window
            .update(cx, |_, _, cx| {
                app.update(cx, |a, cx| {
                    for id in IDS {
                        a.end_plugin(id, cx)
                    }
                })
            })
            .unwrap()
    };
    let path = |id: &str| root.join("data/dev-plugins").join(id).join("probe.txt");
    launch(cx);
    for _ in 0..40 {
        wait().await;
        if window
            .update(cx, |_, _, cx| app.read(cx).access.pending.len() == 4)
            .unwrap()
        {
            break;
        }
    }
    window
        .update(cx, |_, _, cx| {
            app.update(cx, |a, cx| {
                assert_eq!(
                    a.access.pending.len(),
                    4,
                    "duplicate requests must coalesce"
                );
                a.review_pending(cx);
            })
        })
        .unwrap();
    wait().await;
    wait().await;
    let sheet = window
        .update(cx, |_, _, cx| app.read(cx).access.sheet.unwrap())
        .unwrap();
    sheet
        .update(cx, |_, w, _| w.resize(size(px(580.), px(780.))))
        .unwrap();
    wait().await;
    sheet
        .update(cx, |_, w, cx| snapshot(w, cx, "access-list"))
        .unwrap();
    let mut decisions = std::collections::HashMap::new();
    for _ in 0..4 {
        let k = window
            .update(cx, |_, _, cx| {
                app.read(cx).access.pending.last().unwrap().1.clone()
            })
            .unwrap();
        let allow = (k.0 == IDS[0]) == (k.1 == "demo.annotate");
        sheet
            .update(cx, |_, w, cx| {
                press(if allow { "允许" } else { "拒绝" }, w, cx)
            })
            .unwrap();
        wait().await;
        let state = if allow { State::Allowed } else { State::Denied };
        window
            .update(cx, |_, _, cx| {
                assert_eq!(app.read(cx).access.states[&k], state)
            })
            .unwrap();
        decisions.insert(k, state);
    }
    sheet
        .update(cx, |_, w, cx| {
            snapshot(w, cx, "access-decided");
            press("完成", w, cx);
        })
        .unwrap();
    wait().await;
    for (key, state) in &decisions {
        let log = fs::read_to_string(path(&key.0)).unwrap();
        assert!(
            log.contains(&format!("{}={state:?}", key.1)),
            "probe failed: {log}"
        );
        assert!(log.contains("demo.invalid=Unavailable"));
    }
    let key = Key(IDS[0].into(), "demo.annotate".into(), "local".into());
    window
        .update(cx, |_, _, cx| {
            app.update(cx, |a, cx| {
                a.show_page(Destination::Installed, Some((IDS[0].into(), false)), cx);
            })
        })
        .unwrap();
    wait().await;
    wait().await;
    let manager = window
        .update(cx, |_, _, cx| app.read(cx).manager.unwrap())
        .unwrap();
    manager
        .update(cx, |_, w, _| w.resize(size(px(860.), px(926.))))
        .unwrap();
    wait().await;
    manager
        .update(cx, |_, w, cx| {
            snapshot(w, cx, "access-settings");
            press("撤销", w, cx);
        })
        .unwrap();
    wait().await;
    manager
        .update(cx, |_, w, cx| {
            assert_eq!(app.read(cx).access.states[&key], State::Denied);
            snapshot(w, cx, "access-revoked");
            w.remove_window();
        })
        .unwrap();
    let log = fs::read_to_string(path(IDS[0])).unwrap();
    assert!(
        log.rfind("demo.annotate=Denied").unwrap() > log.rfind("demo.annotate=Allowed").unwrap()
    );
    end(cx);
    for _ in 0..35 {
        wait().await;
        if window
            .update(cx, |_, _, cx| app.read(cx).detached.is_empty())
            .unwrap()
        {
            break;
        }
    }
    for id in IDS {
        fs::write(path(id), "").unwrap();
    }
    launch(cx);
    for _ in 0..40 {
        wait().await;
        if IDS.iter().all(|id| {
            fs::read_to_string(path(id))
                .unwrap()
                .contains("demo.invalid=Unavailable")
        }) {
            break;
        }
    }
    wait().await;
    window
        .update(cx, |_, _, cx| {
            let a = app.read(cx);
            assert!(a.access.pending.is_empty());
            for id in IDS {
                let log = fs::read_to_string(path(id)).unwrap();
                assert!(log.contains("demo.annotate=Denied"));
                assert!(log.contains(if id == IDS[0] {
                    "demo.label=Denied"
                } else {
                    "demo.label=Allowed"
                }));
            }
        })
        .unwrap();
    end(cx);
    wait().await;
    eprintln!(
        "Permissions OK: two publishers, independent start/use, coalesced duplicates, undeclared blocked, settings revoke delivered, restart without prompt"
    );
}
