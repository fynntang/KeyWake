//! Opt-in GPUI events restricted to the two windows created by this test.
use super::*;
use gpui_kit::{
    App, Focusable, Keystroke, Modifiers, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    PlatformInput, assets, component::input::Position, point,
};
use keywake_ui as ui;
use std::{fs, path::PathBuf, time::Duration};

struct Sheet(Entity<Editor>);

impl Render for Sheet {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        ui::frame().child(self.0.clone())
    }
}

struct Other;

impl Render for Other {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().child("Focus test")
    }
}

fn divider_gesture(w: &mut Window, cx: &mut App, from: f32, to: f32) {
    let x = w.viewport_size().width;
    let mut position = point(x - px(from), px(90.));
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
    if from != to {
        position.x = x - px(to);
        w.dispatch_event(
            PlatformInput::MouseMove(MouseMoveEvent {
                position,
                pressed_button: Some(MouseButton::Left),
                modifiers: Modifiers::default(),
            }),
            cx,
        );
    }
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

#[test]
#[ignore = "requires a Windows desktop"]
fn editor_smoke() {
    gpui_kit::application()
        .with_assets(assets::Assets)
        .run(|cx| {
            ui::init(cx);
            let task = gpui_kit::open_window(ui::options(cx, "Editor test", 364.), cx, |w, cx| {
                ui::configure_surface(w, cx);
                let editor = cx.new(|cx| Editor::new(w, cx));
                cx.new(|_| Sheet(editor))
            });
            cx.spawn(async move |cx| {
                let (window, sheet) = task.await.unwrap();
                let editor = window
                    .update(cx, |_, _, cx| sheet.read(cx).0.clone())
                    .unwrap();
                let exec = cx.background_executor().clone();
                let wait = || exec.timer(Duration::from_millis(180));
                let text = format!(
                    "采购清单\n单价 = 12\n数量 = 3\n单价 * 数量\n+ 8\n÷ 2\n{} + 1\n12+",
                    "9".repeat(60)
                );
                wait().await;
                let input = window
                    .update(cx, |_, w, cx| {
                        let input = editor.read(cx).input.clone();
                        input.update(cx, |state, cx| state.insert(text.clone(), w, cx));
                        input
                    })
                    .unwrap();
                wait().await;
                window
                    .update(cx, |_, w, cx| {
                        let answers = &editor.read(cx).answers;
                        let val = |number: &str| Some(Calculation::Value(number.into()));
                        assert_eq!(
                            answers,
                            &[
                                None,
                                val("12"),
                                val("3"),
                                val("36"),
                                val("44"),
                                val("22"),
                                val(&format!("1{}", "0".repeat(60))),
                                None
                            ]
                        );
                        let _ = w.draw(cx);
                        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                            .join("../../target/window-tests");
                        fs::create_dir_all(&path).unwrap();
                        w.render_to_image()
                            .unwrap()
                            .save(path.join("editor.png"))
                            .unwrap();
                        let start = editor.read(cx).width();
                        divider_gesture(w, cx, start + 6., 246.);
                        assert_eq!(editor.read(cx).width(), 240.);
                    })
                    .unwrap();
                wait().await;
                window
                    .update(cx, |_, w, cx| {
                        divider_gesture(w, cx, 246., 18.);
                        assert_eq!(editor.read(cx).width(), 0.);
                        assert_eq!(panel::Panel::load().visible_width(), 0.);
                    })
                    .unwrap();
                wait().await;
                window
                    .update(cx, |_, w, cx| {
                        divider_gesture(w, cx, 12., 12.);
                        assert_eq!(editor.read(cx).width(), 240.);
                        assert_eq!(panel::Panel::load().visible_width(), 240.);
                        input.update(cx, |state, cx| {
                            state.set_cursor_position(Position::new(1, 6), w, cx)
                        });
                    })
                    .unwrap();
                wait().await;
                let other = cx.update(|cx| {
                    gpui_kit::open_window(ui::options(cx, "Switch test", 180.), cx, |_, cx| {
                        cx.new(|_| Other)
                    })
                });
                let (other, _) = other.await.unwrap();
                other.update(cx, |_, w, _| w.activate_window()).unwrap();
                wait().await;
                other
                    .update(cx, |_, w, _| assert!(w.is_window_active()))
                    .unwrap();
                window.update(cx, |_, w, _| w.activate_window()).unwrap();
                wait().await;
                window
                    .update(cx, |_, w, cx| {
                        assert!(w.is_window_active());
                        assert!(input.read(cx).focus_handle(cx).is_focused(w));
                        assert_eq!(input.read(cx).cursor_position(), Position::new(1, 6));
                        assert!(w.dispatch_keystroke(Keystroke::parse("9").unwrap(), cx));
                    })
                    .unwrap();
                wait().await;
                window
                    .update(cx, |_, _, cx| {
                        assert_eq!(
                            input.read(cx).value().as_ref(),
                            text.replacen("12", "192", 1)
                        );
                        assert_eq!(input.read(cx).cursor_position(), Position::new(1, 7));
                        assert_eq!(
                            editor.read(cx).answers[5],
                            Some(Calculation::Value("292".into()))
                        );
                    })
                    .unwrap();
                other.update(cx, |_, w, _| w.remove_window()).unwrap();
                window.update(cx, |_, w, _| w.remove_window()).unwrap();
            })
            .detach();
        });
}

const SAMPLE: &str = "采购记录\n单价=100\n单价×2 # 元\n\n100×";

/// The parent never modifies this process's SDK environment. Each stage gets a
/// fresh GPUI application, a new process and the same isolated SDK directory.
#[test]
#[ignore = "requires a Windows desktop"]
fn restart_gpui() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    let history = || History::load(data).0;
    for stage in [
        "edit", "continue", "clear", "empty", "rapid", "replace", "delete", "blank", "restore",
        "wipe", "earlier",
    ] {
        if stage == "earlier" {
            let mut writer = History::writer(data);
            let now = scratchpad_history::timestamp();
            assert!(writer.autosave(
                "prior",
                "材料清单\n单价=50",
                vec![None, Some("50".into())],
                now - 172800
            ));
            assert!(writer.autosave("current", "100×2", vec![Some("200".into())], now));
            assert!(writer.save("周末计划", vec![None]));
        }
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "editor::window_tests::draft_process",
                "--nocapture",
            ])
            .env("SCRATCHPAD_TEST_DIR", data)
            .env("SCRATCHPAD_TEST_STAGE", stage)
            .env("KEYWAKE_LANG", "zh")
            .env(
                "KEYWAKE_LOCALES_DIR",
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("locales"),
            )
            .status()
            .unwrap();
        assert!(status.success(), "{stage}");
        let text = scratchpad_history::Draft::open(data).1.unwrap();
        match stage {
            "edit" => {
                assert_eq!(text, SAMPLE);
                assert_eq!(history().entries().len(), 1);
            }
            "continue" => {
                assert_eq!(text, format!("{SAMPLE}2"));
                assert_eq!(history().entries().len(), 1);
                assert_eq!(history().entries()[0].results[4].as_deref(), Some("200"));
            }
            "clear" | "empty" => {
                assert!(text.is_empty());
                assert_eq!(history().entries().len(), 1);
            }
            "rapid" => {
                assert_eq!(text, "笔记\n\n");
                assert_eq!(history().entries().len(), 3);
                assert_eq!(history().entries()[1].text, "1");
            }
            "replace" => {
                assert_eq!(text, "8+");
                assert_eq!(history().entries().len(), 4);
                assert_eq!(history().entries()[1].text, "笔记\n\n");
            }
            "delete" => {
                assert!(text.is_empty());
                assert_eq!(history().entries().len(), 4);
                assert_eq!(history().entries()[0].text, "8+");
            }
            "blank" => {
                assert_eq!(text, "\n\n");
                assert_eq!(history().entries().len(), 5);
            }
            "restore" => {
                assert_eq!(text, "\n\n\n\n8+");
                assert_eq!(history().entries().len(), 5);
            }
            "wipe" => {
                assert_eq!(text, "\n\n\n\n8+");
                assert_eq!(history().entries().len(), 0);
            }
            "earlier" => {
                assert_eq!(text, "\n\n\n\n8+\n\n材料清单\n单价=50");
                assert_eq!(history().entries().len(), 4);
                assert_eq!(
                    history().entries()[0].results.last().unwrap().as_deref(),
                    Some("50")
                );
            }
            _ => unreachable!(),
        }
    }
}

