//! Color filters on straight RGBA pixels: hue/saturation, brightness/contrast and convolution.
//!
//! These are our own textbook formulas and kernels. They are not compared against Aseprite's
//! filters, so results are close in spirit but not pixel-identical.

use hs_core::Rgba;

/// Which pixels a filter may change (`true` = change), row-major, or `None` for all.
pub type Mask<'a> = Option<&'a [bool]>;

fn allowed(mask: Mask<'_>, i: usize) -> bool {
    mask.is_none_or(|m| m.get(i).copied().unwrap_or(false))
}

/// Moves `v` (0..=1) towards 0 (`amount` < 0) or 1 (`amount` > 0); `amount` in -1..=1.
fn push(v: f32, amount: f32) -> f32 {
    if amount < 0.0 {
        v * (1.0 + amount)
    } else {
        v + (1.0 - v) * amount
    }
}

fn to_hsl(c: Rgba) -> (f32, f32, f32) {
    let (r, g, b) = (c.r as f32 / 255.0, c.g as f32 / 255.0, c.b as f32 / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    let d = max - min;
    if d == 0.0 {
        return (0.0, 0.0, l);
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs());
    let h = if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    } * 60.0;
    (h, s.clamp(0.0, 1.0), l)
}

fn from_hsl(h: f32, s: f32, l: f32, a: u8) -> Rgba {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = h.rem_euclid(360.0) / 60.0;
    let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
    let (r, g, b) = match hp as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    let q = |v: f32| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    Rgba::new(q(r), q(g), q(b), a)
}

/// Shifts hue by `hue` degrees and pushes saturation, lightness and alpha by -100..=100 percent.
pub fn hue_saturation(
    px: &mut [Rgba],
    mask: Mask<'_>,
    hue: f32,
    saturation: f32,
    lightness: f32,
    alpha: f32,
) {
    let (s_amt, l_amt, a_amt) = (
        (saturation / 100.0).clamp(-1.0, 1.0),
        (lightness / 100.0).clamp(-1.0, 1.0),
        (alpha / 100.0).clamp(-1.0, 1.0),
    );
    for (i, p) in px.iter_mut().enumerate() {
        if p.a == 0 || !allowed(mask, i) {
            continue;
        }
        let (h, s, l) = to_hsl(*p);
        let a = (push(p.a as f32 / 255.0, a_amt) * 255.0).round() as u8;
        *p = from_hsl(h + hue, push(s, s_amt), push(l, l_amt), a);
    }
}

