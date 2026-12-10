//! Sprite, Layer, Frame, Cel, Tag, Slice, Palette and Selection objects.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

use hs_core::{AniDir, BlendMode, Cel, CelContent, ColorMode, LayerKind, Rgba, Sprite};
use mlua::{
    FromLua, Lua, MetaMethod, MultiValue, Result as LResult, UserData, UserDataFields,
    UserDataMethods, Value,
};

use crate::image::{ImgSrc, LImage};
use crate::types::*;

/// Called with `aseprite -b`-style arguments to reuse the CLI's exporters.
pub type CliHook = Rc<dyn Fn(&[String]) -> Result<(), String>>;

pub struct DocData {
    pub sprite: Sprite,
    pub filename: String,
    pub selection: Option<Rect>,
    pub modified: bool,
}

pub type Doc = Rc<RefCell<DocData>>;

pub struct AppState {
    pub docs: Vec<Doc>,
    pub active: Option<Doc>,
    /// Active layer (by [`hs_core::Layer::id`]) and frame (0-based) of the active sprite.
    pub layer: Option<u32>,
    pub frame: usize,
    pub fg: Color,
    pub bg: Color,
    pub params: BTreeMap<String, String>,
    pub out: Box<dyn FnMut(&str)>,
    pub cli: Option<CliHook>,
}

pub type App = Rc<RefCell<AppState>>;

pub fn app(lua: &Lua) -> LResult<App> {
    lua.app_data_ref::<App>()
        .map(|a| a.clone())
        .ok_or_else(|| rt("no app state"))
}

impl AppState {
    pub fn activate(&mut self, doc: Option<Doc>) {
        self.layer = doc.as_ref().and_then(|d| default_layer(&d.borrow().sprite));
        self.frame = 0;
        self.active = doc;
    }
}

/// The layer that is active after opening: the top-most pixel layer, else the top layer.
pub fn default_layer(s: &Sprite) -> Option<u32> {
    s.layers
        .iter()
        .rev()
        .find(|l| l.kind == LayerKind::Image)
        .or(s.layers.last())
        .map(|l| l.id)
}

pub fn same_doc(a: &Doc, b: &Doc) -> bool {
    Rc::ptr_eq(a, b)
}

/// Lua frame argument (1-based number or Frame) to a 0-based index.
pub fn frame_index(v: &Value, frames: usize) -> LResult<usize> {
    let n = match v {
        Value::UserData(ud) if ud.is::<LFrame>() => ud.borrow::<LFrame>()?.n,
        other => {
            let n = int(other).ok_or_else(|| rt("expected a frame number or Frame"))?;
            if n < 1 {
                return Err(rt(format!("frame number {n} is out of range")));
            }
            (n - 1) as usize
        }
    };
    if n >= frames {
        return Err(rt(format!(
            "frame {} is out of range (the sprite has {frames})",
            n + 1
        )));
    }
    Ok(n)
}

pub fn blend_to_lua(b: BlendMode) -> i64 {
    BlendMode::ALL.iter().position(|m| *m == b).unwrap_or(0) as i64
}

pub fn blend_from_value(v: &Value) -> LResult<BlendMode> {
    match v {
        Value::Nil => Ok(BlendMode::Normal),
        Value::String(s) => {
            let key = s.to_string_lossy().to_ascii_lowercase().replace('_', "-");
            BlendMode::ALL
                .into_iter()
                .find(|m| m.name() == key || format!("hsl-{}", m.name()) == key)
                .ok_or_else(|| rt(format!("unknown blend mode '{key}'")))
        }
        other => {
            let i = int(other).ok_or_else(|| rt("expected a BlendMode"))?;
            BlendMode::ALL
                .get(i as usize)
                .copied()
                .ok_or_else(|| rt(format!("unknown blend mode {i}")))
        }
    }
}

fn anidir_to_lua(d: AniDir) -> i64 {
    match d {
        AniDir::Forward => 0,
        AniDir::Reverse => 1,
        AniDir::PingPong => 2,
        AniDir::PingPongReverse => 3,
    }
}

fn anidir_from_value(v: &Value) -> LResult<AniDir> {
    match v {
        Value::String(s) => match s.to_string_lossy().to_ascii_lowercase().as_str() {
            "forward" => Ok(AniDir::Forward),
            "reverse" => Ok(AniDir::Reverse),
            "pingpong" | "ping_pong" => Ok(AniDir::PingPong),
            "pingpong_reverse" | "ping_pong_reverse" => Ok(AniDir::PingPongReverse),
            other => Err(rt(format!("unknown direction '{other}'"))),
        },
        other => match int(other) {
            Some(0) => Ok(AniDir::Forward),
            Some(1) => Ok(AniDir::Reverse),
            Some(2) => Ok(AniDir::PingPong),
            Some(3) => Ok(AniDir::PingPongReverse),
            _ => Err(rt("unknown AniDir")),
        },
    }
}

fn opt_color(c: Option<Rgba>) -> Color {
    Color::rgb(c.unwrap_or(Rgba::TRANSPARENT))
}

fn color_arg(lua: &Lua, v: Value) -> LResult<Color> {
    let palette = app(lua)?
        .borrow()
        .active
        .as_ref()
        .map(|d| d.borrow().sprite.palette.clone())
        .unwrap_or_default();
    color_from_args(&[v], &palette)
}

// --- Sprite ------------------------------------------------------------------------------------

#[derive(Clone)]
pub struct LSprite(pub Doc);
from_lua_clone!(
    LSprite, LLayer, LFrame, LCel, LTag, LSlice, LPalette, LSelection, LTileset, LTile
);

/// A new sprite with one layer and an empty cel in the first frame, as Aseprite creates it.
pub fn new_sprite(w: u32, h: u32, mode: ColorMode) -> Sprite {
    let mut s = Sprite::new(w.max(1), h.max(1), mode);
    if mode == ColorMode::Indexed {
        s.palette = default_palette();
    }
    let layer = s
        .add_layer("Layer 1", LayerKind::Image, None)
        .expect("top level");
    let _ = s.canvas_cel_mut(layer, 0);
    s
}

/// 256 colors: transparent black, a 6×6×6 cube and a gray ramp.
pub fn default_palette() -> Vec<Rgba> {
    let mut p = vec![Rgba::new(0, 0, 0, 255)];
    for r in 0..6u8 {
        for g in 0..6u8 {
            for b in 0..6u8 {
                p.push(Rgba::new(r * 51, g * 51, b * 51, 255));
            }
        }
    }
    let mut v = 8u8;
    while p.len() < 256 {
        p.push(Rgba::new(v, v, v, 255));
        v = v.saturating_add(6);
    }
    p
}

pub fn register_doc(lua: &Lua, sprite: Sprite, filename: String) -> LResult<LSprite> {
    let doc = Rc::new(RefCell::new(DocData {
        sprite,
        filename,
        selection: None,
        modified: false,
    }));
    let app = app(lua)?;
    let mut a = app.borrow_mut();
    a.docs.push(doc.clone());
    a.activate(Some(doc.clone()));
    Ok(LSprite(doc))
}

fn layer_list(doc: &Doc, parent: Option<usize>) -> Vec<LLayer> {
    let d = doc.borrow();
    d.sprite
        .children(parent)
        .into_iter()
        .map(|i| LLayer {
            doc: doc.clone(),
            id: d.sprite.layers[i].id,
        })
        .collect()
}

fn ext_of(path: &str) -> String {
    std::path::Path::new(path)
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
}

