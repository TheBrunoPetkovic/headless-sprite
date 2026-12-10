//! `app.useTool` and `app.command.*`.

use hs_core::{Dither, LayerKind, Rgba, Sprite};
use hs_render::{RenderOptions, render_frame};
use mlua::{Lua, Result as LResult, Table, Value};

use crate::doc::*;
use crate::image::{encode, from_rgba};
use crate::types::*;

pub fn active_doc(lua: &Lua) -> LResult<Doc> {
    app(lua)?
        .borrow()
        .active
        .clone()
        .ok_or_else(|| rt("there is no active sprite"))
}

/// Active layer index of `doc` (must be the active sprite).
pub fn active_layer(lua: &Lua, doc: &Doc) -> LResult<usize> {
    let id = app(lua)?
        .borrow()
        .layer
        .ok_or_else(|| rt("there is no active layer"))?;
    doc.borrow()
        .sprite
        .layer_by_id(id)
        .ok_or_else(|| rt("the active layer was deleted"))
}

fn active_frame(lua: &Lua, doc: &Doc) -> LResult<usize> {
    let f = app(lua)?.borrow().frame;
    Ok(f.min(doc.borrow().sprite.frames.len() - 1))
}

fn transparent_px(s: &Sprite) -> Vec<u8> {
    s.transparent_pixel()
}

// --- app.useTool -------------------------------------------------------------------------------

pub fn use_tool(lua: &Lua, t: Table) -> LResult<()> {
    let tool = match t.get::<Value>("tool")? {
        Value::String(s) => s.to_string_lossy(),
        Value::Table(t) => t.get::<String>("id")?,
        Value::Nil => "pencil".into(),
        _ => return Err(rt("useTool: tool must be a string")),
    };
    let app_state = app(lua)?;
    let button = int(&t.get::<Value>("button")?).unwrap_or(1);
    let color = match t.get::<Value>("color")? {
        Value::Nil if button == 2 => app_state.borrow().bg,
        Value::Nil => app_state.borrow().fg,
        v => {
            let pal = app_state
                .borrow()
                .active
                .as_ref()
                .map(|d| d.borrow().sprite.palette.clone())
                .unwrap_or_default();
            color_from_args(&[v], &pal)?
        }
    };
    let brush = Brush::from_value(&t.get::<Value>("brush")?)?;
    let points: Vec<Point> = match t.get::<Value>("points")? {
        Value::Table(pts) => pts
            .sequence_values::<Value>()
            .map(|v| Point::from_args(&[v?]))
            .collect::<LResult<_>>()?,
        Value::Nil => Vec::new(),
        _ => return Err(rt("useTool: points must be a table of Points")),
    };
    if points.is_empty() {
        return Err(rt("useTool: no points"));
    }

    // Target: cel, else layer/frame, else the active ones.
    let (doc, layer, frame) = match t.get::<Value>("cel")? {
        Value::UserData(ud) if ud.is::<LCel>() => {
            let c = ud.borrow::<LCel>()?.clone();
            let li = c
                .doc
                .borrow()
                .sprite
                .layer_by_id(c.layer)
                .ok_or_else(|| rt("the layer was deleted"))?;
            (c.doc.clone(), li, c.frame)
        }
        _ => {
            let layer_v = t.get::<Value>("layer")?;
            let (doc, li) = match layer_v {
                Value::UserData(ud) if ud.is::<LLayer>() => {
                    let l = ud.borrow::<LLayer>()?.clone();
                    let i = l.index()?;
                    (l.doc.clone(), i)
                }
                _ => {
                    let d = active_doc(lua)?;
                    let i = active_layer(lua, &d)?;
                    (d, i)
                }
            };
            let frame = match t.get::<Value>("frame")? {
                Value::Nil => active_frame(lua, &doc)?,
                v => frame_index(&v, doc.borrow().sprite.frames.len())?,
            };
            (doc, li, frame)
        }
    };

    let contiguous = t.get::<Option<bool>>("contiguous")?.unwrap_or(true);
    let tolerance = int(&t.get::<Value>("tolerance")?)
        .unwrap_or(0)
        .clamp(0, 255) as u8;

    let mut d = doc.borrow_mut();
    if d.sprite.layers[layer].kind != LayerKind::Image {
        return Err(rt("useTool: the target layer is not a pixel layer"));
    }
    let (mode, pal, ti) = (
        d.sprite.color_mode,
        d.sprite.palette.clone(),
        d.sprite.transparent_index,
    );
    let px = if tool == "eraser" {
        transparent_px(&d.sprite)
    } else {
        encode(color, mode, &pal, ti)
    };
    let size = brush.size;
    let first = points[0];
    let last = *points.last().expect("non-empty");
    let (bx, by) = (first.x.min(last.x), first.y.min(last.y));
    let (bw, bh) = (first.x.abs_diff(last.x) + 1, first.y.abs_diff(last.y) + 1);
    match tool.as_str() {
        "pencil" | "eraser" => d.sprite.edit_canvas(layer, frame, |img| {
            if points.len() == 1 {
                hs_draw::stamp(img, first.x, first.y, &px, size);
            }
            for w in points.windows(2) {
                hs_draw::line(img, w[0].x, w[0].y, w[1].x, w[1].y, &px, size);
            }
        }),
        "line" => d.sprite.edit_canvas(layer, frame, |img| {
            hs_draw::line(img, first.x, first.y, last.x, last.y, &px, size)
        }),
        "rectangle" => d.sprite.edit_canvas(layer, frame, |img| {
            hs_draw::rect(img, bx, by, bw, bh, &px, false)
        }),
        "filled_rectangle" => d.sprite.edit_canvas(layer, frame, |img| {
            hs_draw::rect(img, bx, by, bw, bh, &px, true)
        }),
        "ellipse" => d.sprite.edit_canvas(layer, frame, |img| {
            hs_draw::ellipse(img, bx, by, bw, bh, &px, false)
        }),
        "filled_ellipse" => d.sprite.edit_canvas(layer, frame, |img| {
            hs_draw::ellipse(img, bx, by, bw, bh, &px, true)
        }),
        "paint_bucket" => d.sprite.edit_canvas(layer, frame, |img| {
            hs_draw::fill(img, first.x, first.y, &px, contiguous, tolerance);
        }),
        other => {
            return Err(rt(format!(
                "app.useTool: tool '{other}' is not supported by hsprite (supported: pencil, \
                 eraser, line, rectangle, filled_rectangle, ellipse, filled_ellipse, paint_bucket)"
            )));
        }
    }
    .map_err(rt)?;
    d.modified = true;
    Ok(())
}

