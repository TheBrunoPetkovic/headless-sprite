//! Globals: `app`, constructors, constants and `json`.

use std::path::Path;

use hs_core::Sprite;
use mlua::{Function, Lua, LuaSerdeExt, MultiValue, Result as LResult, Table, Value, Variadic};

use crate::commands::{run_command, use_tool};
use crate::doc::*;
use crate::image::{ImgSrc, LImage, image_from_args};
use crate::types::*;

/// Aseprite version reported to scripts (the API level hsprite follows).
pub const ASEPRITE_VERSION: &str = "1.3.0";
pub const API_VERSION: i64 = 25;

/// Marker error raised by `app.exit()`.
pub const EXIT_MARKER: &str = "__hsprite_app_exit__";

fn ud<T: mlua::UserData + 'static>(lua: &Lua, v: T) -> LResult<Value> {
    Ok(Value::UserData(lua.create_userdata(v)?))
}

fn constants(lua: &Lua, name: &str, items: &[(&str, i64)]) -> LResult<()> {
    let t = lua.create_table()?;
    for (k, v) in items {
        t.set(*k, *v)?;
    }
    lua.globals().set(name, t)
}

fn next_sprite_name(lua: &Lua) -> LResult<String> {
    let n = app(lua)?.borrow().docs.len() + 1;
    Ok(format!("Sprite-{n:04}"))
}

