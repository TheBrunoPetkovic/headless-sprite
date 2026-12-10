use hs_core::Rgba;

/// A non-premultiplied RGBA8 image, the output of rendering.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RgbaImage {
    pub width: u32,
    pub height: u32,
    /// `width * height * 4` bytes, row-major.
    pub data: Vec<u8>,
}

impl RgbaImage {
    /// A fully transparent image.
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            data: vec![0; width as usize * height as usize * 4],
        }
    }

    #[inline]
    fn offset(&self, x: u32, y: u32) -> usize {
        (y as usize * self.width as usize + x as usize) * 4
    }

    #[inline]
    pub fn get(&self, x: u32, y: u32) -> Rgba {
        let i = self.offset(x, y);
        Rgba::new(
            self.data[i],
            self.data[i + 1],
            self.data[i + 2],
            self.data[i + 3],
        )
    }

    #[inline]
    pub fn put(&mut self, x: u32, y: u32, c: Rgba) {
        let i = self.offset(x, y);
        self.data[i..i + 4].copy_from_slice(&[c.r, c.g, c.b, c.a]);
    }

    /// True when every pixel is fully transparent.
    pub fn is_empty(&self) -> bool {
        self.data.as_chunks::<4>().0.iter().all(|p| p[3] == 0)
    }

    /// Bounding box `(x, y, w, h)` of non-transparent pixels, or `None` if empty.
    pub fn opaque_bounds(&self) -> Option<(u32, u32, u32, u32)> {
        let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
        for y in 0..self.height {
            for x in 0..self.width {
                if self.data[self.offset(x, y) + 3] != 0 {
                    x0 = x0.min(x);
                    y0 = y0.min(y);
                    x1 = x1.max(x);
                    y1 = y1.max(y);
                }
            }
        }
        (x0 != u32::MAX).then(|| (x0, y0, x1 - x0 + 1, y1 - y0 + 1))
    }

    /// Copies a rectangle; parts outside the image become transparent.
    pub fn crop(&self, x: i32, y: i32, width: u32, height: u32) -> RgbaImage {
        let mut out = RgbaImage::new(width, height);
        for dy in 0..height {
            for dx in 0..width {
                let (sx, sy) = (x + dx as i32, y + dy as i32);
                if sx >= 0 && sy >= 0 && (sx as u32) < self.width && (sy as u32) < self.height {
                    out.put(dx, dy, self.get(sx as u32, sy as u32));
                }
            }
        }
        out
    }

    /// Nearest-neighbour resize by a factor (pixel art stays sharp).
    pub fn scale(&self, factor: f64) -> RgbaImage {
        if factor == 1.0 {
            return self.clone();
        }
        let w = ((self.width as f64 * factor).round() as u32).max(1);
        let h = ((self.height as f64 * factor).round() as u32).max(1);
        let mut out = RgbaImage::new(w, h);
        for y in 0..h {
            let sy = ((y as f64 / factor) as u32).min(self.height.saturating_sub(1));
            for x in 0..w {
                let sx = ((x as f64 / factor) as u32).min(self.width.saturating_sub(1));
                out.put(x, y, self.get(sx, sy));
            }
        }
        out
    }
}