// --- layer operations --------------------------------------------------------------------------

/// Replaces all layers with one layer holding the rendered frames.
pub fn flatten(doc: &Doc) -> LResult<()> {
    let mut d = doc.borrow_mut();
    let s = &mut d.sprite;
    let had_background = s.layers.iter().any(|l| l.background);
    let rendered: Vec<_> = (0..s.frames.len())
        .map(|f| render_frame(s, f, &RenderOptions::default()))
        .collect();
    let next_id = s.layers.iter().map(|l| l.id).max().unwrap_or(0) + 1;
    s.layers.clear();
    s.cels.clear();
    let name = if had_background {
        "Background"
    } else {
        "Flattened"
    };
    let li = s.add_layer(name, LayerKind::Image, None).map_err(rt)?;
    s.layers[li].id = next_id;
    s.layers[li].background = had_background;
    for (f, img) in rendered.iter().enumerate() {
        let image = from_rgba(img, s.color_mode, &s.palette, s.transparent_index);
        s.set_cel_image(li, f, image, 0, 0).map_err(rt)?;
    }
    s.trim_cels();
    d.modified = true;
    Ok(())
}

/// Merges a layer into the layer below it.
pub fn merge_down(doc: &Doc, layer: usize) -> LResult<usize> {
    let mut d = doc.borrow_mut();
    let s = &mut d.sprite;
    let parent = s.layers[layer].parent;
    let siblings = s.children(parent);
    let pos = siblings
        .iter()
        .position(|&i| i == layer)
        .ok_or_else(|| rt("layer not found"))?;
    let below = *pos
        .checked_sub(1)
        .and_then(|p| siblings.get(p))
        .ok_or_else(|| rt("MergeDownLayer: there is no layer below"))?;
    if s.layers[layer].kind != LayerKind::Image || s.layers[below].kind != LayerKind::Image {
        return Err(rt("MergeDownLayer: only pixel layers can be merged"));
    }
    let opts = RenderOptions {
        include_hidden: true,
        only_layers: Some(vec![below, layer]),
        exclude_layers: Vec::new(),
    };
    let rendered: Vec<_> = (0..s.frames.len())
        .map(|f| render_frame(s, f, &opts))
        .collect();
    for (f, img) in rendered.iter().enumerate() {
        let image = from_rgba(img, s.color_mode, &s.palette, s.transparent_index);
        s.set_cel_image(below, f, image, 0, 0).map_err(rt)?;
    }
    s.layers[below].opacity = 255;
    s.layers[below].blend_mode = hs_core::BlendMode::Normal;
    s.remove_layer(layer).map_err(rt)?;
    s.trim_cels();
    d.modified = true;
    Ok(below)
}

