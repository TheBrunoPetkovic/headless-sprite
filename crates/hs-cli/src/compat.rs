//! `aseprite -b` compatible argument processing.
//!
//! Options are applied left to right. Options that describe how to open or split a file
//! (`--layer`, `--tag`, `--split-layers`, `--slice`, …) are collected and consumed by the next
//! file name. `--save-as` acts on the last opened sprite; `--scale` on every sprite opened so far.
//! Sprite-sheet options (`--sheet`, `--data`, `--sheet-type`, …) are global and the sheet is
//! written once all arguments have been read, from every sprite that was opened.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use hs_core::{AniDir, ColorMode, Dither, LayerKind, Sprite, parse_palette};
use hs_export::{
    DataFormat, FilenameContext, JsonMeta, Rect, SheetItem, SheetOptions, SheetType, build_sheet,
    encode_png_indexed, expand_template, json_layers, json_slices, json_tags, palette_from_png,
    sequence_path, write_apng, write_bytes, write_gif, write_json, write_png,
};
use hs_render::{RenderOptions, RgbaImage, layer_is_rendered, render_frame};

use crate::select::{Selection, parse_range, parse_scale};
use crate::{CliError, CliResult, print_help, print_version};

/// Options waiting for the next file.
#[derive(Default)]
struct Pending {
    sel: Selection,
    split_layers: bool,
    split_tags: bool,
    split_slices: bool,
    split_grid: bool,
    export_tileset: bool,
    crop: Option<Rect>,
    slice: Option<String>,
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
    split_tags: bool,
    split_slices: bool,
    split_grid: bool,
    /// `--export-tileset`: the items are the tiles of the visible tilemap layers' tilesets.
    export_tileset: bool,
    crop: Option<Rect>,
    slice: Option<String>,
    scale: f64,
    /// Palette or color mode changed on the command line.
    modified: bool,
}

#[derive(Default)]
struct Global {
    script_params: std::collections::BTreeMap<String, String>,
    dither_algorithm: Option<String>,
    dither_matrix: Option<String>,
    ignore_empty: bool,
    filename_format: Option<String>,
    verbose: bool,
    trim: bool,
    trim_sprite: bool,
    trim_by_grid: bool,
    tagname_format: Option<String>,
    sheet: Option<PathBuf>,
    /// `Some("")` writes the JSON to stdout.
    data: Option<String>,
    format: DataFormat,
    sheet_opts: SheetOptions,
    list_layers: bool,
    list_tags: bool,
    list_slices: bool,
}

#[derive(Default)]
struct State {
    pending: Pending,
    docs: Vec<Doc>,
    g: Global,
    /// `--data` appears somewhere: `--list-*` goes into the JSON instead of stdout.
    data_requested: bool,
}

/// Options that exist in Aseprite but are not implemented yet, with their milestone.
const LATER: &[(&str, &str)] = &[("--shell", "later")];

