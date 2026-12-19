use super::*;

#[derive(Clone, Copy, Default, Eq, PartialEq)]
pub(super) enum Mode {
    #[default]
    Box,
    Freehand,
    Polygon,
}
impl Mode {
    pub(super) fn key(self) -> &'static str {
        match self {
            Self::Box => "box",
            Self::Freehand => "freehand",
            Self::Polygon => "polygon",
        }
    }
}

use zeno::{Cap, Fill, Join, Mask, PathBuilder, Stroke};
type Path = Vec<zeno::Command>;

// Keep the original vertices. Rasterize only the bounding box at native resolution.
pub(super) struct Shape {
    bounds: RECT,
    alpha: Vec<u8>,
}
fn path(points: &[POINT], hover: Option<POINT>) -> Path {
    let mut commands = Vec::with_capacity(points.len() + 1);
    let at = |p: POINT| (p.x as f32, p.y as f32);
    commands.move_to(at(points[0]));
    for &p in &points[1..] {
        commands.line_to(at(p));
    }
    if let Some(p) = hover {
        commands.line_to(at(p));
    } else {
        commands.close();
    }
    commands
}

fn bounds(points: impl Iterator<Item = POINT>) -> RECT {
    let mut r = RECT {
        left: i32::MAX,
        top: i32::MAX,
        right: 0,
        bottom: 0,
    };
    for p in points {
        r.left = r.left.min(p.x);
        r.top = r.top.min(p.y);
        r.right = r.right.max(p.x);
        r.bottom = r.bottom.max(p.y);
    }
    r
}

fn mask_size(r: RECT) -> Option<usize> {
    let (w, h) = (width(r), height(r));
    if !(1..=32767).contains(&w) || !(1..=32767).contains(&h) {
        return None;
    }
    let n = w as usize * h as usize;
    (n <= crate::image::LIMIT).then_some(n)
}

impl Shape {
    pub(super) fn new(points: &[POINT]) -> Option<Self> {
        if points.len() < 3 {
            return None;
        }
        let r = bounds(points.iter().copied());
        if width(r) < 3 || height(r) < 3 {
            return None;
        }
        let mut alpha = vec![0; mask_size(r)?];
        Mask::new(&path(points, None))
            .style(Fill::EvenOdd)
            .size(width(r) as _, height(r) as _)
            .offset((-(r.left as f32), -(r.top as f32)))
            .render_into(&mut alpha, None);
        alpha
            .iter()
            .any(|&a| a > 0)
            .then_some(Self { bounds: r, alpha })
    }
    pub(super) fn crop(&self, image: &Image) -> Image {
        let r = self.bounds;
        let mut out = image.crop(r.left as _, r.top as _, width(r) as _, height(r) as _);
        for (pixel, &a) in out.pixels.iter_mut().zip(&self.alpha) {
            *pixel = if a == 0 {
                0
            } else {
                (*pixel & 0xffffff) | (u32::from(a) << 24)
            };
        }
        out
    }
}

// Both operands are straight RGB. Only the preview is blended against the dimmer.
fn mix(bg: u32, fg: u32, a: u8) -> u32 {
    let a = u32::from(a);
    let channel = |shift: u32| {
        ((((bg >> shift) & 255) * (255 - a) + ((fg >> shift) & 255) * a + 127) / 255) << shift
    };
    channel(0) | channel(8) | channel(16)
}

