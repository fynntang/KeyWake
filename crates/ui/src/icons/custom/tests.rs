use super::*;
use std::{fs, time::SystemTime};

fn png(width: u32, height: u32, alpha: u8) -> Vec<u8> {
    let mut bytes = vec![];
    {
        let mut encoder = png::Encoder::new(&mut bytes, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut data = vec![0u8; (width * height * 4) as usize];
        data[..4].copy_from_slice(&[19, 42, 123, alpha]);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&data).unwrap();
        writer.finish().unwrap();
    }
    bytes
}

#[test]
fn full_color_and_alpha_are_converted_once() {
    let source = png(256, 256, 127);
    let key = preview_icon(&source);
    let first = lookup(&key).unwrap();
    let second = lookup(&preview_icon(&source)).unwrap();
    assert!(Arc::ptr_eq(&first, &second));
    assert_eq!(
        &first.as_bytes(0).unwrap()[..8],
        &[123, 42, 19, 127, 0, 0, 0, 0]
    );
    assert_ne!(preview_icon(&png(256, 256, 255)), key);
    assert_eq!(preview_icon(&png(256, 256, 0)), FALLBACK);
}

#[test]
fn invalid_or_truncated_png_is_not_a_preview() {
    let mut data = png(256, 256, 255);
    assert_eq!(preview_icon(&data[..data.len() - 1]), FALLBACK);
    let n = data.len() / 2;
    data[n] ^= 0x80;
    assert_eq!(preview_icon(&data), FALLBACK);
    assert_eq!(preview_icon(&vec![0; LIMIT + 1]), FALLBACK);
    assert_eq!(preview_icon(b"<svg/>"), FALLBACK);
}

#[test]
fn manifest_paths_are_local_and_sizes_are_reported() {
    let unique = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(format!("keywake-icons-{}-{unique}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let dir = root.join("plugin");
    fs::create_dir_all(dir.join("assets")).unwrap();
    let icon = "assets/icon.png";
    for name in ["calculator", "hand", "languages", "puzzle"] {
        assert_eq!(resolve_icon(&dir, name), name);
    }
    assert_eq!(checked_icon(&dir, icon), Err(None));
    for (w, h) in [(64, 64), (256, 255), (512, 512)] {
        let data = png(w, h, 255);
        fs::write(dir.join(icon), &data).unwrap();
        assert_eq!(checked_icon(&dir, icon), Err(Some((w, h))));
        assert_eq!(resolve_icon(&dir, icon), FALLBACK);
        assert_eq!(window_icon(&dir, icon), (FALLBACK.into(), vec![]));
        assert_eq!(preview_icon(&data), FALLBACK);
    }
    let bytes = png(256, 256, 255);
    fs::write(dir.join(icon), &bytes).unwrap();
    let key = checked_icon(&dir, icon).unwrap();
    assert_eq!(window_icon(&dir, icon), (key.clone(), bytes.clone()));
    assert_eq!(key, preview_icon(&bytes));
    assert!(lookup(&key).is_some());
    fs::write(root.join("outside.png"), &bytes).unwrap();
    for bad in [
        "../outside.png",
        "assets/../assets/icon.png",
        "assets//icon.png",
        &key,
        r"assets\icon.png",
        "https://example.org/icon.png",
        "//host/file.png",
        "assets/icon.png:stream.png",
        "assets/con.png",
        "file:///icon.png",
    ] {
        assert_eq!(checked_icon(&dir, bad), Err(None), "{bad}");
        assert_eq!(window_icon(&dir, bad), (FALLBACK.into(), vec![]));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        symlink("../outside.png", dir.join("link.png")).unwrap();
        symlink("assets", dir.join("icons")).unwrap();
        assert_eq!(checked_icon(&dir, "link.png"), Err(None));
        assert_eq!(checked_icon(&dir, "icons/icon.png"), Err(None));
    }
    fs::write(dir.join(icon), vec![0; LIMIT + 1]).unwrap();
    assert_eq!(checked_icon(&dir, icon), Err(None));
    fs::remove_dir_all(root).unwrap();
}