pub fn run(args: &[String]) -> CliResult {
    let mut st = State {
        data_requested: args
            .iter()
            .any(|a| matches!(split_option(a).0.as_str(), "--data")),
        ..Default::default()
    };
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
        let g = &mut st.g;
        let p = &mut st.pending;
        match name.as_str() {
            "-b" | "--batch" | "--noinapp" | "--debug" => {}
            "-v" | "--verbose" => g.verbose = true,
            "-p" | "--preview" => return Err(CliError::not_yet("--preview", "later")),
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
                // `file --tag t --save-as out`: frame and layer options given after the last
                // file (and not followed by another file) apply to this save.
                if let Some(doc) = st.docs.last_mut() {
                    let p = &mut st.pending.sel;
                    if let Some(t) = p.tag.take() {
                        doc.sel.tag = Some(t);
                        doc.sel.frame_range = None;
                    }
                    if let Some(r) = p.frame_range.take() {
                        doc.sel.frame_range = Some(r);
                        doc.sel.tag = None;
                    }
                    if !p.layers.is_empty() {
                        doc.sel.layers = std::mem::take(&mut p.layers);
                    }
                    if !p.ignore_layers.is_empty() {
                        doc.sel.ignore_layers = std::mem::take(&mut p.ignore_layers);
                    }
                }
                save_as(&st, Path::new(&out))?;
            }
            "--scale" => {
                let f = parse_scale(&value()?)?;
                for d in &mut st.docs {
                    d.scale *= f;
                }
            }
            "--script-param" => {
                let v = value()?;
                let (k, val) = v.split_once('=').unwrap_or((v.as_str(), ""));
                g.script_params.insert(k.to_string(), val.to_string());
            }
            "--script" => {
                let file = value()?;
                run_script(&mut st, Path::new(&file))?;
            }
            "--palette" => {
                let file = value()?;
                let colors = load_palette(Path::new(&file))?;
                let doc = st
                    .docs
                    .last_mut()
                    .ok_or_else(|| CliError::usage("--palette needs a sprite file before it"))?;
                doc.sprite.set_palette(colors)?;
                doc.modified = true;
            }
            "--dithering-algorithm" => g.dither_algorithm = Some(value()?),
            "--dithering-matrix" => g.dither_matrix = Some(value()?),
            "--color-mode" => {
                let v = value()?;
                let mode = match v.as_str() {
                    "rgb" | "rgba" => ColorMode::Rgba,
                    "grayscale" | "gray" => ColorMode::Grayscale,
                    "indexed" => ColorMode::Indexed,
                    _ => {
                        return Err(CliError::usage(format!(
                            "--color-mode must be rgb, grayscale or indexed (got '{v}')"
                        )));
                    }
                };
                let dither = dither_from(g)?;
                for d in &mut st.docs {
                    d.sprite.convert_color_mode(mode, dither)?;
                    d.modified = true;
                }
            }
            // Per-file options.
            "--layer" | "--import-layer" => p.sel.layers.push(value()?),
            "--ignore-layer" => p.sel.ignore_layers.push(value()?),
            "--all-layers" => p.sel.all_layers = true,
            "--split-layers" => p.split_layers = true,
            "--split-tags" => p.split_tags = true,
            "--split-slices" => p.split_slices = true,
            "--split-grid" => p.split_grid = true,
            "--export-tileset" => p.export_tileset = true,
            "--tag" | "--frame-tag" => p.sel.tag = Some(value()?),
            "--frame-range" => p.sel.frame_range = Some(parse_range(&value()?)?),
            "--oneframe" => p.sel.one_frame = true,
            "--crop" => p.crop = Some(parse_rect(&value()?)?),
            "--slice" => p.slice = Some(value()?),
            "--list-layers" => {
                p.list_layers = true;
                g.list_layers = true;
            }
            "--list-layer-hierarchy" => {
                p.list_hierarchy = true;
                g.list_layers = true;
            }
            "--list-tags" => {
                p.list_tags = true;
                g.list_tags = true;
            }
            "--list-slices" => {
                p.list_slices = true;
                g.list_slices = true;
            }
            // Global options.
            "--ignore-empty" => {
                g.ignore_empty = true;
                g.sheet_opts.ignore_empty = true;
            }
            "--filename-format" => g.filename_format = Some(value()?),
            "--trim" => g.trim = true,
            "--trim-sprite" => g.trim_sprite = true,
            "--trim-by-grid" => g.trim_by_grid = true,
            "--tagname-format" => g.tagname_format = Some(value()?),
            "--sheet" => g.sheet = Some(PathBuf::from(value()?)),
            "--data" => g.data = Some(value()?),
            "--format" => {
                let v = value()?;
                g.format = DataFormat::parse(&v).ok_or_else(|| {
                    CliError::usage(format!(
                        "--format must be json-hash or json-array (got '{v}')"
                    ))
                })?;
            }
            "--sheet-type" => {
                let v = value()?;
                g.sheet_opts.sheet_type = SheetType::parse(&v).ok_or_else(|| {
                    CliError::usage(format!(
                        "--sheet-type must be horizontal, vertical, rows, columns or packed (got '{v}')"
                    ))
                })?;
            }
            "--sheet-pack" => g.sheet_opts.sheet_type = SheetType::Packed,
            "--sheet-width" => g.sheet_opts.width = parse_u32(&name, &value()?)?,
            "--sheet-height" => g.sheet_opts.height = parse_u32(&name, &value()?)?,
            "--sheet-columns" => g.sheet_opts.columns = parse_u32(&name, &value()?)?,
            "--sheet-rows" => g.sheet_opts.rows = parse_u32(&name, &value()?)?,
            "--border-padding" => g.sheet_opts.border_padding = parse_u32(&name, &value()?)?,
            "--shape-padding" => g.sheet_opts.shape_padding = parse_u32(&name, &value()?)?,
            "--inner-padding" => g.sheet_opts.inner_padding = parse_u32(&name, &value()?)?,
            "--extrude" => g.sheet_opts.extrude = true,
            "--merge-duplicates" => g.sheet_opts.merge_duplicates = true,
            n if n.starts_with('-') && n.len() > 1 => {
                if let Some((opt, ms)) = LATER.iter().find(|(o, _)| *o == n) {
                    return Err(CliError::not_yet(opt, ms));
                }
                return Err(CliError::usage(format!("unknown option {n} (see --help)")));
            }
            _ => open(&mut st, raw)?,
        }
    }
    if st.g.sheet.is_some() || st.g.data.is_some() {
        export_sheet(&st)?;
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

fn parse_u32(name: &str, v: &str) -> CliResult<u32> {
    v.trim()
        .parse()
        .map_err(|_| CliError::usage(format!("{name} expects a whole number (got '{v}')")))
}

/// `x,y,width,height`
fn parse_rect(v: &str) -> CliResult<Rect> {
    let parts: Vec<&str> = v.split(',').map(str::trim).collect();
    let bad = || CliError::usage(format!("--crop expects x,y,width,height (got '{v}')"));
    if parts.len() != 4 {
        return Err(bad());
    }
    Ok(Rect {
        x: parts[0].parse().map_err(|_| bad())?,
        y: parts[1].parse().map_err(|_| bad())?,
        w: parts[2].parse().map_err(|_| bad())?,
        h: parts[3].parse().map_err(|_| bad())?,
    })
}

fn open(st: &mut State, file: &str) -> CliResult {
    let p = std::mem::take(&mut st.pending);
    let sprite = Sprite::open(file)?;
    if st.g.verbose {
        eprintln!("hsprite: opened {file}");
    }
    if !st.data_requested {
        let opts = p.sel.render_options(&sprite)?;
        if p.list_layers {
            for i in 0..sprite.layers.len() {
                if !sprite.layers[i].is_group() && layer_is_rendered(&sprite, &opts, i) {
                    println!("{}", sprite.layers[i].name);
                }
            }
        }
        if p.list_hierarchy {
            for i in 0..sprite.layers.len() {
                if layer_is_rendered(&sprite, &opts, i) {
                    println!("{}", sprite.layer_path(i));
                }
            }
        }
        if p.list_tags {
            for t in &sprite.tags {
                println!("{}", t.name);
            }
        }
        if p.list_slices {
            for s in &sprite.slices {
                println!("{}", s.name);
            }
        }
    }
    st.docs.push(Doc {
        path: PathBuf::from(file),
        sprite,
        sel: p.sel,
        split_layers: p.split_layers,
        split_tags: p.split_tags,
        split_slices: p.split_slices,
        split_grid: p.split_grid,
        export_tileset: p.export_tileset,
        crop: p.crop,
        slice: p.slice,
        scale: 1.0,
        modified: false,
    });
    Ok(())
}

/// One image to export, before trimming.
struct Item {
    image: RgbaImage,
    frame: usize,
    layer: Option<usize>,
    tag: Option<usize>,
    slice: Option<String>,
    /// Grid cell index (`--split-grid`).
    cell: Option<usize>,
    duration: u32,
    /// Index of this item's (layer, tag, slice) group, for GIFs and sequence numbering.
    group: usize,
    /// Position inside its group.
    index_in_group: usize,
}

/// How to split one document.
#[derive(Clone, Copy, Default)]
struct Splits {
    layers: bool,
    tags: bool,
    slices: bool,
}

/// Renders the items of a document: one per frame, multiplied by the requested splits.
fn doc_items(doc: &Doc, splits: Splits, ignore_empty: bool) -> CliResult<Vec<Item>> {
    if doc.export_tileset {
        return tileset_items(doc, ignore_empty);
    }
    let sprite = &doc.sprite;
    let frames = doc.sel.frames(sprite)?;
    let base = doc.sel.render_options(sprite)?;

    let layer_passes: Vec<(Option<usize>, RenderOptions)> = if splits.layers {
        (0..sprite.layers.len())
            .filter(|&i| {
                sprite.layers[i].kind != LayerKind::Group && layer_is_rendered(sprite, &base, i)
            })
            .map(|i| {
                let mut o = base.clone();
                o.only_layers = Some(vec![i]);
                (Some(i), o)
            })
            .collect()
    } else {
        vec![(None, base)]
    };

    let tag_passes: Vec<(Option<usize>, Vec<usize>)> = if splits.tags && !sprite.tags.is_empty() {
        sprite
            .tags
            .iter()
            .enumerate()
            .map(|(ti, t)| {
                let fs = frames
                    .iter()
                    .copied()
                    .filter(|f| (t.from..=t.to).contains(f))
                    .collect();
                (Some(ti), fs)
            })
            .collect()
    } else {
        vec![(None, frames)]
    };

    let slice_passes: Vec<Option<String>> = if splits.slices {
        sprite.slices.iter().map(|s| Some(s.name.clone())).collect()
    } else {
        vec![doc.slice.clone()]
    };
    if let Some(name) = &doc.slice
        && sprite.find_slice(name).is_none()
    {
        return Err(CliError::runtime(format!("slice '{name}' not found")));
    }

    let mut items = Vec::new();
    let mut group = 0;
    for (layer, opts) in &layer_passes {
        for (tag, tag_frames) in &tag_passes {
            for slice in &slice_passes {
                let mut index_in_group = 0;
                for &f in tag_frames {
                    let mut img = render_frame(sprite, f, opts);
                    if let Some(name) = slice {
                        let key = sprite.find_slice(name).and_then(|s| s.key_at(f));
                        let Some(k) = key else { continue };
                        img = img.crop(k.x, k.y, k.width, k.height);
                    } else if let Some(r) = doc.crop {
                        img = img.crop(r.x, r.y, r.w, r.h);
                    }
                    let pieces: Vec<(Option<usize>, RgbaImage)> = if doc.split_grid {
                        grid_cells(sprite, &img)
                            .into_iter()
                            .enumerate()
                            .map(|(i, c)| (Some(i), c))
                            .collect()
                    } else {
                        vec![(None, img)]
                    };
                    for (cell, img) in pieces {
                        if ignore_empty && img.is_empty() {
                            continue;
                        }
                        items.push(Item {
                            image: img.scale(doc.scale),
                            frame: f,
                            layer: *layer,
                            tag: *tag,
                            slice: if splits.slices { slice.clone() } else { None },
                            cell,
                            duration: sprite.frames[f].duration_ms,
                            group,
                            index_in_group,
                        });
                        index_in_group += 1;
                    }
                }
                group += 1;
            }
        }
    }
    Ok(items)
}

/// One item per tile of each tileset used by a rendered tilemap layer (each tileset once).
// TODO(corpus): confirm tile order, whether the empty tile 0 is included, and naming against
// Aseprite's --export-tileset output.
fn tileset_items(doc: &Doc, ignore_empty: bool) -> CliResult<Vec<Item>> {
    let sprite = &doc.sprite;
    let opts = doc.sel.render_options(sprite)?;
    let mut seen = Vec::new();
    let mut items = Vec::new();
    for (i, layer) in sprite.layers.iter().enumerate() {
        let LayerKind::Tilemap { tileset } = layer.kind else {
            continue;
        };
        if seen.contains(&tileset) || !layer_is_rendered(sprite, &opts, i) {
            continue;
        }
        seen.push(tileset);
        let Some(ts) = sprite.tilesets.get(tileset) else {
            continue;
        };
        let group = seen.len() - 1;
        for (t, tile) in ts.tiles.iter().enumerate() {
            let mut img = RgbaImage::new(tile.width, tile.height);
            for y in 0..tile.height {
                for x in 0..tile.width {
                    img.put(
                        x,
                        y,
                        tile.rgba_at(x, y, &sprite.palette, Some(sprite.transparent_index)),
                    );
                }
            }
            if ignore_empty && img.is_empty() {
                continue;
            }
            items.push(Item {
                image: img.scale(doc.scale),
                frame: t,
                layer: Some(i),
                tag: None,
                slice: None,
                cell: None,
                duration: 100,
                group,
                index_in_group: t,
            });
        }
    }
    if items.is_empty() {
        return Err(CliError::runtime(format!(
            "{}: --export-tileset found no visible tilemap layers",
            doc.path.display()
        )));
    }
    Ok(items)
}

fn context(doc: &Doc, item: &Item, output: Option<&Path>) -> FilenameContext {
    let sprite = &doc.sprite;
    let tag = item.tag.map(|t| &sprite.tags[t]).or_else(|| {
        sprite
            .tags
            .iter()
            .find(|t| t.from <= item.frame && item.frame <= t.to)
    });
    FilenameContext {
        source: doc.path.clone(),
        layer: item.layer.map(|i| sprite.layers[i].name.clone()),
        group: item
            .layer
            .and_then(|i| sprite.layers[i].parent)
            .map(|p| sprite.layers[p].name.clone()),
        tag: tag.map(|t| t.name.clone()),
        slice: item.slice.clone(),
        frame: item.frame,
        tag_frame: tag.map_or(0, |t| item.frame.saturating_sub(t.from)),
        duration: item.duration,
        output: output.map(Path::to_path_buf),
    }
}

/// Bounding box of the non-transparent pixels of all items (for `--trim-sprite`).
fn union_bounds(items: &[Item]) -> Option<Rect> {
    let mut acc: Option<(u32, u32, u32, u32)> = None;
    for it in items {
        if let Some((x, y, w, h)) = it.image.opaque_bounds() {
            acc = Some(match acc {
                None => (x, y, x + w, y + h),
                Some((x0, y0, x1, y1)) => (x0.min(x), y0.min(y), x1.max(x + w), y1.max(y + h)),
            });
        }
    }
    acc.map(|(x0, y0, x1, y1)| Rect {
        x: x0 as i32,
        y: y0 as i32,
        w: x1 - x0,
        h: y1 - y0,
    })
}

/// Runs a Lua script with the opened sprites (the last one is `app.activeSprite`).
fn run_script(st: &mut State, file: &Path) -> CliResult {
    for d in &mut st.docs {
        if d.scale != 1.0 {
            d.sprite.scale(d.scale)?;
            d.scale = 1.0;
            d.modified = true;
        }
    }
    let sprites = st
        .docs
        .iter()
        .map(|d| hs_script::OpenSprite {
            sprite: d.sprite.clone(),
            filename: d.path.to_string_lossy().into_owned(),
        })
        .collect();
    let opts = hs_script::ScriptOptions {
        params: st.g.script_params.clone(),
        cli: Some(std::rc::Rc::new(|args: &[String]| {
            run(args).map_err(|e| e.message)
        })),
        out: Box::new(|s| {
            use std::io::Write;
            let mut out = std::io::stdout().lock();
            let _ = out.write_all(s.as_bytes());
            let _ = out.flush();
        }),
    };
    let result = hs_script::run_file(file, opts, sprites).map_err(CliError::runtime)?;
    for (d, s) in st.docs.iter_mut().zip(result) {
        if d.sprite != s.sprite {
            d.sprite = s.sprite;
            d.modified = true;
        }
    }
    Ok(())
}

/// PNG in the sprite's own format: indexed for indexed sprites, RGBA otherwise.
fn write_sprite_png(sprite: &Sprite, img: &RgbaImage, path: &Path) -> CliResult {
    if sprite.color_mode == ColorMode::Indexed && !sprite.palette.is_empty() {
        let bytes = encode_png_indexed(img, &sprite.palette, sprite.transparent_index)?;
        write_bytes(&bytes, path)?;
    } else {
        write_png(img, path)?;
    }
    Ok(())
}

/// Palette from `.gpl`, `.pal`, `.hex`, `.png` or `.aseprite`/`.ase`.
fn load_palette(path: &Path) -> CliResult<Vec<hs_core::Rgba>> {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let bytes = std::fs::read(path)
        .map_err(|e| CliError::runtime(format!("cannot read {}: {e}", path.display())))?;
    Ok(match ext.as_str() {
        "png" => palette_from_png(&bytes)?,
        "aseprite" | "ase" => Sprite::from_bytes(&bytes)?.palette,
        _ => parse_palette(&String::from_utf8_lossy(&bytes))?,
    })
}

fn dither_from(g: &Global) -> CliResult<Dither> {
    let matrix = match g.dither_matrix.as_deref() {
        None | Some("bayer8x8") => 8,
        Some("bayer4x4") => 4,
        Some("bayer2x2") => 2,
        Some(other) => {
            return Err(CliError::usage(format!(
                "--dithering-matrix must be bayer8x8, bayer4x4 or bayer2x2 (got '{other}')"
            )));
        }
    };
    match g.dither_algorithm.as_deref() {
        None | Some("none") => Ok(Dither::None),
        // TODO(corpus): Aseprite's "old" algorithm is not documented; treated as ordered.
        Some("ordered") | Some("old") => Ok(Dither::Ordered(matrix)),
        Some(other) => Err(CliError::usage(format!(
            "--dithering-algorithm must be none, ordered or old (got '{other}')"
        ))),
    }
}

/// Cells of the sprite grid that lie inside the canvas, row by row.
fn grid_cells(sprite: &Sprite, img: &RgbaImage) -> Vec<RgbaImage> {
    let (gx, gy, gw, gh) = sprite.grid;
    let (gw, gh) = (gw.max(1) as i32, gh.max(1) as i32);
    let start = |off: i32, step: i32| {
        off.rem_euclid(step) - if off.rem_euclid(step) > 0 { step } else { 0 }
    };
    let mut out = Vec::new();
    let mut y = start(gy, gh);
    while y < img.height as i32 {
        let mut x = start(gx, gw);
        while x < img.width as i32 {
            out.push(img.crop(x, y, gw as u32, gh as u32));
            x += gw;
        }
        y += gh;
    }
    out
}

/// Opaque bounds of `img`, grown outward to the sprite grid (`--trim-by-grid`).
fn grid_bounds(sprite: &Sprite, img: &RgbaImage) -> Option<Rect> {
    let (x, y, w, h) = img.opaque_bounds()?;
    let (gx, gy, gw, gh) = sprite.grid;
    let (gw, gh) = (gw.max(1) as i32, gh.max(1) as i32);
    let snap_down = |v: i32, off: i32, step: i32| off + (v - off).div_euclid(step) * step;
    let snap_up = |v: i32, off: i32, step: i32| off + (v - off + step - 1).div_euclid(step) * step;
    let x0 = snap_down(x as i32, gx, gw).max(0);
    let y0 = snap_down(y as i32, gy, gh).max(0);
    let x1 = snap_up((x + w) as i32, gx, gw).min(img.width as i32);
    let y1 = snap_up((y + h) as i32, gy, gh).min(img.height as i32);
    Some(Rect {
        x: x0,
        y: y0,
        w: (x1 - x0) as u32,
        h: (y1 - y0) as u32,
    })
}

/// Output path, frames with durations, and the tag of one animation.
type AnimGroup = (PathBuf, Vec<(RgbaImage, u32)>, Option<usize>);

/// Playback order of `n` frames for an animation in direction `dir` (one loop).
fn playback_order(n: usize, dir: AniDir) -> Vec<usize> {
    let fwd: Vec<usize> = (0..n).collect();
    let rev: Vec<usize> = (0..n).rev().collect();
    let inner = |v: &[usize]| v[1..v.len().saturating_sub(1)].to_vec();
    match dir {
        AniDir::Forward => fwd,
        AniDir::Reverse => rev,
        AniDir::PingPong if n > 2 => [fwd.clone(), inner(&rev)].concat(),
        AniDir::PingPongReverse if n > 2 => [rev.clone(), inner(&fwd)].concat(),
        AniDir::PingPong => fwd,
        AniDir::PingPongReverse => rev,
    }
}

fn save_as(st: &State, out: &Path) -> CliResult {
    let doc = st
        .docs
        .last()
        .ok_or_else(|| CliError::usage("--save-as needs a sprite file before it"))?;
    let ext = out
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "png" | "gif" | "apng" | "jpg" | "jpeg" => save_images(st, doc, out, &ext),
        "aseprite" | "ase" => {
            if doc.scale == 1.0 && !doc.modified {
                // Unchanged: keep the original bytes exactly.
                if let Some(dir) = out.parent().filter(|d| !d.as_os_str().is_empty()) {
                    std::fs::create_dir_all(dir)?;
                }
                std::fs::copy(&doc.path, out)?;
                return Ok(());
            }
            let mut sprite = doc.sprite.clone();
            sprite.scale(doc.scale)?;
            sprite.save(out)?;
            Ok(())
        }
        other => Err(CliError::usage(format!(
            "cannot save as '.{other}' (supported now: .png, .gif, .apng, .jpg, .aseprite)"
        ))),
    }
}

