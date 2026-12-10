//! The documents an MCP session works on, and every operation the tools expose.
//!
//! Nothing here knows about MCP: each operation takes plain parameters and returns JSON or an
//! error message, so it can be tested directly.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use hs_core::{AniDir, BlendMode, CelContent, ColorMode, Dither, Image, LayerKind, Rgba, Sprite};
use hs_export::{
    DataFormat, JsonMeta, SheetItem, SheetOptions, SheetType, build_sheet, encode_png,
    encode_png_indexed, json_layers, json_slices, json_tags, palette_from_png, read_png,
    sequence_path, write_apng, write_bytes, write_gif, write_json,
};
use hs_render::{RenderOptions, RgbaImage, render_frame};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

pub type EngineResult<T = Value> = Result<T, String>;

/// Largest canvas `sprite_new` accepts, per side.
const MAX_SIDE: u32 = 4096;
/// Largest area `get_pixel_map` returns.
const MAX_MAP_AREA: u64 = 128 * 128;
/// Characters used for colors in pixel maps (`.` is always transparent).
const MAP_CHARS: &str =
    "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789#@%&*+=-~^:;!?/|<>()[]{}$";

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

// ---------------------------------------------------------------------------------------------
// Parameters
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Deserialize, JsonSchema)]
pub struct NewParams {
    /// Canvas width in pixels.
    pub width: u32,
    /// Canvas height in pixels.
    pub height: u32,
    /// `rgb` (default), `grayscale` or `indexed`.
    pub color_mode: Option<String>,
    /// Number of frames (default 1).
    pub frames: Option<usize>,
    /// Duration of each frame in milliseconds (default 100).
    pub duration: Option<u32>,
    /// Palette as hex colors (`#rrggbb` / `#rrggbbaa`). Needed for indexed sprites; for other
    /// modes it is stored with the file.
    pub palette: Option<Vec<String>>,
    /// Fill the first layer with this color in every frame.
    pub background: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct PathParams {
    /// Path of a file on this machine.
    pub path: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SpriteParams {
    /// Sprite id returned by `sprite_new` or `sprite_open`.
    pub sprite: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SaveParams {
    /// Sprite id.
    pub sprite: String,
    /// Destination `.aseprite` or `.ase` file. Use `export` for images.
    pub path: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct LayerAddParams {
    /// Sprite id.
    pub sprite: String,
    /// Name of the new layer.
    pub name: String,
    /// Create a group instead of a pixel layer.
    pub group: Option<bool>,
    /// Group (name, path like `body/arms`, or index) to put the layer in.
    pub parent: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct LayerSetParams {
    /// Sprite id.
    pub sprite: String,
    /// Layer name, path (`group/layer`) or index (0 = bottom).
    pub layer: String,
    /// New name.
    pub name: Option<String>,
    pub visible: Option<bool>,
    /// 0–255.
    pub opacity: Option<u8>,
    /// Blend mode name: normal, multiply, screen, overlay, darken, lighten, color-dodge,
    /// color-burn, hard-light, soft-light, difference, exclusion, hue, saturation, color,
    /// luminosity, addition, subtract, divide.
    pub blend_mode: Option<String>,
    /// Move the layer one step up (`true`) or down (`false`) among its siblings.
    pub move_up: Option<bool>,
    /// Delete the layer (and its children).
    pub remove: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct FrameAddParams {
    /// Sprite id.
    pub sprite: String,
    /// Index of the new frame (0-based; default: after the last frame).
    pub at: Option<usize>,
    /// Duration in milliseconds (default: same as `copy_from`, else 100).
    pub duration: Option<u32>,
    /// Copy the cels of this frame (as linked cels, like Aseprite's "New Frame").
    pub copy_from: Option<usize>,
    /// How many frames to add (default 1).
    pub count: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct FrameSetParams {
    /// Sprite id.
    pub sprite: String,
    /// Frame index (0-based). Omit to change every frame.
    pub frame: Option<usize>,
    /// New duration in milliseconds.
    pub duration: Option<u32>,
    /// Delete the frame.
    pub remove: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct TagSetParams {
    /// Sprite id.
    pub sprite: String,
    /// Tag name; an existing tag with this name is replaced.
    pub name: String,
    /// First frame (0-based).
    pub from: Option<usize>,
    /// Last frame (0-based, inclusive).
    pub to: Option<usize>,
    /// forward (default), reverse, pingpong or pingpong_reverse.
    pub direction: Option<String>,
    /// Times to play (0 = forever).
    pub repeat: Option<u16>,
    /// Delete the tag instead.
    pub remove: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DrawPixelMapParams {
    /// Sprite id.
    pub sprite: String,
    /// Layer name, path or index (default: the top pixel layer; one is created if there is none).
    pub layer: Option<String>,
    /// Frame (0-based, default 0).
    pub frame: Option<usize>,
    /// Canvas position of the top-left character (default 0, 0).
    pub x: Option<i32>,
    pub y: Option<i32>,
    /// One string per row, one character per pixel. `.` and space leave pixels unchanged.
    pub rows: Vec<String>,
    /// Maps each character to a color: `#rrggbb`, `#rrggbbaa`, `transparent` (erases) or
    /// `@N` (palette index N).
    pub legend: BTreeMap<String, String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct GetPixelMapParams {
    /// Sprite id.
    pub sprite: String,
    /// Frame (0-based, default 0).
    pub frame: Option<usize>,
    /// Read only this layer (default: the rendered image of all visible layers).
    pub layer: Option<String>,
    /// Region to read (default: the whole canvas, at most 128×128 pixels).
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

/// One drawing operation.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Shape {
    /// A single pixel.
    Pixel { x: i32, y: i32, color: String },
    /// A line between two points (Bresenham), `size` is the square brush size (default 1).
    Line {
        x0: i32,
        y0: i32,
        x1: i32,
        y1: i32,
        color: String,
        size: Option<u32>,
    },
    /// A rectangle outline, or filled.
    Rect {
        x: i32,
        y: i32,
        width: u32,
        height: u32,
        color: String,
        filled: Option<bool>,
    },
    /// An ellipse inside the given box, outline or filled.
    Ellipse {
        x: i32,
        y: i32,
        width: u32,
        height: u32,
        color: String,
        filled: Option<bool>,
    },
    /// Paint bucket from a point. `contiguous` defaults to true, `tolerance` to 0.
    Fill {
        x: i32,
        y: i32,
        color: String,
        contiguous: Option<bool>,
        tolerance: Option<u8>,
    },
    /// Replace every pixel of one color with another.
    Replace { from: String, to: String },
    /// Draw an outline around the non-transparent pixels.
    Outline {
        color: String,
        /// Include diagonal neighbours (default false).
        diagonal: Option<bool>,
    },
    /// Make the whole cel transparent.
    Clear {},
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DrawShapesParams {
    /// Sprite id.
    pub sprite: String,
    /// Layer name, path or index (default: the top pixel layer; one is created if there is none).
    pub layer: Option<String>,
    /// Frame (0-based, default 0).
    pub frame: Option<usize>,
    /// Operations, applied in order.
    pub shapes: Vec<Shape>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct PaletteSetParams {
    /// Sprite id.
    pub sprite: String,
    /// New palette as hex colors.
    pub colors: Option<Vec<String>>,
    /// Or load it from a file: `.gpl`, `.pal`, `.hex`, `.png` or `.aseprite`.
    pub path: Option<String>,
    /// Or build it from the colors the sprite uses (at most this many, median cut).
    pub from_sprite: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ColorModeParams {
    /// Sprite id.
    pub sprite: String,
    /// `rgb`, `grayscale` or `indexed`.
    pub mode: String,
    /// `none` (default) or `ordered`.
    pub dithering: Option<String>,
    /// Bayer matrix size for ordered dithering: 2, 4 or 8 (default 8).
    pub matrix: Option<u32>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct PreviewParams {
    /// Sprite id.
    pub sprite: String,
    /// Frame (0-based, default 0).
    pub frame: Option<usize>,
    /// Integer zoom (default: as large as fits in 512 pixels).
    pub scale: Option<u32>,
    /// Show only these layers (names or paths).
    pub layers: Option<Vec<String>>,
    /// Draw a checkerboard behind transparent pixels (default true).
    pub checkerboard: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SheetParams {
    /// horizontal (default), vertical, rows, columns or packed.
    #[serde(rename = "type")]
    pub sheet_type: Option<String>,
    /// Number of columns (rows sheets) or rows (columns sheets).
    pub columns: Option<u32>,
    /// Pixels between frames.
    pub padding: Option<u32>,
    /// Trim transparent borders of each frame.
    pub trim: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ExportParams {
    /// Sprite id.
    pub sprite: String,
    /// Output file. `.png` (one frame, a numbered sequence, or a sheet), `.gif`, `.apng`
    /// (animated), `.aseprite`/`.ase`.
    pub path: String,
    /// Only this frame (0-based).
    pub frame: Option<usize>,
    /// Only the frames of this tag.
    pub tag: Option<String>,
    /// Integer or fractional zoom (default 1).
    pub scale: Option<f64>,
    /// Export a sprite sheet (PNG) instead of separate frames.
    pub sheet: Option<SheetParams>,
    /// With a sheet: also write Aseprite-compatible JSON here.
    pub data: Option<String>,
    /// JSON layout: `hash` (default) or `array`.
    pub data_format: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct RunLuaParams {
    /// Sprite id to run on (it becomes `app.activeSprite`). Omit to start without a sprite.
    pub sprite: Option<String>,
    /// Lua source using Aseprite's scripting API (subset; see docs/lua.md).
    pub code: String,
    /// Values for `app.params`.
    pub params: Option<BTreeMap<String, String>>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DiffParams {
    /// Sprite id.
    pub sprite: String,
    /// Another sprite id, or the path of a `.aseprite` or `.png` file.
    pub other: String,
    /// Frame to compare (default: all frames of the sprite).
    pub frame: Option<usize>,
}

// ---------------------------------------------------------------------------------------------
// Engine
// ---------------------------------------------------------------------------------------------

/// Runs `aseprite -b`-style arguments (the CLI), for scripts that export.
pub type CliRunner = std::sync::Arc<dyn Fn(&[String]) -> Result<(), String> + Send + Sync>;

/// Open documents of one session.
#[derive(Default)]
pub struct Engine {
    docs: HashMap<String, Doc>,
    next_id: u64,
    /// Used by `run_lua` for exports; set by the CLI.
    pub cli: Option<CliRunner>,
}

struct Doc {
    sprite: Sprite,
    path: Option<String>,
}

/// A rendered image for the client, plus a short description.
pub struct Preview {
    pub png: Vec<u8>,
    pub info: Value,
}

impl Engine {
    pub fn new() -> Self {
        Self::default()
    }

    fn insert(&mut self, sprite: Sprite, path: Option<String>) -> String {
        self.next_id += 1;
        let id = format!("s{}", self.next_id);
        self.docs.insert(id.clone(), Doc { sprite, path });
        id
    }

    fn doc(&self, id: &str) -> EngineResult<&Doc> {
        self.docs.get(id).ok_or_else(|| self.unknown(id))
    }

    fn sprite_mut(&mut self, id: &str) -> EngineResult<&mut Sprite> {
        let known = self.ids();
        self.docs
            .get_mut(id)
            .map(|d| &mut d.sprite)
            .ok_or_else(|| format!("no sprite '{id}' is open (open: {known})"))
    }

    fn ids(&self) -> String {
        let mut ids: Vec<_> = self.docs.keys().cloned().collect();
        ids.sort();
        if ids.is_empty() {
            "none".into()
        } else {
            ids.join(", ")
        }
    }

    fn unknown(&self, id: &str) -> String {
        format!("no sprite '{id}' is open (open: {})", self.ids())
    }

    // --- documents ----------------------------------------------------------------------------

    pub fn sprite_new(&mut self, p: NewParams) -> EngineResult {
        if p.width == 0 || p.height == 0 || p.width > MAX_SIDE || p.height > MAX_SIDE {
            return Err(format!("width and height must be 1..={MAX_SIDE}"));
        }
        let mode = parse_mode(p.color_mode.as_deref().unwrap_or("rgb"))?;
        let mut sprite = Sprite::new(p.width, p.height, mode);
        let duration = p.duration.unwrap_or(100).max(1);
        sprite.frames[0].duration_ms = duration;
        let frames = p.frames.unwrap_or(1).clamp(1, 1000);
        for _ in 1..frames {
            sprite
                .insert_frame(usize::MAX, duration, None)
                .map_err(err)?;
        }
        if let Some(colors) = &p.palette {
            sprite.set_palette(parse_colors(colors)?).map_err(err)?;
        }
        if mode == ColorMode::Indexed && sprite.palette.is_empty() {
            return Err("indexed sprites need a palette".into());
        }
        let layer = sprite
            .add_layer("Layer 1", LayerKind::Image, None)
            .map_err(err)?;
        if let Some(bg) = &p.background {
            let px = encode(&sprite, bg)?;
            for f in 0..sprite.frames.len() {
                let img = sprite.canvas_cel_mut(layer, f).map_err(err)?;
                fill_image(img, &px);
            }
        }
        let id = self.insert(sprite, None);
        self.info(&id)
    }

    pub fn sprite_open(&mut self, p: PathParams) -> EngineResult {
        let sprite = Sprite::open(&p.path).map_err(err)?;
        let id = self.insert(sprite, Some(p.path));
        self.info(&id)
    }

    pub fn sprite_close(&mut self, p: SpriteParams) -> EngineResult {
        self.docs
            .remove(&p.sprite)
            .map(|_| json!({ "closed": p.sprite }))
            .ok_or_else(|| self.unknown(&p.sprite))
    }

    pub fn sprite_list(&self) -> EngineResult {
        let mut ids: Vec<_> = self.docs.iter().collect();
        ids.sort_by(|a, b| a.0.cmp(b.0));
        Ok(Value::Array(
            ids.into_iter()
                .map(|(id, d)| {
                    json!({
                        "sprite": id,
                        "path": d.path,
                        "width": d.sprite.width,
                        "height": d.sprite.height,
                        "frames": d.sprite.frames.len(),
                    })
                })
                .collect(),
        ))
    }

    pub fn sprite_save(&mut self, p: SaveParams) -> EngineResult {
        let ext = extension(&p.path);
        if ext != "aseprite" && ext != "ase" {
            return Err("sprite_save writes .aseprite/.ase files; use export for images".into());
        }
        let doc = self.doc(&p.sprite)?;
        let mut sprite = doc.sprite.clone();
        sprite.trim_cels();
        create_parent(&p.path)?;
        sprite.save(&p.path).map_err(err)?;
        if let Some(d) = self.docs.get_mut(&p.sprite) {
            d.path = Some(p.path.clone());
        }
        Ok(json!({ "saved": p.path }))
    }

    pub fn info(&self, id: &str) -> EngineResult {
        let doc = self.doc(id)?;
        let s = &doc.sprite;
        let layers: Vec<Value> = s
            .layers
            .iter()
            .enumerate()
            .map(|(i, l)| {
                let kind = match l.kind {
                    LayerKind::Image => "image",
                    LayerKind::Group => "group",
                    LayerKind::Tilemap { .. } => "tilemap",
                };
                let cels = (0..s.frames.len())
                    .filter(|&f| s.cel(i, f).is_some())
                    .count();
                json!({
                    "index": i,
                    "path": s.layer_path(i),
                    "kind": kind,
                    "visible": l.visible,
                    "opacity": l.opacity,
                    "blendMode": l.blend_mode.name(),
                    "cels": cels,
                })
            })
            .collect();
        Ok(json!({
            "sprite": id,
            "path": doc.path,
            "width": s.width,
            "height": s.height,
            "colorMode": s.color_mode.name(),
            "frames": s.frames.iter().map(|f| f.duration_ms).collect::<Vec<_>>(),
            "layers": layers,
            "tags": s.tags.iter().map(|t| json!({
                "name": t.name, "from": t.from, "to": t.to, "direction": t.direction.name(),
                "repeat": t.repeat,
            })).collect::<Vec<_>>(),
            "slices": s.slices.iter().map(|sl| sl.name.clone()).collect::<Vec<_>>(),
            "palette": s.palette.iter().map(|c| c.to_hex()).collect::<Vec<_>>(),
            "transparentIndex": (s.color_mode == ColorMode::Indexed).then_some(s.transparent_index),
        }))
    }

    // --- structure ----------------------------------------------------------------------------

    pub fn layer_add(&mut self, p: LayerAddParams) -> EngineResult {
        let s = self.sprite_mut(&p.sprite)?;
        let parent = p.parent.as_deref().map(|r| find_layer(s, r)).transpose()?;
        let kind = if p.group.unwrap_or(false) {
            LayerKind::Group
        } else {
            LayerKind::Image
        };
        let index = s.add_layer(p.name, kind, parent).map_err(err)?;
        Ok(json!({ "index": index, "path": s.layer_path(index) }))
    }

    pub fn layer_set(&mut self, p: LayerSetParams) -> EngineResult {
        let s = self.sprite_mut(&p.sprite)?;
        let i = find_layer(s, &p.layer)?;
        if p.remove.unwrap_or(false) {
            s.remove_layer(i).map_err(err)?;
            return Ok(json!({ "removed": p.layer }));
        }
        let blend = p.blend_mode.as_deref().map(parse_blend).transpose()?;
        let layer = &mut s.layers[i];
        if let Some(n) = p.name {
            layer.name = n;
        }
        if let Some(v) = p.visible {
            layer.visible = v;
        }
        if let Some(o) = p.opacity {
            layer.opacity = o;
        }
        if let Some(b) = blend {
            layer.blend_mode = b;
        }
        let mut index = i;
        if let Some(up) = p.move_up {
            // Mark the layer to find it again after the move.
            let name = std::mem::replace(&mut s.layers[i].name, "\u{0}hs-moving".into());
            let moved = s.move_layer(i, up);
            index = s
                .layers
                .iter()
                .position(|l| l.name == "\u{0}hs-moving")
                .expect("marked layer");
            s.layers[index].name = name;
            moved.map_err(err)?;
        }
        Ok(json!({ "index": index, "path": s.layer_path(index) }))
    }

    pub fn frame_add(&mut self, p: FrameAddParams) -> EngineResult {
        let s = self.sprite_mut(&p.sprite)?;
        let count = p.count.unwrap_or(1).clamp(1, 1000);
        if let Some(c) = p.copy_from
            && c >= s.frames.len()
        {
            return Err(format!("no frame {c} (the sprite has {})", s.frames.len()));
        }
        let mut at = p.at.unwrap_or(s.frames.len()).min(s.frames.len());
        let mut src = p.copy_from;
        let mut added = Vec::new();
        for _ in 0..count {
            let duration = p
                .duration
                .or_else(|| src.map(|f| s.frames[f].duration_ms))
                .unwrap_or(100)
                .max(1);
            let index = s.insert_frame(at, duration, src).map_err(err)?;
            // Later frames shifted by one.
            src = src.map(|f| if f >= index { f + 1 } else { f });
            added.push(index);
            at = index + 1;
        }
        Ok(json!({ "added": added, "frames": s.frames.len() }))
    }

    pub fn frame_set(&mut self, p: FrameSetParams) -> EngineResult {
        let s = self.sprite_mut(&p.sprite)?;
        if let Some(f) = p.frame
            && f >= s.frames.len()
        {
            return Err(format!("no frame {f} (the sprite has {})", s.frames.len()));
        }
        if p.remove.unwrap_or(false) {
            let f = p.frame.ok_or("say which frame to remove")?;
            if s.frames.len() == 1 {
                return Err("a sprite needs at least one frame".into());
            }
            s.remove_frame(f).map_err(err)?;
        } else if let Some(d) = p.duration {
            let d = d.max(1);
            match p.frame {
                Some(f) => s.frames[f].duration_ms = d,
                None => s.frames.iter_mut().for_each(|fr| fr.duration_ms = d),
            }
        }
        Ok(json!({ "frames": s.frames.iter().map(|f| f.duration_ms).collect::<Vec<_>>() }))
    }

    pub fn tag_set(&mut self, p: TagSetParams) -> EngineResult {
        let s = self.sprite_mut(&p.sprite)?;
        let existing = s.tags.iter().position(|t| t.name == p.name);
        if p.remove.unwrap_or(false) {
            let i = existing.ok_or_else(|| format!("no tag '{}'", p.name))?;
            s.tags.remove(i);
            return Ok(json!({ "removed": p.name }));
        }
        let last = s.frames.len() - 1;
        let from = p.from.unwrap_or(0);
        let to = p.to.unwrap_or(last);
        let direction = match p.direction.as_deref().unwrap_or("forward") {
            "forward" => AniDir::Forward,
            "reverse" => AniDir::Reverse,
            "pingpong" => AniDir::PingPong,
            "pingpong_reverse" => AniDir::PingPongReverse,
            other => return Err(format!("unknown direction '{other}'")),
        };
        let old = existing.map(|i| s.tags.remove(i));
        let index = match s.add_tag(p.name, from, to, direction) {
            Ok(i) => i,
            Err(e) => {
                if let (Some(t), Some(i)) = (old, existing) {
                    s.tags.insert(i, t);
                }
                return Err(err(e));
            }
        };
        if let Some(r) = p.repeat {
            s.tags[index].repeat = r;
        }
        if let Some(t) = old {
            s.tags[index].color = t.color;
            s.tags[index].data = t.data;
        }
        Ok(
            json!({ "tags": s.tags.iter().map(|t| json!({"name": t.name, "from": t.from, "to": t.to})).collect::<Vec<_>>() }),
        )
    }

    // --- pixels -------------------------------------------------------------------------------

    pub fn draw_pixel_map(&mut self, p: DrawPixelMapParams) -> EngineResult {
        let s = self.sprite_mut(&p.sprite)?;
        let mut legend: HashMap<char, Vec<u8>> = HashMap::new();
        for (k, v) in &p.legend {
            let mut chars = k.chars();
            let (Some(c), None) = (chars.next(), chars.next()) else {
                return Err(format!("legend keys must be single characters (got '{k}')"));
            };
            legend.insert(c, encode(s, v)?);
        }
        for (row, line) in p.rows.iter().enumerate() {
            for (col, c) in line.chars().enumerate() {
                if c != '.' && c != ' ' && !legend.contains_key(&c) {
                    return Err(format!(
                        "character '{c}' at row {row}, column {col} is not in the legend"
                    ));
                }
            }
        }
        let (ox, oy) = (p.x.unwrap_or(0), p.y.unwrap_or(0));
        let mut changed = 0usize;
        draw(s, p.layer.as_deref(), p.frame.unwrap_or(0), |img| {
            for (row, line) in p.rows.iter().enumerate() {
                for (col, c) in line.chars().enumerate() {
                    if let Some(px) = legend.get(&c) {
                        let (x, y) = (ox + col as i32, oy + row as i32);
                        if hs_draw::get(img, x, y).is_some_and(|old| old != px.as_slice()) {
                            changed += 1;
                        }
                        hs_draw::put(img, x, y, px);
                    }
                }
            }
        })?;
        Ok(json!({ "changedPixels": changed }))
    }

    pub fn get_pixel_map(&self, p: GetPixelMapParams) -> EngineResult {
        let s = &self.doc(&p.sprite)?.sprite;
        let frame = check_frame(s, p.frame)?;
        let x0 = p.x.unwrap_or(0);
        let y0 = p.y.unwrap_or(0);
        let w = p.width.unwrap_or(s.width.saturating_sub(x0.max(0) as u32));
        let h = p
            .height
            .unwrap_or(s.height.saturating_sub(y0.max(0) as u32));
        if u64::from(w) * u64::from(h) > MAX_MAP_AREA {
            return Err(format!(
                "region {w}×{h} is too large; read at most {MAX_MAP_AREA} pixels at a time (use x, y, width, height)"
            ));
        }
        let img = match &p.layer {
            None => render_frame(s, frame, &RenderOptions::default()),
            Some(r) => {
                let i = find_layer(s, r)?;
                render_frame(
                    s,
                    frame,
                    &RenderOptions {
                        include_hidden: true,
                        only_layers: Some(vec![i]),
                        exclude_layers: Vec::new(),
                    },
                )
            }
        };
        let mut chars = MAP_CHARS.chars();
        let mut legend: BTreeMap<String, String> = BTreeMap::new();
        let mut lookup: HashMap<Rgba, char> = HashMap::new();
        let mut rows = Vec::with_capacity(h as usize);
        for y in y0..y0 + h as i32 {
            let mut row = String::with_capacity(w as usize);
            for x in x0..x0 + w as i32 {
                let c = if x < 0 || y < 0 || x as u32 >= img.width || y as u32 >= img.height {
                    Rgba::TRANSPARENT
                } else {
                    img.get(x as u32, y as u32)
                };
                if c.a == 0 {
                    row.push('.');
                    continue;
                }
                let ch = match lookup.get(&c) {
                    Some(&ch) => ch,
                    None => {
                        let ch = chars
                            .next()
                            .ok_or("too many colors for a pixel map; read a smaller region")?;
                        lookup.insert(c, ch);
                        legend.insert(ch.to_string(), c.to_hex());
                        ch
                    }
                };
                row.push(ch);
            }
            rows.push(row);
        }
        Ok(
            json!({ "x": x0, "y": y0, "width": w, "height": h, "rows": rows, "legend": legend,
                   "note": "'.' is transparent" }),
        )
    }

    pub fn draw_shapes(&mut self, p: DrawShapesParams) -> EngineResult {
        let s = self.sprite_mut(&p.sprite)?;
        // Resolve every color first so a bad one changes nothing.
        let mut ops = Vec::with_capacity(p.shapes.len());
        for shape in &p.shapes {
            let colors: Vec<Vec<u8>> = match shape {
                Shape::Pixel { color, .. }
                | Shape::Line { color, .. }
                | Shape::Rect { color, .. }
                | Shape::Ellipse { color, .. }
                | Shape::Fill { color, .. }
                | Shape::Outline { color, .. } => vec![encode(s, color)?],
                Shape::Replace { from, to } => vec![encode(s, from)?, encode(s, to)?],
                Shape::Clear {} => vec![],
            };
            ops.push((shape, colors));
        }
        let transparent = s.transparent_pixel();
        let mut report = Vec::new();
        draw(s, p.layer.as_deref(), p.frame.unwrap_or(0), |img| {
            for (shape, c) in &ops {
                match shape {
                    Shape::Pixel { x, y, .. } => hs_draw::put(img, *x, *y, &c[0]),
                    Shape::Line {
                        x0,
                        y0,
                        x1,
                        y1,
                        size,
                        ..
                    } => hs_draw::line(img, *x0, *y0, *x1, *y1, &c[0], size.unwrap_or(1).max(1)),
                    Shape::Rect {
                        x,
                        y,
                        width,
                        height,
                        filled,
                        ..
                    } => {
                        hs_draw::rect(img, *x, *y, *width, *height, &c[0], filled.unwrap_or(false))
                    }
                    Shape::Ellipse {
                        x,
                        y,
                        width,
                        height,
                        filled,
                        ..
                    } => hs_draw::ellipse(
                        img,
                        *x,
                        *y,
                        *width,
                        *height,
                        &c[0],
                        filled.unwrap_or(false),
                    ),
                    Shape::Fill {
                        x,
                        y,
                        contiguous,
                        tolerance,
                        ..
                    } => {
                        let n = hs_draw::fill(
                            img,
                            *x,
                            *y,
                            &c[0],
                            contiguous.unwrap_or(true),
                            tolerance.unwrap_or(0),
                        );
                        report.push(json!({ "fill": n }));
                    }
                    Shape::Replace { .. } => {
                        let n = hs_draw::replace_color(img, &c[0], &c[1]);
                        report.push(json!({ "replace": n }));
                    }
                    Shape::Outline { diagonal, .. } => {
                        let n =
                            hs_draw::outline(img, &c[0], &transparent, diagonal.unwrap_or(false));
                        report.push(json!({ "outline": n }));
                    }
                    Shape::Clear {} => fill_image(img, &transparent),
                }
            }
        })?;
        Ok(json!({ "applied": ops.len(), "details": report }))
    }

    pub fn palette_set(&mut self, p: PaletteSetParams) -> EngineResult {
        let colors = match (&p.colors, &p.path, p.from_sprite) {
            (Some(c), None, None) => parse_colors(c)?,
            (None, Some(path), None) => load_palette(path)?,
            (None, None, Some(n)) => {
                let s = &self.doc(&p.sprite)?.sprite;
                hs_core::median_cut(&s.used_colors(), n.clamp(1, 256))
            }
            _ => return Err("give exactly one of colors, path or from_sprite".into()),
        };
        let s = self.sprite_mut(&p.sprite)?;
        s.set_palette(colors).map_err(err)?;
        Ok(json!({ "palette": s.palette.iter().map(|c| c.to_hex()).collect::<Vec<_>>() }))
    }

    pub fn color_mode_set(&mut self, p: ColorModeParams) -> EngineResult {
        let mode = parse_mode(&p.mode)?;
        let dither = match p.dithering.as_deref().unwrap_or("none") {
            "none" => Dither::None,
            "ordered" => match p.matrix.unwrap_or(8) {
                n @ (2 | 4 | 8) => Dither::Ordered(n as u8),
                n => return Err(format!("matrix must be 2, 4 or 8 (got {n})")),
            },
            other => return Err(format!("unknown dithering '{other}'")),
        };
        let s = self.sprite_mut(&p.sprite)?;
        s.convert_color_mode(mode, dither).map_err(err)?;
        Ok(json!({ "colorMode": s.color_mode.name(), "paletteSize": s.palette.len() }))
    }

    // --- output -------------------------------------------------------------------------------

    pub fn render_preview(&self, p: PreviewParams) -> EngineResult<Preview> {
        let s = &self.doc(&p.sprite)?.sprite;
        let frame = check_frame(s, p.frame)?;
        let only = match &p.layers {
            None => None,
            Some(names) => Some(
                names
                    .iter()
                    .map(|n| find_layer(s, n))
                    .collect::<EngineResult<Vec<_>>>()?,
            ),
        };
        let img = render_frame(
            s,
            frame,
            &RenderOptions {
                include_hidden: false,
                only_layers: only,
                exclude_layers: Vec::new(),
            },
        );
        let side = s.width.max(s.height).max(1);
        let scale = p.scale.unwrap_or((512 / side).max(1)).clamp(1, 64);
        if u64::from(s.width * scale) * u64::from(s.height * scale) > 4096 * 4096 {
            return Err("preview would be too large; use a smaller scale".into());
        }
        let mut img = img.scale(f64::from(scale));
        if p.checkerboard.unwrap_or(true) {
            checkerboard(&mut img, (scale * 4).max(4));
        }
        let png = encode_png(&img).map_err(err)?;
        Ok(Preview {
            png,
            info: json!({ "frame": frame, "scale": scale, "width": img.width, "height": img.height }),
        })
    }

    pub fn export(&self, p: ExportParams) -> EngineResult {
        let s = &self.doc(&p.sprite)?.sprite;
        let ext = extension(&p.path);
        let scale = p.scale.unwrap_or(1.0);
        if !(scale > 0.0 && scale <= 64.0) {
            return Err("scale must be between 0 and 64".into());
        }
        if ext == "aseprite" || ext == "ase" {
            let mut copy = s.clone();
            copy.scale(scale).map_err(err)?;
            copy.trim_cels();
            create_parent(&p.path)?;
            copy.save(&p.path).map_err(err)?;
            return Ok(json!({ "written": [p.path] }));
        }
        let frames: Vec<usize> = match (&p.tag, p.frame) {
            (Some(_), Some(_)) => return Err("give frame or tag, not both".into()),
            (Some(t), None) => {
                let tag = s.find_tag(t).ok_or_else(|| format!("no tag '{t}'"))?;
                (tag.from..=tag.to).collect()
            }
            (None, Some(f)) => vec![check_frame(s, Some(f))?],
            (None, None) => (0..s.frames.len()).collect(),
        };
        let rendered: Vec<(RgbaImage, u32)> = frames
            .iter()
            .map(|&f| {
                let img = render_frame(s, f, &RenderOptions::default());
                let img = if scale == 1.0 { img } else { img.scale(scale) };
                (img, s.frames[f].duration_ms)
            })
            .collect();
        create_parent(&p.path)?;
        let path = Path::new(&p.path);
        match ext.as_str() {
            "gif" => {
                write_gif(&rendered, path).map_err(err)?;
                Ok(json!({ "written": [p.path], "frames": frames.len() }))
            }
            "apng" => {
                write_apng(&rendered, path).map_err(err)?;
                Ok(json!({ "written": [p.path], "frames": frames.len() }))
            }
            "png" if p.sheet.is_some() => self.export_sheet(s, &p, &frames, rendered),
            "png" if rendered.len() == 1 => {
                write_sprite_png(s, &rendered[0].0, path)?;
                Ok(json!({ "written": [p.path] }))
            }
            "png" => {
                let mut written = Vec::new();
                for (i, (img, _)) in rendered.iter().enumerate() {
                    let out = sequence_path(path, i);
                    write_sprite_png(s, img, &out)?;
                    written.push(out.to_string_lossy().into_owned());
                }
                Ok(json!({ "written": written }))
            }
            _ => Err(format!(
                "cannot export to '.{ext}'; use .png, .gif, .apng or .aseprite"
            )),
        }
    }

    fn export_sheet(
        &self,
        s: &Sprite,
        p: &ExportParams,
        frames: &[usize],
        rendered: Vec<(RgbaImage, u32)>,
    ) -> EngineResult {
        let sp = p.sheet.as_ref().expect("checked");
        let sheet_type = match sp.sheet_type.as_deref() {
            None => SheetType::Horizontal,
            Some(t) => SheetType::parse(t).ok_or_else(|| format!("unknown sheet type '{t}'"))?,
        };
        let opts = SheetOptions {
            sheet_type,
            columns: if sheet_type == SheetType::Rows {
                sp.columns.unwrap_or(0)
            } else {
                0
            },
            rows: if sheet_type == SheetType::Columns {
                sp.columns.unwrap_or(0)
            } else {
                0
            },
            shape_padding: sp.padding.unwrap_or(0),
            trim: sp.trim.unwrap_or(false),
            ..SheetOptions::default()
        };
        let title = Path::new(&p.path)
            .file_stem()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let items: Vec<SheetItem> = rendered
            .into_iter()
            .zip(frames)
            .map(|((img, d), f)| {
                let name = if frames.len() == 1 {
                    format!("{title}.aseprite")
                } else {
                    format!("{title} {f}.aseprite")
                };
                SheetItem::new(img, name, d)
            })
            .collect();
        let sheet = build_sheet(&items, &opts);
        let path = Path::new(&p.path);
        write_sprite_png(s, &sheet.image, path)?;
        let mut written = vec![p.path.clone()];
        if let Some(data) = &p.data {
            let format = match p.data_format.as_deref() {
                None | Some("hash") | Some("json-hash") => DataFormat::JsonHash,
                Some("array") | Some("json-array") => DataFormat::JsonArray,
                Some(f) => return Err(format!("unknown data format '{f}' (hash or array)")),
            };
            let indexed = s.color_mode == ColorMode::Indexed && !s.palette.is_empty();
            let meta = JsonMeta {
                image: path.file_name().map(|n| n.to_string_lossy().into_owned()),
                format: if indexed { "I8" } else { "RGBA8888" }.into(),
                size: (sheet.image.width, sheet.image.height),
                scale: p.scale.unwrap_or(1.0),
                frame_tags: Some(json_tags(s, 0)),
                layers: Some(json_layers(s, |i| s.layers[i].visible)),
                slices: Some(json_slices(s, p.scale.unwrap_or(1.0))),
            };
            let text = write_json(&sheet.frames, &meta, format);
            create_parent(data)?;
            std::fs::write(data, text).map_err(|e| format!("cannot write {data}: {e}"))?;
            written.push(data.clone());
        }
        Ok(json!({ "written": written, "size": [sheet.image.width, sheet.image.height] }))
    }

    // --- checks -------------------------------------------------------------------------------

    /// Common pixel-art problems.
    pub fn lint(&self, p: SpriteParams) -> EngineResult {
        let s = &self.doc(&p.sprite)?.sprite;
        let mut issues: Vec<Value> = Vec::new();
        let mut issue = |kind: &str, message: String| {
            issues.push(json!({ "kind": kind, "message": message }));
        };
        let transparent = s.transparent_pixel();

        // Layers.
        let mut seen: HashMap<String, usize> = HashMap::new();
        for (i, l) in s.layers.iter().enumerate() {
            let path = s.layer_path(i);
            if let Some(prev) = seen.insert(path.clone(), i) {
                issue(
                    "duplicate-layer-name",
                    format!("layers {prev} and {i} are both called '{path}'"),
                );
            }
            if l.kind == LayerKind::Image {
                let has_pixels = (0..s.frames.len()).any(|f| {
                    s.cel(i, f).is_some_and(|c| match &c.content {
                        CelContent::Image(img) => img
                            .data
                            .chunks(img.mode.bytes_per_pixel())
                            .any(|px| !hs_draw::is_empty_px(img, px, &transparent)),
                        CelContent::Tilemap(_) => true,
                    })
                });
                if !has_pixels {
                    issue("empty-layer", format!("layer '{path}' has no pixels"));
                }
            }
            if l.kind == LayerKind::Group && s.children(Some(i)).is_empty() {
                issue("empty-group", format!("group '{path}' has no layers"));
            }
            if l.opacity == 0 && l.visible {
                issue(
                    "invisible-layer",
                    format!("layer '{path}' is visible but has opacity 0"),
                );
            }
        }

        // Cels.
        for (&(l, f), cel) in &s.cels {
            if let CelContent::Image(img) = &cel.content {
                let outside = cel.x < 0
                    || cel.y < 0
                    || cel.x + img.width as i32 > s.width as i32
                    || cel.y + img.height as i32 > s.height as i32;
                if outside && cel.linked_from.is_none() {
                    issue(
                        "cel-outside-canvas",
                        format!(
                            "layer '{}' frame {f}: cel extends beyond the canvas (hidden pixels)",
                            s.layer_path(l)
                        ),
                    );
                }
            }
        }

        // Rendered frames.
        let mut semi = 0usize;
        let mut orphans: Vec<String> = Vec::new();
        let mut off_palette = 0usize;
        let palette: std::collections::HashSet<Rgba> = s.palette.iter().copied().collect();
        let mut empty_frames = Vec::new();
        for f in 0..s.frames.len() {
            let img = render_frame(s, f, &RenderOptions::default());
            if img.is_empty() {
                empty_frames.push(f);
                continue;
            }
            for y in 0..img.height {
                for x in 0..img.width {
                    let c = img.get(x, y);
                    if c.a == 0 {
                        continue;
                    }
                    if c.a < 255 {
                        semi += 1;
                    }
                    if s.color_mode == ColorMode::Rgba
                        && !palette.is_empty()
                        && !palette.contains(&Rgba::new(c.r, c.g, c.b, 255))
                        && !palette.contains(&c)
                    {
                        off_palette += 1;
                    }
                    let lonely = [
                        (-1, 0),
                        (1, 0),
                        (0, -1),
                        (0, 1),
                        (-1, -1),
                        (1, -1),
                        (-1, 1),
                        (1, 1),
                    ]
                    .iter()
                    .all(|(dx, dy)| {
                        let (nx, ny) = (x as i64 + dx, y as i64 + dy);
                        nx < 0
                            || ny < 0
                            || nx >= i64::from(img.width)
                            || ny >= i64::from(img.height)
                            || img.get(nx as u32, ny as u32).a == 0
                    });
                    if lonely && orphans.len() < 20 {
                        orphans.push(format!("frame {f} ({x},{y})"));
                    }
                }
            }
        }
        if !empty_frames.is_empty() {
            issue("empty-frame", format!("frames {empty_frames:?} are empty"));
        }
        if semi > 0 {
            issue(
                "semi-transparent",
                format!("{semi} rendered pixels are partly transparent"),
            );
        }
        if off_palette > 0 {
            issue(
                "off-palette",
                format!("{off_palette} rendered pixels use colors that are not in the palette"),
            );
        }
        if !orphans.is_empty() {
            issue(
                "orphan-pixel",
                format!("isolated single pixels: {}", orphans.join(", ")),
            );
        }

        // Tags.
        for t in &s.tags {
            if t.to >= s.frames.len() || t.from > t.to {
                issue(
                    "bad-tag",
                    format!(
                        "tag '{}' has an invalid range {}..={}",
                        t.name, t.from, t.to
                    ),
                );
            }
        }
        let mut names: Vec<&str> = s.tags.iter().map(|t| t.name.as_str()).collect();
        names.sort_unstable();
        for w in names.windows(2) {
            if w[0] == w[1] {
                issue("duplicate-tag", format!("two tags are called '{}'", w[0]));
            }
        }
        let colors = s.used_colors().len();
        Ok(json!({ "issues": issues, "colorsUsed": colors }))
    }

    /// Runs a Lua script on a sprite and keeps its changes.
    pub fn run_lua(&mut self, p: RunLuaParams) -> EngineResult {
        let sprites = match &p.sprite {
            Some(id) => {
                let d = self.doc(id)?;
                vec![hs_script::OpenSprite {
                    sprite: d.sprite.clone(),
                    filename: d.path.clone().unwrap_or_else(|| format!("{id}.aseprite")),
                }]
            }
            None => Vec::new(),
        };
        let out = std::rc::Rc::new(std::cell::RefCell::new(String::new()));
        let sink = out.clone();
        let cli = self.cli.clone();
        let opts = hs_script::ScriptOptions {
            params: p.params.unwrap_or_default(),
            cli: cli
                .map(|c| std::rc::Rc::new(move |args: &[String]| c(args)) as hs_script::CliHook),
            out: Box::new(move |s| {
                let mut o = sink.borrow_mut();
                if o.len() < 1 << 20 {
                    o.push_str(s);
                }
            }),
        };
        let result = hs_script::run(&p.code, "run_lua", opts, sprites);
        let printed = out.borrow().clone();
        match result {
            Ok(sprites) => {
                if let (Some(id), Some(s)) = (&p.sprite, sprites.into_iter().next())
                    && let Some(d) = self.docs.get_mut(id)
                {
                    d.sprite = s.sprite;
                }
                Ok(json!({ "output": printed }))
            }
            Err(e) => Err(format!("{e}\n--- output ---\n{printed}")),
        }
    }

    /// Pixel differences between two sprites (or a sprite and a PNG).
    pub fn diff(&self, p: DiffParams) -> EngineResult {
        let a = &self.doc(&p.sprite)?.sprite;
        let frames: Vec<usize> = match p.frame {
            Some(f) => vec![check_frame(a, Some(f))?],
            None => (0..a.frames.len()).collect(),
        };
        let other: Vec<RgbaImage> = if let Some(d) = self.docs.get(&p.other) {
            frames
                .iter()
                .map(|&f| {
                    if f < d.sprite.frames.len() {
                        render_frame(&d.sprite, f, &RenderOptions::default())
                    } else {
                        RgbaImage::new(d.sprite.width, d.sprite.height)
                    }
                })
                .collect()
        } else if extension(&p.other) == "png" {
            let bytes =
                std::fs::read(&p.other).map_err(|e| format!("cannot read {}: {e}", p.other))?;
            let img = read_png(&bytes).map_err(err)?;
            frames.iter().map(|_| img.clone()).collect()
        } else if Path::new(&p.other).exists() {
            let b = Sprite::open(&p.other).map_err(err)?;
            frames
                .iter()
                .map(|&f| {
                    if f < b.frames.len() {
                        render_frame(&b, f, &RenderOptions::default())
                    } else {
                        RgbaImage::new(b.width, b.height)
                    }
                })
                .collect()
        } else {
            return Err(format!(
                "'{}' is neither an open sprite nor a file",
                p.other
            ));
        };
        let mut out = Vec::new();
        let mut total = 0u64;
        for (&f, b) in frames.iter().zip(&other) {
            let a_img = render_frame(a, f, &RenderOptions::default());
            if (a_img.width, a_img.height) != (b.width, b.height) {
                out.push(json!({ "frame": f, "sizeDiffers": [[a_img.width, a_img.height], [b.width, b.height]] }));
                total += 1;
                continue;
            }
            let mut n = 0u64;
            let mut bounds: Option<(u32, u32, u32, u32)> = None;
            for y in 0..a_img.height {
                for x in 0..a_img.width {
                    let (ca, cb) = (a_img.get(x, y), b.get(x, y));
                    let same = ca == cb || (ca.a == 0 && cb.a == 0);
                    if !same {
                        n += 1;
                        bounds = Some(match bounds {
                            None => (x, y, x, y),
                            Some((x0, y0, x1, y1)) => (x0.min(x), y0.min(y), x1.max(x), y1.max(y)),
                        });
                    }
                }
            }
            total += n;
            if n > 0 {
                let (x0, y0, x1, y1) = bounds.expect("set when n > 0");
                out.push(json!({ "frame": f, "pixels": n,
                    "bounds": { "x": x0, "y": y0, "w": x1 - x0 + 1, "h": y1 - y0 + 1 } }));
            }
        }
        Ok(json!({ "identical": total == 0, "frames": out }))
    }
}

// ---------------------------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------------------------

fn parse_mode(s: &str) -> EngineResult<ColorMode> {
    match s.to_ascii_lowercase().as_str() {
        "rgb" | "rgba" => Ok(ColorMode::Rgba),
        "grayscale" | "gray" => Ok(ColorMode::Grayscale),
        "indexed" => Ok(ColorMode::Indexed),
        _ => Err(format!(
            "color mode must be rgb, grayscale or indexed (got '{s}')"
        )),
    }
}

fn parse_blend(s: &str) -> EngineResult<BlendMode> {
    let key = s.to_ascii_lowercase().replace(['_', ' '], "-");
    BlendMode::ALL
        .into_iter()
        .find(|m| m.name() == key)
        .ok_or_else(|| format!("unknown blend mode '{s}'"))
}

fn parse_color(s: &str) -> EngineResult<Rgba> {
    if s.eq_ignore_ascii_case("transparent") {
        return Ok(Rgba::TRANSPARENT);
    }
    Rgba::from_hex(s).ok_or_else(|| format!("'{s}' is not a color (use #rrggbb or #rrggbbaa)"))
}

fn parse_colors(colors: &[String]) -> EngineResult<Vec<Rgba>> {
    if colors.len() > 256 {
        return Err("a palette has at most 256 colors".into());
    }
    colors.iter().map(|c| parse_color(c)).collect()
}

/// A color in the sprite's pixel format.
fn encode(s: &Sprite, color: &str) -> EngineResult<Vec<u8>> {
    if let Some(n) = color.strip_prefix('@') {
        let i: usize = n
            .parse()
            .map_err(|_| format!("'{color}' is not a palette index"))?;
        let c = *s
            .palette
            .get(i)
            .ok_or_else(|| format!("palette has no index {i}"))?;
        return Ok(match s.color_mode {
            ColorMode::Indexed => vec![i as u8],
            _ => s.encode_color(c),
        });
    }
    let c = parse_color(color)?;
    if c.a == 0 {
        return Ok(s.transparent_pixel());
    }
    if s.color_mode == ColorMode::Indexed && s.palette.is_empty() {
        return Err("the sprite has no palette".into());
    }
    Ok(s.encode_color(c))
}

fn fill_image(img: &mut Image, px: &[u8]) {
    for chunk in img.data.chunks_mut(px.len()) {
        chunk.copy_from_slice(px);
    }
}

fn check_frame(s: &Sprite, frame: Option<usize>) -> EngineResult<usize> {
    let f = frame.unwrap_or(0);
    if f < s.frames.len() {
        Ok(f)
    } else {
        Err(format!(
            "no frame {f} (the sprite has {} frames, numbered from 0)",
            s.frames.len()
        ))
    }
}

/// Layer by index, name or path.
fn find_layer(s: &Sprite, r: &str) -> EngineResult<usize> {
    if let Ok(i) = r.parse::<usize>()
        && i < s.layers.len()
    {
        return Ok(i);
    }
    match s.find_layers(r).as_slice() {
        [i] => Ok(*i),
        [] => Err(format!(
            "no layer '{r}' (layers: {})",
            (0..s.layers.len())
                .map(|i| s.layer_path(i))
                .collect::<Vec<_>>()
                .join(", ")
        )),
        many => Ok(*many.last().expect("non-empty")),
    }
}

/// The layer drawing goes to: the given one, else the top pixel layer, else a new one.
fn draw_layer(s: &mut Sprite, r: Option<&str>) -> EngineResult<usize> {
    if let Some(r) = r {
        let i = find_layer(s, r)?;
        if s.layers[i].kind != LayerKind::Image {
            return Err(format!("layer '{r}' is not a pixel layer"));
        }
        return Ok(i);
    }
    if let Some(i) = (0..s.layers.len())
        .rev()
        .find(|&i| s.layers[i].kind == LayerKind::Image)
    {
        return Ok(i);
    }
    s.add_layer("Layer 1", LayerKind::Image, None).map_err(err)
}

/// Runs `f` on a canvas-sized image of the cel. Linked cels stay linked: every cel sharing the
/// content gets the result.
fn draw(
    s: &mut Sprite,
    layer: Option<&str>,
    frame: usize,
    f: impl FnOnce(&mut Image),
) -> EngineResult<()> {
    let frame = check_frame(s, Some(frame))?;
    let layer = draw_layer(s, layer)?;
    s.edit_canvas(layer, frame, f).map_err(err)
}

fn extension(path: &str) -> String {
    Path::new(path)
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
}

fn create_parent(path: &str) -> EngineResult<()> {
    if let Some(dir) = Path::new(path)
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
    {
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    }
    Ok(())
}

fn write_sprite_png(s: &Sprite, img: &RgbaImage, path: &Path) -> EngineResult<()> {
    let bytes = if s.color_mode == ColorMode::Indexed && !s.palette.is_empty() {
        encode_png_indexed(img, &s.palette, s.transparent_index).map_err(err)?
    } else {
        encode_png(img).map_err(err)?
    };
    write_bytes(&bytes, path).map_err(err)
}

fn load_palette(path: &str) -> EngineResult<Vec<Rgba>> {
    let bytes = std::fs::read(path).map_err(|e| format!("cannot read {path}: {e}"))?;
    match extension(path).as_str() {
        "png" => palette_from_png(&bytes).map_err(err),
        "aseprite" | "ase" => Ok(Sprite::from_bytes(&bytes).map_err(err)?.palette),
        _ => hs_core::parse_palette(&String::from_utf8_lossy(&bytes)).map_err(err),
    }
}

/// Puts a light/dark checkerboard behind the image (for previews).
fn checkerboard(img: &mut RgbaImage, cell: u32) {
    for y in 0..img.height {
        for x in 0..img.width {
            let c = img.get(x, y);
            if c.a == 255 {
                continue;
            }
            let bg: u32 = if ((x / cell) + (y / cell)).is_multiple_of(2) {
                204
            } else {
                153
            };
            let a = u32::from(c.a);
            let mix = |v: u8| ((u32::from(v) * a + bg * (255 - a) + 127) / 255) as u8;
            img.put(x, y, Rgba::new(mix(c.r), mix(c.g), mix(c.b), 255));
        }
    }
}
