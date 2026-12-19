use gpui_kit::RenderImage;
use image::{Frame, RgbaImage};
use std::{
    collections::{HashMap, VecDeque},
    hash::{BuildHasher, RandomState},
    io::Cursor,
    path::Path,
    sync::{Arc, LazyLock, Mutex},
};

mod file;
#[cfg(test)]
mod tests;

const LIMIT: usize = 1024 * 1024;
const SIDE: u32 = 256;
const FALLBACK: &str = "puzzle";
type IconError = Option<(u32, u32)>;
type Decoded = Result<Arc<RenderImage>, IconError>;

/// Resolve a manifest field in its own process. Cache keys are not portable.
pub fn resolve_icon(dir: &Path, value: &str) -> String {
    checked_icon(dir, value).unwrap_or_else(|_| FALLBACK.into())
}

/// Use the exact validated bytes for the native icon and the title image.
pub fn window_icon(dir: &Path, value: &str) -> (String, Vec<u8>) {
    match value {
        "calculator" | "languages" | "hand" | "puzzle" => (value.into(), vec![]),
        _ => file::read(dir, value)
            .and_then(|bytes| cache(&bytes).ok().map(|key| (key, bytes)))
            .unwrap_or_else(|| (FALLBACK.into(), vec![])),
    }
}

/// A size error includes the dimensions declared in the PNG header.
pub fn checked_icon(dir: &Path, value: &str) -> Result<String, Option<(u32, u32)>> {
    match value {
        "calculator" | "languages" | "hand" | "puzzle" => Ok(value.into()),
        _ => cache(&file::read(dir, value).ok_or(None)?),
    }
}

/// Market previews have the same pixel, file size and transparency rules.
pub fn preview_icon(bytes: &[u8]) -> String {
    cache(bytes).unwrap_or_else(|_| FALLBACK.into())
}

// Bound raster memory even when repeatedly refreshing an untrusted source.
// At most 256 * 256 * 4 * 256 = 64 MiB of decoded pixels per process.
#[derive(Default)]
struct Cache {
    entries: HashMap<String, Decoded>,
    order: VecDeque<String>,
}

static IMAGES: LazyLock<Mutex<Cache>> = LazyLock::new(Mutex::default);
static HASH: LazyLock<RandomState> = LazyLock::new(RandomState::new);

fn cache(bytes: &[u8]) -> Result<String, IconError> {
    if bytes.is_empty() || bytes.len() > LIMIT {
        return Err(None);
    }
    let key = format!("png:{:016x}", HASH.hash_one(bytes));
    if let Some(hit) = IMAGES.lock().unwrap().entries.get(&key) {
        return hit.as_ref().map(|_| key).map_err(|e| *e);
    }
    // Decode outside the lock so rendering can continue during a rescan.
    let image = decode(bytes).map(Arc::new);
    let mut cache = IMAGES.lock().unwrap();
    if !cache.entries.contains_key(&key) {
        if cache.entries.len() >= 256
            && let Some(first) = cache.order.pop_front()
        {
            cache.entries.remove(&first);
        }
        cache.order.push_back(key.clone());
        cache.entries.insert(key.clone(), image.clone());
    }
    image.map(|_| key)
}

pub(super) fn lookup(icon: &str) -> Option<Arc<RenderImage>> {
    icon.strip_prefix("png:")?;
    IMAGES
        .lock()
        .ok()?
        .entries
        .get(icon)?
        .as_ref()
        .ok()
        .cloned()
}

fn decode(bytes: &[u8]) -> Result<RenderImage, IconError> {
    let mut options = png::DecodeOptions::default();
    options.set_ignore_checksums(false);
    options.set_skip_ancillary_crc_failures(false);
    options.set_ignore_iccp_chunk(true);
    options.set_ignore_text_chunk(true);
    let mut cursor = Cursor::new(bytes);
    let mut decoder = png::Decoder::new_with_options(&mut cursor, options);
    decoder.set_limits(png::Limits { bytes: 2 * LIMIT });
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let header = decoder.read_header_info().map_err(|_| None)?;
    if (header.width, header.height) != (SIDE, SIDE) {
        return Err(Some((header.width, header.height)));
    }
    let mut reader = decoder.read_info().map_err(|_| None)?;
    if reader.info().animation_control.is_some() {
        return Err(None);
    }
    let mut pixels = vec![0; reader.output_buffer_size().ok_or(None)?];
    let info = reader.next_frame(&mut pixels).map_err(|_| None)?;
    reader.finish().map_err(|_| None)?;
    drop(reader);
    if cursor.position() != bytes.len() as u64 || info.bit_depth != png::BitDepth::Eight {
        return Err(None);
    }
    // GPUI expects straight-alpha BGRA. Grayscale and indexed images have
    // already been expanded to 8-bit samples by the PNG decoder.
    let mut bgra = Vec::with_capacity((SIDE * SIDE * 4) as usize);
    let mut visible = false;
    for pixel in pixels[..info.buffer_size()].chunks_exact(info.color_type.samples()) {
        let (b, g, r, a) = match *pixel {
            [v] => (v, v, v, 255),
            [v, alpha] => (v, v, v, alpha),
            [r, g, b] => (b, g, r, 255),
            [r, g, b, a] => (b, g, r, a),
            _ => return Err(None),
        };
        visible |= a != 0;
        bgra.extend_from_slice(&[b, g, r, a]);
    }
    if !visible {
        return Err(None);
    }
    let data = RgbaImage::from_raw(SIDE, SIDE, bgra).ok_or(None)?;
    Ok(RenderImage::new(vec![Frame::new(data)]))
}