fn opaque_bounds(s: &Sprite) -> Option<Rect> {
    let mut r = Rect::default();
    for f in 0..s.frames.len() {
        if let Some((x, y, w, h)) = render_frame(s, f, &RenderOptions::default()).opaque_bounds() {
            r = r.union(&Rect {
                x: x as i32,
                y: y as i32,
                w: w as i32,
                h: h as i32,
            });
        }
    }
    (!r.is_empty()).then_some(r)
}

// --- app.command -------------------------------------------------------------------------------

fn s_opt(t: &Option<Table>, k: &str) -> LResult<Option<String>> {
    match t {
        Some(t) => match t.get::<Value>(k)? {
            Value::Nil => Ok(None),
            Value::String(s) => Ok(Some(s.to_string_lossy())),
            v => Ok(Some(v.to_string()?)),
        },
        None => Ok(None),
    }
}

fn n_opt(t: &Option<Table>, k: &str) -> LResult<Option<f64>> {
    match t {
        Some(t) => Ok(num(&t.get::<Value>(k)?)),
        None => Ok(None),
    }
}

fn b_opt(t: &Option<Table>, k: &str) -> LResult<Option<bool>> {
    match t {
        Some(t) => match t.get::<Value>(k)? {
            Value::Boolean(b) => Ok(Some(b)),
            Value::Nil => Ok(None),
            v => Ok(Some(int(&v).is_some_and(|n| n != 0))),
        },
        None => Ok(None),
    }
}

fn v_opt(t: &Option<Table>, k: &str) -> LResult<Value> {
    match t {
        Some(t) => t.get(k),
        None => Ok(Value::Nil),
    }
}

