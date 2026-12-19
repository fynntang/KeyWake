use super::*;
use windows_sys::Win32::System::StationsAndDesktops::*;

// Render only synthetic pixels into an offscreen GDI surface.
fn canvas(w: i32, h: i32, paint: impl FnOnce(HDC)) -> Image {
    unsafe {
        let dc = CreateCompatibleDC(null_mut());
        let mut data = null_mut();
        let bitmap = CreateDIBSection(dc, &info(w, h), DIB_RGB_COLORS, &mut data, null_mut(), 0);
        assert!(!bitmap.is_null());
        let old = SelectObject(dc, bitmap);
        paint(dc);
        GdiFlush();
        let pixels = std::slice::from_raw_parts(data.cast::<u32>(), (w * h) as usize).to_vec();
        SelectObject(dc, old);
        DeleteObject(bitmap);
        DeleteDC(dc);
        Image { w: w as _, pixels }
    }
}
fn sample(panel: &mut Panel, name: &str) {
    let img = canvas(width(panel.bounds), height(panel.bounds), |dc| {
        panel.render(dc, false)
    });
    assert!(img.pixels.contains(&0x096578));
    save_preview(&img, name);
}
fn save_preview(img: &Image, name: &str) {
    if let Some(dir) = std::env::var_os("KEYWAKE_SYNTHETIC_SCREENSHOTS") {
        let file = std::fs::File::create_new(std::path::Path::new(&dir).join(name)).unwrap();
        let mut encoder = png::Encoder::new(file, img.w as u32, img.h() as u32);
        encoder.set_color(png::ColorType::Rgb);
        let bytes: Vec<u8> = img
            .pixels
            .iter()
            .copied()
            .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, p as u8])
            .collect();
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&bytes)
            .unwrap();
    }
}