fn save_images(st: &State, doc: &Doc, out: &Path, ext: &str) -> CliResult {
    let animated = ext == "gif" || ext == "apng";
    let out_str = out.to_string_lossy().into_owned();
    let template =
        st.g.filename_format
            .clone()
            .unwrap_or_else(|| out_str.clone());
    let splits = Splits {
        layers: doc.split_layers || template.contains("{layer}"),
        tags: doc.split_tags || template.contains("{tag}"),
        slices: doc.split_slices || template.contains("{slice}"),
    };
    let mut items = doc_items(doc, splits, st.g.ignore_empty)?;
    if st.g.trim_sprite
        && let Some(r) = union_bounds(&items)
    {
        for it in &mut items {
            it.image = it.image.crop(r.x, r.y, r.w, r.h);
        }
    }
    if st.g.trim {
        for it in &mut items {
            if let Some((x, y, w, h)) = it.image.opaque_bounds() {
                it.image = it.image.crop(x as i32, y as i32, w, h);
            }
        }
    }
    if st.g.trim_by_grid {
        for it in &mut items {
            if let Some(r) = grid_bounds(&doc.sprite, &it.image) {
                it.image = it.image.crop(r.x, r.y, r.w, r.h);
            }
        }
    }

    let has_placeholders = template.contains('{');
    let group_sizes = items.iter().fold(BTreeMap::new(), |mut m, it| {
        *m.entry(it.group).or_insert(0usize) += 1;
        m
    });

    let path_for = |it: &Item| -> PathBuf {
        let ctx = context(doc, it, Some(out));
        if has_placeholders {
            return PathBuf::from(expand_template(&template, &ctx));
        }
        let many = group_sizes[&it.group] > 1 && !animated;
        let stem = out.file_stem().unwrap_or_default().to_string_lossy();
        let ext = out.extension().unwrap_or_default().to_string_lossy();
        let mut name = stem.to_string();
        if let Some(l) = &ctx.layer {
            name.push_str(&format!(" ({l})"));
        }
        if splits.tags
            && let Some(t) = &ctx.tag
        {
            name.push_str(&format!(" #{t}"));
        }
        if let Some(s) = &ctx.slice {
            name.push_str(&format!(" ({s})"));
        }
        // TODO(corpus): confirm default names for split exports against Aseprite output.
        if name == stem {
            let plain = out.to_path_buf();
            return if many {
                sequence_path(&plain, it.index_in_group)
            } else {
                plain
            };
        }
        if many {
            name.push_str(&format!(" {}", it.index_in_group + 1));
        }
        out.with_file_name(format!("{name}.{ext}"))
    };

    if animated {
        let mut groups: BTreeMap<usize, AnimGroup> = BTreeMap::new();
        for it in items {
            let path = path_for(&it);
            groups
                .entry(it.group)
                .or_insert_with(|| (path, Vec::new(), it.tag))
                .1
                .push((it.image, it.duration));
        }
        let selected_tag = doc.sel.tag.as_ref().and_then(|n| doc.sprite.find_tag(n));
        for (_, (path, frames, tag)) in groups {
            // Animations play in the tag's direction.
            // TODO(corpus): confirm that Aseprite applies the direction to GIF export.
            let dir = tag
                .map(|t| doc.sprite.tags[t].direction)
                .or(selected_tag.map(|t| t.direction))
                .unwrap_or_default();
            let frames: Vec<_> = playback_order(frames.len(), dir)
                .into_iter()
                .map(|i| frames[i].clone())
                .collect();
            if st.g.verbose {
                eprintln!("hsprite: writing {}", path.display());
            }
            // Frames of different sizes (after --trim) are padded to the largest.
            let w = frames.iter().map(|f| f.0.width).max().unwrap_or(1);
            let h = frames.iter().map(|f| f.0.height).max().unwrap_or(1);
            let frames: Vec<_> = frames
                .into_iter()
                .map(|(img, d)| (img.crop(0, 0, w, h), d))
                .collect();
            if ext == "gif" {
                write_gif(&frames, &path)?;
            } else {
                write_apng(&frames, &path)?;
            }
        }
        return Ok(());
    }

    for it in &items {
        let path = path_for(it);
        if st.g.verbose {
            eprintln!("hsprite: writing {}", path.display());
        }
        if ext == "png" {
            write_sprite_png(&doc.sprite, &it.image, &path)?;
        } else {
            hs_export::write_jpeg(&it.image, &path)?;
        }
    }
    Ok(())
}

