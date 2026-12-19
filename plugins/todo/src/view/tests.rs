//! Explicit opt-in only. Exercise GPUI on the test harness's own desktop.
use super::*;
use std::{fs, time::Duration};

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
                &mut len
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

fn secondary_window(cx: &App, main: AnyWindowHandle) -> AnyWindowHandle {
    let mut others = cx
        .windows()
        .into_iter()
        .filter(|h| h.window_id() != main.window_id());
    let result = others.next().expect("secondary window missing");
    assert!(others.next().is_none(), "unexpected extra window");
    result
}

fn assert_title(w: &Window, expected: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowTextW;
    let mut title = [0u16; 128];
    // Only inspect the HWND owned by this test's GPUI window.
    let len = unsafe {
        GetWindowTextW(
            ui::native_id(w) as _,
            title.as_mut_ptr(),
            title.len() as i32,
        )
    };
    assert!(len > 0);
    assert_eq!(
        String::from_utf16(&title[..len as usize]).unwrap(),
        expected
    );
}

#[core::prelude::v1::test]
#[ignore = "requires a private Windows test desktop"]
fn todo_smoke() {
    private_desktop();
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().to_owned();
    let finished = dir.path().join("finished");
    gpui_kit::application()
        .with_assets(assets::Assets)
        .run(move |cx| {
            ui::init(cx);
            ui::configure_language(keywake_sdk::Language::Zh);
            let path = data.clone();
            let task =
                gpui_kit::open_window(ui::options(cx, "TodoList test", 420.), cx, move |w, cx| {
                    ui::configure_surface(w, cx);
                    cx.new(|cx| Todo::start(Some(path), w, cx))
                });
            cx.spawn(async move |cx| {
                let (window, todo) = task.await.unwrap();
                let executor = cx.background_executor().clone();
                let wait = || executor.timer(Duration::from_millis(150));
                wait().await;
                window
                    .update(cx, |_, w, cx| {
                        todo.update(cx, |this, cx| {
                            use keywake_sdk::SearchEvent;
                            this.search(SearchEvent::Set("整理周会纪要".into()), w, cx);
                            this.search(SearchEvent::Submit, w, cx);
                            assert!(this.query.read(cx).value().is_empty());
                        });
                    })
                    .unwrap();
                wait().await;
                assert_eq!(List::load(&data).unwrap().items()[0].title, "整理周会纪要");
                window
                    .update(cx, |_, w, cx| {
                        todo.update(cx, |this, cx| {
                            this.edit_group(None, w, cx);
                            this.dialog
                                .as_ref()
                                .unwrap()
                                .title
                                .update(cx, |s, cx| s.set_value("读书会", w, cx));
                            this.submit(w, cx);
                            this.create(this.bucket, w, cx);
                            let d = this.dialog.as_mut().unwrap();
                            d.split = Split::Paragraphs;
                            d.body.update(cx, |s, cx| {
                                s.set_value(
                                    "选定本月书目\n征集两本候选书\n\n预约活动室\n\n邀请分享嘉宾",
                                    w,
                                    cx,
                                )
                            });
                        });
                    })
                    .unwrap();
                wait().await;
                window
                    .update(cx, |_, w, cx| {
                        snapshot("todo-add", w, cx);
                        assert_eq!(List::load(&data).unwrap().items().len(), 1);
                        w.dispatch_keystroke(Keystroke::parse("ctrl-enter").unwrap(), cx);
                    })
                    .unwrap();
                wait().await;
                assert_eq!(List::load(&data).unwrap().items().len(), 4);
                window
                    .update(cx, |_, w, cx| {
                        todo.update(cx, |this, cx| {
                            let item = List::load(&data).unwrap().items()[1].clone();
                            this.edit(item, w, cx);
                            let d = this.dialog.as_ref().unwrap();
                            d.title
                                .update(cx, |s, cx| s.set_value("确认场地预约", w, cx));
                            d.body
                                .update(cx, |s, cx| s.set_value("周六下午，二楼阅览室", w, cx));
                            this.submit(w, cx);
                            let task = List::load(&data).unwrap().items()[2].clone();
                            assert!(this.change(cx, |list| list.toggle(&task)));
                            this.create(Bucket::Pending, w, cx);
                            this.dialog
                                .as_ref()
                                .unwrap()
                                .body
                                .update(cx, |s, cx| s.set_value("取消录入", w, cx));
                            this.cancel(w, cx);
                        });
                    })
                    .unwrap();
                wait().await;
                window
                    .update(cx, |_, w, cx| {
                        snapshot("todo", w, cx);
                        // This test owns only the plugin's client area. The
                        // host renders the 56 px search bar above it.
                        todo.update(cx, |this, cx| {
                            this.simulate_header = true;
                            this.focus_body(w, cx);
                            cx.notify();
                        });
                        w.resize(size(px(840.), px(560. - keywake_platform::BAR_HEIGHT)));
                    })
                    .unwrap();
                wait().await;
                window
                    .update(cx, |_, w, cx| {
                        assert!(todo.read(cx).header_search());
                        assert!(!todo.read(cx).board);
                        snapshot("todo-attached", w, cx);
                        w.dispatch_keystroke(Keystroke::parse("ctrl-b").unwrap(), cx);
                    })
                    .unwrap();
                wait().await;
                window
                    .update(cx, |_, w, cx| {
                        assert!(todo.read(cx).board);
                        snapshot("todo-attached-board", w, cx);
                        w.dispatch_keystroke(Keystroke::parse("ctrl-b").unwrap(), cx);
                        w.resize(size(px(480.), px(360.)));
                    })
                    .unwrap();
                wait().await;
                window
                    .update(cx, |_, w, cx| {
                        assert!(!todo.read(cx).board);
                        snapshot("todo-attached-narrow", w, cx);
                        todo.update(cx, |this, cx| {
                            this.simulate_header = false;
                            this.search(keywake_sdk::SearchEvent::Detached, w, cx);
                            this.focus_body(w, cx);
                        });
                        w.resize(size(px(980.), px(680. - keywake_platform::BAR_HEIGHT)));
                        w.dispatch_keystroke(Keystroke::parse("ctrl-b").unwrap(), cx);
                    })
                    .unwrap();
                wait().await;
                window
                    .update(cx, |_, w, cx| {
                        assert!(todo.read(cx).board);
                        assert!(!todo.read(cx).header_search());
                        snapshot("todo-board", w, cx);
                        todo.update(cx, |this, cx| this.stick(this.bucket, cx));
                    })
                    .unwrap();
                wait().await;
                let sticky = cx.update(|cx| secondary_window(cx, window));
                sticky
                    .update(cx, |root, w, cx| {
                        let root = root.downcast::<gpui_kit::base::Root>().ok().unwrap();
                        let note = root
                            .read(cx)
                            .view()
                            .clone()
                            .downcast::<Todo>()
                            .ok()
                            .unwrap();
                        assert_eq!(
                            note.read(cx).shared.entity_id(),
                            todo.read(cx).shared.entity_id()
                        );
                        note.read(cx)
                            .query
                            .clone()
                            .update(cx, |s, cx| s.insert("准备书签", w, cx));
                        w.dispatch_keystroke(Keystroke::parse("enter").unwrap(), cx);
                    })
                    .unwrap();
                wait().await;
                sticky
                    .update(cx, |_, w, cx| {
                        snapshot("todo-sticky", w, cx);
                        w.remove_window();
                    })
                    .unwrap();
                wait().await;
                let items = cx.update(|cx| {
                    let items = todo
                        .read(cx)
                        .shared
                        .read(cx)
                        .list
                        .as_ref()
                        .unwrap()
                        .items()
                        .to_vec();
                    assert_eq!(items.len(), 5);
                    assert_eq!(items[0].title, "准备书签");
                    assert!(!items[0].done);
                    crate::timer::open(items[0].clone(), cx);
                    items
                });
                wait().await;
                let timer = cx.update(|cx| {
                    let timer = secondary_window(cx, window);
                    // Reopening the same task must reuse its original countdown.
                    crate::timer::open(items[0].clone(), cx);
                    timer
                });
                wait().await;
                cx.update(|cx| {
                    assert_eq!(secondary_window(cx, window).window_id(), timer.window_id())
                });
                timer
                    .update(cx, |_, w, cx| {
                        assert_title(w, t("timer_title"));
                        snapshot("todo-timer", w, cx);
                        w.remove_window();
                    })
                    .unwrap();
                wait().await;
                let report = todo_core::report::Report::new(items.clone());
                assert_eq!(report.undated, 0);
                assert_eq!(report.rows().filter(|r| r.done).count(), 1);
                assert_eq!(report.rows().filter(|r| !r.done).count(), 4);
                let text = report.summary(t("report_day"), t("report_done"), t("report_pending"));
                assert!(text.contains("准备书签"));
                assert!(text.contains(&items.iter().find(|i| i.done).unwrap().title));
                assert!(!text.contains("周六下午，二楼阅览室"));
                cx.update(|cx| crate::report::open(items, cx));
                wait().await;
                let summary = cx.update(|cx| secondary_window(cx, window));
                summary
                    .update(cx, |_, w, cx| {
                        assert_title(w, t("report_title"));
                        snapshot("todo-report", w, cx);
                        // Never invoke the copy button or any clipboard shortcut.
                        w.remove_window();
                    })
                    .unwrap();
                wait().await;
                window
                    .update(cx, |_, w, cx| {
                        let list = todo.read(cx).shared.read(cx).list.as_ref().unwrap();
                        assert_eq!(list.items()[0].title, "准备书签");
                        assert_eq!(list.items()[2].note, "周六下午，二楼阅览室");
                        let task = list.items()[0].clone();
                        todo.update(cx, |this, cx| {
                            use keywake_sdk::SearchEvent;
                            this.search(SearchEvent::Set("书签".into()), w, cx);
                            this.search(SearchEvent::Detached, w, cx);
                            assert_eq!(this.query.read(cx).value().to_string(), "书签");
                            assert!(task.matches(&this.query.read(cx).value()));
                            this.edit(task, w, cx);
                            this.search(SearchEvent::Submit, w, cx);
                            assert!(this.dialog.is_some());
                            this.delete(w, cx);
                            assert_eq!(List::load(&data).unwrap().items().len(), 5);
                            this.delete(w, cx);
                            assert!(this.query.read(cx).value().is_empty());
                        });
                        w.remove_window();
                    })
                    .unwrap();
                fs::write(data.join("finished"), "ok").unwrap();
            })
            .detach();
        });
    assert!(finished.is_file());
    let saved = List::load(dir.path()).unwrap();
    assert_eq!(saved.items().len(), 4);
    assert_eq!(saved.groups()[0].name, "读书会");
    assert!(saved.items()[2].done);
}
