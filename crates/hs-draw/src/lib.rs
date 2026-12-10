//! Drawing primitives on [`hs_core::Image`].
//!
//! Every function takes the raw pixel bytes to draw (`px`), already encoded for the image's
//! color mode (see [`hs_core::Sprite::encode_color`]). Drawing replaces pixels; it does not
//! blend, like Aseprite's pencil. Coordinates outside the image are clipped.

use hs_core::{ColorMode, Image};

pub mod filters;

#[inline]
fn bpp(img: &Image) -> usize {
    img.mode.bytes_per_pixel()
}

/// The raw bytes of pixel (x, y), or `None` outside the image.
pub fn get(img: &Image, x: i32, y: i32) -> Option<&[u8]> {
    if x < 0 || y < 0 || x as u32 >= img.width || y as u32 >= img.height {
        return None;
    }
    let b = bpp(img);
    let i = (y as usize * img.width as usize + x as usize) * b;
    Some(&img.data[i..i + b])
}

/// Sets one pixel (ignored outside the image).
pub fn put(img: &mut Image, x: i32, y: i32, px: &[u8]) {
    if x < 0 || y < 0 || x as u32 >= img.width || y as u32 >= img.height {
        return;
    }
    let b = bpp(img);
    let i = (y as usize * img.width as usize + x as usize) * b;
    img.data[i..i + b].copy_from_slice(px);
}

/// A square brush of `size` pixels centered on (x, y) (size 1 = one pixel).
pub fn stamp(img: &mut Image, x: i32, y: i32, px: &[u8], size: u32) {
    let size = size.max(1) as i32;
    let off = (size - 1) / 2;
    for dy in 0..size {
        for dx in 0..size {
            put(img, x - off + dx, y - off + dy, px);
        }
    }
}

/// Bresenham line from (x0, y0) to (x1, y1), both ends included. Lines that leave the image
/// far behind are clipped first, so huge coordinates stay cheap (the clipped part may differ
/// by a pixel from an unclipped line; lines inside the margin are exact).
pub fn line(img: &mut Image, x0: i32, y0: i32, x1: i32, y1: i32, px: &[u8], size: u32) {
    let margin = i64::from(size.max(1)) + 2;
    let (w, h) = (i64::from(img.width), i64::from(img.height));
    let inside = |x: i32, y: i32| {
        let (x, y) = (i64::from(x), i64::from(y));
        x >= -margin && y >= -margin && x < w + margin && y < h + margin
    };
    let (a, b) = if inside(x0, y0) && inside(x1, y1) {
        ((x0, y0), (x1, y1))
    } else {
        match clip(
            (f64::from(x0), f64::from(y0)),
            (f64::from(x1), f64::from(y1)),
            (
                -margin as f64,
                -margin as f64,
                (w + margin) as f64,
                (h + margin) as f64,
            ),
        ) {
            Some((a, b)) => (a, b),
            None => return,
        }
    };
    for (x, y) in line_points(a.0, a.1, b.0, b.1) {
        stamp(img, x, y, px, size);
    }
}

/// Liang–Barsky clipping of a segment to a box; returns rounded endpoints.
fn clip(
    (x0, y0): (f64, f64),
    (x1, y1): (f64, f64),
    (xmin, ymin, xmax, ymax): (f64, f64, f64, f64),
) -> Option<((i32, i32), (i32, i32))> {
    let (dx, dy) = (x1 - x0, y1 - y0);
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for (p, q) in [
        (-dx, x0 - xmin),
        (dx, xmax - x0),
        (-dy, y0 - ymin),
        (dy, ymax - y0),
    ] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else {
            let r = q / p;
            if p < 0.0 {
                t0 = t0.max(r);
            } else {
                t1 = t1.min(r);
            }
        }
    }
    if t0 > t1 {
        return None;
    }
    let pt = |t: f64| ((x0 + t * dx).round() as i32, (y0 + t * dy).round() as i32);
    Some((pt(t0), pt(t1)))
}

