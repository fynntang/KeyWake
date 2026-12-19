//! One palette for launcher, management and plugins. Only the root surface
//! uses the acrylic layer. Foreground text and icons remain fully opaque.
use gpui_kit::{
    App, Hsla, Rgba, WindowAppearance,
    component::{Theme, ThemeMode},
};
use keywake_protocol::Appearance;
use std::cell::Cell;

thread_local! {
    static CHOICE: Cell<Appearance> = const {Cell::new(Appearance::System)};
    static DARK: Cell<bool> = const {Cell::new(false)};
    static ACRYLIC: Cell<bool> = const {Cell::new(false)};
}

pub fn rgb(light: u32) -> Rgba {
    if !DARK.get() {
        return gpui_kit::rgb(light);
    }
    let dark = match light {
        0xffffff => 0x202932,
        0x087d70 | 0x006c60 | 0x007263 => 0x68dfc4,
        0x263747 => 0xe0e8ee,
        0xeaf7f3 | 0xe8f6f2 | 0xdff3ee | 0xedf4f3 => 0x23453f,
        0xe1f1ed | 0xe2f2ed | 0xdaefea | 0xdfeae9 => 0x2d514c,
        0xe5ebef | 0xf3f5f6 | 0xe8edef => 0x384650,
        0x637385 | 0x758393 | 0x718390 | 0x667687 | 0x5f7183 => 0xb3c2cf,
        0x223142 | 0x253345 => 0xeef4f9,
        _ => {
            let mut c = Hsla::from(gpui_kit::rgb(light));
            c.l = (1. - c.l) * 0.88 + 0.11;
            return c.into();
        }
    };
    gpui_kit::rgb(dark)
}

pub fn rgba(light: u32) -> Rgba {
    let mut c = rgb(light >> 8);
    c.a = (light & 255) as f32 / 255.;
    c
}

pub fn apply_theme(choice: Appearance, cx: &mut App) {
    CHOICE.set(choice);
    let dark = match choice {
        Appearance::Light => false,
        Appearance::Dark => true,
        Appearance::System => matches!(
            cx.window_appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        ),
    };
    DARK.set(dark);
    Theme::change(
        if dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        },
        None,
        cx,
    );
    #[cfg(windows)]
    {
        Theme::global_mut(cx).font_family = "Microsoft YaHei UI".into();
    }
    surface(ACRYLIC.get(), cx);
    cx.refresh_windows();
}

pub(super) fn surface(acrylic: bool, cx: &mut App) {
    ACRYLIC.set(acrylic);
    let base = if DARK.get() { 0x151d25 } else { 0xf9fbfc };
    let color = if acrylic {
        gpui_kit::rgba((base << 8) | 0xe3)
    } else {
        gpui_kit::rgb(base)
    };
    Theme::global_mut(cx).tokens.background = Hsla::from(color).into();
    #[cfg(windows)]
    cx.defer(|cx| {
        for window in cx.windows() {
            let _ = window.update(cx, |_, w, _| blend_frame(w));
        }
    });
}

#[cfg(windows)]
pub(super) fn blend_frame(window: &gpui_kit::Window) {
    // Match the composited neutral surface, not the unblended theme token.
    let color = match (DARK.get(), ACRYLIC.get()) {
        (true, true) => 0x1c232a,
        (false, true) => 0xe7e8e9,
        (true, false) => 0x151d25,
        (false, false) => 0xf9fbfc,
    };
    keywake_platform::blend_frame(super::native_id(window), color);
}

pub fn theme_changed(cx: &mut App) {
    apply_theme(CHOICE.get(), cx);
}