/// Saves a document. `.aseprite`/`.ase` are written directly; anything else goes through the
/// CLI exporters (`--save-as`) when available.
pub fn save_doc(lua: &Lua, doc: &Doc, path: &str) -> LResult<()> {
    if let Some(dir) = std::path::Path::new(path)
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
    {
        std::fs::create_dir_all(dir).map_err(rt)?;
    }
    let mut sprite = doc.borrow().sprite.clone();
    sprite.trim_cels();
    let ext = ext_of(path);
    if ext == "aseprite" || ext == "ase" {
        return sprite.save(path).map_err(rt);
    }
    let cli = app(lua)?.borrow().cli.clone();
    match cli {
        Some(cli) => {
            let title = std::path::Path::new(&doc.borrow().filename)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "Sprite".into());
            let tmp = temp_dir()?;
            let src = tmp.join(format!("{title}.aseprite"));
            sprite.save(&src).map_err(rt)?;
            let r = cli(&[
                "-b".into(),
                src.to_string_lossy().into_owned(),
                "--save-as".into(),
                path.into(),
            ]);
            let _ = std::fs::remove_dir_all(&tmp);
            r.map_err(rt)
        }
        None => crate::export::save_images(&sprite, path),
    }
}

pub fn temp_dir() -> LResult<std::path::PathBuf> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "hsprite-lua-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).map_err(rt)?;
    Ok(dir)
}

fn new_cel_image(s: &Sprite) -> hs_core::Image {
    s.blank_image(s.width, s.height)
}

