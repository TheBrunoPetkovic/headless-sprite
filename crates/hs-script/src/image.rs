//! The `Image` object: either a free-standing image or a view of a cel's image.

use std::cell::RefCell;
use std::rc::Rc;

use hs_core::{BlendMode, ColorMode, Image, Rgba, nearest_index};
use hs_render::{RenderOptions, RgbaImage, blend_pixel, render_frame};
use mlua::{
    Function, Lua, MetaMethod, MultiValue, Result as LResult, UserData, UserDataFields,
    UserDataMethods, Value,
};

use crate::doc::{DocData, LCel, LSprite, app, blend_from_value, frame_index};
use crate::types::*;

#[derive(Clone)]
pub enum ImgSrc {
    Owned(Rc<RefCell<Image>>),
    Cel {
        doc: crate::doc::Doc,
        layer: u32,
        frame: usize,
    },
    /// A free-standing tilemap image (`ColorMode.TILEMAP`): one 32-bit tile value per pixel,
    /// stored as RGBA bytes (little endian).
    Tiles(Rc<RefCell<Image>>),
    /// The image of one tile of a tileset.
    Tile {
        doc: crate::doc::Doc,
        tileset: usize,
        index: usize,
    },
}

#[derive(Clone)]
pub struct LImage(pub ImgSrc);
from_lua_clone!(LImage);

impl LImage {
    pub fn owned(img: Image) -> Self {
        LImage(ImgSrc::Owned(Rc::new(RefCell::new(img))))
    }

    pub fn tiles(img: Image) -> Self {
        LImage(ImgSrc::Tiles(Rc::new(RefCell::new(img))))
    }

    /// Whether pixels are tile values (`ColorMode.TILEMAP`).
    pub fn is_tilemap(&self) -> LResult<bool> {
        Ok(match &self.0 {
            ImgSrc::Tiles(_) => true,
            ImgSrc::Cel { doc, layer, frame } => {
                let d = doc.borrow();
                let li = d.sprite.layer_by_id(*layer);
                matches!(
                    li.and_then(|li| d.sprite.cel(li, *frame))
                        .map(|c| &c.content),
                    Some(hs_core::CelContent::Tilemap(_))
                )
            }
            _ => false,
        })
    }

    pub fn read<R>(&self, f: impl FnOnce(&Image) -> R) -> LResult<R> {
        match &self.0 {
            ImgSrc::Owned(img) | ImgSrc::Tiles(img) => Ok(f(&img.borrow())),
            ImgSrc::Cel { doc, layer, frame } => {
                let d = doc.borrow();
                read_cel(&d, *layer, *frame, f)
            }
            ImgSrc::Tile {
                doc,
                tileset,
                index,
            } => {
                let d = doc.borrow();
                let img = d
                    .sprite
                    .tilesets
                    .get(*tileset)
                    .and_then(|t| t.tiles.get(*index))
                    .ok_or_else(|| rt("the tile was deleted"))?;
                Ok(f(img))
            }
        }
    }

    pub fn write<R>(&self, f: impl FnOnce(&mut Image) -> R) -> LResult<R> {
        match &self.0 {
            ImgSrc::Owned(img) | ImgSrc::Tiles(img) => Ok(f(&mut img.borrow_mut())),
            ImgSrc::Cel { doc, layer, frame } => {
                let mut d = doc.borrow_mut();
                let li = d
                    .sprite
                    .layer_by_id(*layer)
                    .ok_or_else(|| rt("the layer was deleted"))?;
                if let Some(hs_core::CelContent::Tilemap(map)) =
                    d.sprite.cel(li, *frame).map(|c| &c.content)
                {
                    let mut img = tiles_to_image(map);
                    let r = f(&mut img);
                    set_cel_tiles(&mut d.sprite, li, *frame, image_to_tiles(&img));
                    return Ok(r);
                }
                d.sprite.edit_cel_image(li, *frame, f).map_err(rt)
            }
            ImgSrc::Tile {
                doc,
                tileset,
                index,
            } => {
                let mut d = doc.borrow_mut();
                let img = d
                    .sprite
                    .tilesets
                    .get_mut(*tileset)
                    .and_then(|t| t.tiles.get_mut(*index))
                    .ok_or_else(|| rt("the tile was deleted"))?;
                Ok(f(std::sync::Arc::make_mut(img)))
            }
        }
    }