fn dot(frame: &mut Image, p: POINT, radius: f32) {
    let radius = radius.max(3.);
    let d = radius.ceil() as i32 + 1;
    for y in (p.y - d).max(0)..(p.y + d).min(frame.h() as i32) {
        for x in (p.x - d).max(0)..(p.x + d).min(frame.w as i32) {
            let distance = (x as f32 + 0.5 - p.x as f32).hypot(y as f32 + 0.5 - p.y as f32);
            let cover = |r: f32| ((r + 0.5 - distance) * 255.).round() as u8;
            let bg = &mut frame.pixels[y as usize * frame.w + x as usize];
            *bg = mix(
                mix(*bg, 0x096578, cover(radius)),
                0xffffff,
                cover(radius * 0.65),
            );
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Adjust {
    r: RECT,
    x: i32,
    y: i32,
}
impl Adjust {
    pub(super) fn hit(r: RECT, p: POINT, slop: i32) -> Option<Self> {
        fn edge(v: i32, a: i32, b: i32, s: i32) -> Option<i32> {
            if v < a - s || v > b + s {
                return None;
            }
            Some(if (v - a).abs() <= s {
                -1
            } else if (v - b).abs() <= s {
                1
            } else {
                0
            })
        }
        Some(Self {
            r,
            x: edge(p.x, r.left, r.right, slop)?,
            y: edge(p.y, r.top, r.bottom, slop)?,
        })
    }
    pub(super) fn moved(self, dx: i32, dy: i32, w: i32, h: i32) -> RECT {
        let mut r = self.r;
        if self.x == 0 && self.y == 0 {
            return shifted(
                r,
                dx.clamp(-r.left, w - r.right),
                dy.clamp(-r.top, h - r.bottom),
            );
        }
        if self.x < 0 {
            r.left = (r.left + dx).clamp(0, r.right - 3);
        }
        if self.x > 0 {
            r.right = (r.right + dx).clamp(r.left + 3, w);
        }
        if self.y < 0 {
            r.top = (r.top + dy).clamp(0, r.bottom - 3);
        }
        if self.y > 0 {
            r.bottom = (r.bottom + dy).clamp(r.top + 3, h);
        }
        r
    }
}
impl Panel {
    pub(super) fn choose(&mut self, mode: Mode) {
        self.mode = mode;
        self.selection = None;
        self.shape = None;
        self.points.clear();
        self.travel = 0;
        self.drag = None;
        self.adjust = None;
        self.note = "";
        self.refresh();
    }
    pub(super) fn add_vertex(&mut self, p: POINT) {
        // Bound scan conversion work even for a path alternating between opposite corners.
        if let Some(prev) = self.points.last() {
            self.travel += prev.x.abs_diff(p.x) + prev.y.abs_diff(p.y);
        }
        if self.points.len() >= 8192 || self.travel > 262144 {
            self.choose(self.mode);
            self.note = "complex";
            return;
        }
        if self
            .points
            .last()
            .is_none_or(|last| p.x != last.x || p.y != last.y)
        {
            self.points.push(p);
        }
    }
    pub(super) fn finish_shape(&mut self) {
        if let Some(region) = Shape::new(&self.points) {
            self.selection = Some(region.bounds);
            self.shape = Some(region);
        } else {
            self.choose(self.mode);
            self.note = "invalid";
        }
        self.refresh();
    }

    pub(super) fn draw_selection(&mut self, dc: HDC, area: RECT) {
        let Some(frame) = &mut self.shade else {
            return;
        };
        let scale = self.unit as f32 / 32.;
        let thickness = (scale * 2.).round() as i32;
        let margin = (scale * 8.).ceil() as i32;
        let hover = self.selection.is_none().then_some(self.hover);
        let region = if self.points.is_empty() {
            self.selection
        } else {
            Some(bounds(self.points.iter().copied().chain(hover)))
        };
        let Some(r) = region else {
            draw(dc, frame, area);
            return;
        };
        let dirty = RECT {
            left: (r.left - margin).max(0),
            top: (r.top - margin).max(0),
            right: (r.right + margin).min(area.right),
            bottom: (r.bottom + margin).min(area.bottom),
        };
        let w = frame.w;
        if let Some(r) = self.selection {
            for y in r.top..r.bottom {
                let start = y as usize * w + r.left as usize;
                let len = width(r) as usize;
                let bg = &mut frame.pixels[start..start + len];
                let fg = &self.image.pixels[start..start + len];
                if let Some(shape) = &self.shape {
                    let row = &shape.alpha[(y - r.top) as usize * len..];
                    for ((p, &src), &a) in bg.iter_mut().zip(fg).zip(row) {
                        *p = match a {
                            0 => *p,
                            255 => src,
                            _ => mix(*p, src, a),
                        };
                    }
                } else {
                    bg.copy_from_slice(fg);
                    if y < r.top + thickness || y >= r.bottom - thickness {
                        bg.fill(0x29e4a2);
                    } else {
                        let t = (thickness as usize).min(len);
                        bg[..t].fill(0x29e4a2);
                        bg[len - t..].fill(0x29e4a2);
                    }
                }
            }
        }
        if self.mode == Mode::Box {
            for x in [r.left, (r.left + r.right) / 2, r.right] {
                for y in [r.top, (r.top + r.bottom) / 2, r.bottom] {
                    if x == r.left || x == r.right || y == r.top || y == r.bottom {
                        dot(frame, POINT { x, y }, 5. * scale);
                    }
                }
            }
        } else if let Some(n) = mask_size(dirty) {
            self.stroke.clear();
            self.stroke.resize(n, 0);
            Mask::new(&path(&self.points, hover))
                .style(Stroke::new(2. * scale).join(Join::Round).cap(Cap::Round))
                .offset((-(dirty.left as f32), -(dirty.top as f32)))
                .size(width(dirty) as _, height(dirty) as _)
                .render_into(&mut self.stroke, None);
            for (y, row) in self.stroke.chunks_exact(width(dirty) as usize).enumerate() {
                let start = (y + dirty.top as usize) * w + dirty.left as usize;
                for (bg, &a) in frame.pixels[start..].iter_mut().zip(row) {
                    if a != 0 {
                        *bg = mix(*bg, 0x29e4a2, a);
                    }
                }
            }
            if self.mode == Mode::Polygon && self.selection.is_none() {
                dot(frame, self.points[0], 6. * scale);
            }
        }
        draw(dc, frame, area);
        for y in dirty.top..dirty.bottom {
            let range =
                (y as usize * w + dirty.left as usize)..(y as usize * w + dirty.right as usize);
            for (p, &src) in frame.pixels[range.clone()]
                .iter_mut()
                .zip(&self.image.pixels[range])
            {
                *p = (src >> 1) & 0x7f7f7f;
            }
        }
        if let Some(r) = self.selection {
            let u = self.unit;
            let badge = rect(
                r.left.clamp(0, width(area) - 4 * u),
                (r.top - u - 8).max(0),
                4 * u,
                u,
            );
            fill(dc, badge, GREEN);
            label(
                dc,
                badge,
                &format!("{} × {}", width(r), height(r)),
                0xffffff,
            );
        }
    }
}
