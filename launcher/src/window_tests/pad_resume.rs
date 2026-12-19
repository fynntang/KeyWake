//! Exercise real launcher close/reopen with the test run's private scratchpad.
use super::*;
use serde_json::{Value, json};
use std::{
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::Path,
    time::Instant,
};
use windows_sys::Win32::{
    Foundation::{HWND, STILL_ACTIVE},
    System::Threading::{GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
    UI::WindowsAndMessaging::*,
};

fn type_in_pad(owner: isize, hwnd: HWND, text: &str) -> OwnedHandle {
    let pid = composite::pid(hwnd).unwrap();
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    assert!(!handle.is_null());
    let process = unsafe { OwnedHandle::from_raw_handle(handle) };
    composite::test_scratchpad(pid).expect("expected this launcher's isolated scratchpad copy");
    let post = |msg, key, flags| unsafe {
        assert_eq!(composite::pid(hwnd), Some(pid));
        assert_eq!(GetWindow(hwnd, GW_OWNER), owner as HWND);
        assert_ne!(IsWindowVisible(hwnd), 0);
        assert_ne!(PostMessageW(hwnd, msg, key, flags), 0);
    };
    // Use a single HWND queue to preserve order. GPUI handles Enter as
    // a keystroke and filters control characters out of WM_CHAR.
    for ch in text.encode_utf16() {
        if ch == 10 {
            post(WM_KEYDOWN, 13, 0x001c0001);
            post(WM_KEYUP, 13, 0xc01c0001u32 as i32 as isize);
        } else {
            post(WM_CHAR, ch as usize, 1);
        }
    }
    process
}

pub(super) async fn run(
    window: AnyWindowHandle,
    app: &Entity<Launcher>,
    root: &Path,
    cx: &mut AsyncApp,
) {
    let executor = cx.background_executor().clone();
    let wait = |ms| executor.timer(Duration::from_millis(ms));
    let data = root.join("data/scratchpad");
    let expected = root.join("plugins/fynntang/keywake/scratchpad/scratchpad.exe");
    let read = |name: &str| -> Value {
        serde_json::from_slice(&fs::read(data.join(name)).unwrap()).unwrap()
    };
    assert!(!data.join("draft.json").exists() && !data.join("history.json").exists());
    window
        .update(cx, |_, _, cx| {
            app.update(cx, |a, _| {
                assert!(a.preferences.set(
                    keywake_catalog::BUNDLED,
                    keywake_catalog::Policy {
                        quit_on_background: true,
                        ..Default::default()
                    }
                ));
            })
        })
        .unwrap();
    let mut revision = 0;
    let mut page = None;
    for (input, text, results) in [
        ("22*11\n7+", "22*11\n7+", json!(["242", null])),
        ("2", "22*11\n7+2", json!(["242", "9"])),
    ] {
        let owner = window
            .update(cx, |_, w, cx| {
                let launcher = app.read(cx);
                assert_eq!(launcher.data_root, root.join("data"));
                assert!(launcher.active.is_none() && launcher.search.read(cx).value().is_empty());
                launcher
                    .search
                    .clone()
                    .update(cx, |s, cx| s.insert("计算", w, cx));
                ui::native_id(w)
            })
            .unwrap();
        wait(60).await;
        window
            .update(cx, |_, w, cx| {
                let launcher = app.read(cx);
                assert_eq!(launcher.results(cx)[launcher.selected].path, expected);
                w.dispatch_keystroke(Keystroke::parse("enter").unwrap(), cx);
            })
            .unwrap();
        let start = Instant::now();
        let hwnd = loop {
            wait(50).await;
            let ready = window
                .update(cx, |_, _, cx| {
                    app.read(cx)
                        .active
                        .as_ref()
                        .is_some_and(|a| a.ready && a.plugin.path == expected)
                })
                .unwrap();
            if ready && let Some(hwnd) = keywake_platform::test_owned_popup(owner) {
                break hwnd;
            }
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "scratchpad did not open"
            );
        };
        wait(180).await; // Allow GPUI to install the first text input handler.
        let child = type_in_pad(owner, hwnd as HWND, input);
        wait(75).await; // Dispatch queued input inside the editor's 200 ms debounce.
        window.update(cx, |_, w, cx| click(w, cx, 28.)).unwrap();
        let start = Instant::now();
        loop {
            wait(50).await;
            let mut status = 0;
            assert_ne!(
                unsafe { GetExitCodeProcess(child.as_raw_handle(), &mut status) },
                0
            );
            if status != STILL_ACTIVE as u32 {
                assert_eq!(status, 0, "scratchpad did not exit cleanly");
                break;
            }
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "scratchpad did not exit"
            );
        }
        window
            .update(cx, |_, w, cx| {
                let launcher = app.read(cx);
                assert!(w.is_visible() && launcher.active.is_none());
                assert!(launcher.search.read(cx).value().is_empty());
            })
            .unwrap();
        let draft = read("draft.json");
        let history = read("history.json");
        assert_eq!(draft["text"], text);
        assert!(draft["revision"].as_u64().unwrap() > revision);
        revision = draft["revision"].as_u64().unwrap();
        let id = draft["page"].as_str().unwrap();
        assert!(!id.is_empty());
        assert_eq!(page.get_or_insert_with(|| id.to_owned()).as_str(), id);
        assert_eq!(history.as_array().unwrap().len(), 1);
        assert_eq!(history[0]["page"], id);
        assert_eq!(history[0]["text"], text);
        assert_eq!(history[0]["results"], results);
        eprintln!("scratchpad closed cleanly, revision {revision}, one page: {text:?}");
    }
    window
        .update(cx, |_, w, cx| {
            app.update(cx, |a, _| {
                assert!(a.preferences.set(
                    keywake_catalog::BUNDLED,
                    keywake_catalog::Policy {
                        preview: true,
                        ..Default::default()
                    }
                ))
            });
            app.read(cx)
                .search
                .clone()
                .update(cx, |s, cx| s.insert("11+22", w, cx));
        })
        .unwrap();
    for _ in 0..60 {
        wait(50).await;
        if window
            .update(cx, |_, _, cx| app.read(cx).preview.is_some())
            .unwrap()
        {
            break;
        }
    }
    window
        .update(cx, |_, w, cx| {
            assert_eq!(app.read(cx).preview.as_ref().unwrap().1, "33");
            w.dispatch_keystroke(Keystroke::parse("enter").unwrap(), cx);
        })
        .unwrap();
    for _ in 0..80 {
        wait(60).await;
        if read("draft.json")["text"] == "22*11\n7+2\n11+22" {
            break;
        }
    }
    assert_eq!(read("draft.json")["text"], "22*11\n7+2\n11+22");
    window
        .update(cx, |_, _, cx| {
            app.update(cx, |a, cx| {
                a.end_plugin(keywake_catalog::BUNDLED, cx);
                assert!(
                    a.preferences
                        .set(keywake_catalog::BUNDLED, Default::default())
                );
            })
        })
        .unwrap();
    wait(400).await;
    eprintln!("Preview opened the original expression and preserved existing draft");
}