#[test]
#[ignore = "only launched by restart_gpui"]
fn draft_process() {
    let Ok(stage) = std::env::var("SCRATCHPAD_TEST_STAGE") else {
        return;
    };
    gpui_kit::application()
        .with_assets(assets::Assets)
        .run(move |cx| {
            ui::init(cx);
            let mut opts = ui::options(cx, "Draft test", 364.);
            opts.show = false;
            opts.focus = false;
            let task = gpui_kit::open_window(opts, cx, |w, cx| {
                ui::configure_surface(w, cx);
                let editor = cx.new(|cx| Editor::new(w, cx));
                cx.new(|_| Sheet(editor))
            });
            cx.spawn(async move |cx| {
                let (window, root) = task.await.unwrap();
                let editor = window
                    .update(cx, |_, _, cx| root.read(cx).0.clone())
                    .unwrap();
                window
                    .update(cx, |_, w, cx| {
                        let state = editor.read(cx);
                        let text = state.input.read(cx).value();
                        let input = state.input.clone();
                        let value = Some(Calculation::Value("200".into()));
                        match stage.as_str() {
                            "edit" => {
                                assert!(text.is_empty());
                                input.update(cx, |s, cx| s.insert(SAMPLE, w, cx));
                            }
                            "continue" => {
                                assert_eq!(text.as_ref(), SAMPLE);
                                assert_eq!(state.answers[2], value);
                                assert_eq!(state.answers[4], None);
                                input.update(cx, |s, cx| s.insert("2", w, cx));
                            }
                            "clear" => {
                                assert_eq!(text.as_ref(), format!("{SAMPLE}2"));
                                assert_eq!(state.answers[4], value);
                                editor.update(cx, |this, cx| this.new_sheet(w, cx));
                            }
                            "empty" => assert!(text.is_empty()),
                            "rapid" => input.update(cx, |s, cx| s.insert("1", w, cx)),
                            "replace" | "delete" => {
                                input.update(cx, |s, cx| {
                                    let end = s.text().len();
                                    s.set_selected_range(0..end, cx);
                                    s.replace(if stage == "replace" { "8+" } else { "" }, w, cx);
                                });
                            }
                            "blank" => input.update(cx, |s, cx| s.insert("\n\n", w, cx)),
                            "restore" | "wipe" | "earlier" => {
                                editor.update(cx, |this, cx| this.open_history(w, cx))
                            }
                            _ => unreachable!(),
                        }
                    })
                    .unwrap();
                if stage == "edit" {
                    cx.background_executor()
                        .timer(Duration::from_millis(380))
                        .await;
                    let data = draft::directory().unwrap();
                    assert_eq!(scratchpad_history::Draft::open(&data).1.unwrap(), SAMPLE);
                    assert_eq!(History::load(&data).0.entries()[0].text, SAMPLE);
                }
                if stage == "rapid" {
                    window
                        .update(cx, |_, w, cx| {
                            editor.update(cx, |this, cx| this.new_sheet(w, cx))
                        })
                        .unwrap();
                    window
                        .update(cx, |_, w, cx| {
                            let input = editor.read(cx).input.clone();
                            assert!(input.read(cx).value().is_empty());
                            input.update(cx, |s, cx| s.insert("笔记\n\n", w, cx));
                        })
                        .unwrap();
                }
                if matches!(stage.as_str(), "restore" | "wipe") {
                    window
                        .update(cx, |_, w, cx| {
                            let _ = w.draw(cx);
                            editor.update(cx, |this, cx| {
                                let Page::History { records, .. } = &this.page else {
                                    panic!("history not shown")
                                };
                                assert_eq!(records.entries().len(), 5);
                                assert_eq!(records.entries()[1].text, "8+");
                                assert_eq!(records.entries()[1].day().len(), 10);
                                if stage == "restore" {
                                    this.restore(1, w, cx);
                                } else {
                                    this.confirm(true, cx);
                                    this.clear(w, cx);
                                }
                            });
                        })
                        .unwrap();
                }
                if stage == "earlier" {
                    window
                        .update(cx, |_, w, cx| {
                            let _ = w.draw(cx);
                            let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                                .join("../../target/window-tests");
                            fs::create_dir_all(&path).unwrap();
                            w.render_to_image()
                                .unwrap()
                                .save(path.join("history.png"))
                                .unwrap();
                            editor.update(cx, |this, cx| {
                                let Page::History { records, .. } = &this.page else {
                                    panic!("history not shown")
                                };
                                let rows = records.entries();
                                assert_eq!(rows.len(), 3);
                                assert_eq!(rows[0].day(), rows[1].day());
                                assert_ne!(rows[1].day(), rows[2].day());
                                this.restore(2, w, cx);
                            })
                        })
                        .unwrap();
                }
                drop(editor);
                drop(root);
                window.update(cx, |_, w, _| w.remove_window()).unwrap();
            })
            .detach();
        });
}

