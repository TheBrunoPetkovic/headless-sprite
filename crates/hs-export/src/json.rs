//! Sprite-sheet data in Aseprite's JSON layout (`--data`, `--format json-hash|json-array`).
//!
//! The text layout (indentation, one-line objects) mirrors what Aseprite writes so that diffs
//! against Aseprite output stay small. `meta.app` and `meta.version` name hsprite, not Aseprite.

use std::fmt::Write as _;

use hs_core::{BlendMode, Rgba, Sprite};

use crate::sheet::{PlacedFrame, Rect};

/// `--format`
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DataFormat {
    #[default]
    JsonHash,
    JsonArray,
}

impl DataFormat {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "json-hash" => Some(Self::JsonHash),
            "json-array" => Some(Self::JsonArray),
            _ => None,
        }
    }
}

/// A tag entry of `meta.frameTags`.
#[derive(Clone, Debug, PartialEq)]
pub struct JsonTag {
    pub name: String,
    pub from: usize,
    pub to: usize,
    pub direction: &'static str,
    pub repeat: u16,
    pub color: Rgba,
    pub data: Option<String>,
}

/// A layer entry of `meta.layers`.
#[derive(Clone, Debug, PartialEq)]
pub struct JsonLayer {
    pub name: String,
    pub group: Option<String>,
    /// `None` for groups.
    pub opacity: Option<u8>,
    pub blend_mode: Option<BlendMode>,
    pub color: Option<Rgba>,
    pub data: Option<String>,
}

/// A slice entry of `meta.slices`.
#[derive(Clone, Debug, PartialEq)]
pub struct JsonSlice {
    pub name: String,
    pub color: Rgba,
    pub data: Option<String>,
    pub keys: Vec<JsonSliceKey>,
}

/// One key of a slice.
#[derive(Clone, Debug, PartialEq)]
pub struct JsonSliceKey {
    pub frame: usize,
    pub bounds: Rect,
    pub center: Option<Rect>,
    pub pivot: Option<(i32, i32)>,
}

/// Everything in `meta`.
#[derive(Clone, Debug, Default)]
pub struct JsonMeta {
    /// File name of the sheet image (no directory).
    pub image: Option<String>,
    pub format: String,
    pub size: (u32, u32),
    pub scale: f64,
    pub frame_tags: Option<Vec<JsonTag>>,
    pub layers: Option<Vec<JsonLayer>>,
    pub slices: Option<Vec<JsonSlice>>,
}

/// Tags of `sprite`, with frame numbers shifted by `frame_offset` (for multi-file sheets).
pub fn json_tags(sprite: &Sprite, frame_offset: usize) -> Vec<JsonTag> {
    sprite
        .tags
        .iter()
        .map(|t| JsonTag {
            name: t.name.clone(),
            from: t.from + frame_offset,
            to: t.to + frame_offset,
            direction: t.direction.name(),
            repeat: t.repeat,
            color: t.color.unwrap_or(Rgba::new(0, 0, 0, 255)),
            data: t.data.clone(),
        })
        .collect()
}

/// Layers of `sprite` that pass `include` (normally: the ones that take part in the export).
pub fn json_layers(sprite: &Sprite, include: impl Fn(usize) -> bool) -> Vec<JsonLayer> {
    (0..sprite.layers.len())
        .filter(|&i| include(i))
        .map(|i| {
            let l = &sprite.layers[i];
            let group = l.parent.map(|p| sprite.layers[p].name.clone());
            let (opacity, blend_mode) = if l.is_group() {
                (None, None)
            } else {
                (Some(l.opacity), Some(l.blend_mode))
            };
            JsonLayer {
                name: l.name.clone(),
                group,
                opacity,
                blend_mode,
                color: l.color,
                data: l.data.clone(),
            }
        })
        .collect()
}

/// Slices of `sprite`, with coordinates multiplied by `scale`.
pub fn json_slices(sprite: &Sprite, scale: f64) -> Vec<JsonSlice> {
    let s = |v: i32| (v as f64 * scale).round() as i32;
    let su = |v: u32| (v as f64 * scale).round() as u32;
    sprite
        .slices
        .iter()
        .map(|sl| JsonSlice {
            name: sl.name.clone(),
            color: sl.color.unwrap_or(Rgba::new(0, 0, 255, 255)),
            data: sl.data.clone(),
            keys: sl
                .keys
                .iter()
                .map(|k| JsonSliceKey {
                    frame: k.frame,
                    bounds: Rect {
                        x: s(k.x),
                        y: s(k.y),
                        w: su(k.width),
                        h: su(k.height),
                    },
                    center: k.center.map(|(x, y, w, h)| Rect {
                        x: s(x),
                        y: s(y),
                        w: su(w),
                        h: su(h),
                    }),
                    pivot: k.pivot.map(|(x, y)| (s(x), s(y))),
                })
                .collect(),
        })
        .collect()
}