pub fn install(lua: &Lua) -> LResult<()> {
    let g = lua.globals();

    // print → the host's output.
    g.set(
        "print",
        lua.create_function(|lua, args: Variadic<Value>| {
            let parts = args
                .iter()
                .map(|v| v.to_string())
                .collect::<LResult<Vec<_>>>()?;
            let app = app(lua)?;
            let mut a = app.borrow_mut();
            (a.out)(&format!("{}\n", parts.join("\t")));
            Ok(())
        })?,
    )?;

    // --- constants ----------------------------------------------------------------------------
    constants(
        lua,
        "ColorMode",
        &[
            ("RGB", 0),
            ("GRAYSCALE", 1),
            ("GRAY", 1),
            ("INDEXED", 2),
            ("TILEMAP", 4),
        ],
    )?;
    constants(
        lua,
        "TileFlags",
        &[
            ("XFLIP", 0x8000_0000),
            ("YFLIP", 0x4000_0000),
            ("DFLIP", 0x2000_0000),
        ],
    )?;
    let blend_names = [
        "NORMAL",
        "MULTIPLY",
        "SCREEN",
        "OVERLAY",
        "DARKEN",
        "LIGHTEN",
        "COLOR_DODGE",
        "COLOR_BURN",
        "HARD_LIGHT",
        "SOFT_LIGHT",
        "DIFFERENCE",
        "EXCLUSION",
        "HSL_HUE",
        "HSL_SATURATION",
        "HSL_COLOR",
        "HSL_LUMINOSITY",
        "ADDITION",
        "SUBTRACT",
        "DIVIDE",
    ];
    let blends: Vec<(&str, i64)> = blend_names
        .iter()
        .enumerate()
        .map(|(i, n)| (*n, i as i64))
        .collect();
    constants(lua, "BlendMode", &blends)?;
    constants(
        lua,
        "AniDir",
        &[
            ("FORWARD", 0),
            ("REVERSE", 1),
            ("PING_PONG", 2),
            ("PING_PONG_REVERSE", 3),
        ],
    )?;
    constants(lua, "FlipType", &[("HORIZONTAL", 0), ("VERTICAL", 1)])?;
    constants(
        lua,
        "Ink",
        &[
            ("SIMPLE", 0),
            ("ALPHA_COMPOSITING", 1),
            ("COPY_COLOR", 2),
            ("LOCK_ALPHA", 3),
            ("SHADING", 4),
        ],
    )?;
    constants(
        lua,
        "BrushType",
        &[("CIRCLE", 0), ("SQUARE", 1), ("LINE", 2), ("IMAGE", 3)],
    )?;
    constants(
        lua,
        "SpriteSheetType",
        &[
            ("HORIZONTAL", 1),
            ("VERTICAL", 2),
            ("ROWS", 3),
            ("COLUMNS", 4),
            ("PACKED", 5),
        ],
    )?;
    constants(
        lua,
        "SpriteSheetDataFormat",
        &[("JSON_HASH", 0), ("JSON_ARRAY", 1)],
    )?;
    constants(
        lua,
        "MouseButton",
        &[("NONE", 0), ("LEFT", 1), ("RIGHT", 2), ("MIDDLE", 3)],
    )?;
    constants(
        lua,
        "RangeType",
        &[("EMPTY", 0), ("LAYERS", 1), ("FRAMES", 2), ("CELS", 4)],
    )?;
    constants(
        lua,
        "SelectionMode",
        &[
            ("REPLACE", 0),
            ("ADD", 1),
            ("SUBTRACT", 2),
            ("INTERSECT", 3),
        ],
    )?;

    // --- constructors -------------------------------------------------------------------------
    g.set(
        "Point",
        lua.create_function(|_, a: MultiValue| {
            Point::from_args(&a.into_iter().collect::<Vec<_>>())
        })?,
    )?;
    g.set(
        "Size",
        lua.create_function(|_, a: MultiValue| {
            Size::from_args(&a.into_iter().collect::<Vec<_>>())
        })?,
    )?;
    g.set(
        "Rectangle",
        lua.create_function(|_, a: MultiValue| {
            Rect::from_args(&a.into_iter().collect::<Vec<_>>())
        })?,
    )?;
    g.set(
        "Color",
        lua.create_function(|lua, a: MultiValue| {
            let pal = app(lua)?
                .borrow()
                .active
                .as_ref()
                .map(|d| d.borrow().sprite.palette.clone())
                .unwrap_or_default();
            color_from_args(&a.into_iter().collect::<Vec<_>>(), &pal)
        })?,
    )?;
    g.set(
        "Brush",
        lua.create_function(|_, v: Option<Value>| Brush::from_value(&v.unwrap_or(Value::Nil)))?,
    )?;
    g.set(
        "Version",
        lua.create_function(|_, s: String| Ok(Version::parse(&s)))?,
    )?;
    g.set(
        "ImageSpec",
        lua.create_function(|_, a: MultiValue| spec_from_args(a))?,
    )?;
    g.set("Image", lua.create_function(image_from_args)?)?;
    g.set(
        "Palette",
        lua.create_function(|_, a: MultiValue| palette_from_args(a))?,
    )?;
    g.set(
        "Selection",
        lua.create_function(|_, a: MultiValue| selection_from_args(a))?,
    )?;
    g.set("Sprite", lua.create_function(sprite_ctor)?)?;

    // --- json ---------------------------------------------------------------------------------
    let json = lua.create_table()?;
    json.set(
        "encode",
        lua.create_function(|lua, v: Value| {
            let j: serde_json::Value = lua.from_value(v)?;
            Ok(j.to_string())
        })?,
    )?;
    json.set(
        "decode",
        lua.create_function(|lua, s: String| {
            let j: serde_json::Value =
                serde_json::from_str(&s).map_err(|e| rt(format!("json.decode: {e}")))?;
            lua.to_value_with(
                &j,
                mlua::serde::SerializeOptions::new()
                    .serialize_none_to_null(false)
                    .serialize_unit_to_null(false),
            )
        })?,
    )?;
    g.set("json", json)?;

    // --- app ----------------------------------------------------------------------------------
    let app_t = lua.create_table()?;
    app_t.set("apiVersion", API_VERSION)?;
    app_t.set("version", Version::parse(ASEPRITE_VERSION))?;
    app_t.set("isUIAvailable", false)?;
    app_t.set("uiScale", 1)?;
    {
        let params = lua.create_table()?;
        for (k, v) in app(lua)?.borrow().params.iter() {
            params.set(k.as_str(), v.as_str())?;
        }
        app_t.set("params", params)?;
    }
    app_t.set(
        "open",
        lua.create_function(|lua, path: String| match Sprite::open(&path) {
            Ok(s) => Ok(Some(register_doc(lua, s, path)?)),
            Err(e) => {
                let app = app(lua)?;
                let mut a = app.borrow_mut();
                (a.out)(&format!("app.open: {e}\n"));
                Ok(None)
            }
        })?,
    )?;
    app_t.set(
        "exit",
        lua.create_function(|_, ()| -> LResult<()> { Err(rt(EXIT_MARKER)) })?,
    )?;
    app_t.set(
        "transaction",
        lua.create_function(|_, args: MultiValue| {
            let f = args
                .into_iter()
                .find_map(|v| match v {
                    Value::Function(f) => Some(f),
                    _ => None,
                })
                .ok_or_else(|| rt("app.transaction: expected a function"))?;
            f.call::<MultiValue>(())
        })?,
    )?;
    app_t.set("useTool", lua.create_function(use_tool)?)?;
    app_t.set(
        "alert",
        lua.create_function(|lua, v: Value| {
            let text = match &v {
                Value::Table(t) => {
                    let title: Option<String> = t.get("title")?;
                    let text: Value = t.get("text")?;
                    let text = match text {
                        Value::Table(lines) => lines
                            .sequence_values::<String>()
                            .collect::<LResult<Vec<_>>>()?
                            .join("\n"),
                        Value::Nil => String::new(),
                        other => other.to_string()?,
                    };
                    match title {
                        Some(t) => format!("{t}: {text}"),
                        None => text,
                    }
                }
                other => other.to_string()?,
            };
            let app = app(lua)?;
            (app.borrow_mut().out)(&format!("{text}\n"));
            Ok(1)
        })?,
    )?;
    app_t.set("refresh", lua.create_function(|_, ()| Ok(()))?)?;
    app_t.set(
        "undo",
        lua.create_function(|_, ()| -> LResult<()> {
            Err(rt("app.undo: hsprite has no undo history"))
        })?,
    )?;
    app_t.set(
        "redo",
        lua.create_function(|_, ()| -> LResult<()> {
            Err(rt("app.redo: hsprite has no undo history"))
        })?,
    )?;

    // app.command.X(params)
    let command = lua.create_table()?;
    let cmd_meta = lua.create_table()?;
    cmd_meta.set(
        "__index",
        lua.create_function(|lua, (_, name): (Table, String)| {
            lua.create_function(move |lua, p: Option<Table>| run_command(lua, &name, p))
        })?,
    )?;
    command.set_metatable(Some(cmd_meta))?;
    app_t.set("command", command)?;

    // app.pixelColor
    let pc = lua.create_table()?;
    pc.set(
        "rgba",
        lua.create_function(|_, (r, g, b, a): (u8, u8, u8, Option<u8>)| {
            Ok(rgba_pixel(hs_core::Rgba::new(r, g, b, a.unwrap_or(255))))
        })?,
    )?;
    pc.set("rgbaR", lua.create_function(|_, v: u32| Ok(v & 0xff))?)?;
    pc.set(
        "rgbaG",
        lua.create_function(|_, v: u32| Ok((v >> 8) & 0xff))?,
    )?;
    pc.set(
        "rgbaB",
        lua.create_function(|_, v: u32| Ok((v >> 16) & 0xff))?,
    )?;
    pc.set(
        "rgbaA",
        lua.create_function(|_, v: u32| Ok((v >> 24) & 0xff))?,
    )?;
    pc.set(
        "graya",
        lua.create_function(|_, (v, a): (u8, Option<u8>)| {
            Ok(u32::from(v) | (u32::from(a.unwrap_or(255)) << 8))
        })?,
    )?;
    pc.set("grayaV", lua.create_function(|_, v: u32| Ok(v & 0xff))?)?;
    pc.set(
        "tileI",
        lua.create_function(|_, v: u32| Ok(v & 0x1fff_ffff))?,
    )?;
    pc.set(
        "tileF",
        lua.create_function(|_, v: u32| Ok(v & 0xe000_0000))?,
    )?;
    pc.set(
        "tile",
        lua.create_function(|_, (i, f): (u32, Option<u32>)| {
            Ok((i & 0x1fff_ffff) | (f.unwrap_or(0) & 0xe000_0000))
        })?,
    )?;
    pc.set(
        "grayaA",
        lua.create_function(|_, v: u32| Ok((v >> 8) & 0xff))?,
    )?;
    app_t.set("pixelColor", pc)?;

    app_t.set("fs", fs_table(lua)?)?;
    app_t.set("preferences", auto_table(lua)?)?;

    let meta = lua.create_table()?;
    meta.set("__index", lua.create_function(app_get)?)?;
    meta.set("__newindex", lua.create_function(app_set)?)?;
    app_t.set_metatable(Some(meta))?;
    g.set("app", app_t)?;
    Ok(())
}