/// Default JSON frame name: `{title}[ ({layer})][ #{tag}][ ({slice})][ {frame}].{extension}`.
fn default_frame_name(doc: &Doc, it: &Item, splits: Splits, many_frames: bool) -> String {
    if doc.export_tileset {
        return expand_template(
            "{title} ({layer}) {frame}.{extension}",
            &context(doc, it, None),
        );
    }
    let mut fmt = String::from("{title}");
    if splits.layers {
        fmt.push_str(" ({layer})");
    }
    if splits.tags {
        fmt.push_str(" #{tag}");
    }
    if splits.slices {
        fmt.push_str(" ({slice})");
    }
    if many_frames {
        fmt.push_str(" {frame}");
    }
    // TODO(corpus): confirm how Aseprite names --split-grid cells.
    if let Some(cell) = it.cell {
        fmt.push_str(&format!(" [{cell}]"));
    }
    fmt.push_str(".{extension}");
    expand_template(&fmt, &context(doc, it, None))
}

fn export_sheet(st: &State) -> CliResult {
    let g = &st.g;
    let mut sheet_items = Vec::new();
    let mut tags = Vec::new();
    let mut layers = Vec::new();
    let mut slices = Vec::new();

    for doc in &st.docs {
        let splits = Splits {
            layers: doc.split_layers,
            tags: doc.split_tags,
            slices: doc.split_slices,
        };
        let items = doc_items(doc, splits, false)?;
        let trim_rect = if g.trim_sprite {
            union_bounds(&items)
        } else {
            None
        };
        let many_frames = doc.sprite.frames.len() > 1;
        let offset = sheet_items.len();

        // Tags refer to positions in the frame list of this sheet.
        let positions: Vec<usize> = items
            .iter()
            .filter(|it| it.group == 0)
            .map(|it| it.frame)
            .collect();
        if g.list_tags {
            for mut t in json_tags(&doc.sprite, 0) {
                if let Some(fmt) = &g.tagname_format {
                    let ctx = FilenameContext {
                        source: doc.path.clone(),
                        tag: Some(t.name.clone()),
                        ..Default::default()
                    };
                    t.name = expand_template(fmt, &ctx);
                }
                let inside: Vec<usize> = positions
                    .iter()
                    .enumerate()
                    .filter(|(_, f)| (t.from..=t.to).contains(*f))
                    .map(|(p, _)| p)
                    .collect();
                if let (Some(&a), Some(&b)) = (inside.first(), inside.last()) {
                    t.from = offset + a;
                    t.to = offset + b;
                    tags.push(t);
                }
            }
        }
        if g.list_layers {
            let opts = doc.sel.render_options(&doc.sprite)?;
            layers.extend(json_layers(&doc.sprite, |i| {
                layer_is_rendered(&doc.sprite, &opts, i)
            }));
        }
        if g.list_slices {
            slices.extend(json_slices(&doc.sprite, doc.scale));
        }

        for it in items {
            let filename = match &g.filename_format {
                Some(fmt) => expand_template(fmt, &context(doc, &it, None)),
                None => default_frame_name(doc, &it, splits, many_frames),
            };
            let canvas = (it.image.width, it.image.height);
            let grid_rect = if g.trim_by_grid {
                grid_bounds(&doc.sprite, &it.image)
            } else {
                None
            };
            let mut item = SheetItem::new(it.image, filename, it.duration);
            if let Some(r) = trim_rect.or(grid_rect) {
                item.image = item.image.crop(r.x, r.y, r.w, r.h);
                item.canvas = Some(((r.x, r.y), canvas));
            }
            sheet_items.push(item);
        }
    }

    let mut opts = g.sheet_opts.clone();
    opts.trim = g.trim;
    let sheet = build_sheet(&sheet_items, &opts);

    // Indexed sprites that share one palette give an indexed sheet, as in Aseprite.
    let shared_palette = st.docs.first().map(|d| &d.sprite).filter(|first| {
        first.color_mode == ColorMode::Indexed
            && !first.palette.is_empty()
            && st.docs.iter().all(|d| {
                d.sprite.color_mode == ColorMode::Indexed
                    && d.sprite.palette == first.palette
                    && d.sprite.transparent_index == first.transparent_index
            })
    });

    if let Some(path) = &g.sheet {
        if g.verbose {
            eprintln!("hsprite: writing {}", path.display());
        }
        match &shared_palette {
            Some(s) => write_sprite_png(s, &sheet.image, path)?,
            None => write_png(&sheet.image, path)?,
        }
    }
    if let Some(data) = &g.data {
        let meta = JsonMeta {
            image: g
                .sheet
                .as_ref()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().into_owned()),
            format: if shared_palette.is_some() {
                "I8".into()
            } else {
                "RGBA8888".into()
            },
            size: (sheet.image.width, sheet.image.height),
            scale: st.docs.first().map_or(1.0, |d| d.scale),
            frame_tags: g.list_tags.then_some(tags),
            layers: g.list_layers.then_some(layers),
            slices: g.list_slices.then_some(slices),
        };
        let text = write_json(&sheet.frames, &meta, g.format);
        if data.is_empty() {
            print!("{text}");
        } else {
            let path = Path::new(data);
            if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
                std::fs::create_dir_all(dir)?;
            }
            std::fs::write(path, text)?;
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

    #[test]
    fn playback_orders() {
        assert_eq!(playback_order(4, AniDir::Reverse), vec![3, 2, 1, 0]);
        assert_eq!(playback_order(4, AniDir::PingPong), vec![0, 1, 2, 3, 2, 1]);
        assert_eq!(playback_order(3, AniDir::PingPongReverse), vec![2, 1, 0, 1]);
        assert_eq!(playback_order(2, AniDir::PingPong), vec![0, 1]);
    }

    #[test]
    fn grid_snapping() {
        let mut s = Sprite::new(32, 32, hs_core::ColorMode::Rgba);
        s.grid = (0, 0, 8, 8);
        let mut img = RgbaImage::new(32, 32);
        img.put(9, 3, hs_core::Rgba::new(1, 1, 1, 255));
        img.put(17, 12, hs_core::Rgba::new(1, 1, 1, 255));
        assert_eq!(
            grid_bounds(&s, &img).unwrap(),
            Rect {
                x: 8,
                y: 0,
                w: 16,
                h: 16
            }
        );
        assert_eq!(grid_cells(&s, &img).len(), 16);
    }

    #[test]
    fn crop_rect() {
        assert_eq!(
            parse_rect("1, 2,3,4").unwrap(),
            Rect {
                x: 1,
                y: 2,
                w: 3,
                h: 4
            }
        );
        assert!(parse_rect("1,2,3").is_err());
    }
}