#[test]
#[ignore = "requires a private Windows desktop"]
fn isolated_drag_pin_scroll_cancel() {
    unsafe {
        let original = GetThreadDesktop(GetCurrentThreadId());
        let name: Vec<_> = format!("KeyWakeTest{}\0", std::process::id())
            .encode_utf16()
            .collect();
        let desk = CreateDesktopW(
            name.as_ptr(),
            null(),
            null(),
            0,
            DESKTOP_CREATEWINDOW | DESKTOP_READOBJECTS | DESKTOP_WRITEOBJECTS,
            null(),
        );
        assert!(!desk.is_null());
        assert_ne!(SetThreadDesktop(desk), 0);
        assert!(register());
        set_language(keywake_i18n::Language::Zh);
        {
            let lines = canvas(1120, 720, |dc| {
                for i in 0..24 {
                    let row = rect(0, i * 30, 1120, 30);
                    fill(dc, row, if i % 2 == 0 { 0xf1f4f4 } else { 0xffffff });
                    label(
                        dc,
                        rect(116, i * 30, 480, 30),
                        &format!("{:02}     KeyWake    /    Scroll stitching sample", i + 1),
                        0x363522,
                    );
                }
            });
            let mut panel =
                Panel::create(rect(0, 0, 1120, 720), lines.clone(), false, false).unwrap();
            let mut pins = vec![];
            sample(&mut panel, "modes.png");
            for (message, x, y) in [
                (WM_LBUTTONDOWN, 110, 60),
                (WM_MOUSEMOVE, 530, 300),
                (WM_LBUTTONUP, 600, 390),
            ] {
                assert!(!mouse(
                    &mut panel,
                    &MSG {
                        message,
                        pt: POINT { x, y },
                        ..Default::default()
                    },
                    &mut pins
                ));
            }
            assert_eq!(panel.result().unwrap(), lines.crop(110, 60, 490, 330));
            sample(&mut panel, "selection.png");
            for (message, x, y) in [
                (WM_LBUTTONDOWN, 300, 300),
                (WM_LBUTTONUP, 360, 330),
                (WM_LBUTTONDOWN, 660, 420),
                (WM_LBUTTONUP, 710, 440),
            ] {
                mouse(
                    &mut panel,
                    &MSG {
                        message,
                        pt: POINT { x, y },
                        ..Default::default()
                    },
                    &mut pins,
                );
            }
            assert_eq!(panel.result().unwrap(), lines.crop(170, 90, 540, 350));
            assert!(act(&mut panel, "pin", &mut pins));
            assert_ne!(
                GetWindowLongW(pins[0].hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST,
                0
            );
            drop(panel);
            let mut panel =
                Panel::create(rect(0, 0, 1120, 720), lines.clone(), false, false).unwrap();
            assert_ne!(IsWindowVisible(pins[0].hwnd), 0);
            panel.unit = 64;
            panel.choose(Mode::Polygon);
            for (x, y) in [(110, 150), (150, 380), (320, 300), (121, 150)] {
                mouse(
                    &mut panel,
                    &MSG {
                        message: WM_LBUTTONDOWN,
                        pt: POINT { x, y },
                        ..Default::default()
                    },
                    &mut pins,
                );
            }
            assert!(panel.selection.is_some());
            panel.unit = 32;
            for mode in [Mode::Freehand, Mode::Polygon] {
                panel.choose(mode);
                let points: Vec<(i32, i32)> = if mode == Mode::Freehand {
                    (0..=140)
                        .map(|i| {
                            let t = i as f64 / 140. * std::f64::consts::TAU;
                            (
                                (386. + (228. + 48. * (t * 3.).cos()) * t.cos()) as i32,
                                (294. + 176. * t.sin()) as i32,
                            )
                        })
                        .collect()
                } else {
                    vec![
                        (140, 140),
                        (630, 140),
                        (620, 470),
                        (400, 350),
                        (140, 470),
                        (140, 140),
                    ]
                };
                for (i, &(x, y)) in points.iter().enumerate() {
                    let message = if mode == Mode::Polygon || i == 0 {
                        WM_LBUTTONDOWN
                    } else if i == points.len() - 1 {
                        WM_LBUTTONUP
                    } else {
                        WM_MOUSEMOVE
                    };
                    mouse(
                        &mut panel,
                        &MSG {
                            message,
                            pt: POINT { x, y },
                            ..Default::default()
                        },
                        &mut pins,
                    );
                }
                assert!(panel.shape.is_some());
                assert!(!panel.tools().iter().any(|(key, _)| *key == "scroll"));
                panel.start_scroll();
                assert!(panel.scroll.is_none());
                let crop = panel.result().unwrap();
                let png = transparent_png(&crop).unwrap();
                let mut reader = png::Decoder::new(std::io::Cursor::new(&png))
                    .read_info()
                    .unwrap();
                let mut bytes = vec![0; reader.output_buffer_size().unwrap()];
                reader.next_frame(&mut bytes).unwrap();
                for (pixel, rgba) in crop
                    .pixels
                    .iter()
                    .zip(bytes.as_chunks::<4>().0.iter().copied())
                {
                    assert_eq!(
                        rgba,
                        [
                            (pixel >> 16) as u8,
                            (pixel >> 8) as u8,
                            *pixel as u8,
                            (pixel >> 24) as u8
                        ]
                    );
                }
                if let Some(dir) = std::env::var_os("KEYWAKE_SYNTHETIC_SCREENSHOTS") {
                    use std::io::Write;
                    let path = std::path::Path::new(&dir).join(format!("{}-alpha.png", mode.key()));
                    std::fs::File::create_new(path)
                        .unwrap()
                        .write_all(&png)
                        .unwrap();
                }
                let hdr = clipboard_header(&crop);
                assert_eq!(hdr.bV5AlphaMask, 0xff000000);
                assert!(crop.pixels.contains(&0));
                assert!(crop.pixels.iter().any(|p| p >> 24 == 255));
                sample(
                    &mut panel,
                    if mode == Mode::Polygon {
                        "polygon.png"
                    } else {
                        "freehand.png"
                    },
                );
                assert!(act(&mut panel, "pin", &mut pins));
                let pin = pins.last().unwrap();
                assert_ne!(
                    GetWindowLongW(pin.hwnd, GWL_EXSTYLE) as u32 & WS_EX_LAYERED,
                    0
                );
                let mut window = RECT::default();
                assert_ne!(GetWindowRect(pin.hwnd, &mut window), 0);
                assert_eq!(
                    (width(window), height(window)),
                    (crop.w as i32, crop.h() as i32)
                );
                assert_eq!(pin.image, crop);
                let (w, h) = (crop.w as i32, crop.h() as i32);
                let composed = canvas(w * 2, h, |dst| {
                    fill(dst, rect(0, 0, w, h), 0);
                    fill(dst, rect(w, 0, w, h), 0xffffff);
                    assert!(with_layer(&crop, |src, blend| {
                        [0, w]
                            .iter()
                            .copied()
                            .all(|x| GdiAlphaBlend(dst, x, 0, w, h, src, 0, 0, w, h, blend) != 0)
                    }));
                });
                save_preview(&composed, &format!("{}-pin.png", mode.key()));
                for (idx, &p) in crop.pixels.iter().enumerate() {
                    let target = idx / crop.w * crop.w * 2 + idx % crop.w;
                    let black = premultiply(p) & 0xffffff;
                    let white = black + (255 - (p >> 24)) * 0x010101;
                    assert_eq!(composed.pixels[target] & 0xffffff, black);
                    assert_eq!(composed.pixels[target + crop.w] & 0xffffff, white);
                }
                let r = panel.selection.unwrap();
                assert_eq!((crop.w, crop.h()), (width(r) as usize, height(r) as usize));
                let mut edges = 0;
                for (idx, &pixel) in crop.pixels.iter().enumerate() {
                    let x = r.left as usize + idx % crop.w;
                    let y = r.top as usize + idx / crop.w;
                    if pixel >> 24 == 0 {
                        assert_eq!(pixel, 0);
                    } else {
                        assert_eq!(pixel & 0xffffff, lines.pixels[y * lines.w + x] & 0xffffff);
                        if pixel >> 24 < 255 {
                            edges += 1;
                        }
                    }
                }
                assert!(edges > 100);
                panel.choose(mode);
                assert!(
                    panel.selection.is_none() && panel.shape.is_none() && panel.points.is_empty()
                );
            }
            panel.choose(Mode::Box);
            panel.selection = Some(rect(110, 60, 490, 330));
            panel.start_scroll();
            assert!(panel.scroll.is_some());
            assert_eq!(
                panel.image.append(&lines.crop(110, 240, 490, 330)),
                Ok(true)
            );
            assert_eq!(panel.image, lines.crop(110, 60, 490, 510));
            sample(&mut panel, "scroll.png");
            assert!(canceled(&MSG {
                message: WM_KEYDOWN,
                wParam: VK_ESCAPE as _,
                ..Default::default()
            }));
        }
        {
            let image = Image {
                w: 3840,
                pixels: vec![0xffbcbcbc; 3840 * 2160],
            };
            let mut panel = Panel::create(rect(0, 0, 3840, 2160), image, false, false).unwrap();
            panel.choose(Mode::Freehand);
            for x in 0..3840 {
                panel.add_vertex(POINT {
                    x,
                    y: ((x as f32 / 600.).sin() * 1030. + 1080.) as i32,
                });
            }
            canvas(3840, 2160, |dc| {
                panel.render(dc, false);
                let start = std::time::Instant::now();
                for x in 0..10 {
                    panel.hover = POINT { x, y: 0 };
                    panel.render(dc, false);
                }
                GdiFlush();
                eprintln!("4K synthetic draw, 3840 points x 10: {:?}", start.elapsed());
            });
            assert!(panel.stroke.len() <= 3840 * 2160);
            for x in 0..100 {
                panel.add_vertex(POINT {
                    x: x % 2 * 3839,
                    y: 0,
                });
            }
            assert!(panel.points.len() < 100);
        }
        assert_ne!(SetThreadDesktop(original), 0);
        CloseDesktop(desk);
    }
}

#[test]
fn masks_reject_empty_and_oversized_paths() {
    assert!(Shape::new(&[]).is_none());
    assert!(
        Shape::new(&[
            POINT { x: 0, y: 0 },
            POINT { x: 4, y: 4 },
            POINT { x: 8, y: 8 }
        ])
        .is_none()
    );
    assert!(
        Shape::new(&[
            POINT { x: 0, y: 0 },
            POINT { x: 9000, y: 4000 },
            POINT { x: 0, y: 4000 }
        ])
        .is_none()
    );
    assert_eq!(premultiply(0x80ff8040), 0x80804020);
    assert_eq!(premultiply(0x00ffffff), 0);
}
