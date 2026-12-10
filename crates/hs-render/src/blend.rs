use hs_core::{BlendMode, Rgba};

/// Rounded 8-bit multiply: `a * b / 255`.
#[inline]
pub fn mul_un8(a: u8, b: u8) -> u8 {
    let t = a as u32 * b as u32 + 0x80;
    (((t >> 8) + t) >> 8) as u8
}

/// Composites `src` over `dst` with the given extra `opacity` and blend `mode`.
///
/// Colors are non-premultiplied. The result follows the W3C general formula:
/// the blended color is mixed with the source by the backdrop's alpha, then composited
/// source-over.
pub fn blend_pixel(dst: Rgba, src: Rgba, opacity: u8, mode: BlendMode) -> Rgba {
    let sa8 = mul_un8(src.a, opacity);
    if sa8 == 0 {
        return dst;
    }
    if dst.a == 0 {
        return Rgba::new(src.r, src.g, src.b, sa8);
    }
    if sa8 == 255 && mode == BlendMode::Normal {
        return Rgba::new(src.r, src.g, src.b, 255);
    }

    let sa = sa8 as f32 / 255.0;
    let ba = dst.a as f32 / 255.0;
    let s = [src.r, src.g, src.b].map(|c| c as f32 / 255.0);
    let b = [dst.r, dst.g, dst.b].map(|c| c as f32 / 255.0);

    let mixed = blend_rgb(mode, b, s);
    let ra = sa + ba * (1.0 - sa);
    let mut out = [0u8; 3];
    for i in 0..3 {
        let cs = (1.0 - ba) * s[i] + ba * mixed[i];
        let c = (sa * cs + ba * (1.0 - sa) * b[i]) / ra;
        out[i] = to_u8(c);
    }
    Rgba::new(out[0], out[1], out[2], to_u8(ra))
}

#[inline]
fn to_u8(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

fn blend_rgb(mode: BlendMode, b: [f32; 3], s: [f32; 3]) -> [f32; 3] {
    let sep = |f: fn(f32, f32) -> f32| [f(b[0], s[0]), f(b[1], s[1]), f(b[2], s[2])];
    match mode {
        BlendMode::Normal => s,
        BlendMode::Multiply => sep(multiply),
        BlendMode::Screen => sep(screen),
        BlendMode::Overlay => sep(|b, s| hard_light(s, b)),
        BlendMode::Darken => sep(f32::min),
        BlendMode::Lighten => sep(f32::max),
        BlendMode::ColorDodge => sep(color_dodge),
        BlendMode::ColorBurn => sep(color_burn),
        BlendMode::HardLight => sep(hard_light),
        BlendMode::SoftLight => sep(soft_light),
        BlendMode::Difference => sep(|b, s| (b - s).abs()),
        BlendMode::Exclusion => sep(|b, s| b + s - 2.0 * b * s),
        BlendMode::Addition => sep(|b, s| (b + s).min(1.0)),
        BlendMode::Subtract => sep(|b, s| (b - s).max(0.0)),
        BlendMode::Divide => sep(divide),
        BlendMode::Hue => set_lum(set_sat(s, sat(b)), lum(b)),
        BlendMode::Saturation => set_lum(set_sat(b, sat(s)), lum(b)),
        BlendMode::Color => set_lum(s, lum(b)),
        BlendMode::Luminosity => set_lum(b, lum(s)),
    }
}

fn multiply(b: f32, s: f32) -> f32 {
    b * s
}

fn screen(b: f32, s: f32) -> f32 {
    b + s - b * s
}

fn hard_light(b: f32, s: f32) -> f32 {
    if s <= 0.5 {
        multiply(b, 2.0 * s)
    } else {
        screen(b, 2.0 * s - 1.0)
    }
}

fn color_dodge(b: f32, s: f32) -> f32 {
    if b == 0.0 {
        0.0
    } else if s >= 1.0 {
        1.0
    } else {
        (b / (1.0 - s)).min(1.0)
    }
}

fn color_burn(b: f32, s: f32) -> f32 {
    if b >= 1.0 {
        1.0
    } else if s <= 0.0 {
        0.0
    } else {
        1.0 - ((1.0 - b) / s).min(1.0)
    }
}

fn soft_light(b: f32, s: f32) -> f32 {
    if s <= 0.5 {
        b - (1.0 - 2.0 * s) * b * (1.0 - b)
    } else {
        let d = if b <= 0.25 {
            ((16.0 * b - 12.0) * b + 4.0) * b
        } else {
            b.sqrt()
        };
        b + (2.0 * s - 1.0) * (d - b)
    }
}

fn divide(b: f32, s: f32) -> f32 {
    if b <= 0.0 {
        0.0
    } else if s <= 0.0 {
        1.0
    } else {
        (b / s).min(1.0)
    }
}

fn lum(c: [f32; 3]) -> f32 {
    0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]
}