    /// A copy of the pixels, when `d` may be the (already borrowed) document of this image.
    pub fn snapshot_in(&self, d: &DocData) -> LResult<Image> {
        match &self.0 {
            ImgSrc::Cel { doc, layer, frame } if std::ptr::eq(doc.as_ptr(), d) => {
                read_cel(d, *layer, *frame, Image::clone)
            }
            _ => self.read(Image::clone),
        }
    }

    pub fn snapshot(&self) -> LResult<Image> {
        self.read(Image::clone)
    }

    /// Palette and transparent index used to read and write colors.
    fn palette(&self, lua: &Lua) -> LResult<(Vec<Rgba>, u8)> {
        match &self.0 {
            ImgSrc::Cel { doc, .. } => {
                let d = doc.borrow();
                Ok((d.sprite.palette.clone(), d.sprite.transparent_index))
            }
            ImgSrc::Tile { doc, .. } => {
                let d = doc.borrow();
                Ok((d.sprite.palette.clone(), d.sprite.transparent_index))
            }
            ImgSrc::Owned(_) | ImgSrc::Tiles(_) => active_palette(lua),
        }
    }
}

/// A tilemap as an image of 32-bit tile values (RGBA bytes, little endian).
pub fn tiles_to_image(m: &hs_core::Tilemap) -> Image {
    let data = m.tiles.iter().flat_map(|v| v.to_le_bytes()).collect();
    Image::from_raw(m.width, m.height, ColorMode::Rgba, data)
        .unwrap_or_else(|| Image::new(m.width, m.height, ColorMode::Rgba))
}

/// The inverse of [`tiles_to_image`].
pub fn image_to_tiles(img: &Image) -> hs_core::Tilemap {
    let (id, x, y, d) = hs_core::Tilemap::canonical_masks();
    hs_core::Tilemap {
        width: img.width,
        height: img.height,
        tiles: img
            .data
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| u32::from_le_bytes(*c))
            .collect(),
        tile_id_mask: id,
        x_flip_mask: x,
        y_flip_mask: y,
        d_flip_mask: d,
    }
}

/// Replaces the tiles of a cel (and of the cels linked to it).
pub fn set_cel_tiles(s: &mut hs_core::Sprite, layer: usize, frame: usize, map: hs_core::Tilemap) {
    let content = hs_core::CelContent::Tilemap(std::sync::Arc::new(map));
    for f in s.linked_group(layer, frame) {
        if let Some(c) = s.cels.get_mut(&(layer, f)) {
            c.content = content.clone();
        }
    }
}

fn read_cel<R>(d: &DocData, layer: u32, frame: usize, f: impl FnOnce(&Image) -> R) -> LResult<R> {
    let li = d
        .sprite
        .layer_by_id(layer)
        .ok_or_else(|| rt("the layer was deleted"))?;
    match d.sprite.cel(li, frame).map(|c| &c.content) {
        Some(hs_core::CelContent::Image(img)) => Ok(f(img)),
        Some(hs_core::CelContent::Tilemap(map)) => Ok(f(&tiles_to_image(map))),
        None => Err(rt("the cel was deleted")),
    }
}

pub fn active_palette(lua: &Lua) -> LResult<(Vec<Rgba>, u8)> {
    let app = app(lua)?;
    let a = app.borrow();
    Ok(match &a.active {
        Some(d) => {
            let d = d.borrow();
            (d.sprite.palette.clone(), d.sprite.transparent_index)
        }
        None => (crate::doc::default_palette(), 0),
    })
}

