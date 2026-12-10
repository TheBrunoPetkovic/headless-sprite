//! File output used when no CLI hook is available, and palette loading.

use std::path::Path;

use hs_core::{ColorMode, Rgba, Sprite};
use hs_render::{RenderOptions, render_frame};
use mlua::Result as LResult;

use crate::types::rt;

/// Saves rendered frames: `.gif`, `.apng`, or `.png`/`.jpg` (one file per frame when there are
/// several).
pub fn save_images(s: &Sprite, path: &str) -> LResult<()> {
    let frames: Vec<_> = (0..s.frames.len())
        .map(|f| {
            (
                render_frame(s, f, &RenderOptions::default()),
                s.frames[f].duration_ms,
            )
        })
        .collect();
    let p = Path::new(path);
    let ext = p
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "gif" => hs_export::write_gif(&frames, p).map_err(rt),
        "apng" => hs_export::write_apng(&frames, p).map_err(rt),
        "png" | "jpg" | "jpeg" => {
            for (i, (img, _)) in frames.iter().enumerate() {
                let out = if frames.len() == 1 {
                    p.to_path_buf()
                } else {
                    hs_export::sequence_path(p, i)
                };
                let bytes = if ext != "png" {
                    hs_export::encode_jpeg(img, hs_export::JPEG_QUALITY)
                } else if s.color_mode == ColorMode::Indexed && !s.palette.is_empty() {
                    hs_export::encode_png_indexed(img, &s.palette, s.transparent_index)
                } else {
                    hs_export::encode_png(img)
                }
                .map_err(rt)?;
                hs_export::write_bytes(&bytes, &out).map_err(rt)?;
            }
            Ok(())
        }
        other => Err(rt(format!("cannot save '.{other}' files"))),
    }
}

/// Palette from `.gpl`, `.pal`, `.hex`, `.png` or `.aseprite`/`.ase`.
pub fn load_palette(path: &str) -> LResult<Vec<Rgba>> {
    let bytes = std::fs::read(path).map_err(|e| rt(format!("cannot read {path}: {e}")))?;
    let ext = Path::new(path)
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "png" => hs_export::palette_from_png(&bytes).map_err(rt),
        "aseprite" | "ase" => Ok(Sprite::from_bytes(&bytes).map_err(rt)?.palette),
        _ => hs_core::parse_palette(&String::from_utf8_lossy(&bytes)).map_err(rt),
    }
}