impl UserData for LSprite {
    fn add_fields<F: UserDataFields<Self>>(f: &mut F) {
        f.add_field_method_get("width", |_, s| Ok(s.0.borrow().sprite.width));
        f.add_field_method_get("height", |_, s| Ok(s.0.borrow().sprite.height));
        f.add_field_method_set("width", |_, s, w: u32| {
            let mut d = s.0.borrow_mut();
            let h = d.sprite.height;
            d.sprite.crop_canvas(0, 0, w.max(1), h).map_err(rt)
        });
        f.add_field_method_set("height", |_, s, h: u32| {
            let mut d = s.0.borrow_mut();
            let w = d.sprite.width;
            d.sprite.crop_canvas(0, 0, w, h.max(1)).map_err(rt)
        });
        f.add_field_method_get("bounds", |_, s| {
            let d = s.0.borrow();
            Ok(Rect {
                x: 0,
                y: 0,
                w: d.sprite.width as i32,
                h: d.sprite.height as i32,
            })
        });
        f.add_field_method_get("colorMode", |_, s| {
            Ok(mode_to_lua(s.0.borrow().sprite.color_mode))
        });
        f.add_field_method_get("spec", |_, s| {
            let d = s.0.borrow();
            Ok(Spec {
                width: d.sprite.width,
                height: d.sprite.height,
                mode: d.sprite.color_mode,
                transparent: d.sprite.transparent_index,
            })
        });
        f.add_field_method_get("filename", |_, s| Ok(s.0.borrow().filename.clone()));
        f.add_field_method_set("filename", |_, s, v: String| {
            s.0.borrow_mut().filename = v;
            Ok(())
        });
        f.add_field_method_get("isModified", |_, s| Ok(s.0.borrow().modified));
        f.add_field_method_get("layers", |_, s| Ok(layer_list(&s.0, None)));
        f.add_field_method_get("frames", |_, s| {
            let n = s.0.borrow().sprite.frames.len();
            Ok((0..n)
                .map(|n| LFrame {
                    doc: s.0.clone(),
                    n,
                })
                .collect::<Vec<_>>())
        });
        f.add_field_method_get("cels", |_, s| {
            let d = s.0.borrow();
            let mut cels: Vec<_> = d.sprite.cels.keys().copied().collect();
            cels.sort_by_key(|(l, f)| (*f, *l));
            Ok(cels
                .into_iter()
                .map(|(l, f)| LCel {
                    doc: s.0.clone(),
                    layer: d.sprite.layers[l].id,
                    frame: f,
                })
                .collect::<Vec<_>>())
        });
        f.add_field_method_get("tags", |_, s| {
            let n = s.0.borrow().sprite.tags.len();
            Ok((0..n)
                .map(|i| LTag {
                    doc: s.0.clone(),
                    index: i,
                })
                .collect::<Vec<_>>())
        });
        f.add_field_method_get("slices", |_, s| {
            let n = s.0.borrow().sprite.slices.len();
            Ok((0..n)
                .map(|i| LSlice {
                    doc: s.0.clone(),
                    index: i,
                })
                .collect::<Vec<_>>())
        });
        f.add_field_method_get("palettes", |_, s| {
            Ok(vec![LPalette(PalSrc::Sprite(s.0.clone()))])
        });
        f.add_field_method_get("selection", |_, s| Ok(LSelection(SelSrc::Doc(s.0.clone()))));
        f.add_field_method_set("selection", |_, s, sel: LSelection| {
            let r = sel.get();
            s.0.borrow_mut().selection = r;
            Ok(())
        });
        f.add_field_method_get("transparentColor", |_, s| {
            Ok(s.0.borrow().sprite.transparent_index)
        });
        f.add_field_method_set("transparentColor", |_, s, v: u8| {
            s.0.borrow_mut().sprite.transparent_index = v;
            Ok(())
        });
        f.add_field_method_get("pixelRatio", |_, s| {
            let (w, h) = s.0.borrow().sprite.pixel_ratio;
            Ok(Size {
                w: w.into(),
                h: h.into(),
            })
        });
        f.add_field_method_set("pixelRatio", |_, s, v: Value| {
            let sz = Size::from_args(&[v])?;
            s.0.borrow_mut().sprite.pixel_ratio =
                (sz.w.clamp(1, 255) as u8, sz.h.clamp(1, 255) as u8);
            Ok(())
        });
        f.add_field_method_get("gridBounds", |_, s| {
            let (x, y, w, h) = s.0.borrow().sprite.grid;
            Ok(Rect {
                x,
                y,
                w: w as i32,
                h: h as i32,
            })
        });
        f.add_field_method_set("gridBounds", |_, s, v: Value| {
            let r = Rect::from_args(&[v])?;
            s.0.borrow_mut().sprite.grid = (r.x, r.y, r.w.max(1) as u32, r.h.max(1) as u32);
            Ok(())
        });
        f.add_field_method_get("tilesets", |lua, s| {
            lua.create_sequence_from(
                s.0.borrow()
                    .sprite
                    .tilesets
                    .iter()
                    .map(|t| t.name.clone())
                    .collect::<Vec<_>>(),
            )
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(m: &mut M) {
        m.add_meta_method(MetaMethod::Eq, |_, a, b: LSprite| Ok(same_doc(&a.0, &b.0)));
        m.add_method("saveAs", |lua, s, path: String| {
            save_doc(lua, &s.0, &path)?;
            let mut d = s.0.borrow_mut();
            d.filename = path;
            d.modified = false;
            Ok(())
        });
        m.add_method("saveCopyAs", |lua, s, path: String| {
            save_doc(lua, &s.0, &path)
        });
        m.add_method("close", |lua, s, ()| {
            let app = app(lua)?;
            let mut a = app.borrow_mut();
            a.docs.retain(|d| !same_doc(d, &s.0));
            if a.active.as_ref().is_some_and(|d| same_doc(d, &s.0)) {
                let next = a.docs.last().cloned();
                a.activate(next);
            }
            Ok(())
        });
        m.add_method("resize", |_, s, args: MultiValue| {
            let args: Vec<Value> = args.into_iter().collect();
            let size = Size::from_args(&args)?;
            let mut d = s.0.borrow_mut();
            let fx = f64::from(size.w.max(1)) / f64::from(d.sprite.width);
            let fy = f64::from(size.h.max(1)) / f64::from(d.sprite.height);
            d.sprite.scale_xy(fx, fy).map_err(rt)?;
            d.sprite.width = size.w.max(1) as u32;
            d.sprite.height = size.h.max(1) as u32;
            Ok(())
        });
        m.add_method("crop", |_, s, args: MultiValue| {
            let args: Vec<Value> = args.into_iter().collect();
            let mut d = s.0.borrow_mut();
            let r = if args.is_empty() {
                d.selection
                    .ok_or_else(|| rt("crop: no rectangle and no selection"))?
            } else {
                Rect::from_args(&args)?
            };
            if r.is_empty() {
                return Err(rt("crop: empty rectangle"));
            }
            d.sprite
                .crop_canvas(r.x, r.y, r.w as u32, r.h as u32)
                .map_err(rt)
        });
        m.add_method("loadPalette", |_, s, path: String| {
            let colors = crate::export::load_palette(&path)?;
            s.0.borrow_mut().sprite.set_palette(colors).map_err(rt)
        });
        m.add_method("setPalette", |_, s, p: LPalette| {
            let colors = p.colors();
            s.0.borrow_mut().sprite.set_palette(colors).map_err(rt)
        });
        m.add_method("assignColorSpace", |_, _, _: MultiValue| Ok(()));
        m.add_method("convertColorSpace", |_, _, _: MultiValue| Ok(()));
        m.add_method("flatten", |lua, s, ()| {
            crate::commands::flatten(&s.0)?;
            let app = app(lua)?;
            let mut a = app.borrow_mut();
            if a.active.as_ref().is_some_and(|d| same_doc(d, &s.0)) {
                a.layer = default_layer(&s.0.borrow().sprite);
            }
            Ok(())
        });
        m.add_method("newLayer", |lua, s, ()| new_layer(lua, s, LayerKind::Image));
        m.add_method("newGroup", |lua, s, ()| new_layer(lua, s, LayerKind::Group));
        m.add_method("deleteLayer", |lua, s, v: Value| {
            let id = match &v {
                Value::UserData(ud) if ud.is::<LLayer>() => ud.borrow::<LLayer>()?.id,
                Value::String(name) => {
                    let d = s.0.borrow();
                    let name = name.to_string_lossy();
                    let i = *d
                        .sprite
                        .find_layers(&name)
                        .first()
                        .ok_or_else(|| rt(format!("no layer '{name}'")))?;
                    d.sprite.layers[i].id
                }
                _ => return Err(rt("deleteLayer: expected a Layer or a name")),
            };
            let mut d = s.0.borrow_mut();
            let i = d
                .sprite
                .layer_by_id(id)
                .ok_or_else(|| rt("the layer was already deleted"))?;
            d.sprite.remove_layer(i).map_err(rt)?;
            let fallback = default_layer(&d.sprite);
            drop(d);
            let app = app(lua)?;
            let mut a = app.borrow_mut();
            if a.layer == Some(id) {
                a.layer = fallback;
            }
            Ok(())
        });
        m.add_method("newFrame", |lua, s, v: Option<Value>| {
            let mut d = s.0.borrow_mut();
            let n = d.sprite.frames.len();
            // Copies the given frame (default: the last one) and inserts the copy after it.
            let src = match &v {
                Some(v) if !v.is_nil() => frame_index(v, n)?,
                _ => n - 1,
            };
            let duration = d.sprite.frames[src].duration_ms;
            let at = d
                .sprite
                .insert_frame(src + 1, duration, Some(src))
                .map_err(rt)?;
            // Aseprite copies the cels; they are not linked.
            for ((_, f), c) in d.sprite.cels.iter_mut() {
                if *f == at {
                    c.linked_from = None;
                }
            }
            drop(d);
            let app = app(lua)?;
            app.borrow_mut().frame = at;
            Ok(LFrame {
                doc: s.0.clone(),
                n: at,
            })
        });
        m.add_method("newEmptyFrame", |lua, s, v: Option<Value>| {
            let mut d = s.0.borrow_mut();
            let n = d.sprite.frames.len();
            let at = match &v {
                Some(v) if !v.is_nil() => {
                    let k = int(v).unwrap_or(n as i64 + 1);
                    ((k - 1).max(0) as usize).min(n)
                }
                _ => n,
            };
            let at = d.sprite.insert_frame(at, 100, None).map_err(rt)?;
            drop(d);
            app(lua)?.borrow_mut().frame = at;
            Ok(LFrame {
                doc: s.0.clone(),
                n: at,
            })
        });
        m.add_method("deleteFrame", |lua, s, v: Value| {
            let mut d = s.0.borrow_mut();
            let n = d.sprite.frames.len();
            let f = frame_index(&v, n)?;
            if n == 1 {
                return Err(rt("deleteFrame: a sprite needs at least one frame"));
            }
            d.sprite.remove_frame(f).map_err(rt)?;
            let left = d.sprite.frames.len();
            drop(d);
            let app = app(lua)?;
            let mut a = app.borrow_mut();
            a.frame = a.frame.min(left - 1);
            Ok(())
        });
        m.add_method("newCel", |_, s, args: MultiValue| {
            let args: Vec<Value> = args.into_iter().collect();
            let layer = match args.first() {
                Some(Value::UserData(ud)) if ud.is::<LLayer>() => ud.borrow::<LLayer>()?.id,
                _ => return Err(rt("newCel: expected a Layer")),
            };
            let src = match args.get(2) {
                Some(Value::UserData(ud)) if ud.is::<LImage>() => {
                    let i = ud.borrow::<LImage>()?.clone();
                    let t = i.is_tilemap()?;
                    Some((i, t))
                }
                _ => None,
            };
            let mut d = s.0.borrow_mut();
            let li = d
                .sprite
                .layer_by_id(layer)
                .ok_or_else(|| rt("the layer was deleted"))?;
            let frame = frame_index(args.get(1).unwrap_or(&Value::Nil), d.sprite.frames.len())?;
            let p = if src.is_some() {
                Point::from_args(&args[3..])?
            } else {
                Point::default()
            };
            let content = match d.sprite.layers[li].kind {
                LayerKind::Group => return Err(rt("newCel: groups have no cels")),
                LayerKind::Tilemap { tileset } => {
                    let map = match &src {
                        Some((img, true)) => crate::image::image_to_tiles(&img.snapshot_in(&d)?),
                        Some((_, false)) => {
                            return Err(rt(
                                "newCel: a tilemap layer needs a ColorMode.TILEMAP image",
                            ));
                        }
                        None => {
                            let ts = &d.sprite.tilesets[tileset];
                            let cols = d.sprite.width.div_ceil(ts.tile_width.max(1));
                            let rows = d.sprite.height.div_ceil(ts.tile_height.max(1));
                            crate::image::image_to_tiles(&hs_core::Image::new(
                                cols,
                                rows,
                                ColorMode::Rgba,
                            ))
                        }
                    };
                    CelContent::Tilemap(Arc::new(map))
                }
                LayerKind::Image => {
                    let image = match &src {
                        Some((_, true)) => {
                            return Err(rt("newCel: a tilemap image needs a tilemap layer"));
                        }
                        Some((img, false)) => convert_mode(img.snapshot_in(&d)?, &d.sprite),
                        None => new_cel_image(&d.sprite),
                    };
                    CelContent::Image(Arc::new(image))
                }
            };
            d.sprite.cels.insert(
                (li, frame),
                Cel {
                    content,
                    x: p.x,
                    y: p.y,
                    opacity: 255,
                    z_index: 0,
                    linked_from: None,
                },
            );
            drop(d);
            Ok(LCel {
                doc: s.0.clone(),
                layer,
                frame,
            })
        });
        m.add_method("deleteCel", |_, s, args: MultiValue| {
            let args: Vec<Value> = args.into_iter().collect();
            let (layer, frame) = match args.as_slice() {
                [Value::UserData(ud), ..] if ud.is::<LCel>() => {
                    let c = ud.borrow::<LCel>()?;
                    (c.layer, c.frame)
                }
                [Value::UserData(ud), f, ..] if ud.is::<LLayer>() => {
                    let id = ud.borrow::<LLayer>()?.id;
                    let n = s.0.borrow().sprite.frames.len();
                    (id, frame_index(f, n)?)
                }
                _ => return Err(rt("deleteCel: expected a Cel or a Layer and a frame")),
            };
            let mut d = s.0.borrow_mut();
            let li = d
                .sprite
                .layer_by_id(layer)
                .ok_or_else(|| rt("the layer was deleted"))?;
            d.sprite.clear_cel(li, frame);
            Ok(())
        });
        m.add_method("newTag", |_, s, (from, to): (Value, Value)| {
            let mut d = s.0.borrow_mut();
            let n = d.sprite.frames.len();
            let (a, b) = (frame_index(&from, n)?, frame_index(&to, n)?);
            let i = d
                .sprite
                .add_tag("Tag", a.min(b), a.max(b), AniDir::Forward)
                .map_err(rt)?;
            Ok(LTag {
                doc: s.0.clone(),
                index: i,
            })
        });
        m.add_method("deleteTag", |_, s, v: Value| {
            let mut d = s.0.borrow_mut();
            let i = match &v {
                Value::UserData(ud) if ud.is::<LTag>() => ud.borrow::<LTag>()?.index,
                Value::String(name) => {
                    let name = name.to_string_lossy();
                    d.sprite
                        .tags
                        .iter()
                        .position(|t| t.name == name)
                        .ok_or_else(|| rt(format!("no tag '{name}'")))?
                }
                _ => return Err(rt("deleteTag: expected a Tag or a name")),
            };
            if i >= d.sprite.tags.len() {
                return Err(rt("the tag was already deleted"));
            }
            d.sprite.tags.remove(i);
            Ok(())
        });
        m.add_method("newSlice", |_, s, args: MultiValue| {
            let args: Vec<Value> = args.into_iter().collect();
            let r = if args.is_empty() {
                Rect::default()
            } else {
                Rect::from_args(&args)?
            };
            let mut d = s.0.borrow_mut();
            let name = format!("Slice {}", d.sprite.slices.len() + 1);
            d.sprite
                .set_slice(name, r.x, r.y, r.w.max(0) as u32, r.h.max(0) as u32);
            Ok(LSlice {
                doc: s.0.clone(),
                index: d.sprite.slices.len() - 1,
            })
        });
        m.add_method("deleteSlice", |_, s, v: Value| {
            let mut d = s.0.borrow_mut();
            let i = match &v {
                Value::UserData(ud) if ud.is::<LSlice>() => ud.borrow::<LSlice>()?.index,
                Value::String(name) => {
                    let name = name.to_string_lossy();
                    d.sprite
                        .slices
                        .iter()
                        .position(|t| t.name == name)
                        .ok_or_else(|| rt(format!("no slice '{name}'")))?
                }
                _ => return Err(rt("deleteSlice: expected a Slice or a name")),
            };
            if i >= d.sprite.slices.len() {
                return Err(rt("the slice was already deleted"));
            }
            d.sprite.slices.remove(i);
            Ok(())
        });
        m.add_method("newTile", |_, s, (ts, at): (LTileset, Option<i64>)| {
            let mut d = s.0.borrow_mut();
            let blank = {
                let t = d
                    .sprite
                    .tilesets
                    .get(ts.index)
                    .ok_or_else(|| rt("no such tileset"))?;
                d.sprite.blank_image(t.tile_width, t.tile_height)
            };
            let tiles = &mut d.sprite.tilesets[ts.index].tiles;
            let i = at
                .map(|i| (i.max(1) as usize).min(tiles.len()))
                .unwrap_or(tiles.len());
            tiles.insert(i, Arc::new(blank));
            Ok(LTile {
                doc: s.0.clone(),
                tileset: ts.index,
                index: i,
            })
        });
        m.add_meta_method(MetaMethod::ToString, |_, s, ()| {
            Ok(format!("Sprite({})", s.0.borrow().filename))
        });
    }
}

/// Converts an image to the sprite's color mode.
pub fn convert_mode(img: hs_core::Image, s: &Sprite) -> hs_core::Image {
    if img.mode == s.color_mode {
        return img;
    }
    let mut out = s.blank_image(img.width, img.height);
    let bpp = s.color_mode.bytes_per_pixel();
    for y in 0..img.height {
        for x in 0..img.width {
            let c = img.rgba_at(x, y, &s.palette, Some(s.transparent_index));
            let px = s.encode_color(c);
            let i = (y as usize * img.width as usize + x as usize) * bpp;
            out.data[i..i + bpp].copy_from_slice(&px);
        }
    }
    out
}

fn new_layer(lua: &Lua, s: &LSprite, kind: LayerKind) -> LResult<LLayer> {
    let mut d = s.0.borrow_mut();
    let n = d.sprite.layers.len() + 1;
    let name = if kind == LayerKind::Group {
        format!("Group {n}")
    } else {
        format!("Layer {n}")
    };
    let i = d.sprite.add_layer(name, kind, None).map_err(rt)?;
    let id = d.sprite.layers[i].id;
    drop(d);
    let app = app(lua)?;
    let mut a = app.borrow_mut();
    if a.active.as_ref().is_some_and(|x| same_doc(x, &s.0)) {
        a.layer = Some(id);
    }
    Ok(LLayer {
        doc: s.0.clone(),
        id,
    })
}

// --- Layer -------------------------------------------------------------------------------------

#[derive(Clone)]
pub struct LLayer {
    pub doc: Doc,
    pub id: u32,
}

impl LLayer {
    pub fn index(&self) -> LResult<usize> {
        self.doc
            .borrow()
            .sprite
            .layer_by_id(self.id)
            .ok_or_else(|| rt("the layer was deleted"))
    }

    fn with<R>(&self, f: impl FnOnce(&hs_core::Layer) -> R) -> LResult<R> {
        let i = self.index()?;
        Ok(f(&self.doc.borrow().sprite.layers[i]))
    }

    fn with_mut<R>(&self, f: impl FnOnce(&mut hs_core::Layer) -> R) -> LResult<R> {
        let i = self.index()?;
        Ok(f(&mut self.doc.borrow_mut().sprite.layers[i]))
    }
}

impl UserData for LLayer {
    fn add_fields<F: UserDataFields<Self>>(f: &mut F) {
        f.add_field_method_get("name", |_, l| l.with(|l| l.name.clone()));
        f.add_field_method_set("name", |_, l, v: String| l.with_mut(|l| l.name = v));
        f.add_field_method_get("opacity", |_, l| l.with(|l| l.opacity));
        f.add_field_method_set("opacity", |_, l, v: f64| {
            l.with_mut(|l| l.opacity = v.round().clamp(0.0, 255.0) as u8)
        });
        f.add_field_method_get("blendMode", |_, l| l.with(|l| blend_to_lua(l.blend_mode)));
        f.add_field_method_set("blendMode", |_, l, v: Value| {
            let b = blend_from_value(&v)?;
            l.with_mut(|l| l.blend_mode = b)
        });
        f.add_field_method_get("isVisible", |_, l| l.with(|l| l.visible));
        f.add_field_method_set("isVisible", |_, l, v: bool| l.with_mut(|l| l.visible = v));
        f.add_field_method_get("isEditable", |_, l| l.with(|l| l.editable));
        f.add_field_method_set("isEditable", |_, l, v: bool| l.with_mut(|l| l.editable = v));
        f.add_field_method_get("isImage", |_, l| l.with(|l| l.kind == LayerKind::Image));
        f.add_field_method_get("isGroup", |_, l| l.with(|l| l.kind == LayerKind::Group));
        f.add_field_method_get("isTilemap", |_, l| {
            l.with(|l| matches!(l.kind, LayerKind::Tilemap { .. }))
        });
        f.add_field_method_get("isBackground", |_, l| l.with(|l| l.background));
        f.add_field_method_get("isTransparent", |_, l| l.with(|l| !l.background));
        f.add_field_method_get("isReference", |_, l| l.with(|l| l.reference));
        f.add_field_method_get("isCollapsed", |_, l| l.with(|l| l.collapsed));
        f.add_field_method_get("isExpanded", |_, l| l.with(|l| !l.collapsed));
        f.add_field_method_set("isCollapsed", |_, l, v: bool| {
            l.with_mut(|l| l.collapsed = v)
        });
        f.add_field_method_set("isExpanded", |_, l, v: bool| {
            l.with_mut(|l| l.collapsed = !v)
        });
        f.add_field_method_get("color", |_, l| l.with(|l| opt_color(l.color)));
        f.add_field_method_set("color", |lua, l, v: Value| {
            let c = color_arg(lua, v)?;
            l.with_mut(|l| l.color = (c.rgba.a > 0).then_some(c.rgba))
        });
        f.add_field_method_get("data", |_, l| {
            l.with(|l| l.data.clone().unwrap_or_default())
        });
        f.add_field_method_set("data", |_, l, v: String| {
            l.with_mut(|l| l.data = (!v.is_empty()).then_some(v))
        });
        f.add_field_method_get("sprite", |_, l| Ok(LSprite(l.doc.clone())));
        f.add_field_method_get("parent", |lua, l| {
            let i = l.index()?;
            let parent = l.doc.borrow().sprite.layers[i].parent;
            match parent {
                None => LSprite(l.doc.clone()).into_lua_value(lua),
                Some(p) => {
                    let id = l.doc.borrow().sprite.layers[p].id;
                    LLayer {
                        doc: l.doc.clone(),
                        id,
                    }
                    .into_lua_value(lua)
                }
            }
        });
        f.add_field_method_set("parent", |_, l, v: Value| {
            let parent = match &v {
                Value::UserData(u) if u.is::<LSprite>() => None,
                Value::Nil => None,
                Value::UserData(u) if u.is::<LLayer>() => {
                    let p = u.borrow::<LLayer>()?.clone();
                    if !same_doc(&p.doc, &l.doc) {
                        return Err(rt("Layer.parent: the group is in another sprite"));
                    }
                    Some(p.index()?)
                }
                _ => return Err(rt("Layer.parent: expected a group Layer or the Sprite")),
            };
            let i = l.index()?;
            l.doc
                .borrow_mut()
                .sprite
                .set_layer_parent(i, parent)
                .map_err(rt)?;
            Ok(())
        });
        f.add_field_method_get("layers", |_, l| {
            let i = l.index()?;
            let group = l.doc.borrow().sprite.layers[i].is_group();
            Ok(group.then(|| layer_list(&l.doc, Some(i))))
        });
        f.add_field_method_get("tileset", |_, l| {
            l.with(|layer| match layer.kind {
                LayerKind::Tilemap { tileset } => Some(LTileset {
                    doc: l.doc.clone(),
                    index: tileset,
                }),
                _ => None,
            })
        });
        f.add_field_method_get("stackIndex", |_, l| {
            let i = l.index()?;
            let d = l.doc.borrow();
            let parent = d.sprite.layers[i].parent;
            Ok(d.sprite
                .children(parent)
                .iter()
                .position(|&c| c == i)
                .map(|p| p + 1)
                .unwrap_or(1))
        });
        f.add_field_method_set("stackIndex", |_, l, target: i64| {
            loop {
                let i = l.index()?;
                let mut d = l.doc.borrow_mut();
                let parent = d.sprite.layers[i].parent;
                let siblings = d.sprite.children(parent);
                let pos = siblings.iter().position(|&c| c == i).unwrap_or(0) as i64 + 1;
                let target = target.clamp(1, siblings.len() as i64);
                if pos == target || !d.sprite.move_layer(i, target > pos).map_err(rt)? {
                    return Ok(());
                }
            }
        });
        f.add_field_method_get("cels", |_, l| {
            let i = l.index()?;
            let d = l.doc.borrow();
            Ok((0..d.sprite.frames.len())
                .filter(|&f| d.sprite.cel(i, f).is_some())
                .map(|f| LCel {
                    doc: l.doc.clone(),
                    layer: l.id,
                    frame: f,
                })
                .collect::<Vec<_>>())
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(m: &mut M) {
        m.add_method("cel", |_, l, v: Value| {
            let i = l.index()?;
            let d = l.doc.borrow();
            let f = frame_index(&v, d.sprite.frames.len())?;
            Ok(d.sprite.cel(i, f).is_some().then(|| LCel {
                doc: l.doc.clone(),
                layer: l.id,
                frame: f,
            }))
        });
        m.add_meta_method(MetaMethod::Eq, |_, a, b: LLayer| {
            Ok(same_doc(&a.doc, &b.doc) && a.id == b.id)
        });
        m.add_meta_method(MetaMethod::ToString, |_, l, ()| {
            Ok(format!("Layer({})", l.with(|l| l.name.clone())?))
        });
    }
}

trait IntoLuaValue {
    fn into_lua_value(self, lua: &Lua) -> LResult<Value>;
}

impl<T: UserData + 'static> IntoLuaValue for T {
    fn into_lua_value(self, lua: &Lua) -> LResult<Value> {
        Ok(Value::UserData(lua.create_userdata(self)?))
    }
}

// --- Frame -------------------------------------------------------------------------------------

#[derive(Clone)]
pub struct LFrame {
    pub doc: Doc,
    /// 0-based.
    pub n: usize,
}

impl UserData for LFrame {
    fn add_fields<F: UserDataFields<Self>>(f: &mut F) {
        f.add_field_method_get("frameNumber", |_, fr| Ok(fr.n + 1));
        f.add_field_method_get("sprite", |_, fr| Ok(LSprite(fr.doc.clone())));
        f.add_field_method_get("duration", |_, fr| {
            let d = fr.doc.borrow();
            let f = d
                .sprite
                .frames
                .get(fr.n)
                .ok_or_else(|| rt("the frame was deleted"))?;
            Ok(f64::from(f.duration_ms) / 1000.0)
        });
        f.add_field_method_set("duration", |_, fr, secs: f64| {
            let mut d = fr.doc.borrow_mut();
            let f = d
                .sprite
                .frames
                .get_mut(fr.n)
                .ok_or_else(|| rt("the frame was deleted"))?;
            f.duration_ms = ((secs * 1000.0).round() as i64).clamp(1, 65535) as u32;
            Ok(())
        });
        f.add_field_method_get("previous", |_, fr| {
            Ok(fr.n.checked_sub(1).map(|n| LFrame {
                doc: fr.doc.clone(),
                n,
            }))
        });
        f.add_field_method_get("next", |_, fr| {
            let len = fr.doc.borrow().sprite.frames.len();
            Ok((fr.n + 1 < len).then(|| LFrame {
                doc: fr.doc.clone(),
                n: fr.n + 1,
            }))
        });
    }
    fn add_methods<M: UserDataMethods<Self>>(m: &mut M) {
        m.add_meta_method(MetaMethod::Eq, |_, a, b: LFrame| {
            Ok(same_doc(&a.doc, &b.doc) && a.n == b.n)
        });
        m.add_meta_method(MetaMethod::ToString, |_, f, ()| {
            Ok(format!("Frame({})", f.n + 1))
        });
    }
}

// --- Cel ---------------------------------------------------------------------------------------

#[derive(Clone)]
pub struct LCel {
    pub doc: Doc,
    pub layer: u32,
    pub frame: usize,
}

impl LCel {
    fn key(&self) -> LResult<(usize, usize)> {
        let li = self
            .doc
            .borrow()
            .sprite
            .layer_by_id(self.layer)
            .ok_or_else(|| rt("the layer was deleted"))?;
        Ok((li, self.frame))
    }

    fn with<R>(&self, f: impl FnOnce(&Cel) -> R) -> LResult<R> {
        let k = self.key()?;
        let d = self.doc.borrow();
        let cel = d
            .sprite
            .cels
            .get(&k)
            .ok_or_else(|| rt("the cel was deleted"))?;
        Ok(f(cel))
    }

    /// Changes the cel and every cel linked with it.
    fn with_mut<R>(&self, f: impl Fn(&mut Cel) -> R) -> LResult<R> {
        let (l, fr) = self.key()?;
        let mut d = self.doc.borrow_mut();
        let group = d.sprite.linked_group(l, fr);
        let mut out = None;
        for g in group {
            if let Some(c) = d.sprite.cels.get_mut(&(l, g)) {
                let r = f(c);
                if g == fr {
                    out = Some(r);
                }
            }
        }
        out.ok_or_else(|| rt("the cel was deleted"))
    }
}

impl UserData for LCel {
    fn add_fields<F: UserDataFields<Self>>(f: &mut F) {
        f.add_field_method_get("sprite", |_, c| Ok(LSprite(c.doc.clone())));
        f.add_field_method_get("layer", |_, c| {
            Ok(LLayer {
                doc: c.doc.clone(),
                id: c.layer,
            })
        });
        f.add_field_method_get("frame", |_, c| {
            Ok(LFrame {
                doc: c.doc.clone(),
                n: c.frame,
            })
        });
        f.add_field_method_get("frameNumber", |_, c| Ok(c.frame + 1));
        f.add_field_method_get("image", |_, c| {
            c.with(|_| ())?;
            Ok(LImage(ImgSrc::Cel {
                doc: c.doc.clone(),
                layer: c.layer,
                frame: c.frame,
            }))
        });
        f.add_field_method_set("image", |_, c, img: LImage| {
            let tiles = img.is_tilemap()?;
            let (l, fr) = c.key()?;
            let mut d = c.doc.borrow_mut();
            let snap = img.snapshot_in(&d)?;
            let is_tilemap_layer = matches!(d.sprite.layers[l].kind, LayerKind::Tilemap { .. });
            if tiles != is_tilemap_layer {
                return Err(rt(if tiles {
                    "a tilemap image needs a tilemap layer"
                } else {
                    "a tilemap layer needs a ColorMode.TILEMAP image"
                }));
            }
            if tiles {
                crate::image::set_cel_tiles(
                    &mut d.sprite,
                    l,
                    fr,
                    crate::image::image_to_tiles(&snap),
                );
                return Ok(());
            }
            let image = Arc::new(convert_mode(snap, &d.sprite));
            let group = d.sprite.linked_group(l, fr);
            for g in group {
                if let Some(cel) = d.sprite.cels.get_mut(&(l, g)) {
                    cel.content = CelContent::Image(image.clone());
                }
            }
            Ok(())
        });
        f.add_field_method_get("bounds", |_, c| {
            c.with(|c| match &c.content {
                CelContent::Image(i) => Rect {
                    x: c.x,
                    y: c.y,
                    w: i.width as i32,
                    h: i.height as i32,
                },
                CelContent::Tilemap(_) => Rect {
                    x: c.x,
                    y: c.y,
                    w: 0,
                    h: 0,
                },
            })
        });
        f.add_field_method_get("position", |_, c| c.with(|c| Point { x: c.x, y: c.y }));
        f.add_field_method_set("position", |_, c, v: Value| {
            let p = Point::from_args(&[v])?;
            c.with_mut(|cel| {
                cel.x = p.x;
                cel.y = p.y;
            })
        });
        f.add_field_method_get("opacity", |_, c| c.with(|c| c.opacity));
        f.add_field_method_set("opacity", |_, c, v: f64| {
            let o = v.round().clamp(0.0, 255.0) as u8;
            c.with_mut(|cel| cel.opacity = o)
        });
        f.add_field_method_get("zIndex", |_, c| c.with(|c| c.z_index));
        f.add_field_method_set("zIndex", |_, c, v: i16| c.with_mut(|cel| cel.z_index = v));
        f.add_field_method_get("color", |_, _| Ok(Color::default()));
        f.add_field_method_get("data", |_, _| Ok(""));
    }
    fn add_methods<M: UserDataMethods<Self>>(m: &mut M) {
        m.add_meta_method(MetaMethod::Eq, |_, a, b: LCel| {
            Ok(same_doc(&a.doc, &b.doc) && a.layer == b.layer && a.frame == b.frame)
        });
    }
}

// --- Tag ---------------------------------------------------------------------------------------

#[derive(Clone)]
pub struct LTag {
    pub doc: Doc,
    pub index: usize,
}

impl LTag {
    fn with<R>(&self, f: impl FnOnce(&hs_core::Tag) -> R) -> LResult<R> {
        let d = self.doc.borrow();
        d.sprite
            .tags
            .get(self.index)
            .map(f)
            .ok_or_else(|| rt("the tag was deleted"))
    }
    fn with_mut<R>(&self, f: impl FnOnce(&mut hs_core::Tag) -> R) -> LResult<R> {
        let mut d = self.doc.borrow_mut();
        d.sprite
            .tags
            .get_mut(self.index)
            .map(f)
            .ok_or_else(|| rt("the tag was deleted"))
    }
}

impl UserData for LTag {
    fn add_fields<F: UserDataFields<Self>>(f: &mut F) {
        f.add_field_method_get("sprite", |_, t| Ok(LSprite(t.doc.clone())));
        f.add_field_method_get("name", |_, t| t.with(|t| t.name.clone()));
        f.add_field_method_set("name", |_, t, v: String| t.with_mut(|t| t.name = v));
        f.add_field_method_get("fromFrame", |_, t| {
            let n = t.with(|t| t.from)?;
            Ok(LFrame {
                doc: t.doc.clone(),
                n,
            })
        });
        f.add_field_method_get("toFrame", |_, t| {
            let n = t.with(|t| t.to)?;
            Ok(LFrame {
                doc: t.doc.clone(),
                n,
            })
        });
        f.add_field_method_set("fromFrame", |_, t, v: Value| {
            let n = frame_index(&v, t.doc.borrow().sprite.frames.len())?;
            t.with_mut(|t| {
                t.from = n;
                t.to = t.to.max(n);
            })
        });
        f.add_field_method_set("toFrame", |_, t, v: Value| {
            let n = frame_index(&v, t.doc.borrow().sprite.frames.len())?;
            t.with_mut(|t| {
                t.to = n;
                t.from = t.from.min(n);
            })
        });
        f.add_field_method_get("frames", |_, t| t.with(|t| t.to - t.from + 1));
        f.add_field_method_get("aniDir", |_, t| t.with(|t| anidir_to_lua(t.direction)));
        f.add_field_method_set("aniDir", |_, t, v: Value| {
            let d = anidir_from_value(&v)?;
            t.with_mut(|t| t.direction = d)
        });
        f.add_field_method_get("repeats", |_, t| t.with(|t| t.repeat));
        f.add_field_method_set("repeats", |_, t, v: u16| t.with_mut(|t| t.repeat = v));
        f.add_field_method_get("color", |_, t| t.with(|t| opt_color(t.color)));
        f.add_field_method_set("color", |lua, t, v: Value| {
            let c = color_arg(lua, v)?;
            t.with_mut(|t| t.color = Some(c.rgba))
        });
        f.add_field_method_get("data", |_, t| {
            t.with(|t| t.data.clone().unwrap_or_default())
        });
        f.add_field_method_set("data", |_, t, v: String| {
            t.with_mut(|t| t.data = (!v.is_empty()).then_some(v))
        });
    }
}

// --- Slice -------------------------------------------------------------------------------------

#[derive(Clone)]
pub struct LSlice {
    pub doc: Doc,
    pub index: usize,
}

impl LSlice {
    fn with<R>(&self, f: impl FnOnce(&hs_core::Slice) -> R) -> LResult<R> {
        let d = self.doc.borrow();
        d.sprite
            .slices
            .get(self.index)
            .map(f)
            .ok_or_else(|| rt("the slice was deleted"))
    }
    fn with_mut<R>(&self, f: impl FnOnce(&mut hs_core::Slice) -> R) -> LResult<R> {
        let mut d = self.doc.borrow_mut();
        d.sprite
            .slices
            .get_mut(self.index)
            .map(f)
            .ok_or_else(|| rt("the slice was deleted"))
    }
}

impl UserData for LSlice {
    fn add_fields<F: UserDataFields<Self>>(f: &mut F) {
        f.add_field_method_get("sprite", |_, s| Ok(LSprite(s.doc.clone())));
        f.add_field_method_get("name", |_, s| s.with(|s| s.name.clone()));
        f.add_field_method_set("name", |_, s, v: String| s.with_mut(|s| s.name = v));
        f.add_field_method_get("bounds", |_, s| {
            s.with(|s| {
                s.keys.first().map(|k| Rect {
                    x: k.x,
                    y: k.y,
                    w: k.width as i32,
                    h: k.height as i32,
                })
            })
        });
        f.add_field_method_set("bounds", |_, s, v: Value| {
            let r = Rect::from_args(&[v])?;
            s.with_mut(|s| {
                for k in &mut s.keys {
                    k.x = r.x;
                    k.y = r.y;
                    k.width = r.w.max(0) as u32;
                    k.height = r.h.max(0) as u32;
                }
            })
        });
        f.add_field_method_get("center", |_, s| {
            s.with(|s| {
                s.keys
                    .first()
                    .and_then(|k| k.center)
                    .map(|(x, y, w, h)| Rect {
                        x,
                        y,
                        w: w as i32,
                        h: h as i32,
                    })
            })
        });
        f.add_field_method_set("center", |_, s, v: Value| {
            let r = if v.is_nil() {
                None
            } else {
                Some(Rect::from_args(&[v])?)
            };
            s.with_mut(|s| {
                for k in &mut s.keys {
                    k.center = r.map(|r| (r.x, r.y, r.w.max(0) as u32, r.h.max(0) as u32));
                }
            })
        });
        f.add_field_method_get("pivot", |_, s| {
            s.with(|s| {
                s.keys
                    .first()
                    .and_then(|k| k.pivot)
                    .map(|(x, y)| Point { x, y })
            })
        });
        f.add_field_method_set("pivot", |_, s, v: Value| {
            let p = if v.is_nil() {
                None
            } else {
                Some(Point::from_args(&[v])?)
            };
            s.with_mut(|s| {
                for k in &mut s.keys {
                    k.pivot = p.map(|p| (p.x, p.y));
                }
            })
        });
        f.add_field_method_get("color", |_, s| s.with(|s| opt_color(s.color)));
        f.add_field_method_set("color", |lua, s, v: Value| {
            let c = color_arg(lua, v)?;
            s.with_mut(|s| s.color = Some(c.rgba))
        });
        f.add_field_method_get("data", |_, s| {
            s.with(|s| s.data.clone().unwrap_or_default())
        });
        f.add_field_method_set("data", |_, s, v: String| {
            s.with_mut(|s| s.data = (!v.is_empty()).then_some(v))
        });
    }
}

// --- Palette -----------------------------------------------------------------------------------

#[derive(Clone)]
pub enum PalSrc {
    Sprite(Doc),
    Owned(Rc<RefCell<Vec<Rgba>>>),
}

#[derive(Clone)]
pub struct LPalette(pub PalSrc);

impl LPalette {
    pub fn colors(&self) -> Vec<Rgba> {
        match &self.0 {
            PalSrc::Sprite(d) => d.borrow().sprite.palette.clone(),
            PalSrc::Owned(p) => p.borrow().clone(),
        }
    }
    fn edit<R>(&self, f: impl FnOnce(&mut Vec<Rgba>) -> R) -> R {
        match &self.0 {
            PalSrc::Sprite(d) => f(&mut d.borrow_mut().sprite.palette),
            PalSrc::Owned(p) => f(&mut p.borrow_mut()),
        }
    }
}

pub fn palette_from_args(args: MultiValue) -> LResult<LPalette> {
    let colors = match args.into_iter().next() {
        None | Some(Value::Nil) => vec![Rgba::new(0, 0, 0, 255); 256],
        Some(Value::UserData(ud)) if ud.is::<LPalette>() => ud.borrow::<LPalette>()?.colors(),
        Some(Value::Table(t)) => {
            let path: Option<String> = t.get("fromFile")?;
            match path {
                Some(p) => crate::export::load_palette(&p)?,
                None => {
                    let name: Option<String> = t.get("fromResource")?;
                    return Err(rt(format!(
                        "Palette{{fromResource='{}'}} is not supported by hsprite",
                        name.unwrap_or_default()
                    )));
                }
            }
        }
        Some(v) => {
            let n = int(&v).ok_or_else(|| rt("Palette: expected a number of colors"))?;
            vec![Rgba::new(0, 0, 0, 255); n.clamp(0, 256) as usize]
        }
    };
    Ok(LPalette(PalSrc::Owned(Rc::new(RefCell::new(colors)))))
}

impl UserData for LPalette {
    fn add_fields<F: UserDataFields<Self>>(f: &mut F) {
        f.add_field_method_get("frame", |_, _| Ok(1));
    }
    fn add_methods<M: UserDataMethods<Self>>(m: &mut M) {
        m.add_meta_method(MetaMethod::Len, |_, p, ()| Ok(p.colors().len()));
        m.add_method("getColor", |_, p, i: i64| {
            let colors = p.colors();
            let c = colors
                .get(i.max(0) as usize)
                .copied()
                .ok_or_else(|| rt(format!("palette index {i} is out of range")))?;
            Ok(Color {
                rgba: c,
                index: Some(i as u8),
            })
        });
        m.add_method("setColor", |lua, p, (i, c): (i64, Value)| {
            let c = color_arg(lua, c)?;
            p.edit(|colors| {
                let i = i.max(0) as usize;
                if i >= 256 {
                    return Err(rt("palette index out of range"));
                }
                if i >= colors.len() {
                    colors.resize(i + 1, Rgba::new(0, 0, 0, 255));
                }
                colors[i] = c.rgba;
                Ok(())
            })
        });
        m.add_method("resize", |_, p, n: i64| {
            p.edit(|c| c.resize(n.clamp(0, 256) as usize, Rgba::new(0, 0, 0, 255)));
            Ok(())
        });
        m.add_method("saveAs", |_, p, path: String| {
            let name = std::path::Path::new(&path)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            std::fs::write(&path, hs_core::palette_to_gpl(&p.colors(), &name)).map_err(rt)
        });
    }
}

// --- Selection ---------------------------------------------------------------------------------

#[derive(Clone)]
pub enum SelSrc {
    Doc(Doc),
    Owned(Rc<RefCell<Option<Rect>>>),
}

#[derive(Clone)]
pub struct LSelection(pub SelSrc);

impl LSelection {
    pub fn get(&self) -> Option<Rect> {
        match &self.0 {
            SelSrc::Doc(d) => d.borrow().selection,
            SelSrc::Owned(r) => *r.borrow(),
        }
    }
    fn set(&self, r: Option<Rect>) {
        let r = r.filter(|r| !r.is_empty());
        match &self.0 {
            SelSrc::Doc(d) => d.borrow_mut().selection = r,
            SelSrc::Owned(o) => *o.borrow_mut() = r,
        }
    }
    fn canvas(&self) -> Option<Rect> {
        match &self.0 {
            SelSrc::Doc(d) => {
                let s = &d.borrow().sprite;
                Some(Rect {
                    x: 0,
                    y: 0,
                    w: s.width as i32,
                    h: s.height as i32,
                })
            }
            SelSrc::Owned(_) => None,
        }
    }
}

pub fn selection_from_args(args: MultiValue) -> LResult<LSelection> {
    let args: Vec<Value> = args.into_iter().collect();
    let r = if args.is_empty() {
        None
    } else {
        Some(Rect::from_args(&args)?)
    };
    Ok(LSelection(SelSrc::Owned(Rc::new(RefCell::new(
        r.filter(|r| !r.is_empty()),
    )))))
}

impl UserData for LSelection {
    fn add_fields<F: UserDataFields<Self>>(f: &mut F) {
        f.add_field_method_get("bounds", |_, s| Ok(s.get().unwrap_or_default()));
        f.add_field_method_get("isEmpty", |_, s| Ok(s.get().is_none()));
        f.add_field_method_get("origin", |_, s| {
            let r = s.get().unwrap_or_default();
            Ok(Point { x: r.x, y: r.y })
        });
    }
    fn add_methods<M: UserDataMethods<Self>>(m: &mut M) {
        m.add_method("deselect", |_, s, ()| {
            s.set(None);
            Ok(())
        });
        m.add_method("select", |_, s, args: MultiValue| {
            let args: Vec<Value> = args.into_iter().collect();
            s.set(Some(Rect::from_args(&args)?));
            Ok(())
        });
        m.add_method("selectAll", |_, s, ()| {
            s.set(s.canvas());
            Ok(())
        });
        m.add_method("add", |_, s, args: MultiValue| {
            let args: Vec<Value> = args.into_iter().collect();
            let r = Rect::from_args(&args)?;
            s.set(Some(s.get().map_or(r, |o| o.union(&r))));
            Ok(())
        });
        m.add_method("intersect", |_, s, args: MultiValue| {
            let args: Vec<Value> = args.into_iter().collect();
            let r = Rect::from_args(&args)?;
            s.set(s.get().map(|o| o.intersect(&r)));
            Ok(())
        });
        m.add_method("contains", |_, s, args: MultiValue| {
            let args: Vec<Value> = args.into_iter().collect();
            let p = Point::from_args(&args)?;
            Ok(s.get().is_some_and(|r| r.contains_point(p.x, p.y)))
        });
    }
}

impl LSprite {
    pub fn from_value(v: &Value, lua: &Lua) -> LResult<LSprite> {
        LSprite::from_lua(v.clone(), lua)
    }
}

// --- Tileset and Tile ---------------------------------------------------------------------

#[derive(Clone)]
pub struct LTileset {
    pub doc: Doc,
    pub index: usize,
}

impl UserData for LTileset {
    fn add_fields<F: UserDataFields<Self>>(f: &mut F) {
        f.add_field_method_get("name", |_, t| {
            Ok(t.doc
                .borrow()
                .sprite
                .tilesets
                .get(t.index)
                .map(|x| x.name.clone())
                .unwrap_or_default())
        });
        f.add_field_method_set("name", |_, t, v: String| {
            if let Some(ts) = t.doc.borrow_mut().sprite.tilesets.get_mut(t.index) {
                ts.name = v;
            }
            Ok(())
        });
        f.add_field_method_get("grid", |lua, t| {
            let d = t.doc.borrow();
            let ts = d
                .sprite
                .tilesets
                .get(t.index)
                .ok_or_else(|| rt("no such tileset"))?;
            let g = lua.create_table()?;
            g.set(
                "tileSize",
                Size {
                    w: ts.tile_width as i32,
                    h: ts.tile_height as i32,
                },
            )?;
            g.set("origin", Point::default())?;
            Ok(g)
        });
    }
    fn add_methods<M: UserDataMethods<Self>>(m: &mut M) {
        m.add_meta_method(MetaMethod::Len, |_, t, ()| {
            Ok(t.doc
                .borrow()
                .sprite
                .tilesets
                .get(t.index)
                .map(|x| x.tiles.len())
                .unwrap_or(0))
        });
        m.add_method("tile", |_, t, i: i64| {
            let n = t
                .doc
                .borrow()
                .sprite
                .tilesets
                .get(t.index)
                .map(|x| x.tiles.len())
                .unwrap_or(0);
            if i < 0 || i as usize >= n {
                return Ok(None);
            }
            Ok(Some(LTile {
                doc: t.doc.clone(),
                tileset: t.index,
                index: i as usize,
            }))
        });
        m.add_method("getTile", |_, t, i: i64| {
            let d = t.doc.borrow();
            let img = d
                .sprite
                .tilesets
                .get(t.index)
                .and_then(|x| x.tiles.get(i.max(0) as usize))
                .ok_or_else(|| rt(format!("tile {i} is out of range")))?;
            Ok(LImage::owned((**img).clone()))
        });
    }
}

#[derive(Clone)]
pub struct LTile {
    pub doc: Doc,
    pub tileset: usize,
    pub index: usize,
}

impl UserData for LTile {
    fn add_fields<F: UserDataFields<Self>>(f: &mut F) {
        f.add_field_method_get("index", |_, t| Ok(t.index));
        f.add_field_method_get("image", |_, t| {
            Ok(LImage(ImgSrc::Tile {
                doc: t.doc.clone(),
                tileset: t.tileset,
                index: t.index,
            }))
        });
        f.add_field_method_set("image", |_, t, img: LImage| {
            let snap = img.snapshot()?;
            let mut d = t.doc.borrow_mut();
            let mode = d.sprite.color_mode;
            let converted = convert_mode(snap, &d.sprite);
            let ts = d
                .sprite
                .tilesets
                .get_mut(t.tileset)
                .ok_or_else(|| rt("no such tileset"))?;
            if converted.width != ts.tile_width || converted.height != ts.tile_height {
                return Err(rt(format!(
                    "tile images must be {}×{}",
                    ts.tile_width, ts.tile_height
                )));
            }
            let _ = mode;
            let slot = ts
                .tiles
                .get_mut(t.index)
                .ok_or_else(|| rt("the tile was deleted"))?;
            *slot = Arc::new(converted);
            Ok(())
        });
        f.add_field_method_get("data", |_, _| Ok(""));
        f.add_field_method_get("color", |_, _| Ok(Color::default()));
    }
}
