//! Palettes, color conversion between modes, palette files and color quantization.

use std::sync::Arc;

use crate::{CelContent, ColorMode, CoreError, Image, Result, Rgba, Sprite};

/// Dithering used when reducing RGB colors to a palette.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Dither {
    #[default]
    None,
    /// Ordered dithering with a Bayer matrix of size 2, 4 or 8.
    Ordered(u8),
}

impl Rgba {
    /// Gray value used for RGB → grayscale (Rec. 709 luma weights).
    // TODO(corpus): confirm the weights Aseprite uses for color-mode conversion.
    pub fn luma(self) -> u8 {
        ((self.r as u32 * 2126 + self.g as u32 * 7152 + self.b as u32 * 722 + 5000) / 10000) as u8
    }

    /// Parses `#rgb`, `#rrggbb` or `#rrggbbaa` (the `#` is optional).
    pub fn from_hex(s: &str) -> Option<Rgba> {
        let h = s.trim().trim_start_matches('#');
        let byte = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok();
        match h.len() {
            3 => {
                let n = |i: usize| u8::from_str_radix(&h[i..i + 1], 16).ok().map(|v| v * 17);
                Some(Rgba::new(n(0)?, n(1)?, n(2)?, 255))
            }
            6 => Some(Rgba::new(byte(0)?, byte(2)?, byte(4)?, 255)),
            8 => Some(Rgba::new(byte(0)?, byte(2)?, byte(4)?, byte(6)?)),
            _ => None,
        }
    }
}

/// Index of the palette entry closest to `c` (squared distance over RGBA), skipping `skip`.
pub fn nearest_index(palette: &[Rgba], c: Rgba, skip: Option<u8>) -> u8 {
    let mut best = (u32::MAX, 0u8);
    for (i, p) in palette.iter().enumerate() {
        if Some(i as u8) == skip {
            continue;
        }
        let d = |a: u8, b: u8| (a as i32 - b as i32).pow(2) as u32;
        let dist = d(p.r, c.r) * 3 + d(p.g, c.g) * 4 + d(p.b, c.b) * 2 + d(p.a, c.a) * 3;
        if dist < best.0 {
            best = (dist, i as u8);
            if dist == 0 {
                break;
            }
        }
    }
    best.1
}

const BAYER8: [[u8; 8]; 8] = [
    [0, 32, 8, 40, 2, 34, 10, 42],
    [48, 16, 56, 24, 50, 18, 58, 26],
    [12, 44, 4, 36, 14, 46, 6, 38],
    [60, 28, 52, 20, 62, 30, 54, 22],
    [3, 35, 11, 43, 1, 33, 9, 41],
    [51, 19, 59, 27, 49, 17, 57, 25],
    [15, 47, 7, 39, 13, 45, 5, 37],
    [63, 31, 55, 23, 61, 29, 53, 21],
];

/// Threshold in [-0.5, 0.5) for pixel (x, y) of a Bayer matrix of size `n` (2, 4 or 8).
fn bayer(n: u8, x: u32, y: u32) -> f32 {
    let n = n.clamp(2, 8) as u32;
    // The top-left n×n block of the 8×8 matrix is an n×n Bayer matrix scaled by 64 / n².
    let v = BAYER8[(y % n) as usize][(x % n) as usize] as f32;
    let rank = v / (64 / (n * n)) as f32;
    (rank + 0.5) / (n * n) as f32 - 0.5
}

impl Sprite {
    /// Encodes an RGBA color as raw pixel bytes in this sprite's mode.
    pub fn encode_color(&self, c: Rgba) -> Vec<u8> {
        match self.color_mode {
            ColorMode::Rgba => vec![c.r, c.g, c.b, c.a],
            ColorMode::Grayscale => vec![c.luma(), c.a],
            ColorMode::Indexed => {
                if c.a == 0 {
                    vec![self.transparent_index]
                } else {
                    vec![nearest_index(
                        &self.palette,
                        c,
                        Some(self.transparent_index),
                    )]
                }
            }
        }
    }

