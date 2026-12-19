//! Run with --features window-tests --test config_sync -- --ignored on a Windows desktop.
#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    let child = std::env::args().nth(1).as_deref() == Some(keywake_protocol::HOSTED);
    if !child && !std::env::args().any(|arg| arg == "--ignored") {
        eprintln!("config_sync skipped (requires --ignored and a Windows desktop)");
        return;
    }
    // Independent watchdogs also cover a stuck native message loop after detachment.
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(if child { 25 } else { 35 }));
        eprintln!("config_sync timed out");
        std::process::exit(1);
    });
    if child {
        probe::plugin();
    } else {
        probe::host();
    }
}

#[cfg(windows)]
mod probe {
    use gpui_kit::{
        component::{
            ActiveTheme,
            input::{Position, Textarea, TextareaState},
        },
        *,
    };
    use keywake_i18n::{Lang, Language};
    use keywake_protocol::{Appearance, Command, Event};
    use keywake_runtime::Session;
    use keywake_ui as ui;
    use std::{
        cell::Cell,
        env, fs,
        path::PathBuf,
        time::{Duration, SystemTime, UNIX_EPOCH},
    };

    fn output() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../target/window-tests")
    }

    struct Host;
    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            ui::frame().child(ui::bar().child("KeyWake SDK · config_sync"))
        }
    }

    pub fn host() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = output().join(format!("config-sync-{stamp}"));
        fs::create_dir_all(output()).unwrap();
        fs::create_dir(&dir).unwrap();
        eprintln!("config_sync output: {}", dir.display());
        let root = dir.clone();
        gpui_kit::application()
            .with_assets(assets::Assets)
            .run(move |cx| {
                ui::init(cx);
                let host =
                    gpui_kit::open_window(ui::options(cx, "SDK test host", 420.), cx, |w, cx| {
                        ui::configure_surface(w, cx);
                        cx.new(|_| Host)
                    });
                cx.spawn(async move |cx| {
                    let (window, _) = host.await.unwrap();
                    let owner = window.update(cx, |_, w, _| ui::native_id(w)).unwrap();
                    assert_ne!(owner, 0);
                    let (session, events) = Session::start_in(
                        &env::current_exe().unwrap(),
                        keywake_runtime::WindowLaunch::Foreground(owner),
                        "calculator",
                        &root,
                        &root.join("plugins/test/sdk/config-sync"),
                        Appearance::Light,
                        "zh",
                    )
                    .unwrap();
                    assert_eq!(events.recv().await, Ok(Event::Ready));
                    session.send(Command::Focus);
                    assert_eq!(events.recv().await, Ok(Event::Running));
                    session.send(Command::Detach);
                    assert_eq!(events.recv().await, Ok(Event::Detached));
                    session.send(Command::Configure {
                        theme: Appearance::Dark,
                        language: Language::En,
                    });
                    while !root.join("en-dark.png").is_file() && !events.is_closed() {
                        cx.background_executor()
                            .timer(Duration::from_millis(25))
                            .await;
                    }
                    session.send(Command::Configure {
                        theme: Appearance::Light,
                        language: Language::Zh,
                    });
                    // A detached window closes itself. The event pipe reaches EOF at process exit.
                    assert!(events.recv().await.is_err());
                    assert!(
                        root.join("passed").is_file(),
                        "child failed: {:?}",
                        fs::read_to_string(root.join("panic"))
                    );
                    window.update(cx, |_, w, _| w.remove_window()).unwrap();
                })
                .detach();
            });
        assert_eq!(
            fs::read_to_string(dir.join("passed")).as_deref().ok(),
            Some("ok"),
            "SDK configuration probe failed: {:?}",
            fs::read_to_string(dir.join("panic"))
        );
        eprintln!("config_sync passed");
    }

    fn title() -> &'static str {
        match Lang::current() {
            Lang::Zh => "同步测试",
            Lang::En => "Sync test",
        }
    }

    pub fn plugin() {
        let dir = PathBuf::from(env::var_os("KEYWAKE_DATA_DIR").unwrap());
        assert_eq!(dir.parent(), Some(output().as_path()));
        std::panic::set_hook(Box::new(move |error| {
            let _ = fs::write(dir.join("panic"), error.to_string());
        }));
        keywake_sdk::run_localized(title, Draft::new, Draft::focus, Draft::configured);
    }

    struct Draft {
        input: Entity<TextareaState>,
        hwnd: isize,
        edited: Cell<bool>,
        changed: bool,
    }

    impl Draft {
        fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
            assert_eq!(Lang::current(), Lang::Zh);
            assert!(!cx.theme().is_dark());
            let input = cx.new(|cx| TextareaState::new(w, cx));
            Self {
                input,
                hwnd: ui::native_id(w),
                edited: Cell::new(false),
                changed: false,
            }
        }

        fn focus(&self, w: &mut Window, cx: &mut Context<Self>) {
            self.input.update(cx, |state, cx| {
                state.focus(w, cx);
                // Focus runs once while hosted and again at detach. Never re-create a lost draft.
                if !self.edited.replace(true) {
                    state.set_value("12+3\n中文草稿", w, cx);
                    state.set_cursor_position(Position::new(0, 1), w, cx);
                    state.insert("9", w, cx);
                }
            });
        }

        fn configured(&mut self, w: &mut Window, cx: &mut Context<Self>) {
            let dark = !self.changed;
            self.changed = true;
            assert_eq!(ui::native_id(w), self.hwnd);
            assert_eq!(Lang::current(), if dark { Lang::En } else { Lang::Zh });
            assert_eq!(cx.theme().is_dark(), dark);
            let input = self.input.clone();
            assert_eq!(input.read(cx).value().as_ref(), "192+3\n中文草稿");
            assert_eq!(input.read(cx).cursor_position(), Position::new(0, 2));
            w.defer(cx, move |w, cx| {
                let dir = PathBuf::from(env::var_os("KEYWAKE_DATA_DIR").unwrap());
                let _ = w.draw(cx);
                w.render_to_image()
                    .unwrap()
                    .save(dir.join(if dark { "en-dark.png" } else { "zh-light.png" }))
                    .unwrap();
                if !dark {
                    w.dispatch_keystroke(Keystroke::parse("ctrl-z").unwrap(), cx);
                    assert_eq!(input.read(cx).value().as_ref(), "12+3\n中文草稿");
                    fs::write(dir.join("passed"), "ok").unwrap();
                    w.remove_window();
                }
            });
        }
    }

    impl Render for Draft {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            Textarea::new(&self.input).h(relative(1.))
        }
    }
}