/// Points of a Bresenham line, both ends included.
pub fn line_points(x0: i32, y0: i32, x1: i32, y1: i32) -> Vec<(i32, i32)> {
    let (x0, y0, x1, y1) = (i64::from(x0), i64::from(y0), i64::from(x1), i64::from(y1));
    let (dx, dy) = ((x1 - x0).abs(), -(y1 - y0).abs());
    let (sx, sy) = (if x0 < x1 { 1 } else { -1 }, if y0 < y1 { 1 } else { -1 });
    let (mut x, mut y, mut err) = (x0, y0, dx + dy);
    let mut out = Vec::with_capacity(((dx - dy) as usize + 1).min(1 << 20));
    loop {
        out.push((x as i32, y as i32));
        if x == x1 && y == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x += sx;
        }
        if e2 <= dx {
            err += dx;
            y += sy;
        }
    }
    out
}

/// Rows and columns of the box (x, y, w, h) that lie inside the image.
fn visible(
    img: &Image,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
) -> (std::ops::Range<i64>, std::ops::Range<i64>) {
    let (x, y) = (i64::from(x), i64::from(y));
    let xs = x.max(0)..(x + i64::from(w)).min(i64::from(img.width));
    let ys = y.max(0)..(y + i64::from(h)).min(i64::from(img.height));
    (xs, ys)
}

/// Rectangle with its top-left corner at (x, y).
pub fn rect(img: &mut Image, x: i32, y: i32, w: u32, h: u32, px: &[u8], filled: bool) {
    if w == 0 || h == 0 {
        return;
    }
    let (x0, y0) = (i64::from(x), i64::from(y));
    let (x1, y1) = (x0 + i64::from(w) - 1, y0 + i64::from(h) - 1);
    let (xs, ys) = visible(img, x, y, w, h);
    for yy in ys {
        for xx in xs.clone() {
            if filled || yy == y0 || yy == y1 || xx == x0 || xx == x1 {
                put(img, xx as i32, yy as i32, px);
            }
        }
    }
}

/// Ellipse inscribed in the rectangle (x, y, w, h).
pub fn ellipse(img: &mut Image, x: i32, y: i32, w: u32, h: u32, px: &[u8], filled: bool) {
    if w == 0 || h == 0 {
        return;
    }
    // Pixel centers inside the ellipse; the outline is the inside pixels with an outside
    // 4-neighbour. Exact pixel shapes may differ from Aseprite's ellipse tool.
    let (cx, cy) = (x as f64 + w as f64 / 2.0, y as f64 + h as f64 / 2.0);
    let (rx, ry) = (w as f64 / 2.0, h as f64 / 2.0);
    let inside = |px: i64, py: i64| {
        let dx = (px as f64 + 0.5 - cx) / rx;
        let dy = (py as f64 + 0.5 - cy) / ry;
        dx * dx + dy * dy <= 1.0 + 1e-9
    };
    let (xs, ys) = visible(img, x, y, w, h);
    for yy in ys {
        for xx in xs.clone() {
            if !inside(xx, yy) {
                continue;
            }
            let edge = !inside(xx - 1, yy)
                || !inside(xx + 1, yy)
                || !inside(xx, yy - 1)
                || !inside(xx, yy + 1);
            if filled || edge {
                put(img, xx as i32, yy as i32, px);
            }
        }
    }
}

/// Whether two pixels match within `tolerance` (largest channel difference; exact for
/// indexed images).
fn matches(img: &Image, a: &[u8], b: &[u8], tolerance: u8) -> bool {
    if img.mode == ColorMode::Indexed || tolerance == 0 {
        return a == b;
    }
    a.iter().zip(b).all(|(x, y)| x.abs_diff(*y) <= tolerance)
}