fn clip_color(c: [f32; 3]) -> [f32; 3] {
    let l = lum(c);
    let n = c[0].min(c[1]).min(c[2]);
    let x = c[0].max(c[1]).max(c[2]);
    let mut out = c;
    if n < 0.0 && l - n > 0.0 {
        out = out.map(|v| l + (v - l) * l / (l - n));
    }
    if x > 1.0 && x - l > 0.0 {
        out = out.map(|v| l + (v - l) * (1.0 - l) / (x - l));
    }
    out
}

fn set_lum(c: [f32; 3], l: f32) -> [f32; 3] {
    let d = l - lum(c);
    clip_color(c.map(|v| v + d))
}

fn sat(c: [f32; 3]) -> f32 {
    c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2])
}

fn set_sat(c: [f32; 3], s: f32) -> [f32; 3] {
    let max = c[0].max(c[1]).max(c[2]);
    let min = c[0].min(c[1]).min(c[2]);
    if max <= min {
        return [0.0; 3];
    }
    c.map(|v| {
        if v == max {
            s
        } else if v == min {
            0.0
        } else {
            (v - min) * s / (max - min)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Rgba = Rgba::new(255, 0, 0, 255);
    const BLUE: Rgba = Rgba::new(0, 0, 255, 255);
    const GRAY: Rgba = Rgba::new(128, 128, 128, 255);
    const WHITE: Rgba = Rgba::new(255, 255, 255, 255);

    #[test]
    fn mul_un8_is_rounded() {
        assert_eq!(mul_un8(255, 255), 255);
        assert_eq!(mul_un8(255, 0), 0);
        assert_eq!(mul_un8(128, 255), 128);
        assert_eq!(mul_un8(128, 128), 64);
    }

    #[test]
    fn normal_over_transparent_keeps_source() {
        let c = Rgba::new(10, 20, 30, 200);
        assert_eq!(blend_pixel(Rgba::TRANSPARENT, c, 255, BlendMode::Normal), c);
    }

    #[test]
    fn opacity_scales_alpha_over_transparent() {
        let out = blend_pixel(Rgba::TRANSPARENT, RED, 128, BlendMode::Multiply);
        assert_eq!(out, Rgba::new(255, 0, 0, 128));
    }

    #[test]
    fn half_normal_mixes() {
        let out = blend_pixel(BLUE, RED, 128, BlendMode::Normal);
        assert_eq!(out, Rgba::new(128, 0, 127, 255));
    }

    #[test]
    fn transparent_source_is_noop() {
        assert_eq!(
            blend_pixel(BLUE, Rgba::TRANSPARENT, 255, BlendMode::Screen),
            BLUE
        );
    }

    #[test]
    fn separable_modes_on_opaque() {
        assert_eq!(blend_pixel(GRAY, WHITE, 255, BlendMode::Multiply), GRAY);
        assert_eq!(blend_pixel(GRAY, WHITE, 255, BlendMode::Screen), WHITE);
        assert_eq!(
            blend_pixel(RED, BLUE, 255, BlendMode::Addition),
            Rgba::new(255, 0, 255, 255)
        );
        assert_eq!(
            blend_pixel(WHITE, RED, 255, BlendMode::Subtract),
            Rgba::new(0, 255, 255, 255)
        );
        assert_eq!(
            blend_pixel(WHITE, RED, 255, BlendMode::Difference),
            Rgba::new(0, 255, 255, 255)
        );
        assert_eq!(blend_pixel(GRAY, GRAY, 255, BlendMode::Darken), GRAY);
    }

    #[test]
    fn luminosity_of_white_on_red_is_light() {
        let out = blend_pixel(RED, WHITE, 255, BlendMode::Luminosity);
        assert_eq!(out, WHITE);
    }

    #[test]
    fn every_mode_is_identity_on_transparent_backdrop() {
        let c = Rgba::new(40, 90, 200, 255);
        for mode in BlendMode::ALL {
            assert_eq!(blend_pixel(Rgba::TRANSPARENT, c, 255, mode), c, "{mode:?}");
        }
    }
}
