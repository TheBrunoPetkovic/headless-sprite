//! `hsprite info <file> [--json]`

use hs_core::{LayerKind, Sprite};
use serde_json::{Value, json};

use crate::{CliError, CliResult};

pub fn run(args: &[String]) -> CliResult {
    let mut file = None;
    let mut as_json = false;
    for a in args {
        match a.as_str() {
            "--json" => as_json = true,
            s if s.starts_with('-') => return Err(CliError::usage(format!("unknown option {s}"))),
            s => file = Some(s.to_string()),
        }
    }
    let file = file.ok_or_else(|| CliError::usage("info: missing <file>"))?;
    let sprite = Sprite::open(&file)?;
    if as_json {
        println!("{}", serde_json::to_string_pretty(&to_json(&sprite))?);
    } else {
        print_text(&file, &sprite);
    }
    Ok(())
}

pub fn to_json(s: &Sprite) -> Value {
    json!({
        "width": s.width,
        "height": s.height,
        "colorMode": s.color_mode.name(),
        "transparentIndex": s.transparent_index,
        "pixelRatio": [s.pixel_ratio.0, s.pixel_ratio.1],
        "frames": s.frames.iter().map(|f| json!({"duration": f.duration_ms})).collect::<Vec<_>>(),
        "layers": (0..s.layers.len()).map(|i| {
            let l = &s.layers[i];
            json!({
                "name": l.name,
                "path": s.layer_path(i),
                "kind": match l.kind {
                    LayerKind::Image => "image",
                    LayerKind::Group => "group",
                    LayerKind::Tilemap { .. } => "tilemap",
                },
                "parent": l.parent,
                "visible": l.visible,
                "opacity": l.opacity,
                "blendMode": l.blend_mode.name(),
                "background": l.background,
                "reference": l.reference,
            })
        }).collect::<Vec<_>>(),
        "tags": s.tags.iter().map(|t| json!({
            "name": t.name,
            "from": t.from,
            "to": t.to,
            "direction": t.direction.name(),
            "repeat": t.repeat,
            "color": t.color.map(|c| c.to_hex()),
        })).collect::<Vec<_>>(),
        "slices": s.slices.iter().map(|sl| json!({
            "name": sl.name,
            "color": sl.color.map(|c| c.to_hex()),
            "keys": sl.keys.iter().map(|k| json!({
                "frame": k.frame,
                "bounds": {"x": k.x, "y": k.y, "w": k.width, "h": k.height},
                "center": k.center.map(|(x, y, w, h)| json!({"x": x, "y": y, "w": w, "h": h})),
                "pivot": k.pivot.map(|(x, y)| json!({"x": x, "y": y})),
            })).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "palette": s.palette.iter().map(|c| c.to_hex()).collect::<Vec<_>>(),
        "tilesets": s.tilesets.iter().map(|t| json!({
            "name": t.name,
            "tileWidth": t.tile_width,
            "tileHeight": t.tile_height,
            "tiles": t.tiles.len(),
        })).collect::<Vec<_>>(),
        "cels": s.cels.len(),
    })
}

fn print_text(file: &str, s: &Sprite) {
    println!(
        "{file}: {}x{}, {}, {} frame{} ({} ms)",
        s.width,
        s.height,
        s.color_mode.name(),
        s.frames.len(),
        if s.frames.len() == 1 { "" } else { "s" },
        s.duration_ms()
    );
    println!("layers (top to bottom):");
    print_layers(s, None);
    if !s.tags.is_empty() {
        println!("tags:");
        for t in &s.tags {
            println!("  {} {}-{} {}", t.name, t.from, t.to, t.direction.name());
        }
    }
    if !s.slices.is_empty() {
        println!("slices:");
        for sl in &s.slices {
            if let Some(k) = sl.keys.first() {
                println!("  {} {},{} {}x{}", sl.name, k.x, k.y, k.width, k.height);
            }
        }
    }
    if !s.palette.is_empty() {
        println!("palette: {} colors", s.palette.len());
    }
}

fn print_layers(s: &Sprite, parent: Option<usize>) {
    for &i in s.children(parent).iter().rev() {
        let l = &s.layers[i];
        let indent = "  ".repeat(s.layer_depth(i) + 1);
        let mut notes = Vec::new();
        if !l.visible {
            notes.push("hidden".to_string());
        }
        if (!l.is_group() || s.group_blend_valid) && l.blend_mode != hs_core::BlendMode::Normal {
            notes.push(l.blend_mode.name().to_string());
        }
        let opacity_valid = if l.is_group() {
            s.group_blend_valid
        } else {
            s.layer_opacity_valid
        };
        if opacity_valid && l.opacity != 255 {
            notes.push(format!("opacity {}", l.opacity));
        }
        if l.background {
            notes.push("background".into());
        }
        if l.reference {
            notes.push("reference".into());
        }
        let prefix = if l.is_group() { "▸ " } else { "" };
        let notes = if notes.is_empty() {
            String::new()
        } else {
            format!(" [{}]", notes.join(", "))
        };
        println!("{indent}{prefix}{}{notes}", l.name);
        if l.is_group() {
            print_layers(s, Some(i));
        }
    }
}
