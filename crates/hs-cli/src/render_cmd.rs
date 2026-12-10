//! `hsprite render <file> -o <out.png> [--frame N | --all-frames] [--scale F] ...`

use std::path::PathBuf;

use hs_core::Sprite;
use hs_export::{FilenameContext, expand_template, write_apng, write_gif, write_png};
use hs_render::render_frame;

use crate::select::{Selection, parse_scale};
use crate::{CliError, CliResult};

pub fn run(args: &[String]) -> CliResult {
    let mut file = None;
    let mut out = None;
    let mut frame = None;
    let mut all_frames = false;
    let mut scale = 1.0;
    let mut sel = Selection::default();

    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut value = |name: &str| {
            it.next()
                .cloned()
                .ok_or_else(|| CliError::usage(format!("{name} needs a value")))
        };
        match a.as_str() {
            "-o" | "--output" => out = Some(PathBuf::from(value("-o")?)),
            "--frame" => {
                let v = value("--frame")?;
                frame = Some(
                    v.parse::<usize>()
                        .map_err(|_| CliError::usage(format!("invalid frame '{v}'")))?,
                );
            }
            "--all-frames" => all_frames = true,
            "--scale" => scale = parse_scale(&value("--scale")?)?,
            "--layer" => sel.layers.push(value("--layer")?),
            "--ignore-layer" => sel.ignore_layers.push(value("--ignore-layer")?),
            "--all-layers" => sel.all_layers = true,
            "--tag" => sel.tag = Some(value("--tag")?),
            s if s.starts_with('-') => return Err(CliError::usage(format!("unknown option {s}"))),
            s => file = Some(s.to_string()),
        }
    }

    let file = file.ok_or_else(|| CliError::usage("render: missing <file>"))?;
    let out = out.ok_or_else(|| CliError::usage("render: missing -o <out.png>"))?;
    let sprite = Sprite::open(&file)?;
    let opts = sel.render_options(&sprite)?;

    let frames = if all_frames || sel.tag.is_some() {
        sel.frames(&sprite)?
    } else {
        let f = frame.unwrap_or(0);
        if f >= sprite.frames.len() {
            return Err(CliError::runtime(format!(
                "frame {f} out of range (sprite has {} frames)",
                sprite.frames.len()
            )));
        }
        vec![f]
    };

    let ext = out
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if ext == "gif" || ext == "apng" {
        // Animated output: every selected frame (all of them unless --frame was given).
        let frames = if frame.is_some() && !all_frames {
            frames
        } else {
            sel.frames(&sprite)?
        };
        let anim: Vec<_> = frames
            .iter()
            .map(|&f| {
                (
                    render_frame(&sprite, f, &opts).scale(scale),
                    sprite.frames[f].duration_ms,
                )
            })
            .collect();
        if ext == "gif" {
            write_gif(&anim, &out)?;
        } else {
            write_apng(&anim, &out)?;
        }
        return Ok(());
    }

    for &f in &frames {
        let img = render_frame(&sprite, f, &opts).scale(scale);
        let path = frame_path(&out, &file, f, frames.len() > 1);
        write_png(&img, &path)?;
    }
    Ok(())
}

/// `-o` may contain `{frame}`-style placeholders. Without them, several frames are written as
/// `<stem>-<frame>.<ext>` (0-based frame index); a single frame uses the path as given.
fn frame_path(out: &std::path::Path, source: &str, frame: usize, many: bool) -> PathBuf {
    let text = out.to_string_lossy();
    if text.contains('{') {
        let ctx = FilenameContext {
            source: PathBuf::from(source),
            frame,
            output: Some(out.to_path_buf()),
            ..Default::default()
        };
        return PathBuf::from(expand_template(&text, &ctx));
    }
    if !many {
        return out.to_path_buf();
    }
    let stem = out.file_stem().unwrap_or_default().to_string_lossy();
    let ext = out
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    out.with_file_name(format!("{stem}-{frame}{ext}"))
}
