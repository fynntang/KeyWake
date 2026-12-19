//! Only the dedicated Windows test harness can start this GPUI scenario.
use super::*;
use std::{fs, path::PathBuf};
use windows_sys::Win32::UI::WindowsAndMessaging::{IsWindowVisible, SW_HIDE, SW_SHOW, ShowWindow};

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
fn structured_data_smoke() {
    verify_desktop();
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().to_owned();
    let finished = data.join("finished");
    gpui_kit::application()
        .with_assets(assets::Assets)
        .run(move |cx| {
            ui::init(cx);
            ui::configure_language(keywake_sdk::Language::Zh);

            let mut options = ui::options(cx, "JSON test", 480.);
            options.window_bounds = Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(960.), px(570.)),
                cx,
            )));
            let task = gpui_kit::open_window(options, cx, move |w, cx| {
                ui::configure_surface(w, cx);
                cx.new(|cx| Editor::new(w,cx))
            });
            cx.spawn(async move |cx| {
                let (window, view) = task.await.unwrap();
                let exec = cx.background_executor().clone();
                let wait = || exec.timer(Duration::from_millis(460));
                wait().await;
                window
                    .update(cx, |_, w, cx| {
                        view.update(cx, |this, cx| {
                            let raw="{\r\n  \"中文\": \"a\\nb\",\n  \"n\": 123456789012345678901234567890\r\n}";
                            this.receive(raw.into(),w,cx);
                            assert_eq!(this.panes[0].text.read(cx).value().as_ref(),raw);
                            assert!(!this.show_result);
                            let before=this.panes[0].text.read(cx).value();
                            this.receive(raw.into(),w,cx);
                            assert_eq!(this.incoming.as_ref().map(|p|p.0.as_str()),Some(raw));
                            assert_eq!(before,this.panes[0].text.read(cx).value());
                            this.incoming=None;
                        });
                    }).unwrap();
                wait().await;
                window.update(cx,|_,w,cx|{
                        snapshot("structured-source", w, cx);
                        view.update(cx,|this,cx| {
                            assert!(!this.show_result);
                            assert!(this.view.valid);
                            this.edit("compact",w,cx);
                            this.edit("pretty",w,cx);
                            assert!(!this.show_result);
                            this.sample(w,cx);
                        });
                }).unwrap();
                wait().await;
                window.update(cx,|_,w,cx| {
                        snapshot("structured-filter", w, cx);
                        view.update(cx, |this, cx| {
                            assert_eq!(this.view.output, "[\n  \"Lin\",\n  \"Alex\"\n]");
                            assert!(this.view.first.is_some());
                            assert!(this.show_result);
                            this.run("to_ts",w,cx);
                        });
                }).unwrap();
                wait().await;
                let original=window.update(cx,|_,w,cx| {
                    snapshot("structured-convert", w, cx);
                    view.update(cx,|this,cx| {
                        assert!(this.show_result);
                        assert!(this.view.output.contains("export type Root"));
                        this.collapse(w,cx);
                        (this.panes[0].text.read(cx).value(),this.view.output.clone())
                    })
                }).unwrap();
                wait().await;
                window.update(cx,|_,w,cx| {
                    snapshot("structured-collapsed", w, cx);
                    let hwnd=ui::native_id(w) as windows_sys::Win32::Foundation::HWND;
                    assert!(!hwnd.is_null());
                    unsafe{
                        ShowWindow(hwnd,SW_HIDE);
                        assert_eq!(IsWindowVisible(hwnd),0);
                    }
                }).unwrap();
                wait().await;
                window.update(cx,|_,w,cx| {
                    unsafe{ShowWindow(ui::native_id(w) as _,SW_SHOW);}
                    view.update(cx,|this,cx| {
                        this.focus(w,cx);
                        assert!(!this.show_result);
                        assert_eq!(this.panes[0].text.read(cx).value(),original.0);
                        assert_eq!(this.view.output,original.1);
                    });
                }).unwrap();
                wait().await;
                window.update(cx,|_,w,cx| {
                    snapshot("structured-reopened", w, cx);
                    view.update(cx,|this,cx| this.run(this.operation,w,cx));
                }).unwrap();
                wait().await;
                window.update(cx,|_,w,cx| {
                        view.update(cx, |this,cx| {
                            assert!(this.show_result);
                            assert_eq!(this.view.output,original.1);
                            assert_eq!(this.panes[0].text.read(cx).value(),original.0);
                            this.replace(0, "{\n  \"bad\": ]".to_owned(), w, cx);
                        });
                    })
                    .unwrap();
                wait().await;
                window
                    .update(cx, |_, w, cx| {
                        ui::configure_language(keywake_sdk::Language::En);
                        view.update(cx, |this, cx| {
                            this.changed(w, cx);
                            assert_eq!(this.view.error.unwrap().line, 2);
                            assert!(this.panes[1].text.read(cx).value().is_empty());
                            assert!(this.show_result);
                        });
                    })
                    .unwrap();
                wait().await;
                window
                    .update(cx, |_, w, cx| {
                        snapshot("structured-error-en", w, cx);
                        w.remove_window();
                    })
                    .unwrap();
                fs::write(data.join("finished"), b"ok").unwrap();
            })
            .detach();
        });
    assert!(finished.is_file());
}
