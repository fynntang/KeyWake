//! Opt-in native GPUI regression. Only the test's own windows receive events.
use super::*;
use gpui_kit::component::input::{Position, Textarea, TextareaState};
use std::time::{Duration, Instant};

struct Draft(Entity<TextareaState>);

impl Draft {
    fn focus(&self, w: &mut Window, cx: &mut Context<Self>) {
        self.0.update(cx, |state, cx| state.focus(w, cx));
    }
}

impl Render for Draft {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Textarea::new(&self.0).h(relative(1.))
    }
}

struct Host;
impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let mut bar = ui::bar().child(ui::drag().flex_1());
        for control in [
            Control::Detach,
            Control::Settings,
            Control::Minimize,
            Control::Zoom,
            Control::Close,
        ] {
            bar = bar.child(ui::control(control, false, |_, _, _| {}));
        }
        ui::frame().child(bar)
    }
}

async fn show_hint(window: AnyWindowHandle, cx: &mut AsyncApp, offset: f32, name: &str) {
    let (id, position, scale) = window
        .update(cx, |_, w, _| {
            let position = point(w.viewport_size().width - px(offset), px(28.));
            (ui::native_id(w), position, w.scale_factor())
        })
        .unwrap();
    // WM_MOUSEMOVE enters GPUI's native hover handler. Release the window borrow first.
    let x = (f32::from(position.x) * scale).round() as i32;
    let y = (f32::from(position.y) * scale).round() as i32;
    let entered = Instant::now();
    keywake_platform::test_dwell(id, Some((x, y)));
    window
        .update(cx, |_, w, cx| {
            assert!(w.is_window_hovered());
            let _ = w.draw(cx);
        })
        .unwrap();

    // The separate native popup is absent from GPUI's offscreen image.
    // Poll through the 420 ms dwell period without blocking frame callbacks.
    let executor = cx.background_executor().clone();
    loop {
        if let Some(rect @ [left, top, right, bottom]) = keywake_platform::test_hint(id) {
            assert!(
                entered.elapsed() >= Duration::from_millis(380),
                "{name}: hint appeared before the hover delay"
            );
            assert!(
                left <= x && x < right && top < bottom,
                "{name}: hint {rect:?} must align with button center {x}"
            );
            let bar_bottom = (keywake_platform::BAR_HEIGHT * scale).floor() as i32;
            eprintln!("hint {name} {rect:?} {:?}", entered.elapsed());
            assert!(
                top >= bar_bottom,
                "{name}: hint {rect:?} overlaps title bar"
            );
            break;
        }
        assert!(
            entered.elapsed() < Duration::from_secs(2),
            "{name}: no native hint"
        );
        executor.timer(Duration::from_millis(30)).await;
    }
}

async fn assert_hidden(id: isize, cx: &AsyncApp, reason: &str) {
    let executor = cx.background_executor().clone();
    for _ in 0..10 {
        if keywake_platform::test_hint(id).is_none() {
            return;
        }
        executor.timer(Duration::from_millis(20)).await;
    }
    assert_eq!(
        keywake_platform::test_hint(id),
        None,
        "hint remained after {reason}"
    );
}

async fn leave_hint(id: isize, cx: &AsyncApp) {
    keywake_platform::test_dwell(id, None);
    assert_hidden(id, cx, "pointer exit").await;
}

async fn click_hint(window: AnyWindowHandle, cx: &mut AsyncApp, id: isize, offset: f32) {
    window.update(cx, |_, w, cx| click(w, cx, offset)).unwrap();
    // Verify the click itself hid the popup before moving the pointer away.
    assert_hidden(id, cx, "button click").await;
    keywake_platform::test_dwell(id, None);
}