/// A table that creates empty sub-tables on access (`app.preferences.tool("pencil")...`).
fn auto_table(lua: &Lua) -> LResult<Table> {
    let t = lua.create_table()?;
    let meta = lua.create_table()?;
    meta.set(
        "__index",
        lua.create_function(|lua, (t, k): (Table, Value)| {
            let sub = auto_table(lua)?;
            t.raw_set(k, sub.clone())?;
            Ok(sub)
        })?,
    )?;
    meta.set(
        "__call",
        lua.create_function(|lua, _: MultiValue| auto_table(lua))?,
    )?;
    t.set_metatable(Some(meta))?;
    Ok(t)
}

fn sprite_ctor(lua: &Lua, args: MultiValue) -> LResult<LSprite> {
    let args: Vec<Value> = args.into_iter().collect();
    match args.as_slice() {
        [Value::UserData(u)] if u.is::<LSprite>() => {
            let src = u.borrow::<LSprite>()?.clone();
            let s = src.0.borrow().sprite.clone();
            let name = next_sprite_name(lua)?;
            register_doc(lua, s, name)
        }
        [Value::UserData(u)] if u.is::<Spec>() => {
            let s = *u.borrow::<Spec>()?;
            if u64::from(s.width) * u64::from(s.height) > hs_core::MAX_CANVAS_PIXELS {
                return Err(rt("Sprite: size out of range"));
            }
            let name = next_sprite_name(lua)?;
            register_doc(lua, new_sprite(s.width, s.height, s.mode), name)
        }
        [Value::Table(t)] => {
            let path: Option<String> = t.get("fromFile")?;
            if let Some(path) = path {
                let s = Sprite::open(&path).map_err(rt)?;
                return register_doc(lua, s, path);
            }
            let s = Spec::from_table(t)?;
            if u64::from(s.width) * u64::from(s.height) > hs_core::MAX_CANVAS_PIXELS {
                return Err(rt("Sprite: size out of range"));
            }
            let name = next_sprite_name(lua)?;
            register_doc(lua, new_sprite(s.width, s.height, s.mode), name)
        }
        [w, h, rest @ ..] => {
            let w = int(w).ok_or_else(|| rt("Sprite: width must be a number"))?;
            let h = int(h).ok_or_else(|| rt("Sprite: height must be a number"))?;
            if !(1..=65535).contains(&w)
                || !(1..=65535).contains(&h)
                || (w * h) as u64 > hs_core::MAX_CANVAS_PIXELS
            {
                return Err(rt("Sprite: size out of range"));
            }
            let mode = mode_from_value(rest.first().unwrap_or(&Value::Nil))?;
            let name = next_sprite_name(lua)?;
            register_doc(lua, new_sprite(w as u32, h as u32, mode), name)
        }
        _ => Err(rt(
            "Sprite: expected width, height[, colorMode], an ImageSpec, a Sprite or {fromFile=}",
        )),
    }
}

