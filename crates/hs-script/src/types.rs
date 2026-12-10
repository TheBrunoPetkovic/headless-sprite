//! Value types: Point, Size, Rectangle, Color, Brush, Version, ImageSpec.

use hs_core::{ColorMode, Rgba};
use mlua::{
    MetaMethod, MultiValue, Result as LResult, Table, UserData, UserDataFields, UserDataMethods,
    Value,
};

/// `impl FromLua` for a `Clone` userdata type.
macro_rules! from_lua_clone {
    ($($t:ty),*) => {$(
        impl mlua::FromLua for $t {
            fn from_lua(v: mlua::Value, _: &mlua::Lua) -> mlua::Result<Self> {
                match v {
                    mlua::Value::UserData(ud) => Ok(ud.borrow::<Self>()?.clone()),
                    other => Err(mlua::Error::FromLuaConversionError {
                        from: other.type_name(),
                        to: stringify!($t).into(),
                        message: None,
                    }),
                }
            }
        }
    )*};
}
pub(crate) use from_lua_clone;

pub fn rt(msg: impl std::fmt::Display) -> mlua::Error {
    mlua::Error::runtime(msg)
}

/// A number argument (integers and floats).
pub fn num(v: &Value) -> Option<f64> {
    match v {
        Value::Integer(i) => Some(*i as f64),
        Value::Number(n) => Some(*n),
        Value::String(s) => s.to_string_lossy().trim().parse().ok(),
        _ => None,
    }
}

pub fn int(v: &Value) -> Option<i64> {
    num(v).map(|n| n.round() as i64)
}

/// Field of a table by name, or by position when `index` is given.
pub fn field(t: &Table, name: &str, index: Option<i64>) -> LResult<Value> {
    let v: Value = t.get(name)?;
    if !v.is_nil() {
        return Ok(v);
    }
    match index {
        Some(i) => t.get(i),
        None => Ok(Value::Nil),
    }
}

// --- Point -------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

impl Point {
    /// From `Point`, `{x=,y=}`, `{x, y}` or two numbers.
    pub fn from_args(args: &[Value]) -> LResult<Self> {
        match args {
            [] => Ok(Point::default()),
            [Value::UserData(ud)] if ud.is::<Point>() => Ok(*ud.borrow::<Point>()?),
            [Value::UserData(ud)] if ud.is::<Rect>() => {
                let r = ud.borrow::<Rect>()?;
                Ok(Point { x: r.x, y: r.y })
            }
            [Value::Table(t)] => Ok(Point {
                x: int(&field(t, "x", Some(1))?).unwrap_or(0) as i32,
                y: int(&field(t, "y", Some(2))?).unwrap_or(0) as i32,
            }),
            [a, b, ..] => Ok(Point {
                x: int(a).ok_or_else(|| rt("Point: x must be a number"))? as i32,
                y: int(b).ok_or_else(|| rt("Point: y must be a number"))? as i32,
            }),
            _ => Err(rt("Point: expected x, y or a table")),
        }
    }
}

from_lua_clone!(Point, Size, Rect, Color, Brush, Version, Spec);

impl UserData for Point {
    fn add_fields<F: UserDataFields<Self>>(f: &mut F) {
        f.add_field_method_get("x", |_, p| Ok(p.x));
        f.add_field_method_get("y", |_, p| Ok(p.y));
        f.add_field_method_set("x", |_, p, v: f64| {
            p.x = v.round() as i32;
            Ok(())
        });
        f.add_field_method_set("y", |_, p, v: f64| {
            p.y = v.round() as i32;
            Ok(())
        });
    }
    fn add_methods<M: UserDataMethods<Self>>(m: &mut M) {
        m.add_meta_method(MetaMethod::Eq, |_, a, b: Point| Ok(*a == b));
        m.add_meta_method(MetaMethod::Add, |_, a, b: Value| {
            let b = Point::from_args(&[b])?;
            Ok(Point {
                x: a.x + b.x,
                y: a.y + b.y,
            })
        });
        m.add_meta_method(MetaMethod::Sub, |_, a, b: Value| {
            let b = Point::from_args(&[b])?;
            Ok(Point {
                x: a.x - b.x,
                y: a.y - b.y,
            })
        });
        m.add_meta_method(MetaMethod::Unm, |_, a, ()| Ok(Point { x: -a.x, y: -a.y }));
        m.add_meta_method(MetaMethod::ToString, |_, p, ()| {
            Ok(format!("Point{{ x={}, y={} }}", p.x, p.y))
        });
    }
}