/// Brightness and contrast, each -100..=100.
pub fn brightness_contrast(px: &mut [Rgba], mask: Mask<'_>, brightness: f32, contrast: f32) {
    let b = (brightness / 100.0).clamp(-1.0, 1.0);
    // Contrast slope: 0 at -100, 1 at 0, steep near +100.
    let c = (contrast / 100.0).clamp(-1.0, 0.99);
    let slope = ((c + 1.0) * std::f32::consts::FRAC_PI_4).tan();
    let f = |v: u8| {
        let v = v as f32 / 255.0 + b;
        (((v - 0.5) * slope + 0.5) * 255.0)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    for (i, p) in px.iter_mut().enumerate() {
        if p.a == 0 || !allowed(mask, i) {
            continue;
        }
        *p = Rgba::new(f(p.r), f(p.g), f(p.b), p.a);
    }
}

/// A convolution kernel: `w`×`h` weights, divided by `div`, plus `bias` (0..=255 scale).
#[derive(Clone, Debug, PartialEq)]
pub struct Kernel {
    pub w: usize,
    pub h: usize,
    pub weights: Vec<f32>,
    pub div: f32,
    pub bias: f32,
}

impl Kernel {
    fn new(w: usize, h: usize, weights: Vec<f32>, bias: f32) -> Kernel {
        let sum: f32 = weights.iter().sum();
        let div = if sum.abs() < f32::EPSILON { 1.0 } else { sum };
        Kernel {
            w,
            h,
            weights,
            div,
            bias,
        }
    }

    fn filled(w: usize, h: usize, f: impl Fn(usize, usize) -> f32, bias: f32) -> Kernel {
        let weights = (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .map(|(x, y)| f(x, y))
            .collect();
        Kernel::new(w, h, weights, bias)
    }

    fn sharpen(n: usize) -> Kernel {
        let c = n / 2;
        Kernel::filled(
            n,
            n,
            |x, y| {
                if x == c && y == c {
                    (n * n) as f32
                } else {
                    -1.0
                }
            },
            0.0,
        )
    }

    /// A box blur `w`×`h` anchored so that the kernel trails to the left or top.
    fn trail(w: usize, h: usize) -> Kernel {
        Kernel::filled(
            w,
            h,
            |x, y| {
                let fx = if w > h { (x + 1) as f32 } else { 1.0 };
                let fy = if h > w { (y + 1) as f32 } else { 1.0 };
                fx * fy
            },
            0.0,
        )
    }

    /// The kernels hsprite knows by the names Aseprite's `ConvolutionMatrix{fromResource}` uses.
    /// The weights are our own standard choices.
    pub fn named(name: &str) -> Option<Kernel> {
        let k = |w, h, v: &[f32], bias| Kernel::new(w, h, v.to_vec(), bias);
        Some(match name {
            "blur-3x3" => k(3, 3, &[1., 2., 1., 2., 4., 2., 1., 2., 1.], 0.0),
            "blur-3x3-hard" => Kernel::filled(3, 3, |_, _| 1.0, 0.0),
            "blur-5x5" => Kernel::filled(5, 5, |_, _| 1.0, 0.0),
            "blur-7x7" => Kernel::filled(7, 7, |_, _| 1.0, 0.0),
            "blur-9x9" => Kernel::filled(9, 9, |_, _| 1.0, 0.0),
            "blur-17x17" => Kernel::filled(17, 17, |_, _| 1.0, 0.0),
            "blur-5x3-left" => Kernel::trail(5, 3),
            "blur-17x3-left" => Kernel::trail(17, 3),
            "blur-3x17-top" => Kernel::trail(3, 17),
            "blur-5x5-diagonal(\\)" => Kernel::filled(5, 5, |x, y| (x == y) as u8 as f32, 0.0),
            "blur-5x5-diagonal(/)" => Kernel::filled(5, 5, |x, y| (x + y == 4) as u8 as f32, 0.0),
            "sharpen-3x3" => Kernel::sharpen(3),
            "sharpen-5x5" => Kernel::sharpen(5),
            "sharpen-7x7" => Kernel::sharpen(7),
            "edges-find" => k(3, 3, &[-1., -1., -1., -1., 8., -1., -1., -1., -1.], 0.0),
            "edges-find-horizontal" => k(3, 3, &[-1., -2., -1., 0., 0., 0., 1., 2., 1.], 0.0),
            "edges-find-vertical" => k(3, 3, &[-1., 0., 1., -2., 0., 2., -1., 0., 1.], 0.0),
            "misc-contour" => k(3, 3, &[-1., -1., -1., -1., 8., -1., -1., -1., -1.], 255.0),
            "misc-emboss" => k(3, 3, &[-2., -1., 0., -1., 1., 1., 0., 1., 2.], 0.0),
            "misc-texturize" => k(3, 3, &[0., -1., 0., -1., 5., -1., 0., 1., 0.], 0.0),
            "misc-marmolize" => k(3, 3, &[1., -2., 1., -2., 5., -2., 1., -2., 1.], 0.0),
            "misc-rock" => k(3, 3, &[-1., 0., 0., 0., 2., 0., 0., 0., 0.], 0.0),
            "misc-rock-edges" => k(3, 3, &[-1., -1., 0., -1., 3., 0., 0., 0., 1.], 64.0),
            _ => return None,
        })
    }
}

/// Every name [`Kernel::named`] knows.
pub const KERNEL_NAMES: &[&str] = &[
    "blur-3x3",
    "blur-3x3-hard",
    "blur-5x5",
    "blur-7x7",
    "blur-9x9",
    "blur-17x17",
    "blur-5x3-left",
    "blur-17x3-left",
    "blur-3x17-top",
    "blur-5x5-diagonal(\\)",
    "blur-5x5-diagonal(/)",
    "sharpen-3x3",
    "sharpen-5x5",
    "sharpen-7x7",
    "edges-find",
    "edges-find-horizontal",
    "edges-find-vertical",
    "misc-contour",
    "misc-emboss",
    "misc-texturize",
    "misc-marmolize",
    "misc-rock",
    "misc-rock-edges",
];

/// Convolves a `w`×`h` image. Color channels are weighted by alpha so transparent pixels don't
/// bleed black; samples outside the image repeat the nearest edge pixel. Only opaque-ish pixels
/// (alpha > 0) inside the mask change.
pub fn convolve(px: &mut [Rgba], w: u32, h: u32, mask: Mask<'_>, k: &Kernel) {
    let (w, h) = (w as i64, h as i64);
    if px.len() as i64 != w * h || w == 0 || h == 0 {
        return;
    }
    let src = px.to_vec();
    let (cx, cy) = ((k.w / 2) as i64, (k.h / 2) as i64);
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) as usize;
            if src[i].a == 0 || !allowed(mask, i) {
                continue;
            }
            let (mut r, mut g, mut b, mut wa) = (0f32, 0f32, 0f32, 0f32);
            for ky in 0..k.h as i64 {
                for kx in 0..k.w as i64 {
                    let wt = k.weights[(ky as usize) * k.w + kx as usize];
                    if wt == 0.0 {
                        continue;
                    }
                    let sx = (x + kx - cx).clamp(0, w - 1);
                    let sy = (y + ky - cy).clamp(0, h - 1);
                    let s = src[(sy * w + sx) as usize];
                    let a = s.a as f32 / 255.0;
                    r += wt * s.r as f32 * a;
                    g += wt * s.g as f32 * a;
                    b += wt * s.b as f32 * a;
                    wa += wt * a;
                }
            }
            // Normalise by the alpha-weighted sum for blurs; signed kernels use the divisor.
            let norm = if k.weights.iter().all(|v| *v >= 0.0) && wa > f32::EPSILON {
                wa
            } else {
                k.div
            };
            let q = |v: f32| (v / norm + k.bias).round().clamp(0.0, 255.0) as u8;
            px[i] = Rgba::new(q(r), q(g), q(b), src[i].a);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kernel_name_resolves() {
        for n in KERNEL_NAMES {
            let k = Kernel::named(n).unwrap();
            assert_eq!(k.weights.len(), k.w * k.h, "{n}");
        }
        assert!(Kernel::named("nope").is_none());
    }

    #[test]
    fn blur_keeps_flat_colors_and_softens_edges() {
        let red = Rgba::new(200, 0, 0, 255);
        let mut px = vec![red; 16];
        convolve(&mut px, 4, 4, None, &Kernel::named("blur-3x3").unwrap());
        assert!(px.iter().all(|p| *p == red));
        let mut px = vec![Rgba::new(0, 0, 0, 255); 9];
        px[4] = Rgba::new(255, 255, 255, 255);
        convolve(&mut px, 3, 3, None, &Kernel::named("blur-3x3").unwrap());
        assert!(px[4].r < 255 && px[0].r > 0);
    }

    #[test]
    fn hue_and_brightness_respect_the_mask() {
        let mut px = vec![Rgba::new(255, 0, 0, 255); 2];
        hue_saturation(&mut px, Some(&[true, false]), 120.0, 0.0, 0.0, 0.0);
        assert_eq!(px[0], Rgba::new(0, 255, 0, 255));
        assert_eq!(px[1], Rgba::new(255, 0, 0, 255));
        let mut px = vec![Rgba::new(100, 100, 100, 255)];
        brightness_contrast(&mut px, None, 20.0, 0.0);
        assert_eq!(px[0].r, 151);
        let mut px = vec![Rgba::new(100, 100, 100, 255)];
        brightness_contrast(&mut px, None, 0.0, 0.0);
        assert_eq!(px[0].r, 100);
    }
}
