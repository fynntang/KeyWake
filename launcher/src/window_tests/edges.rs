//! Opt-in DWM verification. The only background is our own opaque test view.
use super::*;
use gpui_kit::prelude::*;
use keywake_i18n::Language;
use keywake_protocol::Appearance;
use std::cell::Cell;
use std::rc::Rc;

struct Backdrop;
impl Render for Backdrop {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().bg(gpui_kit::rgb(0x161616))
    }
}

fn capture(owner: isize, background: isize, label: &str) -> bool {
    let Some((width, height, rgb)) = composite::composed_frame(owner, background) else {
        eprintln!("DWM sample unavailable: {label}");
        return false;
    };
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../target/window-tests");
    let file = fs::File::create(dir.join(format!("tooltip-{label}.png"))).unwrap();
    let mut encoder = png::Encoder::new(file, width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&rgb)
        .unwrap();
    let pixel = |x: u32, y: u32| {
        let start = ((y * width + x) * 3) as usize;
        &rgb[start..start + 3]
    };
    let gray = [false, true].map(|right| {
        (height - 15..height - 3)
            .map(|y| {
                (3..15)
                    .filter(|&x| pixel(if right { width - 1 - x } else { x }, y) == [84, 84, 84])
                    .count()
            })
            .sum::<usize>()
    });
    // The three sides with a native inset should match the neutral surface
    // at the status bar. Keep the panels' deliberate separators out of it.
    let edges = [
        pixel(2, height - 14),
        pixel(width - 3, height - 14),
        pixel(width / 2, height - 3),
    ];
    let fill = pixel(6, height - 14);
    let contrast = edges
        .iter()
        .flat_map(|c| c.iter().zip(fill))
        .map(|(&a, &b)| a.abs_diff(b))
        .max()
        .unwrap();
    eprintln!(
        "DWM sample {label} {width}x{height}, gray pixels {gray:?}, edge {edges:?}, fill {fill:?}"
    );
    gray == [0, 0] && contrast <= 8
}