/// Encodes a color for an image of `mode`.
pub fn encode(c: Color, mode: ColorMode, palette: &[Rgba], ti: u8) -> Vec<u8> {
    match mode {
        ColorMode::Rgba => vec![c.rgba.r, c.rgba.g, c.rgba.b, c.rgba.a],
        ColorMode::Grayscale => vec![c.rgba.luma(), c.rgba.a],
        ColorMode::Indexed => vec![match c.index {
            Some(i) => i,
            None if c.rgba.a == 0 || palette.is_empty() => ti,
            None => nearest_index(palette, c.rgba, Some(ti)),
        }],
    }
}

/// A pixel argument: an integer pixel value or anything `Color()` accepts.
pub fn pixel_arg(v: &Value, mode: ColorMode, palette: &[Rgba], ti: u8) -> LResult<Vec<u8>> {
    match v {
        Value::Integer(_) | Value::Number(_) => Ok(pixel_bytes(mode, int(v).unwrap_or(0) as u32)),
        Value::Nil => Ok(encode(Color::default(), mode, palette, ti)),
        other => Ok(encode(
            color_from_args(std::slice::from_ref(other), palette)?,
            mode,
            palette,
            ti,
        )),
    }
}

/// RGBA view of an image.
pub fn to_rgba(img: &Image, palette: &[Rgba], ti: u8) -> RgbaImage {
    let mut out = RgbaImage::new(img.width, img.height);
    for y in 0..img.height {
        for x in 0..img.width {
            out.put(x, y, img.rgba_at(x, y, palette, Some(ti)));
        }
    }
    out
}

/// Composites `src` onto `dst` at (`ox`, `oy`).
fn composite(
    dst: &mut Image,
    src: &RgbaImage,
    (ox, oy): (i32, i32),
    (opacity, blend): (u8, BlendMode),
    palette: &[Rgba],
    ti: u8,
) {
    for sy in 0..src.height {
        for sx in 0..src.width {
            let (x, y) = (ox + sx as i32, oy + sy as i32);
            if x < 0 || y < 0 || x as u32 >= dst.width || y as u32 >= dst.height {
                continue;
            }
            let s = src.get(sx, sy);
            if s.a == 0 {
                continue;
            }
            let d = dst.rgba_at(x as u32, y as u32, palette, Some(ti));
            let out = blend_pixel(d, s, opacity, blend);
            hs_draw::put(dst, x, y, &encode(Color::rgb(out), dst.mode, palette, ti));
        }
    }
}

pub fn image_from_args(lua: &Lua, args: MultiValue) -> LResult<LImage> {
    let args: Vec<Value> = args.into_iter().collect();
    match args.as_slice() {
        [Value::UserData(ud)] if ud.is::<LImage>() => {
            let src = ud.borrow::<LImage>()?.clone();
            let img = src.snapshot()?;
            Ok(if src.is_tilemap()? {
                LImage::tiles(img)
            } else {
                LImage::owned(img)
            })
        }
        [Value::UserData(ud), rest @ ..] if ud.is::<LSprite>() => {
            let s = ud.borrow::<LSprite>()?.clone();
            let d = s.0.borrow();
            let frame = match rest.first() {
                Some(v) => frame_index(v, d.sprite.frames.len())?,
                None => 0,
            };
            let rgba = render_frame(&d.sprite, frame, &RenderOptions::default());
            let img = from_rgba(
                &rgba,
                d.sprite.color_mode,
                &d.sprite.palette,
                d.sprite.transparent_index,
            );
            Ok(LImage::owned(img))
        }
        [Value::UserData(ud)] if ud.is::<Spec>() => {
            let s = *ud.borrow::<Spec>()?;
            check_size(s.width, s.height)?;
            Ok(LImage::owned(Image::new(s.width, s.height, s.mode)))
        }
        [Value::Table(t)] => {
            let path: Option<String> = t.get("fromFile")?;
            if let Some(path) = path {
                let bytes =
                    std::fs::read(&path).map_err(|e| rt(format!("cannot read {path}: {e}")))?;
                let rgba = hs_export::read_png(&bytes).map_err(rt)?;
                return Ok(LImage::owned(from_rgba(&rgba, ColorMode::Rgba, &[], 0)));
            }
            let s = Spec::from_table(t)?;
            check_size(s.width, s.height)?;
            Ok(LImage::owned(Image::new(s.width, s.height, s.mode)))
        }
        [w, h, rest @ ..] => {
            let w = int(w).ok_or_else(|| rt("Image: width must be a number"))?;
            let h = int(h).ok_or_else(|| rt("Image: height must be a number"))?;
            if !(0..=65535).contains(&w)
                || !(0..=65535).contains(&h)
                || (w * h) as u64 > hs_core::MAX_CANVAS_PIXELS
            {
                return Err(rt("Image: size out of range"));
            }
            if rest.first().and_then(int) == Some(4) {
                return Ok(LImage::tiles(Image::new(
                    w as u32,
                    h as u32,
                    ColorMode::Rgba,
                )));
            }
            let mode = mode_from_value(rest.first().unwrap_or(&Value::Nil))?;
            let _ = lua;
            Ok(LImage::owned(Image::new(w as u32, h as u32, mode)))
        }
        _ => Err(rt(
            "Image: expected width, height[, colorMode], an ImageSpec, a Sprite or {fromFile=}",
        )),
    }
}