fn active_cel(lua: &Lua) -> LResult<Option<LCel>> {
    let app = app(lua)?;
    let a = app.borrow();
    let (Some(doc), Some(layer)) = (a.active.clone(), a.layer) else {
        return Ok(None);
    };
    let d = doc.borrow();
    let Some(li) = d.sprite.layer_by_id(layer) else {
        return Ok(None);
    };
    let frame = a.frame.min(d.sprite.frames.len() - 1);
    Ok(d.sprite.cel(li, frame).is_some().then(|| LCel {
        doc: doc.clone(),
        layer,
        frame,
    }))
}

fn app_get(lua: &Lua, (_, key): (Table, String)) -> LResult<Value> {
    let app = app(lua)?;
    match key.as_str() {
        "activeSprite" | "sprite" => match app.borrow().active.clone() {
            Some(d) => ud(lua, LSprite(d)),
            None => Ok(Value::Nil),
        },
        "activeLayer" | "layer" => {
            let a = app.borrow();
            match (a.active.clone(), a.layer) {
                (Some(doc), Some(id)) if doc.borrow().sprite.layer_by_id(id).is_some() => {
                    ud(lua, LLayer { doc, id })
                }
                _ => Ok(Value::Nil),
            }
        }
        "activeFrame" | "frame" => {
            let a = app.borrow();
            match a.active.clone() {
                Some(doc) => {
                    let n = a.frame.min(doc.borrow().sprite.frames.len() - 1);
                    ud(lua, LFrame { doc, n })
                }
                None => Ok(Value::Nil),
            }
        }
        "activeCel" | "cel" => match active_cel(lua)? {
            Some(c) => ud(lua, c),
            None => Ok(Value::Nil),
        },
        "activeImage" | "image" => match active_cel(lua)? {
            Some(c) => ud(
                lua,
                LImage(ImgSrc::Cel {
                    doc: c.doc,
                    layer: c.layer,
                    frame: c.frame,
                }),
            ),
            None => Ok(Value::Nil),
        },
        "activeTag" | "tag" => {
            let a = app.borrow();
            match a.active.clone() {
                Some(doc) => {
                    let idx = doc
                        .borrow()
                        .sprite
                        .tags
                        .iter()
                        .position(|t| (t.from..=t.to).contains(&a.frame));
                    match idx {
                        Some(index) => ud(lua, LTag { doc, index }),
                        None => Ok(Value::Nil),
                    }
                }
                None => Ok(Value::Nil),
            }
        }
        "sprites" => {
            let docs = app.borrow().docs.clone();
            Ok(Value::Table(lua.create_sequence_from(
                docs.into_iter().map(LSprite).collect::<Vec<_>>(),
            )?))
        }
        "fgColor" => ud(lua, app.borrow().fg),
        "bgColor" => ud(lua, app.borrow().bg),
        "site" => {
            let t = lua.create_table()?;
            for k in ["sprite", "layer", "frame", "cel", "image"] {
                let v = app_get(lua, (lua.create_table()?, k.to_string()))?;
                t.set(k, v)?;
            }
            Ok(Value::Table(t))
        }
        "range" => {
            let t = lua.create_table()?;
            t.set("isEmpty", true)?;
            t.set("type", 0)?;
            t.set("layers", lua.create_table()?)?;
            t.set("frames", lua.create_table()?)?;
            t.set("cels", lua.create_table()?)?;
            t.set("images", lua.create_table()?)?;
            Ok(Value::Table(t))
        }
        _ => Ok(Value::Nil),
    }
}