pub(super) fn run(root: PathBuf) {
    let success = Rc::new(Cell::new(false));
    let done = Rc::clone(&success);
    gpui_kit::application()
        .with_assets(assets::Assets)
        .run(move |cx| {
            ui::init(cx);
            ui::configure_language(Language::Zh);
            ui::apply_theme(Appearance::Dark, cx);
            let mut opts = ui::options(cx, "KeyWake • DWM test", 540.);
            opts.window_background = WindowBackgroundAppearance::Opaque;
            opts.window_bounds = Some(WindowBounds::Windowed(Bounds::new(
                point(px(36.), px(48.)),
                size(px(740.), px(520.)),
            )));
            opts.focus = false;
            let back = gpui_kit::open_window(opts, cx, |_, cx| cx.new(|_| Backdrop));
            cx.spawn(async move |cx| {
                let (back, _) = back.await.unwrap();
                let background = back.update(cx, |_, w, _| ui::native_id(w)).unwrap();
                let (plugins, errors) = scan(&root, Lang::Zh);
                let state = Home::load(&root.join("data"), &plugins);
                let window = cx.update(|cx| {
                    let mut options = ui::options(cx, "KeyWake • Frame", 420.);
                    options.window_bounds = Some(WindowBounds::Windowed(Bounds::new(
                        point(px(86.), px(98.)),
                        size(px(640.), px(420.)),
                    )));
                    gpui_kit::open_window(options, cx, move |w, cx| {
                        cx.new(|cx| Launcher::new(root, plugins, errors, state, w, cx))
                    })
                });
                let (window, app) = window.await.unwrap();
                let exec = cx.background_executor().clone();
                let frame = || exec.timer(Duration::from_millis(100));
                let (id, scale) = window
                    .update(cx, |_, w, cx| {
                        app.update(cx, |a, cx| {
                            let mut settings = a.general.clone();
                            settings.theme = Appearance::Dark;
                            settings.language = Language::Zh;
                            a.save_general(settings, cx).unwrap();
                            a.open(a.plugins[0].clone(), w, cx);
                        });
                        (ui::native_id(w), w.scale_factor())
                    })
                    .unwrap();
                for _ in 0..30 {
                    frame().await;
                    if keywake_platform::owned_popup(id).is_some_and(|(_, visible, _)| visible) {
                        break;
                    }
                }
                let mut ok = true;
                for (theme, language, width, label) in [
                    (Appearance::Dark, Language::Zh, 640., "dark"),
                    (Appearance::Light, Language::Zh, 640., "light"),
                    (Appearance::Dark, Language::En, 480., "narrow"),
                ] {
                    if std::env::var("KEYWAKE_HINT_VARIANT").is_ok_and(|only| only != label) {
                        continue;
                    }
                    // Re-establish the two test layers together without activating either.
                    assert!(keywake_platform::pin(background, true));
                    assert!(keywake_platform::pin(id, true));
                    window
                        .update(cx, |_, w, cx| {
                            app.update(cx, |this, cx| {
                                let mut settings = this.general.clone();
                                settings.theme = theme;
                                settings.language = language;
                                this.save_general(settings, cx).unwrap();
                                w.resize(size(px(width), px(420.)));
                            })
                        })
                        .unwrap();
                    frame().await;
                    frame().await;
                    assert_layout(id, scale);
                    let mut controls = vec![(28., "close"), (172., "detach")];
                    if label == "dark" {
                        controls.extend([
                            (64., "restore-or-zoom"),
                            (100., "minimize"),
                            (136., "settings"),
                            (width - 117., "tab"),
                        ]);
                    }
                    for (offset, control) in controls {
                        let x = ((width - offset) * scale).round() as i32;
                        let y = (28. * scale).round() as i32;
                        let start = std::time::Instant::now();
                        composite::pointer(id, Some((x, y)));
                        window
                            .update(cx, |_, w, cx| {
                                let _ = w.draw(cx);
                            })
                            .unwrap();
                        frame().await;
                        assert!(
                            keywake_platform::test_hint(id).is_none(),
                            "hint flashed on entry"
                        );
                        if control == "close" && label == "dark" {
                            ok &= capture(id, background, "dark-enter");
                        }
                        let mut rect = None;
                        for _ in 0..36 {
                            exec.timer(Duration::from_millis(25)).await;
                            rect = keywake_platform::test_hint(id);
                            if rect.is_some() {
                                break;
                            }
                        }
                        let elapsed = start.elapsed();
                        eprintln!("HINT {label} {control}, {elapsed:?}, bounds={rect:?}");
                        let Some([left, top, right, bottom]) = rect else {
                            ok = false;
                            composite::pointer(id, None);
                            continue;
                        };
                        assert!(elapsed >= Duration::from_millis(380));
                        assert!(
                            left <= x
                                && x < right
                                && top >= (56. * scale).round() as i32
                                && top < bottom
                        );
                        // A small movement within the button must not reset or jump the popup.
                        composite::pointer(id, Some((x - 2, y + 1)));
                        exec.timer(Duration::from_millis(40)).await;
                        assert_eq!(keywake_platform::test_hint(id), rect);
                        if composite::visible_hint(id) != rect {
                            eprintln!("DWM hint not above sheet, or another window covered it");
                            ok = false;
                        } else {
                            ok &= capture(id, background, &format!("{label}-{control}"));
                        }
                        composite::pointer(id, Some(((230. * scale).round() as i32, y)));
                        assert!(keywake_platform::test_hint(id).is_none());
                        composite::pointer(id, None);
                        if control == "close" || control == "detach" {
                            frame().await;
                            ok &= capture(id, background, &format!("{label}-{control}-leave"));
                        }
                    }
                }
                window.update(cx, |_, w, cx| click(w, cx, 28.)).unwrap();
                frame().await;
                window
                    .update(cx, |_, w, cx| {
                        assert!(app.read(cx).active.is_none());
                        w.remove_window();
                    })
                    .unwrap();
                done.set(ok);
                back.update(cx, |_, w, _| w.remove_window()).unwrap();
            })
            .detach();
        });
    assert!(
        success.get(),
        "composition sample unavailable, hover lost or unexpected outer pixels"
    );
}
