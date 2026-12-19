//! Run via cargo run --release --manifest-path scripts/brand/Cargo.toml
use resvg::{
    tiny_skia::{Pixmap, Transform},
    usvg,
};
use std::{fs, path::Path};

const SIZES: [u32; 10] = [16, 20, 24, 32, 40, 48, 64, 96, 128, 256];
fn raster(svg: &str, w: u32, h: u32, sample: u32, options: &usvg::Options) -> Pixmap {
    let tree = usvg::Tree::from_str(svg, options).unwrap();
    let mut src = Pixmap::new(w * sample, h * sample).unwrap();
    let scale = src.width() as f32 / tree.size().width();
    resvg::render(
        &tree,
        Transform::from_scale(scale, scale),
        &mut src.as_mut(),
    );
    if sample == 1 {
        return src;
    }
    // Average premultiplied samples before PNG encoding to avoid edge halos.
    let mut dst = Pixmap::new(w, h).unwrap();
    for (i, p) in dst.data_mut().chunks_exact_mut(4).enumerate() {
        let mut sums = [0u32; 4];
        for y in 0..sample {
            for x in 0..sample {
                let j = 4
                    * ((i as u32 / w * sample + y) * src.width() + i as u32 % w * sample + x)
                        as usize;
                for c in 0..4 {
                    sums[c] += src.data()[j + c] as u32;
                }
            }
        }
        for c in 0..4 {
            p[c] = ((sums[c] + sample * sample / 2) / (sample * sample)) as u8;
        }
    }
    dst
}
fn main() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../launcher/assets");
    let source = fs::read_to_string(dir.join("keywake.svg")).unwrap();
    let mut options = usvg::Options::default();
    let mut ico = vec![0, 0, 1, 0, SIZES.len() as u8, 0];
    let mut pixels = vec![];
    let mut frames = vec![];
    for n in SIZES {
        let svg = if n == 16 {
            let (prefix, mark) = source.split_once(r#"id="mark""#).unwrap();
            let (start, _) = mark.split_once(" d=").unwrap();
            format!(
                r#"{prefix}id="mark"{start} d="M64 48H96V112L144 64L116 36H204V124L174 94L147 121L208 192H161L121 141L96 166V192H64Z"/></svg>"#
            )
        } else {
            source.clone()
        };
        let img = raster(&svg, n, n, if n <= 64 { 8 } else { 4 }, &options);
        let bytes = img.encode_png().unwrap();
        let offset = 6 + 16 * SIZES.len() + pixels.len();
        ico.extend([n as u8, n as u8, 0, 0, 1, 0, 32, 0]);
        ico.extend((bytes.len() as u32).to_le_bytes());
        ico.extend((offset as u32).to_le_bytes());
        pixels.extend(bytes);
        if n == 256 {
            img.save_png(dir.join("keywake.png")).unwrap();
        }
        frames.push(img);
    }
    ico.extend(pixels);
    fs::write(dir.join("keywake.ico"), ico).unwrap();
    options.fontdb_mut().load_system_fonts();
    let out = dir.join("../../target");
    let mut svg = String::from(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="960" height="456"><rect width="960" height="456" fill="#f4f7f8"/><rect x="480" width="480" height="456" fill="#10191e"/>"##,
    );
    for (x, ink) in [(0, "#19433f"), (480, "#e0f6f1")] {
        svg += &format!(
            r#"<g transform="translate({x},0)" fill="{ink}" font-family="Segoe UI"><text x="38" y="49" font-size="23" font-weight="600">KeyWake</text><text x="442" y="48" text-anchor="end" font-size="14">256 px</text>"#
        );
        for (i, side) in SIZES[..7].iter().enumerate() {
            svg += &format!(
                r#"<text x="{}" y="429" text-anchor="middle" font-size="14">{side}</text>"#,
                48 + i * 61
            );
        }
        svg += "</g>";
    }
    svg += "</svg>";
    let mut board = raster(&svg, 960, 456, 1, &options);
    for x in [0, 480] {
        for (i, img) in frames.iter().enumerate() {
            let side = img.width() as i32;
            let (left, top) = if side == 256 {
                (112, 69)
            } else if side <= 64 {
                (48 + i as i32 * 61 - side / 2, 372 - side / 2)
            } else {
                continue;
            };
            board.draw_pixmap(
                x + left,
                top,
                img.as_ref(),
                &Default::default(),
                Transform::identity(),
                None,
            );
        }
    }
    board
        .save_png(out.join("KeyWake-Brand-preview.png"))
        .unwrap();
}