fn app_set(lua: &Lua, (t, key, v): (Table, String, Value)) -> LResult<()> {
    let app = app(lua)?;
    match key.as_str() {
        "activeSprite" | "sprite" => {
            let s = match &v {
                Value::Nil => None,
                v => Some(LSprite::from_value(v, lua)?.0),
            };
            app.borrow_mut().activate(s);
        }
        "activeLayer" | "layer" => {
            let Value::UserData(u) = &v else {
                return Err(rt("app.activeLayer: expected a Layer"));
            };
            let l = u.borrow::<LLayer>()?.clone();
            let mut a = app.borrow_mut();
            if !a.active.as_ref().is_some_and(|d| same_doc(d, &l.doc)) {
                let frame = a.frame;
                a.activate(Some(l.doc.clone()));
                a.frame = frame.min(l.doc.borrow().sprite.frames.len() - 1);
            }
            a.layer = Some(l.id);
        }
        "activeFrame" | "frame" => {
            let mut a = app.borrow_mut();
            let doc = a
                .active
                .clone()
                .ok_or_else(|| rt("there is no active sprite"))?;
            a.frame = frame_index(&v, doc.borrow().sprite.frames.len())?;
        }
        "activeCel" | "cel" => {
            let Value::UserData(u) = &v else {
                return Err(rt("app.activeCel: expected a Cel"));
            };
            let c = u.borrow::<LCel>()?.clone();
            let mut a = app.borrow_mut();
            if !a.active.as_ref().is_some_and(|d| same_doc(d, &c.doc)) {
                a.activate(Some(c.doc.clone()));
            }
            a.layer = Some(c.layer);
            a.frame = c.frame;
        }
        "fgColor" | "bgColor" => {
            let pal = app
                .borrow()
                .active
                .as_ref()
                .map(|d| d.borrow().sprite.palette.clone())
                .unwrap_or_default();
            let c = color_from_args(&[v], &pal)?;
            let mut a = app.borrow_mut();
            if key == "fgColor" {
                a.fg = c;
            } else {
                a.bg = c;
            }
        }
        _ => t.raw_set(key, v)?,
    }
    Ok(())
}