// --- Size --------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Size {
    pub w: i32,
    pub h: i32,
}

impl Size {
    pub fn from_args(args: &[Value]) -> LResult<Self> {
        match args {
            [] => Ok(Size::default()),
            [Value::UserData(ud)] if ud.is::<Size>() => Ok(*ud.borrow::<Size>()?),
            [Value::UserData(ud)] if ud.is::<Rect>() => {
                let r = ud.borrow::<Rect>()?;
                Ok(Size { w: r.w, h: r.h })
            }
            [Value::Table(t)] => Ok(Size {
                w: int(&field(t, "width", Some(1))?)
                    .or(int(&t.get::<Value>("w")?))
                    .unwrap_or(0) as i32,
                h: int(&field(t, "height", Some(2))?)
                    .or(int(&t.get::<Value>("h")?))
                    .unwrap_or(0) as i32,
            }),
            [a, b, ..] => Ok(Size {
                w: int(a).ok_or_else(|| rt("Size: width must be a number"))? as i32,
                h: int(b).ok_or_else(|| rt("Size: height must be a number"))? as i32,
            }),
            _ => Err(rt("Size: expected width, height or a table")),
        }
    }
}

impl UserData for Size {
    fn add_fields<F: UserDataFields<Self>>(f: &mut F) {
        for name in ["width", "w"] {
            f.add_field_method_get(name, |_, s| Ok(s.w));
            f.add_field_method_set(name, |_, s, v: f64| {
                s.w = v.round() as i32;
                Ok(())
            });
        }
        for name in ["height", "h"] {
            f.add_field_method_get(name, |_, s| Ok(s.h));
            f.add_field_method_set(name, |_, s, v: f64| {
                s.h = v.round() as i32;
                Ok(())
            });
        }
    }
    fn add_methods<M: UserDataMethods<Self>>(m: &mut M) {
        m.add_meta_method(MetaMethod::Eq, |_, a, b: Size| Ok(*a == b));
        m.add_meta_method(MetaMethod::ToString, |_, s, ()| {
            Ok(format!("Size{{ width={}, height={} }}", s.w, s.h))
        });
    }
}

// --- Rectangle ---------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn from_args(args: &[Value]) -> LResult<Self> {
        match args {
            [] => Ok(Rect::default()),
            [Value::UserData(ud)] if ud.is::<Rect>() => Ok(*ud.borrow::<Rect>()?),
            [Value::Table(t)] => {
                let g = |names: &[&str], i: i64| -> LResult<i32> {
                    for n in names {
                        if let Some(v) = int(&t.get::<Value>(*n)?) {
                            return Ok(v as i32);
                        }
                    }
                    Ok(int(&t.get::<Value>(i)?).unwrap_or(0) as i32)
                };
                Ok(Rect {
                    x: g(&["x"], 1)?,
                    y: g(&["y"], 2)?,
                    w: g(&["width", "w"], 3)?,
                    h: g(&["height", "h"], 4)?,
                })
            }
            [p, s] => {
                let p = Point::from_args(std::slice::from_ref(p))?;
                let s = Size::from_args(std::slice::from_ref(s))?;
                Ok(Rect {
                    x: p.x,
                    y: p.y,
                    w: s.w,
                    h: s.h,
                })
            }
            [a, b, c, d, ..] => {
                let n = |v: &Value| {
                    int(v)
                        .map(|v| v as i32)
                        .ok_or_else(|| rt("Rectangle: expected numbers"))
                };
                Ok(Rect {
                    x: n(a)?,
                    y: n(b)?,
                    w: n(c)?,
                    h: n(d)?,
                })
            }
            _ => Err(rt("Rectangle: expected x, y, width, height or a table")),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.w <= 0 || self.h <= 0
    }

    pub fn intersect(&self, o: &Rect) -> Rect {
        let x0 = self.x.max(o.x);
        let y0 = self.y.max(o.y);
        let x1 = (self.x + self.w).min(o.x + o.w);
        let y1 = (self.y + self.h).min(o.y + o.h);
        if x1 <= x0 || y1 <= y0 {
            Rect::default()
        } else {
            Rect {
                x: x0,
                y: y0,
                w: x1 - x0,
                h: y1 - y0,
            }
        }
    }

    pub fn union(&self, o: &Rect) -> Rect {
        if self.is_empty() {
            return *o;
        }
        if o.is_empty() {
            return *self;
        }
        let x0 = self.x.min(o.x);
        let y0 = self.y.min(o.y);
        let x1 = (self.x + self.w).max(o.x + o.w);
        let y1 = (self.y + self.h).max(o.y + o.h);
        Rect {
            x: x0,
            y: y0,
            w: x1 - x0,
            h: y1 - y0,
        }
    }

    pub fn contains_point(&self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
}

