/// Top-down 32-bit BGRA pixels. Screen images are never serialized to disk.
#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub w: usize,
    pub pixels: Vec<u32>,
}

pub const LIMIT: usize = 32 * 1024 * 1024;

impl Image {
    pub fn h(&self) -> usize {
        self.pixels.len() / self.w
    }
    pub fn crop(&self, x: usize, y: usize, w: usize, h: usize) -> Self {
        let mut pixels = Vec::with_capacity(w * h);
        for row in self.pixels.chunks_exact(self.w).skip(y).take(h) {
            pixels.extend_from_slice(&row[x..x + w]);
        }
        Self { w, pixels }
    }

    /// Require one unambiguous, exact overlap, not a guessed best match.
    pub fn append(&mut self, next: &Self) -> Result<bool, &'static str> {
        let h = next.h();
        if next.w != self.w || h < 48 || h > self.h() {
            return Err("unstable");
        }
        let old = &self.pixels[self.pixels.len() - next.pixels.len()..];
        if old == next.pixels {
            return Ok(false);
        }
        let w = self.w;
        // KMP over whole scanlines keeps large blank areas linear in pixel count.
        let mut prefix = vec![0; h];
        let row = |i: usize| &next.pixels[i * w..(i + 1) * w];
        let extend = |mut n: usize, line: &[u32], prefix: &[usize]| {
            while n > 0 && row(n) != line {
                n = prefix[n - 1];
            }
            n + usize::from(row(n) == line)
        };
        for i in 1..h {
            prefix[i] = extend(prefix[i - 1], row(i), &prefix);
        }
        let mut overlap = 0;
        for line in old[w..].chunks_exact(w) {
            overlap = extend(overlap, line, &prefix);
        }
        let minimum = (h / 4).max(24);
        if overlap < minimum || prefix[overlap - 1] >= minimum {
            return Err("unstable");
        }
        let offset = h - overlap;
        let tail = &next.pixels[(h - offset) * w..];
        if self.pixels.len() + tail.len() > LIMIT || self.h() + offset > 32767 {
            return Err("limit");
        }
        self.pixels.extend_from_slice(tail);
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rows(from: u32, count: u32) -> Image {
        Image {
            w: 32,
            pixels: (from..from + count)
                .flat_map(|line| (0..32).map(move |x| line * 32 + x))
                .collect(),
        }
    }
    #[test]
    fn line_numbers_are_preserved_once() {
        let mut image = rows(0, 120);
        assert_eq!(image.append(&image.clone()), Ok(false));
        for start in [1, 17, 57, 145] {
            assert_eq!(image.append(&rows(start, 120)), Ok(true));
        }
        assert_eq!(image, rows(0, 265));
        assert_eq!(
            image.crop(4, 134, 4, 1).pixels,
            vec![4292, 4293, 4294, 4295]
        );
    }
    #[test]
    fn unreliable_scroll_does_not_change_the_preview() {
        let mut sticky = rows(12, 120);
        sticky.pixels[..320].copy_from_slice(&rows(0, 10).pixels);
        for next in [sticky, rows(106, 120), rows(121, 120)] {
            let mut image = rows(0, 120);
            assert_eq!(image.append(&next), Err("unstable"));
            assert_eq!(image, rows(0, 120));
        }
        let mut tiled = rows(0, 120);
        for p in &mut tiled.pixels {
            *p %= 256;
        }
        let mut shifted = tiled.clone();
        shifted.pixels.rotate_left(32);
        assert_eq!(tiled.append(&shifted), Err("unstable"));
    }
}