    /// Decodes raw pixel bytes of this sprite's mode as RGBA (indexed: the transparent index
    /// is transparent).
    pub fn decode_color(&self, px: &[u8]) -> Rgba {
        match self.color_mode {
            ColorMode::Rgba => Rgba::new(px[0], px[1], px[2], px[3]),
            ColorMode::Grayscale => Rgba::new(px[0], px[0], px[0], px[1]),
            ColorMode::Indexed => {
                if px[0] == self.transparent_index {
                    Rgba::TRANSPARENT
                } else {
                    self.palette
                        .get(px[0] as usize)
                        .copied()
                        .unwrap_or(Rgba::TRANSPARENT)
                }
            }
        }
    }

    /// Every distinct visible color used by image cels and tiles (as RGBA).
    pub fn used_colors(&self) -> Vec<Rgba> {
        let mut set = std::collections::BTreeSet::new();
        let bpp = self.color_mode.bytes_per_pixel();
        let mut add = |img: &Image| {
            for px in img.data.chunks_exact(bpp) {
                let c = self.decode_color(px);
                if c.a > 0 {
                    set.insert((c.r, c.g, c.b, c.a));
                }
            }
        };
        for cel in self.cels.values() {
            if let CelContent::Image(img) = &cel.content {
                add(img);
            }
        }
        for ts in &self.tilesets {
            for t in &ts.tiles {
                add(t);
            }
        }
        set.into_iter()
            .map(|(r, g, b, a)| Rgba::new(r, g, b, a))
            .collect()
    }

    /// Converts every cel and tile to another color mode.
    ///
    /// RGB/grayscale → indexed uses the current palette (built from the used colors with
    /// median cut when the palette is empty) and the given dithering.
    pub fn convert_color_mode(&mut self, target: ColorMode, dither: Dither) -> Result<()> {
        if target == self.color_mode {
            return Ok(());
        }
        if target == ColorMode::Indexed && self.palette.is_empty() {
            let mut colors = self.used_colors();
            colors.retain(|c| c.a > 0);
            let mut pal = vec![Rgba::new(0, 0, 0, 0)];
            pal.extend(median_cut(&colors, 255));
            self.palette = pal;
            self.transparent_index = 0;
        }
        let source = self.clone();
        let mut encoder = Sprite::new(1, 1, target);
        encoder.palette = self.palette.clone();
        encoder.transparent_index = self.transparent_index;
        let mut out_sprite = self.clone();
        out_sprite.color_mode = target;
        let convert = |img: &Image, background: bool| -> Image {
            let mut data = Vec::with_capacity(
                img.width as usize * img.height as usize * target.bytes_per_pixel(),
            );
            let bpp = img.mode.bytes_per_pixel();
            for (i, px) in img.data.chunks_exact(bpp).enumerate() {
                let mut c = source.decode_color(px);
                if background && source.color_mode == ColorMode::Indexed {
                    c = source.palette.get(px[0] as usize).copied().unwrap_or(c);
                }
                let encoded = match (target, dither) {
                    (ColorMode::Indexed, Dither::Ordered(n)) if c.a > 0 => {
                        let (x, y) = (i as u32 % img.width, i as u32 / img.width);
                        let t = bayer(n, x, y) * 64.0;
                        let adj = |v: u8| (v as f32 + t).round().clamp(0.0, 255.0) as u8;
                        encoder.encode_color(Rgba::new(adj(c.r), adj(c.g), adj(c.b), c.a))
                    }
                    _ => encoder.encode_color(c),
                };
                data.extend_from_slice(&encoded);
            }
            Image {
                width: img.width,
                height: img.height,
                mode: target,
                data,
            }
        };
        for (&(l, _), cel) in out_sprite.cels.iter_mut() {
            if let CelContent::Image(img) = &mut cel.content {
                let bg = source.layers.get(l).is_some_and(|l| l.background);
                *img = Arc::new(convert(img, bg));
            }
        }
        for ts in &mut out_sprite.tilesets {
            for t in &mut ts.tiles {
                *t = Arc::new(convert(t, false));
            }
        }
        *self = out_sprite;
        Ok(())
    }
}