/// Runs `app.command.<name>(params)`.
pub fn run_command(lua: &Lua, name: &str, p: Option<Table>) -> LResult<()> {
    let p = &p;
    match name {
        "ChangePixelFormat" => {
            let doc = active_doc(lua)?;
            let format = s_opt(p, "format")?.unwrap_or_else(|| "rgb".into());
            let mode = mode_from_value(&Value::String(lua.create_string(&format)?))?;
            let dither = match s_opt(p, "dithering")?.as_deref() {
                None | Some("none") => Dither::None,
                Some(_) => {
                    let m = s_opt(p, "dithering-matrix")?
                        .or(s_opt(p, "ditheringMatrix")?)
                        .unwrap_or_default();
                    Dither::Ordered(if m.contains('2') {
                        2
                    } else if m.contains('4') {
                        4
                    } else {
                        8
                    })
                }
            };
            let mut d = doc.borrow_mut();
            d.sprite.convert_color_mode(mode, dither).map_err(rt)?;
            d.modified = true;
        }
        "SpriteSize" => {
            let doc = active_doc(lua)?;
            let mut d = doc.borrow_mut();
            let (w, h) = (f64::from(d.sprite.width), f64::from(d.sprite.height));
            let lock = b_opt(p, "lockRatio")?.unwrap_or(false);
            let scale = n_opt(p, "scale")?;
            let mut fx = n_opt(p, "scaleX")?.or(scale).unwrap_or(1.0);
            let mut fy = n_opt(p, "scaleY")?.or(scale).unwrap_or(1.0);
            if let Some(nw) = n_opt(p, "width")? {
                fx = nw / w;
                if lock && n_opt(p, "height")?.is_none() {
                    fy = fx;
                }
            }
            if let Some(nh) = n_opt(p, "height")? {
                fy = nh / h;
                if lock && n_opt(p, "width")?.is_none() {
                    fx = fy;
                }
            }
            d.sprite.scale_xy(fx, fy).map_err(rt)?;
            d.modified = true;
        }
        "CanvasSize" => {
            let doc = active_doc(lua)?;
            let mut d = doc.borrow_mut();
            let (w, h) = (d.sprite.width as i32, d.sprite.height as i32);
            let r = match v_opt(p, "bounds")? {
                Value::Nil => {
                    let g = |k| -> LResult<i32> { Ok(n_opt(p, k)?.unwrap_or(0.0).round() as i32) };
                    let (l, t, r, b) = (g("left")?, g("top")?, g("right")?, g("bottom")?);
                    Rect {
                        x: -l,
                        y: -t,
                        w: w + l + r,
                        h: h + t + b,
                    }
                }
                v => Rect::from_args(&[v])?,
            };
            if r.is_empty() {
                return Err(rt("CanvasSize: the new canvas is empty"));
            }
            d.sprite
                .crop_canvas(r.x, r.y, r.w as u32, r.h as u32)
                .map_err(rt)?;
            d.modified = true;
        }
        "CropSprite" => {
            let doc = active_doc(lua)?;
            let mut d = doc.borrow_mut();
            let r = match v_opt(p, "bounds")? {
                Value::Nil => d
                    .selection
                    .ok_or_else(|| rt("CropSprite: nothing selected"))?,
                v => Rect::from_args(&[v])?,
            };
            d.sprite
                .crop_canvas(r.x, r.y, r.w.max(1) as u32, r.h.max(1) as u32)
                .map_err(rt)?;
            d.modified = true;
        }
        "AutocropSprite" | "TrimSprite" => {
            let doc = active_doc(lua)?;
            let mut d = doc.borrow_mut();
            if let Some(r) = opaque_bounds(&d.sprite) {
                d.sprite
                    .crop_canvas(r.x, r.y, r.w as u32, r.h as u32)
                    .map_err(rt)?;
                d.modified = true;
            }
        }
        "Flip" => {
            let doc = active_doc(lua)?;
            let horizontal = s_opt(p, "orientation")?.as_deref() != Some("vertical");
            if s_opt(p, "target")?.as_deref() == Some("canvas") {
                doc.borrow_mut().sprite.flip(horizontal);
            } else {
                let layer = active_layer(lua, &doc)?;
                let frame = active_frame(lua, &doc)?;
                let mut d = doc.borrow_mut();
                d.sprite
                    .edit_canvas(layer, frame, |img| {
                        let src = img.clone();
                        for y in 0..img.height {
                            for x in 0..img.width {
                                let (sx, sy) = if horizontal {
                                    (img.width - 1 - x, y)
                                } else {
                                    (x, img.height - 1 - y)
                                };
                                if let Some(px) = hs_draw::get(&src, sx as i32, sy as i32) {
                                    hs_draw::put(img, x as i32, y as i32, px);
                                }
                            }
                        }
                    })
                    .map_err(rt)?;
            }
            doc.borrow_mut().modified = true;
        }
        "RotateCanvas" => {
            let doc = active_doc(lua)?;
            let angle = n_opt(p, "angle")?.unwrap_or(90.0).round() as i64;
            let q = match angle.rem_euclid(360) {
                0 => 0,
                90 => 1,
                180 => 2,
                270 => 3,
                _ => return Err(rt("RotateCanvas: angle must be a multiple of 90")),
            };
            let mut d = doc.borrow_mut();
            d.sprite.rotate(q);
            d.modified = true;
        }
        "FlattenLayers" => {
            let doc = active_doc(lua)?;
            flatten(&doc)?;
            let id = default_layer(&doc.borrow().sprite);
            app(lua)?.borrow_mut().layer = id;
        }
        "MergeDownLayer" => {
            let doc = active_doc(lua)?;
            let layer = active_layer(lua, &doc)?;
            let below = merge_down(&doc, layer)?;
            let id = doc.borrow().sprite.layers.get(below).map(|l| l.id);
            app(lua)?.borrow_mut().layer = id;
        }
        "NewLayer" => {
            let doc = active_doc(lua)?;
            let group = b_opt(p, "group")?.unwrap_or(false);
            let tilemap = b_opt(p, "tilemap")?.unwrap_or(false);
            let mut d = doc.borrow_mut();
            let n = d.sprite.layers.len() + 1;
            let name = s_opt(p, "name")?.unwrap_or_else(|| {
                if group {
                    format!("Group {n}")
                } else if tilemap {
                    format!("Tilemap {n}")
                } else {
                    format!("Layer {n}")
                }
            });
            let kind = if group {
                LayerKind::Group
            } else if tilemap {
                // A new tileset sized by the sprite grid; tile 0 is the empty tile.
                let (_, _, tw, th) = d.sprite.grid;
                let empty = d.sprite.blank_image(tw, th);
                d.sprite.tilesets.push(hs_core::Tileset {
                    name: String::new(),
                    tile_width: tw,
                    tile_height: th,
                    tiles: vec![std::sync::Arc::new(empty)],
                });
                LayerKind::Tilemap {
                    tileset: d.sprite.tilesets.len() - 1,
                }
            } else {
                LayerKind::Image
            };
            let i = d.sprite.add_layer(name, kind, None).map_err(rt)?;
            let id = d.sprite.layers[i].id;
            d.modified = true;
            drop(d);
            app(lua)?.borrow_mut().layer = Some(id);
        }
        "RemoveLayer" => {
            let doc = active_doc(lua)?;
            let layer = active_layer(lua, &doc)?;
            let mut d = doc.borrow_mut();
            d.sprite.remove_layer(layer).map_err(rt)?;
            d.modified = true;
            let id = default_layer(&d.sprite);
            drop(d);
            app(lua)?.borrow_mut().layer = id;
        }
        "NewFrame" => {
            let doc = active_doc(lua)?;
            let frame = active_frame(lua, &doc)?;
            let mut d = doc.borrow_mut();
            let dur = d.sprite.frames[frame].duration_ms;
            let empty = s_opt(p, "content")?.as_deref() == Some("empty");
            let at = d
                .sprite
                .insert_frame(frame + 1, dur, (!empty).then_some(frame))
                .map_err(rt)?;
            for ((_, f), c) in d.sprite.cels.iter_mut() {
                if *f == at {
                    c.linked_from = None;
                }
            }
            d.modified = true;
            drop(d);
            app(lua)?.borrow_mut().frame = at;
        }
        "RemoveFrame" => {
            let doc = active_doc(lua)?;
            let frame = active_frame(lua, &doc)?;
            let mut d = doc.borrow_mut();
            if d.sprite.frames.len() == 1 {
                return Err(rt("RemoveFrame: a sprite needs at least one frame"));
            }
            d.sprite.remove_frame(frame).map_err(rt)?;
            d.modified = true;
            let left = d.sprite.frames.len();
            drop(d);
            let app = app(lua)?;
            let mut a = app.borrow_mut();
            a.frame = a.frame.min(left - 1);
        }
        "GotoFrame" | "GotoFirstFrame" | "GotoLastFrame" | "GotoNextFrame"
        | "GotoPreviousFrame" => {
            let doc = active_doc(lua)?;
            let n = doc.borrow().sprite.frames.len();
            let app = app(lua)?;
            let mut a = app.borrow_mut();
            a.frame = match name {
                "GotoFirstFrame" => 0,
                "GotoLastFrame" => n - 1,
                "GotoNextFrame" => (a.frame + 1) % n,
                "GotoPreviousFrame" => (a.frame + n - 1) % n,
                _ => {
                    let f = n_opt(p, "frame")?.unwrap_or(1.0).round() as i64;
                    (f.clamp(1, n as i64) - 1) as usize
                }
            };
        }
        "InvertColor" | "Outline" | "ReplaceColor" => {
            let doc = active_doc(lua)?;
            let layer = active_layer(lua, &doc)?;
            let frame = active_frame(lua, &doc)?;
            let fg = app(lua)?.borrow().fg;
            let mut d = doc.borrow_mut();
            let (mode, pal, ti) = (
                d.sprite.color_mode,
                d.sprite.palette.clone(),
                d.sprite.transparent_index,
            );
            let transparent = d.sprite.transparent_pixel();
            let color_of = |v: Value, default: Color| -> LResult<Color> {
                if v.is_nil() {
                    Ok(default)
                } else {
                    color_from_args(&[v], &pal)
                }
            };
            match name {
                "InvertColor" => d.sprite.edit_canvas(layer, frame, |img| {
                    for y in 0..img.height {
                        for x in 0..img.width {
                            let c = img.rgba_at(x, y, &pal, Some(ti));
                            if c.a == 0 {
                                continue;
                            }
                            let inv = Rgba::new(255 - c.r, 255 - c.g, 255 - c.b, c.a);
                            hs_draw::put(
                                img,
                                x as i32,
                                y as i32,
                                &encode(Color::rgb(inv), mode, &pal, ti),
                            );
                        }
                    }
                }),
                "Outline" => {
                    let c = color_of(v_opt(p, "color")?, fg)?;
                    let px = encode(c, mode, &pal, ti);
                    let diagonal = s_opt(p, "matrix")?.as_deref() == Some("square");
                    let inside = match s_opt(p, "place")?.as_deref() {
                        None | Some("outside") => false,
                        Some("inside") => true,
                        Some(other) => {
                            return Err(rt(format!(
                                "Outline: place must be \"outside\" or \"inside\", not {other:?}"
                            )));
                        }
                    };
                    d.sprite.edit_canvas(layer, frame, |img| {
                        if inside {
                            hs_draw::outline_inside(img, &px, &transparent, diagonal);
                        } else {
                            hs_draw::outline(img, &px, &transparent, diagonal);
                        }
                    })
                }
                _ => {
                    let from = encode(color_of(v_opt(p, "from")?, fg)?, mode, &pal, ti);
                    let to = encode(color_of(v_opt(p, "to")?, Color::default())?, mode, &pal, ti);
                    d.sprite.edit_canvas(layer, frame, |img| {
                        hs_draw::replace_color(img, &from, &to);
                    })
                }
            }
            .map_err(rt)?;
            d.modified = true;
        }
        "HueSaturation" | "BrightnessContrast" | "ConvolutionMatrix" => {
            use hs_draw::filters;
            let kernel = if name == "ConvolutionMatrix" {
                let res = s_opt(p, "fromResource")?
                    .ok_or_else(|| rt("ConvolutionMatrix: fromResource is required"))?;
                Some(filters::Kernel::named(&res).ok_or_else(|| {
                    rt(format!(
                        "ConvolutionMatrix: unknown matrix {res:?} (known: {})",
                        filters::KERNEL_NAMES.join(", ")
                    ))
                })?)
            } else {
                None
            };
            let num = |k: &str| -> LResult<f32> { Ok(n_opt(p, k)?.unwrap_or(0.0) as f32) };
            let (hue, sat, light, alpha) = (
                num("hue")?,
                num("saturation")?,
                num("lightness")?,
                num("alpha")?,
            );
            let (bright, contrast) = (num("brightness")?, num("contrast")?);
            let doc = active_doc(lua)?;
            let layer = active_layer(lua, &doc)?;
            let frame = active_frame(lua, &doc)?;
            let mut d = doc.borrow_mut();
            let sel = d.selection;
            let (mode, pal, ti) = (
                d.sprite.color_mode,
                d.sprite.palette.clone(),
                d.sprite.transparent_index,
            );
            d.sprite
                .edit_canvas(layer, frame, |img| {
                    let (w, h) = (img.width, img.height);
                    let mut px: Vec<Rgba> = (0..h)
                        .flat_map(|y| (0..w).map(move |x| (x, y)))
                        .map(|(x, y)| img.rgba_at(x, y, &pal, Some(ti)))
                        .collect();
                    let before = px.clone();
                    let mask: Option<Vec<bool>> = sel.map(|r| {
                        (0..h as i32)
                            .flat_map(|y| (0..w as i32).map(move |x| (x, y)))
                            .map(|(x, y)| x >= r.x && y >= r.y && x < r.x + r.w && y < r.y + r.h)
                            .collect()
                    });
                    let m = mask.as_deref();
                    match name {
                        "HueSaturation" => {
                            filters::hue_saturation(&mut px, m, hue, sat, light, alpha)
                        }
                        "BrightnessContrast" => {
                            filters::brightness_contrast(&mut px, m, bright, contrast)
                        }
                        _ => {
                            if let Some(k) = &kernel {
                                filters::convolve(&mut px, w, h, m, k)
                            }
                        }
                    }
                    for (i, (a, b)) in before.iter().zip(&px).enumerate() {
                        if a != b {
                            let (x, y) = ((i as u32 % w) as i32, (i as u32 / w) as i32);
                            hs_draw::put(img, x, y, &encode(Color::rgb(*b), mode, &pal, ti));
                        }
                    }
                })
                .map_err(rt)?;
            d.modified = true;
        }
        "ColorQuantization" => {
            let doc = active_doc(lua)?;
            let n = n_opt(p, "maxColors")?.unwrap_or(256.0).clamp(1.0, 256.0) as usize;
            let mut d = doc.borrow_mut();
            let colors = hs_core::median_cut(&d.sprite.used_colors(), n);
            d.sprite.set_palette(colors).map_err(rt)?;
            d.modified = true;
        }
        "LoadPalette" => {
            let doc = active_doc(lua)?;
            let file =
                s_opt(p, "filename")?.ok_or_else(|| rt("LoadPalette: filename is required"))?;
            let colors = crate::export::load_palette(&file)?;
            doc.borrow_mut().sprite.set_palette(colors).map_err(rt)?;
        }
        "BackgroundFromLayer" | "LayerFromBackground" => {
            let doc = active_doc(lua)?;
            let layer = active_layer(lua, &doc)?;
            doc.borrow_mut().sprite.layers[layer].background = name == "BackgroundFromLayer";
        }
        "SaveFile" | "SaveFileAs" | "SaveFileCopyAs" => {
            let doc = active_doc(lua)?;
            let file = match s_opt(p, "filename")? {
                Some(f) => f,
                None if name == "SaveFile" => doc.borrow().filename.clone(),
                None => return Err(rt(format!("{name}: filename is required"))),
            };
            if file.is_empty() {
                return Err(rt(format!("{name}: the sprite has no filename")));
            }
            save_doc(lua, &doc, &file)?;
            if name != "SaveFileCopyAs" {
                let mut d = doc.borrow_mut();
                d.filename = file;
                d.modified = false;
            }
        }
        "ExportSpriteSheet" => export_sprite_sheet(lua, p)?,
        "Undo" | "Redo" => {
            return Err(rt(format!(
                "app.command.{name}: hsprite has no undo history (scripts run without one)"
            )));
        }
        other => {
            return Err(rt(format!(
                "app.command.{other} is not supported by hsprite yet"
            )));
        }
    }
    Ok(())
}