fn check_size(w: u32, h: u32) -> LResult<()> {
    if u64::from(w) * u64::from(h) > hs_core::MAX_CANVAS_PIXELS {
        return Err(rt("Image: size out of range"));
    }
    Ok(())
}

pub fn from_rgba(rgba: &RgbaImage, mode: ColorMode, palette: &[Rgba], ti: u8) -> Image {
    let mut img = Image::new(rgba.width, rgba.height, mode);
    if mode == ColorMode::Indexed {
        img.data.fill(ti);
    }
    for y in 0..rgba.height {
        for x in 0..rgba.width {
            let c = rgba.get(x, y);
            hs_draw::put(
                &mut img,
                x as i32,
                y as i32,
                &encode(Color::rgb(c), mode, palette, ti),
            );
        }
    }
    img
}

#[derive(Clone)]
pub struct LPixel {
    img: LImage,
    x: u32,
    y: u32,
}

impl UserData for LPixel {
    fn add_fields<F: UserDataFields<Self>>(f: &mut F) {
        f.add_field_method_get("x", |_, p| Ok(p.x));
        f.add_field_method_get("y", |_, p| Ok(p.y));
    }
    fn add_methods<M: UserDataMethods<Self>>(m: &mut M) {
        m.add_meta_method(MetaMethod::Call, |lua, p, v: Option<Value>| match v {
            None => p
                .img
                .read(|img| {
                    hs_draw::get(img, p.x as i32, p.y as i32).map(|px| pixel_value(img.mode, px))
                })
                .map(|v| Value::Integer(i64::from(v.unwrap_or(0)))),
            Some(v) => {
                let (pal, ti) = p.img.palette(lua)?;
                let mode = p.img.read(|i| i.mode)?;
                let px = pixel_arg(&v, mode, &pal, ti)?;
                p.img
                    .write(|img| hs_draw::put(img, p.x as i32, p.y as i32, &px))?;
                Ok(Value::Nil)
            }
        });
    }
}