impl UserData for Rect {
    fn add_fields<F: UserDataFields<Self>>(f: &mut F) {
        f.add_field_method_get("x", |_, r| Ok(r.x));
        f.add_field_method_get("y", |_, r| Ok(r.y));
        f.add_field_method_set("x", |_, r, v: f64| {
            r.x = v.round() as i32;
            Ok(())
        });
        f.add_field_method_set("y", |_, r, v: f64| {
            r.y = v.round() as i32;
            Ok(())
        });
        for name in ["width", "w"] {
            f.add_field_method_get(name, |_, r| Ok(r.w));
            f.add_field_method_set(name, |_, r, v: f64| {
                r.w = v.round() as i32;
                Ok(())
            });
        }
        for name in ["height", "h"] {
            f.add_field_method_get(name, |_, r| Ok(r.h));
            f.add_field_method_set(name, |_, r, v: f64| {
                r.h = v.round() as i32;
                Ok(())
            });
        }
        f.add_field_method_get("origin", |_, r| Ok(Point { x: r.x, y: r.y }));
        f.add_field_method_get("size", |_, r| Ok(Size { w: r.w, h: r.h }));
        f.add_field_method_get("isEmpty", |_, r| Ok(r.is_empty()));
    }
    fn add_methods<M: UserDataMethods<Self>>(m: &mut M) {
        m.add_method("contains", |_, r, o: Value| {
            if let Value::UserData(ud) = &o
                && ud.is::<Rect>()
            {
                let o = *ud.borrow::<Rect>()?;
                return Ok(r.intersect(&o) == o && !o.is_empty());
            }
            let p = Point::from_args(&[o])?;
            Ok(r.contains_point(p.x, p.y))
        });
        m.add_method("intersects", |_, r, o: Rect| {
            Ok(!r.intersect(&o).is_empty())
        });
        m.add_method("intersect", |_, r, o: Rect| Ok(r.intersect(&o)));
        m.add_method("union", |_, r, o: Rect| Ok(r.union(&o)));
        m.add_meta_method(MetaMethod::BAnd, |_, r, o: Rect| Ok(r.intersect(&o)));
        m.add_meta_method(MetaMethod::BOr, |_, r, o: Rect| Ok(r.union(&o)));
        m.add_meta_method(MetaMethod::Eq, |_, a, b: Rect| Ok(*a == b));
        m.add_meta_method(MetaMethod::ToString, |_, r, ()| {
            Ok(format!(
                "Rectangle{{ x={}, y={}, width={}, height={} }}",
                r.x, r.y, r.w, r.h
            ))
        });
    }
}

// --- Color -------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Color {
    pub rgba: Rgba,
    /// Set when the color was made from a palette index.
    pub index: Option<u8>,
}

impl Color {
    pub fn rgb(c: Rgba) -> Self {
        Self {
            rgba: c,
            index: None,
        }
    }
}

