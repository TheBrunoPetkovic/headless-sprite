//! `aseprite -b` compatible argument processing.
//!
//! Options are applied left to right. Options that describe how to open a file (`--layer`,
//! `--tag`, `--split-layers`, `--list-*`, …) are collected and consumed by the next file name.
//! `--save-as` acts on the last opened sprite; `--scale` on every sprite opened so far.

use std::path::{Path, PathBuf};

use hs_core::{LayerKind, Sprite};
use hs_export::{FilenameContext, expand_template, sequence_path, write_png};
use hs_render::render_frame;

use crate::select::{Selection, parse_range, parse_scale};
use crate::{CliError, CliResult, print_help, print_version};

/// Options waiting for the next file.
#[derive(Default)]
struct Pending {
    sel: Selection,
    split_layers: bool,
    list_layers: bool,
    list_hierarchy: bool,
    list_tags: bool,
    list_slices: bool,
}

struct Doc {
    path: PathBuf,
    sprite: Sprite,
    sel: Selection,
    split_layers: bool,
    scale: f64,
}

#[derive(Default)]
struct State {
    pending: Pending,
    docs: Vec<Doc>,
    ignore_empty: bool,
    filename_format: Option<String>,
    verbose: bool,
}

/// Options that exist in Aseprite but are not implemented yet, with their milestone.
const LATER: &[(&str, &str, bool)] = &[
    // (option, milestone, takes a value)
    ("--sheet", "M2", true),
    ("--data", "M2", true),
    ("--format", "M2", true),
    ("--sheet-type", "M2", true),
    ("--sheet-width", "M2", true),
    ("--sheet-height", "M2", true),
    ("--sheet-columns", "M2", true),
    ("--sheet-rows", "M2", true),
    ("--sheet-pack", "M2", false),
    ("--border-padding", "M2", true),
    ("--shape-padding", "M2", true),
    ("--inner-padding", "M2", true),
    ("--extrude", "M2", false),
    ("--merge-duplicates", "M2", false),
    ("--split-tags", "M2", false),
    ("--split-slices", "M2", false),
    ("--split-grid", "M2", false),
    ("--trim", "M2", false),
    ("--trim-sprite", "M2", false),
    ("--trim-by-grid", "M2", false),
    ("--crop", "M2", true),
    ("--slice", "M2", true),
    ("--tagname-format", "M2", true),
    ("--palette", "M3", true),
    ("--color-mode", "M3", true),
    ("--dithering-algorithm", "M3", true),
    ("--dithering-matrix", "M3", true),
    ("--script", "M5", true),
    ("--script-param", "M5", true),
    ("--shell", "later", false),
    ("--export-tileset", "M6", false),
];

pub fn run(args: &[String]) -> CliResult {
    let mut st = State::default();
    let mut i = 0;
    while i < args.len() {
        let raw = &args[i];
        i += 1;
        // Aseprite also accepts single-dash long options (`-save-as`) and `--opt=value`.
        let (name, inline) = split_option(raw);
        let mut value = || -> CliResult<String> {
            if let Some(v) = &inline {
                return Ok(v.clone());
            }
            let v = args
                .get(i)
                .cloned()
                .ok_or_else(|| CliError::usage(format!("{name} needs a value")))?;
            i += 1;
            Ok(v)
        };
        match name.as_str() {
            "-b" | "--batch" | "--noinapp" | "--debug" => {}
            "-v" | "--verbose" => st.verbose = true,
            "-p" | "--preview" => return Err(CliError::not_yet("--preview", "M2")),
            "-?" | "-h" | "--help" => {
                print_help();
                return Ok(());
            }
            "--version" => {
                print_version();
                return Ok(());
            }
            "--save-as" => {
                let out = value()?;
                save_as(&mut st, Path::new(&out))?;
            }
            "--scale" => {
                let f = parse_scale(&value()?)?;
                for d in &mut st.docs {
                    d.scale *= f;
                }
            }
            "--layer" | "--import-layer" => st.pending.sel.layers.push(value()?),
            "--ignore-layer" => st.pending.sel.ignore_layers.push(value()?),
            "--all-layers" => st.pending.sel.all_layers = true,
            "--split-layers" => st.pending.split_layers = true,
            "--tag" | "--frame-tag" => st.pending.sel.tag = Some(value()?),
            "--frame-range" => st.pending.sel.frame_range = Some(parse_range(&value()?)?),
            "--oneframe" => st.pending.sel.one_frame = true,
            "--ignore-empty" => st.ignore_empty = true,
            "--filename-format" => st.filename_format = Some(value()?),
            "--list-layers" => st.pending.list_layers = true,
            "--list-layer-hierarchy" => st.pending.list_hierarchy = true,
            "--list-tags" => st.pending.list_tags = true,
            "--list-slices" => st.pending.list_slices = true,
            n if n.starts_with('-') && n.len() > 1 => {
                if let Some((opt, ms, _)) = LATER.iter().find(|(o, _, _)| *o == n) {
                    return Err(CliError::not_yet(opt, ms));
                }
                return Err(CliError::usage(format!("unknown option {n} (see --help)")));
            }
            _ => open(&mut st, raw)?,
        }
    }
    Ok(())
}

/// Normalises `-save-as` to `--save-as` and splits `--opt=value`.
fn split_option(arg: &str) -> (String, Option<String>) {
    if !arg.starts_with('-') || arg == "-" {
        return (arg.to_string(), None);
    }
    let long = if arg.starts_with("--") || arg.len() == 2 {
        arg.to_string()
    } else {
        format!("-{arg}")
    };
    match long.split_once('=') {
        Some((n, v)) if n.starts_with("--") => (n.to_string(), Some(v.to_string())),
        _ => (long, None),
    }
}