/// Paint bucket. `contiguous` fills the 4-connected area around (x, y); otherwise every
/// matching pixel of the image is replaced. Returns the number of pixels changed.
pub fn fill(img: &mut Image, x: i32, y: i32, px: &[u8], contiguous: bool, tolerance: u8) -> usize {
    let Some(target) = get(img, x, y).map(<[u8]>::to_vec) else {
        return 0;
    };
    if target == px {
        return 0;
    }
    let (w, h) = (img.width as i32, img.height as i32);
    let mut changed = 0;
    if !contiguous {
        for yy in 0..h {
            for xx in 0..w {
                if get(img, xx, yy).is_some_and(|p| matches(img, p, &target, tolerance)) {
                    put(img, xx, yy, px);
                    changed += 1;
                }
            }
        }
        return changed;
    }
    let mut seen = vec![false; (w * h) as usize];
    let mut stack = vec![(x, y)];
    while let Some((cx, cy)) = stack.pop() {
        if cx < 0 || cy < 0 || cx >= w || cy >= h {
            continue;
        }
        let i = (cy * w + cx) as usize;
        if seen[i] {
            continue;
        }
        seen[i] = true;
        if !get(img, cx, cy).is_some_and(|p| matches(img, p, &target, tolerance)) {
            continue;
        }
        put(img, cx, cy, px);
        changed += 1;
        stack.extend([(cx + 1, cy), (cx - 1, cy), (cx, cy + 1), (cx, cy - 1)]);
    }
    changed
}

/// Replaces every pixel equal to `from` with `to`. Returns the number changed.
pub fn replace_color(img: &mut Image, from: &[u8], to: &[u8]) -> usize {
    let b = bpp(img);
    let mut n = 0;
    for chunk in img.data.chunks_exact_mut(b) {
        if chunk == from {
            chunk.copy_from_slice(to);
            n += 1;
        }
    }
    n
}

/// Whether a pixel counts as empty (transparent) in this image.
pub fn is_empty_px(img: &Image, p: &[u8], transparent: &[u8]) -> bool {
    match img.mode {
        ColorMode::Rgba => p[3] == 0,
        ColorMode::Grayscale => p[1] == 0,
        ColorMode::Indexed => p == transparent,
    }
}

/// Draws a one-pixel outline around the shapes of the image: every empty pixel next to a
/// filled one becomes `px`. With `diagonal`, corners count as neighbours too.
pub fn outline(img: &mut Image, px: &[u8], transparent: &[u8], diagonal: bool) -> usize {
    let (w, h) = (img.width as i32, img.height as i32);
    let filled = |img: &Image, x: i32, y: i32| {
        get(img, x, y).is_some_and(|p| !is_empty_px(img, p, transparent))
    };
    let mut targets = Vec::new();
    for y in 0..h {
        for x in 0..w {
            if filled(img, x, y) {
                continue;
            }
            let mut n = [(1, 0), (-1, 0), (0, 1), (0, -1)].to_vec();
            if diagonal {
                n.extend([(1, 1), (1, -1), (-1, 1), (-1, -1)]);
            }
            if n.iter().any(|(dx, dy)| filled(img, x + dx, y + dy)) {
                targets.push((x, y));
            }
        }
    }
    for &(x, y) in &targets {
        put(img, x, y, px);
    }
    targets.len()
}

/// Recolors the filled pixels that touch an empty pixel (an outline drawn inside the shape).
/// Returns how many pixels changed.
pub fn outline_inside(img: &mut Image, px: &[u8], transparent: &[u8], diagonal: bool) -> usize {
    let (w, h) = (img.width as i32, img.height as i32);
    let empty = |img: &Image, x: i32, y: i32| {
        get(img, x, y).is_some_and(|p| is_empty_px(img, p, transparent))
    };
    let mut targets = Vec::new();
    for y in 0..h {
        for x in 0..w {
            if empty(img, x, y) {
                continue;
            }
            let mut n = [(1, 0), (-1, 0), (0, 1), (0, -1)].to_vec();
            if diagonal {
                n.extend([(1, 1), (1, -1), (-1, 1), (-1, -1)]);
            }
            if n.iter().any(|(dx, dy)| empty(img, x + dx, y + dy)) {
                targets.push((x, y));
            }
        }
    }
    for &(x, y) in &targets {
        put(img, x, y, px);
    }
    targets.len()
}