/// Reduces colors to at most `n` with the median-cut algorithm (deterministic).
pub fn median_cut(colors: &[Rgba], n: usize) -> Vec<Rgba> {
    if colors.len() <= n {
        return colors.to_vec();
    }
    let mut boxes: Vec<Vec<Rgba>> = vec![colors.to_vec()];
    while boxes.len() < n {
        // Split the box with the widest channel range.
        let (bi, ch, range) = boxes
            .iter()
            .enumerate()
            .filter(|(_, b)| b.len() > 1)
            .map(|(i, b)| {
                let r = |f: fn(&Rgba) -> u8| {
                    let (lo, hi) = b
                        .iter()
                        .map(f)
                        .fold((255u8, 0u8), |(lo, hi), v| (lo.min(v), hi.max(v)));
                    hi.saturating_sub(lo)
                };
                let ranges = [r(|c| c.r), r(|c| c.g), r(|c| c.b)];
                let (ch, range) = ranges
                    .iter()
                    .enumerate()
                    .max_by_key(|(_, v)| **v)
                    .map(|(c, v)| (c, *v))
                    .unwrap_or((0, 0));
                (i, ch, range)
            })
            .max_by_key(|(_, _, range)| *range)
            .unwrap_or((0, 0, 0));
        if range == 0 {
            break;
        }
        let mut b = boxes.swap_remove(bi);
        b.sort_by_key(|c| match ch {
            0 => (c.r, c.g, c.b),
            1 => (c.g, c.r, c.b),
            _ => (c.b, c.r, c.g),
        });
        let half = b.split_off(b.len() / 2);
        boxes.push(b);
        boxes.push(half);
    }
    let mut out: Vec<Rgba> = boxes
        .iter()
        .filter(|b| !b.is_empty())
        .map(|b| {
            let n = b.len() as u32;
            let sum = b.iter().fold([0u32; 4], |mut s, c| {
                s[0] += c.r as u32;
                s[1] += c.g as u32;
                s[2] += c.b as u32;
                s[3] += c.a as u32;
                s
            });
            Rgba::new(
                ((sum[0] + n / 2) / n) as u8,
                ((sum[1] + n / 2) / n) as u8,
                ((sum[2] + n / 2) / n) as u8,
                ((sum[3] + n / 2) / n) as u8,
            )
        })
        .collect();
    out.sort_by_key(|c| (c.luma(), c.r, c.g, c.b));
    out.dedup();
    out
}

/// Reads a palette file: GIMP `.gpl`, JASC `.pal`, plain `.hex`, or one hex color per line.
pub fn parse_palette(text: &str) -> Result<Vec<Rgba>> {
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    let bad = |msg: &str| CoreError::Parse(format!("palette: {msg}"));
    let mut out = Vec::new();
    if lines.first().is_some_and(|l| l.starts_with("GIMP Palette")) {
        for l in &lines[1..] {
            if l.is_empty()
                || l.starts_with('#')
                || l.contains(':') && !l.starts_with(|c: char| c.is_ascii_digit())
            {
                continue;
            }
            let nums: Vec<u8> = l
                .split_whitespace()
                .take(4)
                .map_while(|v| v.parse().ok())
                .collect();
            match nums.len() {
                3 => out.push(Rgba::new(nums[0], nums[1], nums[2], 255)),
                4 => out.push(Rgba::new(nums[0], nums[1], nums[2], nums[3])),
                _ => {}
            }
        }
    } else if lines.first().is_some_and(|l| *l == "JASC-PAL") {
        for l in lines.iter().skip(3) {
            let nums: Vec<u8> = l.split_whitespace().map_while(|v| v.parse().ok()).collect();
            if nums.len() >= 3 {
                out.push(Rgba::new(nums[0], nums[1], nums[2], 255));
            }
        }
    } else {
        for l in lines
            .iter()
            .filter(|l| !l.is_empty() && !l.starts_with(';'))
        {
            out.push(Rgba::from_hex(l).ok_or_else(|| bad(&format!("cannot read color '{l}'")))?);
        }
    }
    if out.is_empty() {
        return Err(bad("no colors found"));
    }
    if out.len() > 256 {
        return Err(bad("more than 256 colors"));
    }
    Ok(out)
}