fn open(st: &mut State, file: &str) -> CliResult {
    let pending = std::mem::take(&mut st.pending);
    let sprite = Sprite::open(file)?;
    if st.verbose {
        eprintln!("hsprite: opened {file}");
    }
    if pending.list_layers {
        for i in 0..sprite.layers.len() {
            if !sprite.layers[i].is_group() {
                println!("{}", sprite.layers[i].name);
            }
        }
    }
    if pending.list_hierarchy {
        for i in 0..sprite.layers.len() {
            println!("{}", sprite.layer_path(i));
        }
    }
    if pending.list_tags {
        for t in &sprite.tags {
            println!("{}", t.name);
        }
    }
    if pending.list_slices {
        for s in &sprite.slices {
            println!("{}", s.name);
        }
    }
    st.docs.push(Doc {
        path: PathBuf::from(file),
        sprite,
        sel: pending.sel,
        split_layers: pending.split_layers,
        scale: 1.0,
    });
    Ok(())
}

fn save_as(st: &mut State, out: &Path) -> CliResult {
    let doc = st
        .docs
        .last()
        .ok_or_else(|| CliError::usage("--save-as needs a sprite file before it"))?;
    let ext = out
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "png" => save_png(st, doc, out),
        "aseprite" | "ase" => {
            let unchanged = doc.scale == 1.0
                && doc.sel.layers.is_empty()
                && doc.sel.ignore_layers.is_empty()
                && doc.sel.tag.is_none()
                && doc.sel.frame_range.is_none()
                && !doc.sel.one_frame;
            if !unchanged {
                return Err(CliError::not_yet("saving a modified .aseprite", "M3"));
            }
            if let Some(dir) = out.parent().filter(|d| !d.as_os_str().is_empty()) {
                std::fs::create_dir_all(dir)?;
            }
            std::fs::copy(&doc.path, out)?;
            Ok(())
        }
        "gif" => Err(CliError::not_yet("--save-as .gif", "M2")),
        other => Err(CliError::usage(format!(
            "cannot save as '.{other}' (supported now: .png, .aseprite)"
        ))),
    }
}

fn save_png(st: &State, doc: &Doc, out: &Path) -> CliResult {
    let sprite = &doc.sprite;
    let frames = doc.sel.frames(sprite)?;
    let out_str = out.to_string_lossy().into_owned();
    let template = st
        .filename_format
        .clone()
        .unwrap_or_else(|| out_str.clone());
    let split = doc.split_layers || template.contains("{layer}");

    // (layer index, render options) pairs: one pass, or one per visible image layer.
    let base = doc.sel.render_options(sprite)?;
    let mut passes = Vec::new();
    if split {
        for i in 0..sprite.layers.len() {
            let l = &sprite.layers[i];
            if l.kind == LayerKind::Group || l.reference {
                continue;
            }
            if !(base.include_hidden || sprite.is_effectively_visible(i)) {
                continue;
            }
            if base
                .exclude_layers
                .iter()
                .any(|&e| sprite.is_ancestor_or_self(e, i))
            {
                continue;
            }
            if let Some(only) = &base.only_layers {
                if !only.iter().any(|&o| sprite.is_ancestor_or_self(o, i)) {
                    continue;
                }
            }
            let mut opts = base.clone();
            opts.only_layers = Some(vec![i]);
            passes.push((Some(i), opts));
        }
    } else {
        passes.push((None, base));
    }

    let has_placeholders = template.contains('{');
    for (layer, opts) in &passes {
        for (n, &f) in frames.iter().enumerate() {
            let img = render_frame(sprite, f, opts);
            if st.ignore_empty && img.is_empty() {
                continue;
            }
            let img = img.scale(doc.scale);
            let tag = sprite.tags.iter().find(|t| t.from <= f && f <= t.to);
            let ctx = FilenameContext {
                source: doc.path.clone(),
                layer: layer.map(|i| sprite.layers[i].name.clone()),
                group: layer
                    .and_then(|i| sprite.layers[i].parent)
                    .map(|p| sprite.layers[p].name.clone()),
                tag: tag.map(|t| t.name.clone()),
                slice: None,
                frame: f,
                tag_frame: tag.map_or(0, |t| f - t.from),
                duration: sprite.frames[f].duration_ms,
                output: Some(out.to_path_buf()),
            };
            // TODO(corpus): confirm default split-layer naming against Aseprite output.
            let path = if has_placeholders {
                PathBuf::from(expand_template(&template, &ctx))
            } else if let Some(name) = &ctx.layer {
                let stem = out.file_stem().unwrap_or_default().to_string_lossy();
                let ext = out.extension().unwrap_or_default().to_string_lossy();
                let file = if frames.len() > 1 {
                    format!("{stem} ({name}) {}.{ext}", n + 1)
                } else {
                    format!("{stem} ({name}).{ext}")
                };
                out.with_file_name(file)
            } else if frames.len() > 1 {
                sequence_path(out, n)
            } else {
                out.to_path_buf()
            };
            if st.verbose {
                eprintln!("hsprite: writing {}", path.display());
            }
            write_png(&img, &path)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn option_spellings() {
        assert_eq!(split_option("-save-as"), ("--save-as".into(), None));
        assert_eq!(
            split_option("--scale=2"),
            ("--scale".into(), Some("2".into()))
        );
        assert_eq!(split_option("-b"), ("-b".into(), None));
        assert_eq!(
            split_option("file.aseprite"),
            ("file.aseprite".into(), None)
        );
    }
}