/// HSV (h in degrees, s and v in 0..=1) to RGB.
pub fn hsv_to_rgb(h: f64, s: f64, v: f64) -> (u8, u8, u8) {
    let h = h.rem_euclid(360.0) / 60.0;
    let c = v * s;
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    let to = |f: f64| ((f + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    (to(r), to(g), to(b))
}

pub fn rgb_to_hsv(c: Rgba) -> (f64, f64, f64) {
    let (r, g, b) = (
        f64::from(c.r) / 255.0,
        f64::from(c.g) / 255.0,
        f64::from(c.b) / 255.0,
    );
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d == 0.0 {
        0.0
    } else if max == r {
        60.0 * ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    let s = if max == 0.0 { 0.0 } else { d / max };
    (h, s, max)
}

impl UserData for Color {
    fn add_fields<F: UserDataFields<Self>>(f: &mut F) {
        macro_rules! channel {
            ($name:literal, $alias:literal, $c:ident) => {
                for n in [$name, $alias] {
                    f.add_field_method_get(n, |_, c| Ok(c.rgba.$c));
                    f.add_field_method_set(n, |_, c, v: f64| {
                        c.rgba.$c = v.round().clamp(0.0, 255.0) as u8;
                        c.index = None;
                        Ok(())
                    });
                }
            };
        }
        channel!("red", "r", r);
        channel!("green", "g", g);
        channel!("blue", "b", b);
        channel!("alpha", "a", a);
        f.add_field_method_get("index", |_, c| Ok(c.index.map(i64::from)));
        f.add_field_method_get("gray", |_, c| Ok(c.rgba.luma()));
        f.add_field_method_get("hue", |_, c| Ok(rgb_to_hsv(c.rgba).0));
        f.add_field_method_get("saturation", |_, c| Ok(rgb_to_hsv(c.rgba).1));
        f.add_field_method_get("value", |_, c| Ok(rgb_to_hsv(c.rgba).2));
        f.add_field_method_get("rgbaPixel", |_, c| Ok(rgba_pixel(c.rgba)));
        f.add_field_method_get("grayPixel", |_, c| {
            Ok(u32::from(c.rgba.luma()) | (u32::from(c.rgba.a) << 8))
        });
    }
    fn add_methods<M: UserDataMethods<Self>>(m: &mut M) {
        m.add_meta_method(MetaMethod::Eq, |_, a, b: Color| Ok(a.rgba == b.rgba));
        m.add_meta_method(MetaMethod::ToString, |_, c, ()| {
            Ok(format!(
                "Color{{ r={}, g={}, b={}, a={} }}",
                c.rgba.r, c.rgba.g, c.rgba.b, c.rgba.a
            ))
        });
    }
}

pub fn rgba_pixel(c: Rgba) -> u32 {
    u32::from(c.r) | (u32::from(c.g) << 8) | (u32::from(c.b) << 16) | (u32::from(c.a) << 24)
}

/// Raw pixel bytes as Aseprite's integer pixel value.
pub fn pixel_value(mode: ColorMode, px: &[u8]) -> u32 {
    match mode {
        ColorMode::Rgba => rgba_pixel(Rgba::new(px[0], px[1], px[2], px[3])),
        ColorMode::Grayscale => u32::from(px[0]) | (u32::from(px[1]) << 8),
        ColorMode::Indexed => u32::from(px[0]),
    }
}

/// Aseprite's integer pixel value as raw bytes.
pub fn pixel_bytes(mode: ColorMode, v: u32) -> Vec<u8> {
    match mode {
        ColorMode::Rgba => vec![v as u8, (v >> 8) as u8, (v >> 16) as u8, (v >> 24) as u8],
        ColorMode::Grayscale => vec![v as u8, (v >> 8) as u8],
        ColorMode::Indexed => vec![v as u8],
    }
}

/// `Color(...)` constructor arguments.
pub fn color_from_args(args: &[Value], palette: &[Rgba]) -> LResult<Color> {
    let byte = |v: &Value| num(v).map(|n| n.round().clamp(0.0, 255.0) as u8);
    match args {
        [] | [Value::Nil] => Ok(Color::default()),
        [Value::UserData(ud)] if ud.is::<Color>() => Ok(*ud.borrow::<Color>()?),
        [Value::Integer(_) | Value::Number(_)] => {
            let i = int(&args[0]).unwrap_or(0);
            let c = palette
                .get(i as usize)
                .copied()
                .ok_or_else(|| rt(format!("Color: no palette index {i}")))?;
            Ok(Color {
                rgba: c,
                index: Some(i as u8),
            })
        }
        [Value::Table(t)] => {
            let get = |names: &[&str]| -> LResult<Option<Value>> {
                for n in names {
                    let v: Value = t.get(*n)?;
                    if !v.is_nil() {
                        return Ok(Some(v));
                    }
                }
                Ok(None)
            };
            let alpha = get(&["alpha", "a"])?.and_then(|v| byte(&v)).unwrap_or(255);
            if let Some(i) = get(&["index"])? {
                let mut c = color_from_args(&[i], palette)?;
                c.rgba.a = alpha.min(c.rgba.a);
                return Ok(c);
            }
            if let Some(g) = get(&["gray"])? {
                let g = byte(&g).unwrap_or(0);
                return Ok(Color::rgb(Rgba::new(g, g, g, alpha)));
            }
            if let Some(h) = get(&["hue", "h"])? {
                let s = get(&["saturation", "s"])?
                    .and_then(|v| num(&v))
                    .unwrap_or(0.0);
                let (r, g, b) = if let Some(l) = get(&["lightness", "l"])? {
                    // HSL → HSV.
                    let l = num(&l).unwrap_or(0.0);
                    let v = l + s * l.min(1.0 - l);
                    let sv = if v == 0.0 { 0.0 } else { 2.0 * (1.0 - l / v) };
                    hsv_to_rgb(num(&h).unwrap_or(0.0), sv, v)
                } else {
                    let v = get(&["value", "v"])?.and_then(|v| num(&v)).unwrap_or(0.0);
                    hsv_to_rgb(num(&h).unwrap_or(0.0), s, v)
                };
                return Ok(Color::rgb(Rgba::new(r, g, b, alpha)));
            }
            let ch = |names: &[&str], i: i64| -> LResult<u8> {
                Ok(match get(names)? {
                    Some(v) => byte(&v).unwrap_or(0),
                    None => byte(&t.get::<Value>(i)?).unwrap_or(0),
                })
            };
            let a = match get(&["alpha", "a"])? {
                Some(v) => byte(&v).unwrap_or(255),
                None => byte(&t.get::<Value>(4)?).unwrap_or(255),
            };
            Ok(Color::rgb(Rgba::new(
                ch(&["red", "r"], 1)?,
                ch(&["green", "g"], 2)?,
                ch(&["blue", "b"], 3)?,
                a,
            )))
        }
        [Value::String(s)] => {
            let s = s.to_string_lossy();
            Rgba::from_hex(&s)
                .map(Color::rgb)
                .ok_or_else(|| rt(format!("Color: '{s}' is not a color")))
        }
        [r, g, b, rest @ ..] => Ok(Color::rgb(Rgba::new(
            byte(r).unwrap_or(0),
            byte(g).unwrap_or(0),
            byte(b).unwrap_or(0),
            rest.first().and_then(byte).unwrap_or(255),
        ))),
        _ => Err(rt("Color: unexpected arguments")),
    }
}

// --- Brush -------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Brush {
    pub size: u32,
    /// 0 = circle, 1 = square, 2 = line.
    pub kind: i64,
    pub angle: i64,
}

impl Default for Brush {
    fn default() -> Self {
        Self {
            size: 1,
            kind: 0,
            angle: 0,
        }
    }
}

impl Brush {
    pub fn from_value(v: &Value) -> LResult<Self> {
        match v {
            Value::Nil => Ok(Brush::default()),
            Value::UserData(ud) if ud.is::<Brush>() => Ok(*ud.borrow::<Brush>()?),
            Value::Table(t) => Ok(Brush {
                size: int(&t.get::<Value>("size")?).unwrap_or(1).clamp(1, 256) as u32,
                kind: int(&t.get::<Value>("type")?).unwrap_or(0),
                angle: int(&t.get::<Value>("angle")?).unwrap_or(0),
            }),
            other => Ok(Brush {
                size: int(other).unwrap_or(1).clamp(1, 256) as u32,
                ..Brush::default()
            }),
        }
    }
}

impl UserData for Brush {
    fn add_fields<F: UserDataFields<Self>>(f: &mut F) {
        f.add_field_method_get("size", |_, b| Ok(b.size));
        f.add_field_method_get("type", |_, b| Ok(b.kind));
        f.add_field_method_get("angle", |_, b| Ok(b.angle));
        // The API docs don't say whether these can be set; scripts in the wild set them.
        f.add_field_method_set("size", |_, b, v: i64| {
            b.size = v.clamp(1, 256) as u32;
            Ok(())
        });
        f.add_field_method_set("type", |_, b, v: i64| {
            b.kind = v;
            Ok(())
        });
        f.add_field_method_set("angle", |_, b, v: i64| {
            b.angle = v;
            Ok(())
        });
    }
}

// --- Version -----------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub Vec<u32>);

impl Version {
    pub fn parse(s: &str) -> Self {
        Version(
            s.split(['.', '-'])
                .map_while(|p| p.trim().parse().ok())
                .collect(),
        )
    }
    fn part(&self, i: usize) -> u32 {
        self.0.get(i).copied().unwrap_or(0)
    }
    fn padded(&self) -> [u32; 4] {
        [self.part(0), self.part(1), self.part(2), self.part(3)]
    }
}

impl UserData for Version {
    fn add_fields<F: UserDataFields<Self>>(f: &mut F) {
        f.add_field_method_get("major", |_, v| Ok(v.part(0)));
        f.add_field_method_get("minor", |_, v| Ok(v.part(1)));
        f.add_field_method_get("patch", |_, v| Ok(v.part(2)));
        f.add_field_method_get("prereleaseLabel", |_, _| Ok(""));
        f.add_field_method_get("prereleaseNumber", |_, _| Ok(0));
    }
    fn add_methods<M: UserDataMethods<Self>>(m: &mut M) {
        fn other(v: Value) -> LResult<Version> {
            match v {
                Value::String(s) => Ok(Version::parse(&s.to_string_lossy())),
                Value::UserData(ud) => Ok(ud.borrow::<Version>()?.clone()),
                _ => Err(rt("expected a Version")),
            }
        }
        m.add_meta_method(MetaMethod::Eq, |_, a, b: Value| {
            Ok(a.padded() == other(b)?.padded())
        });
        m.add_meta_method(MetaMethod::Lt, |_, a, b: Value| {
            Ok(a.padded() < other(b)?.padded())
        });
        m.add_meta_method(MetaMethod::Le, |_, a, b: Value| {
            Ok(a.padded() <= other(b)?.padded())
        });
        m.add_meta_method(MetaMethod::ToString, |_, v, ()| {
            Ok(v.0.iter().map(u32::to_string).collect::<Vec<_>>().join("."))
        });
        m.add_meta_method(MetaMethod::Concat, |_, v, b: Value| {
            let s = v.0.iter().map(u32::to_string).collect::<Vec<_>>().join(".");
            Ok(format!("{s}{}", b.to_string()?))
        });
    }
}

// --- ImageSpec ---------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spec {
    pub width: u32,
    pub height: u32,
    pub mode: ColorMode,
    pub transparent: u8,
}

pub fn mode_to_lua(m: ColorMode) -> i64 {
    match m {
        ColorMode::Rgba => 0,
        ColorMode::Grayscale => 1,
        ColorMode::Indexed => 2,
    }
}

pub fn mode_from_value(v: &Value) -> LResult<ColorMode> {
    match v {
        Value::Nil => Ok(ColorMode::Rgba),
        Value::String(s) => match s.to_string_lossy().to_ascii_lowercase().as_str() {
            "rgb" | "rgba" => Ok(ColorMode::Rgba),
            "gray" | "grayscale" => Ok(ColorMode::Grayscale),
            "indexed" => Ok(ColorMode::Indexed),
            other => Err(rt(format!("unknown color mode '{other}'"))),
        },
        other => match int(other) {
            Some(0) => Ok(ColorMode::Rgba),
            Some(1) => Ok(ColorMode::Grayscale),
            Some(2) => Ok(ColorMode::Indexed),
            _ => Err(rt("unknown color mode")),
        },
    }
}

impl Spec {
    pub fn from_table(t: &Table) -> LResult<Self> {
        Ok(Spec {
            width: int(&t.get::<Value>("width")?).unwrap_or(0).max(0) as u32,
            height: int(&t.get::<Value>("height")?).unwrap_or(0).max(0) as u32,
            mode: mode_from_value(&t.get::<Value>("colorMode")?)?,
            transparent: int(&t.get::<Value>("transparentColor")?).unwrap_or(0) as u8,
        })
    }
}

impl UserData for Spec {
    fn add_fields<F: UserDataFields<Self>>(f: &mut F) {
        f.add_field_method_get("width", |_, s| Ok(s.width));
        f.add_field_method_get("height", |_, s| Ok(s.height));
        f.add_field_method_get("colorMode", |_, s| Ok(mode_to_lua(s.mode)));
        f.add_field_method_get("transparentColor", |_, s| Ok(s.transparent));
        f.add_field_method_set("width", |_, s, v: u32| {
            s.width = v;
            Ok(())
        });
        f.add_field_method_set("height", |_, s, v: u32| {
            s.height = v;
            Ok(())
        });
        f.add_field_method_set("colorMode", |_, s, v: Value| {
            s.mode = mode_from_value(&v)?;
            Ok(())
        });
        f.add_field_method_set("transparentColor", |_, s, v: u8| {
            s.transparent = v;
            Ok(())
        });
    }
}

/// `ImageSpec{...}` / `ImageSpec(spec)`.
pub fn spec_from_args(args: MultiValue) -> LResult<Spec> {
    match args.into_iter().next() {
        Some(Value::Table(t)) => Spec::from_table(&t),
        Some(Value::UserData(ud)) if ud.is::<Spec>() => Ok(*ud.borrow::<Spec>()?),
        _ => Ok(Spec {
            width: 0,
            height: 0,
            mode: ColorMode::Rgba,
            transparent: 0,
        }),
    }
}