#[test]
#[ignore = "requires a private Windows desktop"]
fn scratchpad_smoke() {
    assert!(
        std::env::var("KEYWAKE_PRIVATE_DESKTOP")
            .unwrap()
            .starts_with("KeyWake-Tests-")
    );
    gpui_kit::application()
        .with_assets(assets::Assets)
        .run(|cx| {
            ui::init(cx);
            let task = gpui_kit::open_window(ui::options(cx, "Examples", 526.), cx, |w, cx| {
                ui::configure_surface(w, cx);
                let editor = cx.new(|cx| Editor::new(w, cx));
                cx.new(|_| Sheet(editor))
            });
            cx.spawn(async move |cx| {
                let (window, sheet) = task.await.unwrap();
                let exec = cx.background_executor().clone();
                let wait = || exec.timer(Duration::from_millis(250));
                let original = "午餐\n32 + 8\n- 8\n-8";
                let editor = window
                    .update(cx, |_, w, cx| {
                        let editor = sheet.read(cx).0.clone();
                        editor
                            .read(cx)
                            .input
                            .clone()
                            .update(cx, |s, cx| s.insert(original, w, cx));
                        editor
                    })
                    .unwrap();
                wait().await;
                window
                    .update(cx, |_, w, cx| {
                        editor.update(cx, |e, cx| e.open_examples(w, cx));
                    })
                    .unwrap();
                wait().await;
                let capture = |w: &mut Window, cx: &mut App, name: &str| {
                    let path =
                        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/window-tests");
                    fs::create_dir_all(&path).unwrap();
                    let _ = w.draw(cx);
                    w.render_to_image().unwrap().save(path.join(name)).unwrap();
                };
                window
                    .update(cx, |_, w, cx| {
                        capture(w, cx, "scratchpad-examples.png");
                        editor.update(cx, |e, cx| e.append_block(t("variable_sample"), w, cx));
                    })
                    .unwrap();
                wait().await;
                window
                    .update(cx, |_, w, cx| {
                        capture(w, cx, "scratchpad-try.png");
                        let val = |v: &str| Some(Calculation::Value(v.into()));
                        assert_eq!(
                            editor.read(cx).answers,
                            vec![
                                None,
                                val("40"),
                                val("32"),
                                val("-8"),
                                None,
                                val("128"),
                                val("3"),
                                val("384")
                            ]
                        );
                        assert!(w.dispatch_keystroke(Keystroke::parse("ctrl-z").unwrap(), cx));
                    })
                    .unwrap();
                wait().await;
                window
                    .update(cx, |_, w, cx| {
                        assert_eq!(editor.read(cx).input.read(cx).value().as_ref(), original);
                        w.remove_window();
                    })
                    .unwrap();
            })
            .detach();
        });
}