fn click(w: &mut Window, cx: &mut App, offset: f32) {
    let position = point(w.viewport_size().width - px(offset), px(28.));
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
#[ignore = "needs a Windows desktop"]
fn native_draft_controls() {
    gpui_kit::application()
        .with_assets(assets::Assets)
        .run(|cx| {
            ui::init(cx);
            let host = gpui_kit::open_window(ui::options(cx, "KeyWake test", 420.), cx, |_, cx| {
                cx.new(|_| Host)
            });
            cx.spawn(async move |cx| {
                let (parent, _) = host.await.unwrap();
                let owner = parent
                    .update(cx, |_, w, cx| {
                        ui::configure_surface(w, cx);
                        ui::native_id(w)
                    })
                    .unwrap();
                let mut opts = cx.update(|cx| ui::options(cx, "KeyWake draft test", 420.));
                opts.show = false;
                opts.focus = false;
                opts.window_min_size = None;
                let child = cx.update(|cx| {
                    gpui_kit::open_window(opts, cx, |w, cx| {
                        let input = cx.new(|cx| TextareaState::new(w, cx));
                        let content = cx.new(|cx| {
                            let draft = Draft(input);
                            draft.focus(w, cx);
                            draft
                        });
                        cx.new(|cx| Shell {
                            title: "计算稿纸",
                            localized: None,
                            icon: "calculator".into(),
                            native_icons: keywake_platform::icon::WindowIcons::new(
                                ui::native_id(w),
                                vec![],
                            ),
                            content,
                            focus: Draft::focus,
                            search: None,
                            receive_content: None,
                            titlebar: None,
                            connected: true,
                            hosted: true,
                            focus_handle: cx.focus_handle(),
                        })
                    })
                });
                let (window, shell) = child.await.unwrap();
                let (id, scale) = window
                    .update(cx, |_, w, cx| {
                        ui::configure_surface(w, cx);
                        (ui::native_id(w), w.scale_factor())
                    })
                    .unwrap();
                let dock = keywake_platform::Dock::attach(owner, id).unwrap();
                window
                    .update(cx, |_, w, cx| ui::hosted_surface(w, true, cx))
                    .unwrap();
                dock.layout(scale, true);
                let executor = cx.background_executor().clone();
                let wait = || executor.timer(Duration::from_millis(180));
                wait().await;
                show_hint(parent, cx, 172., "detach").await;
                leave_hint(owner, cx).await;
                let input = window
                    .update(cx, |_, w, cx| {
                        let input = shell.read(cx).content.read(cx).0.clone();
                        input.update(cx, |state, cx| {
                            state.set_value("12+3\n草稿\n5+", w, cx);
                            state.set_cursor_position(Position::new(0, 1), w, cx);
                            state.insert("9", w, cx);
                        });
                        assert!(w.dispatch_keystroke(Keystroke::parse("ctrl-d").unwrap(), cx));
                        input
                    })
                    .unwrap();
                dock.detach(scale);
                // Exercise the production detach path, including hosted_surface(false).
                window
                    .update(cx, |_, w, cx| {
                        shell.update(cx, |s, cx| s.apply(Command::Detach, w, cx))
                    })
                    .unwrap();
                wait().await;
                keywake_platform::verify_client_targets(id, scale);
                show_hint(window, cx, 172., "feedback").await;
                leave_hint(id, cx).await;
                show_hint(window, cx, 136., "pin").await;
                let normal = window
                    .update(cx, |_, w, cx| {
                        assert_eq!(ui::native_id(w), id);
                        assert_eq!(input.read(cx).value().as_ref(), "192+3\n草稿\n5+");
                        assert_eq!(input.read(cx).cursor_position(), Position::new(0, 2));
                        w.bounds()
                    })
                    .unwrap();
                click_hint(window, cx, id, 136.).await;
                assert!(keywake_platform::is_pinned(id));
                for i in 0..2 {
                    show_hint(window, cx, 136., if i == 0 { "pinned" } else { "unpinned" }).await;
                    leave_hint(id, cx).await;
                    show_hint(window, cx, 64., "maximize").await;
                    click_hint(window, cx, id, 64.).await;
                    wait().await;
                    keywake_platform::verify_client_targets(id, scale);
                    show_hint(
                        window,
                        cx,
                        136.,
                        if i == 0 {
                            "maximized-pinned"
                        } else {
                            "maximized-pin"
                        },
                    )
                    .await;
                    window
                        .update(cx, |_, w, _| assert!(w.is_maximized()))
                        .unwrap();
                    click_hint(window, cx, id, 136.).await;
                    assert_eq!(keywake_platform::is_pinned(id), i == 1);
                    show_hint(
                        window,
                        cx,
                        64.,
                        if i == 0 { "restore" } else { "restore-pinned" },
                    )
                    .await;
                    click_hint(window, cx, id, 64.).await;
                    wait().await;
                    window
                        .update(cx, |_, w, _| {
                            assert!(!w.is_maximized());
                            assert_eq!(w.bounds(), normal);
                        })
                        .unwrap();
                }
                window
                    .update(cx, |_, w, cx| {
                        w.dispatch_keystroke(Keystroke::parse("ctrl-z").unwrap(), cx);
                    })
                    .unwrap();
                wait().await;
                window
                    .update(cx, |_, _, cx| {
                        assert_eq!(input.read(cx).value().as_ref(), "12+3\n草稿\n5+");
                    })
                    .unwrap();
                show_hint(window, cx, 28., "detached-close").await;
                leave_hint(id, cx).await;
                show_hint(window, cx, 64., "normal").await;
                click_hint(window, cx, id, 64.).await;
                wait().await;
                show_hint(window, cx, 100., "maximized-minimize").await;
                window
                    .update(cx, |_, w, _| assert!(w.is_maximized()))
                    .unwrap();
                click_hint(window, cx, id, 100.).await;
                wait().await;
                window
                    .update(cx, |_, w, _| {
                        assert!(!w.is_visible());
                        keywake_platform::restore_taskbar(id);
                    })
                    .unwrap();
                wait().await;
                show_hint(window, cx, 28., "maximized-close").await;
                window
                    .update(cx, |_, w, cx| {
                        assert!(w.is_visible() && w.is_maximized());
                        assert_eq!(input.read(cx).value().as_ref(), "12+3\n草稿\n5+");
                        click(w, cx, 28.);
                    })
                    .unwrap();
                wait().await;
                assert!(
                    window.update(cx, |_, _, _| ()).is_err(),
                    "close must remove the detached window"
                );
                parent.update(cx, |_, w, _| w.remove_window()).unwrap();
            })
            .detach();
        });
}