/// Aseprite's JSON name for a blend mode.
pub fn blend_mode_json_name(m: BlendMode) -> &'static str {
    match m {
        BlendMode::Normal => "normal",
        BlendMode::Multiply => "multiply",
        BlendMode::Screen => "screen",
        BlendMode::Overlay => "overlay",
        BlendMode::Darken => "darken",
        BlendMode::Lighten => "lighten",
        BlendMode::ColorDodge => "color_dodge",
        BlendMode::ColorBurn => "color_burn",
        BlendMode::HardLight => "hard_light",
        BlendMode::SoftLight => "soft_light",
        BlendMode::Difference => "difference",
        BlendMode::Exclusion => "exclusion",
        BlendMode::Hue => "hsl_hue",
        BlendMode::Saturation => "hsl_saturation",
        BlendMode::Color => "hsl_color",
        BlendMode::Luminosity => "hsl_luminosity",
        BlendMode::Addition => "addition",
        BlendMode::Subtract => "subtract",
        BlendMode::Divide => "divide",
    }
}

fn q(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".into())
}

fn hex8(c: Rgba) -> String {
    format!("#{:02x}{:02x}{:02x}{:02x}", c.r, c.g, c.b, c.a)
}

fn rect(r: Rect) -> String {
    format!(
        "{{ \"x\": {}, \"y\": {}, \"w\": {}, \"h\": {} }}",
        r.x, r.y, r.w, r.h
    )
}

/// Rect in the compact form Aseprite uses inside slices: `{"x": 1, "y": 2, "w": 3, "h": 4 }`.
fn slice_rect(r: Rect) -> String {
    format!(
        "{{\"x\": {}, \"y\": {}, \"w\": {}, \"h\": {} }}",
        r.x, r.y, r.w, r.h
    )
}

fn scale_text(scale: f64) -> String {
    if scale.fract() == 0.0 {
        format!("{}", scale as i64)
    } else {
        format!("{scale}")
    }
}