/// Writes a GIMP `.gpl` palette (alpha as a fourth column when any color is translucent).
pub fn palette_to_gpl(colors: &[Rgba], name: &str) -> String {
    let alpha = colors.iter().any(|c| c.a != 255);
    let mut s = format!("GIMP Palette\nName: {name}\nColumns: 8\n#\n");
    for c in colors {
        if alpha {
            s.push_str(&format!(
                "{:3} {:3} {:3} {:3}\t{}\n",
                c.r,
                c.g,
                c.b,
                c.a,
                c.to_hex()
            ));
        } else {
            s.push_str(&format!("{:3} {:3} {:3}\t{}\n", c.r, c.g, c.b, c.to_hex()));
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Layer, LayerKind};

    #[test]
    fn hex_and_files() {
        assert_eq!(Rgba::from_hex("#f00"), Some(Rgba::new(255, 0, 0, 255)));
        assert_eq!(Rgba::from_hex("00ff0080"), Some(Rgba::new(0, 255, 0, 128)));
        let gpl = "GIMP Palette\nName: x\nColumns: 4\n#\n255 0 0 red\n 0 0 255\tblue\n";
        assert_eq!(
            parse_palette(gpl).unwrap(),
            vec![Rgba::new(255, 0, 0, 255), Rgba::new(0, 0, 255, 255)]
        );
        let jasc = "JASC-PAL\n0100\n2\n1 2 3\n4 5 6\n";
        assert_eq!(parse_palette(jasc).unwrap().len(), 2);
        assert_eq!(parse_palette("ff0000\n00ff00\n").unwrap().len(), 2);
        let round = parse_palette(&palette_to_gpl(&[Rgba::new(1, 2, 3, 4)], "t")).unwrap();
        assert_eq!(round, vec![Rgba::new(1, 2, 3, 4)]);
        assert!(parse_palette("nonsense").is_err());
    }

    #[test]
    fn median_cut_limits_colors() {
        let colors: Vec<_> = (0..=255u8)
            .map(|v| Rgba::new(v, 255 - v, v / 2, 255))
            .collect();
        let p = median_cut(&colors, 16);
        assert!(p.len() <= 16 && p.len() >= 8, "{}", p.len());
    }

    #[test]
    fn rgb_to_indexed_and_back() {
        let mut s = Sprite::new(2, 1, ColorMode::Rgba);
        s.layers.push(Layer::new("l", LayerKind::Image));
        let img = Image::from_raw(2, 1, ColorMode::Rgba, vec![250, 0, 0, 255, 0, 0, 0, 0]).unwrap();
        s.set_cel_image(0, 0, img, 0, 0).unwrap();
        s.palette = vec![
            Rgba::new(0, 0, 0, 0),
            Rgba::new(255, 0, 0, 255),
            Rgba::new(0, 0, 255, 255),
        ];
        s.convert_color_mode(ColorMode::Indexed, Dither::None)
            .unwrap();
        let CelContent::Image(img) = &s.cel(0, 0).unwrap().content else {
            panic!()
        };
        assert_eq!(img.data, vec![1, 0]);
        s.convert_color_mode(ColorMode::Grayscale, Dither::None)
            .unwrap();
        let CelContent::Image(img) = &s.cel(0, 0).unwrap().content else {
            panic!()
        };
        assert_eq!(img.data, vec![Rgba::new(255, 0, 0, 255).luma(), 255, 0, 0]);
    }

    #[test]
    fn auto_palette_when_empty() {
        let mut s = Sprite::new(1, 1, ColorMode::Rgba);
        s.layers.push(Layer::new("l", LayerKind::Image));
        let img = Image::from_raw(1, 1, ColorMode::Rgba, vec![10, 20, 30, 255]).unwrap();
        s.set_cel_image(0, 0, img, 0, 0).unwrap();
        s.convert_color_mode(ColorMode::Indexed, Dither::Ordered(4))
            .unwrap();
        assert_eq!(s.palette.len(), 2);
        assert_eq!(s.transparent_index, 0);
    }

    #[test]
    fn bayer_thresholds_are_centered() {
        for n in [2u8, 4, 8] {
            let sum: f32 = (0..n as u32)
                .flat_map(|y| (0..n as u32).map(move |x| bayer(n, x, y)))
                .sum();
            assert!(sum.abs() < 1e-3, "{n}: {sum}");
        }
    }
}
