use gpui_kit::{
    AnyElement, ObjectFit, StyledImage,
    component::{Icon, Sizable},
    div, img,
    prelude::*,
    px,
};

mod custom;
pub use custom::{checked_icon, preview_icon, resolve_icon, window_icon};

/// Resolve PNG content only during discovery. Rendering just clones an Arc.
pub fn plugin_icon(icon: &str, side: f32) -> AnyElement {
    if let Some(image) = custom::lookup(icon) {
        return img(image)
            .size(px(side))
            .flex_none()
            .object_fit(ObjectFit::Contain)
            .into_any_element();
    }
    let (data, ink, background): (&[u8], _, _) = match icon {
        "calculator" => (include_bytes!("icons/calculator.svg"), 0x087d70, 0xd9f4eb),
        "languages" => (include_bytes!("icons/languages.svg"), 0x355dc4, 0xe5edff),
        "hand" => (include_bytes!("icons/hand.svg"), 0xab5713, 0xffefd6),
        _ => (include_bytes!("icons/puzzle.svg"), 0x7050b4, 0xefe9ff),
    };
    tile(data, ink, background, side)
}

/// System shortcuts and file actions share the search grid's icon geometry.
pub fn location_icon(kind: &str, side: f32) -> AnyElement {
    let (data, ink, background): (&[u8], _, _) = match kind {
        "home" => (include_bytes!("icons/home.svg"), 0x007263, 0xdff3ee),
        "desktop" => (include_bytes!("icons/desktop.svg"), 0x235ca4, 0xe5edff),
        "downloads" => (include_bytes!("icons/downloads.svg"), 0x007263, 0xdff3ee),
        "docs" => (include_bytes!("icons/docs.svg"), 0x235ca4, 0xe5edff),
        "temp" => (include_bytes!("icons/temp.svg"), 0x985010, 0xffefd6),
        "hosts" => (include_bytes!("icons/hosts.svg"), 0x6741a1, 0xefe9ff),
        "path" => (include_bytes!("icons/path.svg"), 0x47586b, 0xecf1f6),
        "folder" => (include_bytes!("icons/folder.svg"), 0x985010, 0xffefd6),
        "reveal" => (include_bytes!("icons/reveal.svg"), 0x007263, 0xdff3ee),
        // "file" is also the fallback for unrecognized file types.
        _ => (include_bytes!("icons/file.svg"), 0x47586b, 0xecf1f6),
    };
    tile(data, ink, background, side)
}

fn tile(data: &'static [u8], ink: u32, background: u32, side: f32) -> AnyElement {
    div()
        .size(px(side))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(side * 0.28))
        .bg(super::rgb(background))
        .text_color(super::rgb(ink))
        .child(Icon::default().data(data).with_size(px(side * 0.62)))
        .into_any_element()
}