fn export_sprite_sheet(lua: &Lua, p: &Option<Table>) -> LResult<()> {
    let doc = active_doc(lua)?;
    let cli = app(lua)?
        .borrow()
        .cli
        .clone()
        .ok_or_else(|| rt("ExportSpriteSheet needs the hsprite CLI"))?;
    let tmp = temp_dir()?;
    let title = std::path::Path::new(&doc.borrow().filename)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Sprite".into());
    let src = tmp.join(format!("{title}.aseprite"));
    {
        let mut s = doc.borrow().sprite.clone();
        s.trim_cels();
        s.save(&src).map_err(rt)?;
    }
    let mut args: Vec<String> = vec!["-b".into()];
    let flag = |args: &mut Vec<String>, key: &str, cli_name: &str, default: bool| -> LResult<()> {
        if b_opt(p, key)?.unwrap_or(default) {
            args.push(cli_name.into());
        }
        Ok(())
    };
    if let Some(l) = s_opt(p, "layer")?.filter(|s| !s.is_empty()) {
        args.extend(["--layer".into(), l]);
    }
    if let Some(t) = s_opt(p, "tag")?.filter(|s| !s.is_empty()) {
        args.extend(["--tag".into(), t]);
    }
    flag(&mut args, "splitLayers", "--split-layers", false)?;
    flag(&mut args, "splitTags", "--split-tags", false)?;
    flag(&mut args, "splitGrid", "--split-grid", false)?;
    let texture = s_opt(p, "textureFilename")?.filter(|s| !s.is_empty());
    let data = s_opt(p, "dataFilename")?.filter(|s| !s.is_empty());
    // Lists only go into the JSON file (never to stdout, which may be an MCP channel).
    if data.is_some() {
        flag(&mut args, "listLayers", "--list-layers", true)?;
        flag(&mut args, "listTags", "--list-tags", true)?;
        flag(&mut args, "listSlices", "--list-slices", true)?;
    }
    args.push(src.to_string_lossy().into_owned());
    if texture.is_none() && data.is_none() {
        let _ = std::fs::remove_dir_all(&tmp);
        return Err(rt(
            "ExportSpriteSheet: set textureFilename and/or dataFilename",
        ));
    }
    let sheet = texture.unwrap_or_else(|| tmp.join("sheet.png").to_string_lossy().into_owned());
    args.extend(["--sheet".into(), sheet]);
    if let Some(d) = data {
        args.extend(["--data".into(), d]);
        let format = match v_opt(p, "dataFormat")? {
            Value::Nil => "json-hash".to_string(),
            v => match int(&v) {
                Some(1) => "json-array".into(),
                Some(_) => "json-hash".into(),
                None => {
                    let s = v.to_string()?;
                    if s.contains("array") {
                        "json-array".into()
                    } else {
                        "json-hash".into()
                    }
                }
            },
        };
        args.extend(["--format".into(), format]);
    }
    let sheet_type = match v_opt(p, "type")? {
        Value::Nil => None,
        v => Some(match int(&v) {
            Some(1) => "horizontal".to_string(),
            Some(2) => "vertical".into(),
            Some(3) => "rows".into(),
            Some(4) => "columns".into(),
            Some(5) => "packed".into(),
            _ => v.to_string()?.to_ascii_lowercase(),
        }),
    };
    if let Some(t) = sheet_type {
        args.extend(["--sheet-type".into(), t]);
    }
    for (key, name) in [
        ("columns", "--sheet-columns"),
        ("rows", "--sheet-rows"),
        ("width", "--sheet-width"),
        ("height", "--sheet-height"),
        ("borderPadding", "--border-padding"),
        ("shapePadding", "--shape-padding"),
        ("innerPadding", "--inner-padding"),
    ] {
        if let Some(n) = n_opt(p, key)?.filter(|n| *n > 0.0) {
            args.extend([name.into(), (n.round() as i64).to_string()]);
        }
    }
    flag(&mut args, "trimSprite", "--trim-sprite", false)?;
    flag(&mut args, "trim", "--trim", false)?;
    flag(&mut args, "trimByGrid", "--trim-by-grid", false)?;
    flag(&mut args, "extrude", "--extrude", false)?;
    flag(&mut args, "ignoreEmpty", "--ignore-empty", false)?;
    flag(&mut args, "mergeDuplicates", "--merge-duplicates", false)?;
    if let Some(f) = s_opt(p, "filenameFormat")?.filter(|s| !s.is_empty()) {
        args.extend(["--filename-format".into(), f]);
    }
    if let Some(f) = s_opt(p, "tagnameFormat")?.filter(|s| !s.is_empty()) {
        args.extend(["--tagname-format".into(), f]);
    }
    let r = cli(&args);
    let _ = std::fs::remove_dir_all(&tmp);
    r.map_err(rt)
}