fn fs_table(lua: &Lua) -> LResult<Table> {
    let fs = lua.create_table()?;
    fs.set("pathSeparator", std::path::MAIN_SEPARATOR.to_string())?;
    fn path_fn(lua: &Lua, f: fn(&Path) -> String) -> LResult<Function> {
        lua.create_function(move |_, p: String| Ok(f(Path::new(&p))))
    }
    fs.set(
        "fileName",
        path_fn(lua, |p| {
            p.file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default()
        })?,
    )?;
    fs.set(
        "fileExtension",
        path_fn(lua, |p| {
            p.extension()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default()
        })?,
    )?;
    fs.set(
        "fileTitle",
        path_fn(lua, |p| {
            p.file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default()
        })?,
    )?;
    fs.set(
        "filePath",
        path_fn(lua, |p| {
            p.parent()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default()
        })?,
    )?;
    fs.set(
        "filePathAndTitle",
        path_fn(lua, |p| p.with_extension("").to_string_lossy().into_owned())?,
    )?;
    fs.set(
        "normalizePath",
        path_fn(lua, |p| p.to_string_lossy().into_owned())?,
    )?;
    fs.set(
        "joinPath",
        lua.create_function(|_, parts: Variadic<String>| {
            let mut p = std::path::PathBuf::new();
            for part in parts.iter() {
                p.push(part);
            }
            Ok(p.to_string_lossy().into_owned())
        })?,
    )?;
    fs.set(
        "isFile",
        lua.create_function(|_, p: String| Ok(Path::new(&p).is_file()))?,
    )?;
    fs.set(
        "isDirectory",
        lua.create_function(|_, p: String| Ok(Path::new(&p).is_dir()))?,
    )?;
    fs.set(
        "fileSize",
        lua.create_function(|_, p: String| {
            Ok(std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0))
        })?,
    )?;
    fs.set(
        "listFiles",
        lua.create_function(|_, p: String| {
            let mut names: Vec<String> = std::fs::read_dir(&p)
                .map(|rd| {
                    rd.filter_map(|e| e.ok())
                        .map(|e| e.file_name().to_string_lossy().into_owned())
                        .collect()
                })
                .unwrap_or_default();
            names.sort();
            Ok(names)
        })?,
    )?;
    fs.set(
        "makeDirectory",
        lua.create_function(|_, p: String| Ok(std::fs::create_dir(&p).is_ok()))?,
    )?;
    fs.set(
        "makeAllDirectories",
        lua.create_function(|_, p: String| Ok(std::fs::create_dir_all(&p).is_ok()))?,
    )?;
    fs.set(
        "currentPath",
        std::env::current_dir()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default(),
    )?;
    fs.set(
        "tempPath",
        std::env::temp_dir().to_string_lossy().into_owned(),
    )?;
    fs.set(
        "appPath",
        std::env::current_exe()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default(),
    )?;
    fs.set(
        "userConfigPath",
        std::env::temp_dir().to_string_lossy().into_owned(),
    )?;
    fs.set(
        "userDocsPath",
        std::env::temp_dir().to_string_lossy().into_owned(),
    )?;
    Ok(fs)
}