/// Rotates an image by 90° clockwise `quarter_turns` times.
pub fn rotate90(img: &Image, quarter_turns: u32) -> Image {
    let mut out = img.clone();
    for _ in 0..quarter_turns % 4 {
        let b = bpp(&out);
        let (w, h) = (out.width, out.height);
        let mut data = vec![0; out.data.len()];
        for y in 0..h {
            for x in 0..w {
                // (x, y) -> (h - 1 - y, x) in an image of size (h, w)
                let (nx, ny) = (h - 1 - y, x);
                let si = (y as usize * w as usize + x as usize) * b;
                let di = (ny as usize * h as usize + nx as usize) * b;
                data[di..di + b].copy_from_slice(&out.data[si..si + b]);
            }
        }
        out = Image {
            width: h,
            height: w,
            mode: out.mode,
            data,
        };
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const R: [u8; 4] = [255, 0, 0, 255];
    const T: [u8; 4] = [0, 0, 0, 0];

    fn img(w: u32, h: u32) -> Image {
        Image::new(w, h, ColorMode::Rgba)
    }

    fn count(img: &Image) -> usize {
        img.data
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[3] != 0)
            .count()
    }

    #[test]
    fn lines() {
        assert_eq!(
            line_points(0, 0, 3, 1),
            vec![(0, 0), (1, 0), (2, 1), (3, 1)]
        );
        assert_eq!(line_points(2, 2, 2, 2), vec![(2, 2)]);
        let mut i = img(5, 5);
        line(&mut i, 0, 0, 4, 4, &R, 1);
        assert_eq!(count(&i), 5);
        let mut i = img(5, 5);
        line(&mut i, 2, 0, 2, 4, &R, 3);
        assert_eq!(count(&i), 15);
    }

    #[test]
    fn rects_and_ellipses() {
        let mut i = img(6, 6);
        rect(&mut i, 1, 1, 4, 3, &R, false);
        assert_eq!(count(&i), 10);
        let mut i = img(6, 6);
        rect(&mut i, -2, -2, 4, 4, &R, true);
        assert_eq!(count(&i), 4, "clipped");
        let mut i = img(5, 5);
        ellipse(&mut i, 0, 0, 5, 5, &R, true);
        assert_eq!(count(&i), 21);
        let mut o = img(5, 5);
        ellipse(&mut o, 0, 0, 5, 5, &R, false);
        assert!(count(&o) < 21 && count(&o) >= 12);
        assert_eq!(get(&o, 2, 2).unwrap(), &T, "hollow");
    }

    #[test]
    fn bucket() {
        let mut i = img(5, 5);
        rect(&mut i, 0, 0, 5, 5, &R, false);
        assert_eq!(fill(&mut i, 2, 2, &[0, 255, 0, 255], true, 0), 9);
        assert_eq!(fill(&mut i, 0, 0, &[0, 0, 255, 255], false, 0), 16);
        assert_eq!(
            fill(&mut i, 0, 0, &[0, 0, 255, 255], true, 0),
            0,
            "same color"
        );
    }

    #[test]
    fn outline_and_replace() {
        let mut i = img(5, 5);
        put(&mut i, 2, 2, &R);
        assert_eq!(outline(&mut i, &[0, 0, 0, 255], &T, false), 4);
        let mut j = i.clone();
        // The 4 outline pixels plus the original one: the inside ring is the 4 outer pixels.
        assert_eq!(outline_inside(&mut j, &[9, 9, 9, 255], &T, false), 4);
        assert_eq!(replace_color(&mut i, &[0, 0, 0, 255], &R), 4);
        assert_eq!(count(&i), 5);
    }

    #[test]
    fn rotation() {
        let mut i = img(3, 2);
        put(&mut i, 0, 0, &R);
        let r = rotate90(&i, 1);
        assert_eq!((r.width, r.height), (2, 3));
        assert_eq!(get(&r, 1, 0).unwrap(), &R);
        assert_eq!(rotate90(&i, 4), i);
    }

    #[test]
    fn indexed_fill_is_exact() {
        let mut i = Image::new(3, 1, ColorMode::Indexed);
        put(&mut i, 1, 0, &[2]);
        assert_eq!(
            fill(&mut i, 0, 0, &[5], true, 255),
            1,
            "tolerance ignored for indices"
        );
    }
}