impl UserData for LImage {
    fn add_fields<F: UserDataFields<Self>>(f: &mut F) {
        f.add_field_method_get("width", |_, i| i.read(|i| i.width));
        f.add_field_method_get("height", |_, i| i.read(|i| i.height));
        f.add_field_method_get("colorMode", |_, i| {
            if i.is_tilemap()? {
                return Ok(4);
            }
            i.read(|i| mode_to_lua(i.mode))
        });
        f.add_field_method_get("spec", |lua, i| {
            let (_, ti) = i.palette(lua)?;
            i.read(|i| Spec {
                width: i.width,
                height: i.height,
                mode: i.mode,
                transparent: ti,
            })
        });
        f.add_field_method_get("bounds", |_, i| {
            i.read(|i| Rect {
                x: 0,
                y: 0,
                w: i.width as i32,
                h: i.height as i32,
            })
        });
        f.add_field_method_get("rowStride", |_, i| {
            i.read(|i| i.width as usize * i.mode.bytes_per_pixel())
        });
        f.add_field_method_get("bytesPerPixel", |_, i| i.read(|i| i.mode.bytes_per_pixel()));
        f.add_field_method_get("bytes", |lua, i| {
            let data = i.read(|i| i.data.clone())?;
            lua.create_string(&data)
        });
        f.add_field_method_set("bytes", |_, i, s: mlua::LuaString| {
            let bytes = s.as_bytes().to_vec();
            i.write(|img| {
                if bytes.len() == img.data.len() {
                    img.data = bytes;
                    Ok(())
                } else {
                    Err(rt("Image.bytes: wrong length"))
                }
            })?
        });
        f.add_field_method_get("cel", |_, i| match &i.0 {
            ImgSrc::Cel { doc, layer, frame } => Ok(Some(LCel {
                doc: doc.clone(),
                layer: *layer,
                frame: *frame,
            })),
            _ => Ok(None),
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(m: &mut M) {
        m.add_method("getPixel", |_, i, (x, y): (f64, f64)| {
            i.read(|img| {
                hs_draw::get(img, x.floor() as i32, y.floor() as i32)
                    .map(|px| pixel_value(img.mode, px))
                    .unwrap_or(0)
            })
        });
        for name in ["putPixel", "drawPixel"] {
            m.add_method(name, |lua, i, (x, y, v): (f64, f64, Value)| {
                let (pal, ti) = i.palette(lua)?;
                let mode = i.read(|i| i.mode)?;
                let px = pixel_arg(&v, mode, &pal, ti)?;
                i.write(|img| hs_draw::put(img, x.floor() as i32, y.floor() as i32, &px))
            });
        }
        m.add_method("clear", |lua, i, args: MultiValue| {
            let args: Vec<Value> = args.into_iter().collect();
            let (pal, ti) = i.palette(lua)?;
            let mode = i.read(|i| i.mode)?;
            let (rect, color) = match args.as_slice() {
                [] => (None, Value::Nil),
                [Value::UserData(ud)] if ud.is::<Rect>() => {
                    (Some(*ud.borrow::<Rect>()?), Value::Nil)
                }
                [Value::UserData(ud), c, ..] if ud.is::<Rect>() => {
                    (Some(*ud.borrow::<Rect>()?), c.clone())
                }
                [c, ..] => (None, c.clone()),
            };
            let px = if color.is_nil() {
                match mode {
                    ColorMode::Indexed => vec![ti],
                    _ => vec![0; mode.bytes_per_pixel()],
                }
            } else {
                pixel_arg(&color, mode, &pal, ti)?
            };
            i.write(|img| {
                let r = rect.unwrap_or(Rect {
                    x: 0,
                    y: 0,
                    w: img.width as i32,
                    h: img.height as i32,
                });
                for y in r.y..r.y + r.h {
                    for x in r.x..r.x + r.w {
                        hs_draw::put(img, x, y, &px);
                    }
                }
            })
        });
        m.add_method("drawImage", |lua, i, args: MultiValue| {
            let args: Vec<Value> = args.into_iter().collect();
            let src = match args.first() {
                Some(Value::UserData(ud)) if ud.is::<LImage>() => ud.borrow::<LImage>()?.clone(),
                _ => return Err(rt("drawImage: expected an Image")),
            };
            let (pos, rest) = match &args[1..] {
                [Value::UserData(_) | Value::Table(_), rest @ ..] => {
                    (Point::from_args(&args[1..2])?, rest)
                }
                [a @ (Value::Integer(_) | Value::Number(_)), b, rest @ ..] => {
                    (Point::from_args(&[a.clone(), b.clone()])?, rest)
                }
                rest => (Point::default(), rest),
            };
            let opacity = rest.first().and_then(int).unwrap_or(255).clamp(0, 255) as u8;
            let blend = blend_from_value(rest.get(1).unwrap_or(&Value::Nil))?;
            let (src_pal, src_ti) = src.palette(lua)?;
            let src_img = src.snapshot()?;
            let (pal, ti) = i.palette(lua)?;
            let dst_mode = i.read(|i| i.mode)?;
            if dst_mode == ColorMode::Indexed
                && src_img.mode == ColorMode::Indexed
                && opacity == 255
            {
                // Index to index: copy every non-transparent index.
                return i.write(|img| {
                    for y in 0..src_img.height {
                        for x in 0..src_img.width {
                            let v = src_img.data[(y * src_img.width + x) as usize];
                            if v != src_ti {
                                hs_draw::put(img, pos.x + x as i32, pos.y + y as i32, &[v]);
                            }
                        }
                    }
                });
            }
            let rgba = to_rgba(&src_img, &src_pal, src_ti);
            i.write(|img| composite(img, &rgba, (pos.x, pos.y), (opacity, blend), &pal, ti))
        });
        m.add_method("drawSprite", |lua, i, args: MultiValue| {
            let args: Vec<Value> = args.into_iter().collect();
            let s = match args.first() {
                Some(Value::UserData(ud)) if ud.is::<LSprite>() => ud.borrow::<LSprite>()?.clone(),
                _ => return Err(rt("drawSprite: expected a Sprite")),
            };
            let rgba = {
                let d = s.0.borrow();
                let frame = frame_index(
                    args.get(1).unwrap_or(&Value::Integer(1)),
                    d.sprite.frames.len(),
                )?;
                render_frame(&d.sprite, frame, &RenderOptions::default())
            };
            let pos = Point::from_args(&args[2.min(args.len())..])?;
            let (pal, ti) = i.palette(lua)?;
            i.write(|img| {
                composite(
                    img,
                    &rgba,
                    (pos.x, pos.y),
                    (255, BlendMode::Normal),
                    &pal,
                    ti,
                )
            })
        });
        m.add_method("clone", |_, i, ()| {
            let img = i.snapshot()?;
            Ok(if i.is_tilemap()? {
                LImage::tiles(img)
            } else {
                LImage::owned(img)
            })
        });
        m.add_method("isEmpty", |lua, i, ()| {
            let (_, ti) = i.palette(lua)?;
            i.read(|img| {
                let t: Vec<u8> = match img.mode {
                    ColorMode::Indexed => vec![ti],
                    m => vec![0; m.bytes_per_pixel()],
                };
                img.data
                    .chunks(img.mode.bytes_per_pixel())
                    .all(|px| hs_draw::is_empty_px(img, px, &t))
            })
        });
        m.add_method("isEqual", |_, i, o: LImage| {
            let other = o.snapshot()?;
            i.read(|img| *img == other)
        });
        m.add_method("isPlain", |lua, i, v: Value| {
            let (pal, ti) = i.palette(lua)?;
            let mode = i.read(|i| i.mode)?;
            let px = pixel_arg(&v, mode, &pal, ti)?;
            i.read(|img| img.data.chunks(px.len()).all(|c| c == px.as_slice()))
        });
        m.add_method("shrinkBounds", |lua, i, ()| {
            let (_, ti) = i.palette(lua)?;
            i.read(|img| {
                let t: Vec<u8> = match img.mode {
                    ColorMode::Indexed => vec![ti],
                    m => vec![0; m.bytes_per_pixel()],
                };
                let mut r: Option<(u32, u32, u32, u32)> = None;
                for y in 0..img.height {
                    for x in 0..img.width {
                        let px = hs_draw::get(img, x as i32, y as i32).unwrap_or(&[]);
                        if !hs_draw::is_empty_px(img, px, &t) {
                            r = Some(match r {
                                None => (x, y, x, y),
                                Some((a, b, c, d)) => (a.min(x), b.min(y), c.max(x), d.max(y)),
                            });
                        }
                    }
                }
                r.map_or(Rect::default(), |(a, b, c, d)| Rect {
                    x: a as i32,
                    y: b as i32,
                    w: (c - a + 1) as i32,
                    h: (d - b + 1) as i32,
                })
            })
        });
        m.add_method("resize", |_, i, args: MultiValue| {
            let args: Vec<Value> = args.into_iter().collect();
            let size = Size::from_args(&args)?;
            if size.w <= 0
                || size.h <= 0
                || size.w as u64 * size.h as u64 > hs_core::MAX_CANVAS_PIXELS
            {
                return Err(rt("resize: invalid size"));
            }
            i.write(|img| {
                let mut s = hs_core::Sprite::new(img.width, img.height, img.mode);
                s.layers
                    .push(hs_core::Layer::new("tmp", hs_core::LayerKind::Image));
                s.set_cel_image(0, 0, img.clone(), 0, 0).ok();
                let fx = f64::from(size.w) / f64::from(img.width.max(1));
                let fy = f64::from(size.h) / f64::from(img.height.max(1));
                if s.scale_xy(fx, fy).is_ok()
                    && let Some(hs_core::CelContent::Image(out)) = s.cel(0, 0).map(|c| &c.content)
                {
                    let mut out = (**out).clone();
                    if out.width != size.w as u32 || out.height != size.h as u32 {
                        let mut fixed = Image::new(size.w as u32, size.h as u32, img.mode);
                        for y in 0..fixed.height.min(out.height) {
                            for x in 0..fixed.width.min(out.width) {
                                if let Some(px) = hs_draw::get(&out, x as i32, y as i32) {
                                    let px = px.to_vec();
                                    hs_draw::put(&mut fixed, x as i32, y as i32, &px);
                                }
                            }
                        }
                        out = fixed;
                    }
                    *img = out;
                }
            })
        });
        m.add_method("flip", |_, i, v: Option<Value>| {
            let vertical = v.as_ref().and_then(int) == Some(1);
            i.write(|img| {
                let mut out = img.clone();
                for y in 0..img.height {
                    for x in 0..img.width {
                        let (sx, sy) = if vertical {
                            (x, img.height - 1 - y)
                        } else {
                            (img.width - 1 - x, y)
                        };
                        if let Some(px) = hs_draw::get(img, sx as i32, sy as i32) {
                            hs_draw::put(&mut out, x as i32, y as i32, px);
                        }
                    }
                }
                *img = out;
            })
        });
        m.add_method("saveAs", |lua, i, v: Value| {
            let path = match &v {
                Value::String(s) => s.to_string_lossy(),
                Value::Table(t) => t.get::<String>("filename")?,
                _ => return Err(rt("saveAs: expected a filename")),
            };
            let (pal, ti) = i.palette(lua)?;
            let img = i.snapshot()?;
            let rgba = to_rgba(&img, &pal, ti);
            let bytes = if img.mode == ColorMode::Indexed && !pal.is_empty() {
                hs_export::encode_png_indexed(&rgba, &pal, ti).map_err(rt)?
            } else {
                hs_export::encode_png(&rgba).map_err(rt)?
            };
            hs_export::write_bytes(&bytes, std::path::Path::new(&path)).map_err(rt)
        });
        m.add_method("pixels", |lua, i, r: Option<Value>| {
            let (w, h) = i.read(|i| (i.width, i.height))?;
            let r = match r {
                Some(v) if !v.is_nil() => Rect::from_args(&[v])?,
                _ => Rect {
                    x: 0,
                    y: 0,
                    w: w as i32,
                    h: h as i32,
                },
            }
            .intersect(&Rect {
                x: 0,
                y: 0,
                w: w as i32,
                h: h as i32,
            });
            let img = i.clone();
            let next = Rc::new(std::cell::Cell::new(0i64));
            let total = i64::from(r.w.max(0)) * i64::from(r.h.max(0));
            let f: Function = lua.create_function(move |_, _: MultiValue| {
                let k = next.get();
                if k >= total {
                    return Ok(None);
                }
                next.set(k + 1);
                Ok(Some(LPixel {
                    img: img.clone(),
                    x: (r.x as i64 + k % r.w as i64) as u32,
                    y: (r.y as i64 + k / r.w as i64) as u32,
                }))
            })?;
            Ok(f)
        });
    }
}
