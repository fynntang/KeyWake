//! Only the dedicated Windows test harness can start this GPUI scenario.
use super::*;
use std::fs;

fn verify_desktop() {
    use windows_sys::Win32::System::{StationsAndDesktops::*, Threading::GetCurrentThreadId};
    let expected = std::env::var("KEYWAKE_PRIVATE_DESKTOP").expect("private test desktop required");
    assert!(expected.to_ascii_lowercase().starts_with("keywake") && expected.len() > 24);
    let mut name = [0u16; 128];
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

#[core::prelude::v1::test]
#[ignore = "requires a private Windows test desktop"]
fn markdown_smoke() {
    verify_desktop();
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().to_owned();
    let finished = data.join("finished");
    gpui_kit::application()
        .with_assets(assets::Assets)
        .run(move |cx| {
            ui::init(cx);
            ui::configure_language(keywake_sdk::Language::Zh);
            let path = data.clone();
            let mut options = ui::options(cx, "Markdown test", 590.);
            options.window_bounds = Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(940.), px(590.)),
                cx,
            )));
            let task = gpui_kit::open_window(options, cx, move |w, cx| {
                ui::configure_surface(w, cx);
                cx.new(|cx| Notes::start(Some(path), w, cx))
            });
            cx.spawn(async move |cx| {
                let (window, view) = task.await.unwrap();
                let executor = cx.background_executor().clone();
                let wait = || executor.timer(Duration::from_millis(180));
                wait().await;
                let text = "# 今日记录\n\n- [ ] 核对清单\n\n一段文字";
                window
                    .update(cx, |_, w, cx| {
                        snapshot("markdown-reader", w, cx);
                        assert!(view.read(cx).document.is_some());
                        view.update(cx, |this, cx| {
                            let root = this.book.create(None, "演示", None).unwrap();
                            let nested = this.book.create(Some(root), "工作", None).unwrap();
                            this.new_note(Some(nested), "复盘", String::new(), w, cx);
                            this.fields
                                .body
                                .update(cx, |input, cx| input.replace(text, w, cx));
                        });
                    })
                    .unwrap();
                wait().await;
                window
                    .update(cx, |_, w, cx| {
                        view.update(cx, |this, cx| {
                            use keywake_sdk::SearchEvent;
                            let body = this.fields.body.clone();
                            this.sidebar = false;
                            this.header_search(SearchEvent::Set("核对".into()), w, cx);
                            assert!(this.sidebar);
                            let query = this.search.read(cx).value();
                            assert_eq!(this.book.rows(&query).len(), 1);
                            this.header_search(SearchEvent::Submit, w, cx);
                            this.header_search(SearchEvent::Detached, w, cx);
                            assert_eq!(this.search.read(cx).value().as_ref(), "核对");
                            assert_eq!(this.fields.body.entity_id(), body.entity_id());
                            assert_eq!(body.read(cx).value().as_ref(), text);
                            let start = text.find("一段文字").unwrap();
                            this.fields
                                .body
                                .update(cx, |s, cx| s.set_selected_range(start..text.len(), cx));
                            this.insert("bold", w, cx);
                        });
                    })
                    .unwrap();
                wait().await;
                window
                    .update(cx, |_, w, cx| {
                        snapshot("markdown-source", w, cx);
                        view.update(cx, |this, cx| {
                            assert!(this.fields.body.read(cx).value().ends_with("**一段文字**"));
                            this.act(Action::Preview, w, cx);
                            this.check(text.find("[ ]").unwrap() + 1, false, w, cx);
                        });
                    })
                    .unwrap();
                executor.timer(Duration::from_millis(650)).await;
                window
                    .update(cx, |_, w, cx| {
                        view.update(cx, |this, cx| {
                            let id = this.book.active.unwrap();
                            assert!(!this.dirty && this.error.is_none());
                            assert!(
                                this.book
                                    .current()
                                    .unwrap()
                                    .body
                                    .as_ref()
                                    .unwrap()
                                    .contains("[x]")
                            );
                            this.act(Action::Delete(id), w, cx);
                            assert!(this.dialog.is_some());
                            this.cancel(w, cx);
                            assert!(this.book.entry(id).is_some());
                        });
                        ui::configure_language(keywake_sdk::Language::En);
                        view.update(cx, |this, cx| this.changed(w, cx));
                    })
                    .unwrap();
                wait().await;
                window
                    .update(cx, |_, w, cx| {
                        snapshot("markdown-en", w, cx);
                        w.remove_window();
                    })
                    .unwrap();
                fs::write(data.join("finished"), b"ok").unwrap();
            })
            .detach();
        });
    assert!(finished.is_file());
    let (_, book) = Store::open(dir.path(), Book::welcome("", "")).unwrap();
    assert_eq!(book.current().unwrap().title, "复盘");
    assert!(
        book.current()
            .unwrap()
            .body
            .as_ref()
            .unwrap()
            .contains("[x]")
    );
}