/// Serialises the sheet data.
pub fn write_json(frames: &[PlacedFrame], meta: &JsonMeta, format: DataFormat) -> String {
    let mut o = String::new();
    let array = format == DataFormat::JsonArray;
    o.push_str(if array {
        "{ \"frames\": [\n"
    } else {
        "{ \"frames\": {\n"
    });
    for (i, f) in frames.iter().enumerate() {
        if array {
            o.push_str("   {\n");
            let _ = writeln!(o, "    \"filename\": {},", q(&f.filename));
        } else {
            let _ = writeln!(o, "   {}: {{", q(&f.filename));
        }
        let _ = writeln!(o, "    \"frame\": {},", rect(f.frame));
        o.push_str("    \"rotated\": false,\n");
        let _ = writeln!(o, "    \"trimmed\": {},", f.trimmed);
        let _ = writeln!(o, "    \"spriteSourceSize\": {},", rect(f.sprite_source));
        let _ = writeln!(
            o,
            "    \"sourceSize\": {{ \"w\": {}, \"h\": {} }},",
            f.source_size.0, f.source_size.1
        );
        let _ = writeln!(o, "    \"duration\": {}", f.duration);
        o.push_str(if i + 1 < frames.len() {
            "   },\n"
        } else {
            "   }\n"
        });
    }
    o.push_str(if array { " ],\n" } else { " },\n" });

    o.push_str(" \"meta\": {\n");
    let _ = writeln!(
        o,
        "  \"app\": \"https://github.com/TheBrunoPetkovic/headless-sprite\","
    );
    let _ = writeln!(
        o,
        "  \"version\": \"hsprite {}\",",
        env!("CARGO_PKG_VERSION")
    );
    if let Some(image) = &meta.image {
        let _ = writeln!(o, "  \"image\": {},", q(image));
    }
    let _ = writeln!(o, "  \"format\": {},", q(&meta.format));
    let _ = writeln!(
        o,
        "  \"size\": {{ \"w\": {}, \"h\": {} }},",
        meta.size.0, meta.size.1
    );
    let mut sections: Vec<(&str, Vec<String>)> = Vec::new();
    if let Some(tags) = &meta.frame_tags {
        let lines = tags
            .iter()
            .map(|t| {
                let mut s = format!(
                    "{{ \"name\": {}, \"from\": {}, \"to\": {}, \"direction\": \"{}\"",
                    q(&t.name),
                    t.from,
                    t.to,
                    t.direction
                );
                if t.repeat > 0 {
                    let _ = write!(s, ", \"repeat\": \"{}\"", t.repeat);
                }
                let _ = write!(s, ", \"color\": \"{}\"", hex8(t.color));
                if let Some(d) = &t.data {
                    let _ = write!(s, ", \"data\": {}", q(d));
                }
                s.push_str(" }");
                s
            })
            .collect();
        sections.push(("frameTags", lines));
    }
    if let Some(layers) = &meta.layers {
        let lines = layers
            .iter()
            .map(|l| {
                let mut s = format!("{{ \"name\": {}", q(&l.name));
                if let Some(g) = &l.group {
                    let _ = write!(s, ", \"group\": {}", q(g));
                }
                if let Some(op) = l.opacity {
                    let _ = write!(s, ", \"opacity\": {op}");
                }
                if let Some(m) = l.blend_mode {
                    let _ = write!(s, ", \"blendMode\": \"{}\"", blend_mode_json_name(m));
                }
                if let Some(c) = l.color {
                    let _ = write!(s, ", \"color\": \"{}\"", hex8(c));
                }
                if let Some(d) = &l.data {
                    let _ = write!(s, ", \"data\": {}", q(d));
                }
                s.push_str(" }");
                s
            })
            .collect();
        sections.push(("layers", lines));
    }
    if let Some(slices) = &meta.slices {
        let lines = slices
            .iter()
            .map(|sl| {
                let mut s = format!(
                    "{{ \"name\": {}, \"color\": \"{}\"",
                    q(&sl.name),
                    hex8(sl.color)
                );
                if let Some(d) = &sl.data {
                    let _ = write!(s, ", \"data\": {}", q(d));
                }
                let keys: Vec<String> = sl
                    .keys
                    .iter()
                    .map(|key| {
                        let mut k = format!(
                            "{{ \"frame\": {}, \"bounds\": {}",
                            key.frame,
                            slice_rect(key.bounds)
                        );
                        if let Some(c) = key.center {
                            let _ = write!(k, ", \"center\": {}", slice_rect(c));
                        }
                        if let Some((x, y)) = key.pivot {
                            let _ = write!(k, ", \"pivot\": {{\"x\": {x}, \"y\": {y} }}");
                        }
                        k.push_str(" }");
                        k
                    })
                    .collect();
                let _ = write!(s, ", \"keys\": [{}] }}", keys.join(", "));
                s
            })
            .collect();
        sections.push(("slices", lines));
    }

    let scale_line = format!("  \"scale\": \"{}\"", scale_text(meta.scale));
    if sections.is_empty() {
        o.push_str(&scale_line);
        o.push('\n');
    } else {
        o.push_str(&scale_line);
        o.push_str(",\n");
        let n = sections.len();
        for (si, (name, lines)) in sections.into_iter().enumerate() {
            let _ = writeln!(o, "  \"{name}\": [");
            let count = lines.len();
            for (li, line) in lines.into_iter().enumerate() {
                let comma = if li + 1 < count { "," } else { "" };
                let _ = writeln!(o, "   {line}{comma}");
            }
            o.push_str(if si + 1 < n { "  ],\n" } else { "  ]\n" });
        }
    }
    o.push_str(" }\n}\n");
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(name: &str, x: i32) -> PlacedFrame {
        PlacedFrame {
            filename: name.into(),
            duration: 100,
            frame: Rect {
                x,
                y: 0,
                w: 1,
                h: 1,
            },
            trimmed: false,
            sprite_source: Rect {
                x: 0,
                y: 0,
                w: 1,
                h: 1,
            },
            source_size: (1, 1),
        }
    }

    #[test]
    fn hash_layout_matches_aseprite_text() {
        let meta = JsonMeta {
            image: Some("s.png".into()),
            format: "RGBA8888".into(),
            size: (2, 1),
            scale: 1.0,
            frame_tags: Some(vec![]),
            layers: Some(vec![JsonLayer {
                name: "Background".into(),
                group: None,
                opacity: Some(255),
                blend_mode: Some(BlendMode::Normal),
                color: None,
                data: None,
            }]),
            slices: Some(vec![]),
        };
        let text = write_json(
            &[frame("s 0.aseprite", 0), frame("s 1.aseprite", 1)],
            &meta,
            DataFormat::JsonHash,
        );
        let expected_tail = "  \"scale\": \"1\",\n  \"frameTags\": [\n  ],\n  \"layers\": [\n   { \"name\": \"Background\", \"opacity\": 255, \"blendMode\": \"normal\" }\n  ],\n  \"slices\": [\n  ]\n }\n}\n";
        assert!(text.ends_with(expected_tail), "{text}");
        assert!(text.starts_with("{ \"frames\": {\n   \"s 0.aseprite\": {\n    \"frame\": { \"x\": 0, \"y\": 0, \"w\": 1, \"h\": 1 },\n"));
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["frames"]["s 1.aseprite"]["frame"]["x"], 1);
    }

    #[test]
    fn array_is_valid_json_without_lists() {
        let meta = JsonMeta {
            format: "RGBA8888".into(),
            size: (1, 1),
            scale: 2.0,
            ..Default::default()
        };
        let text = write_json(&[frame("a.aseprite", 0)], &meta, DataFormat::JsonArray);
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["frames"][0]["filename"], "a.aseprite");
        assert_eq!(v["meta"]["scale"], "2");
        assert!(text.contains("  \"scale\": \"2\"\n }\n}\n"));
    }
}
