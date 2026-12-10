//! WebAssembly bindings: read, render and export `.aseprite` files without a file system.
//!
//! ```js
//! import init, { Sprite } from "headless-sprite";
//! await init();
//! const sprite = new Sprite(new Uint8Array(await file.arrayBuffer()));
//! const rgba = sprite.renderRgba(0);            // Uint8Array for ImageData
//! const png = sprite.renderPng(0, 4);           // 4× zoom
//! const sheet = sprite.sheet("rows", 4, true);  // { png, json }
//! ```

use hs_core::{ColorMode, LayerKind};
use hs_export::{
    DataFormat, JsonMeta, SheetItem, SheetOptions, SheetType, build_sheet, encode_png,
    encode_png_indexed, json_layers, json_slices, json_tags, write_json,
};
use hs_render::{RenderOptions, RgbaImage, render_frame};
use serde_json::json;
use wasm_bindgen::prelude::*;

/// A sprite loaded from `.aseprite` bytes.
#[wasm_bindgen]
pub struct Sprite {
    inner: hs_core::Sprite,
}

/// A sprite sheet: PNG bytes and Aseprite-compatible JSON.
#[wasm_bindgen]
pub struct SpriteSheet {
    png: Vec<u8>,
    json: String,
}

#[wasm_bindgen]
impl SpriteSheet {
    #[wasm_bindgen(getter)]
    pub fn png(&self) -> Vec<u8> {
        self.png.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn json(&self) -> String {
        self.json.clone()
    }
}

fn err(e: impl std::fmt::Display) -> JsError {
    JsError::new(&e.to_string())
}

impl Sprite {
    fn frame(&self, frame: usize) -> Result<usize, JsError> {
        if frame < self.inner.frames.len() {
            Ok(frame)
        } else {
            Err(JsError::new(&format!(
                "no frame {frame} (the sprite has {})",
                self.inner.frames.len()
            )))
        }
    }

    fn render(&self, frame: usize, scale: f64) -> Result<RgbaImage, JsError> {
        let img = render_frame(&self.inner, self.frame(frame)?, &RenderOptions::default());
        if !(scale > 0.0 && scale <= 64.0) {
            return Err(JsError::new("scale must be between 0 and 64"));
        }
        Ok(if scale == 1.0 { img } else { img.scale(scale) })
    }

    fn png_bytes(&self, img: &RgbaImage) -> Result<Vec<u8>, JsError> {
        let s = &self.inner;
        if s.color_mode == ColorMode::Indexed && !s.palette.is_empty() {
            encode_png_indexed(img, &s.palette, s.transparent_index).map_err(err)
        } else {
            encode_png(img).map_err(err)
        }
    }
}

#[wasm_bindgen]
impl Sprite {
    /// Parses `.aseprite` / `.ase` bytes.
    #[wasm_bindgen(constructor)]
    pub fn new(bytes: &[u8]) -> Result<Sprite, JsError> {
        Ok(Sprite {
            inner: hs_core::Sprite::from_bytes(bytes).map_err(err)?,
        })
    }

    #[wasm_bindgen(getter)]
    pub fn width(&self) -> u32 {
        self.inner.width
    }

    #[wasm_bindgen(getter)]
    pub fn height(&self) -> u32 {
        self.inner.height
    }

    #[wasm_bindgen(getter, js_name = frameCount)]
    pub fn frame_count(&self) -> usize {
        self.inner.frames.len()
    }

    /// Duration of a frame in milliseconds.
    #[wasm_bindgen(js_name = frameDuration)]
    pub fn frame_duration(&self, frame: usize) -> Result<u32, JsError> {
        Ok(self.inner.frames[self.frame(frame)?].duration_ms)
    }

    /// Size, color mode, frames, layers, tags and slices as JSON.
    pub fn info(&self) -> String {
        let s = &self.inner;
        let layers: Vec<_> = (0..s.layers.len())
            .rev()
            .map(|i| {
                let l = &s.layers[i];
                json!({
                    "index": i,
                    "name": s.layer_path(i),
                    "kind": match l.kind {
                        LayerKind::Image => "image",
                        LayerKind::Group => "group",
                        LayerKind::Tilemap { .. } => "tilemap",
                    },
                    "visible": l.visible,
                    "opacity": l.opacity,
                    "blendMode": l.blend_mode.name(),
                })
            })
            .collect();
        json!({
            "width": s.width,
            "height": s.height,
            "colorMode": s.color_mode.name(),
            "frames": s.frames.iter().map(|f| f.duration_ms).collect::<Vec<_>>(),
            "layers": layers,
            "tags": s.tags.iter().map(|t| json!({
                "name": t.name, "from": t.from, "to": t.to, "direction": t.direction.name()
            })).collect::<Vec<_>>(),
            "slices": s.slices.iter().map(|x| x.name.clone()).collect::<Vec<_>>(),
            "paletteSize": s.palette.len(),
        })
        .to_string()
    }

    /// RGBA pixels of a rendered frame (`width * height * 4` bytes), for `ImageData`.
    #[wasm_bindgen(js_name = renderRgba)]
    pub fn render_rgba(&self, frame: usize) -> Result<Vec<u8>, JsError> {
        Ok(self.render(frame, 1.0)?.data)
    }

    /// RGBA pixels of one layer (by its `index` in `info()`) alone, as if it were the only
    /// visible layer. Groups render with their children.
    #[wasm_bindgen(js_name = renderLayerRgba)]
    pub fn render_layer_rgba(&self, frame: usize, layer: usize) -> Result<Vec<u8>, JsError> {
        let frame = self.frame(frame)?;
        if layer >= self.inner.layers.len() {
            return Err(JsError::new("no such layer"));
        }
        let opts = RenderOptions {
            include_hidden: true,
            only_layers: Some(vec![layer]),
            exclude_layers: Vec::new(),
        };
        Ok(render_frame(&self.inner, frame, &opts).data)
    }

    /// A rendered frame as PNG, optionally zoomed (nearest neighbour).
    #[wasm_bindgen(js_name = renderPng)]
    pub fn render_png(&self, frame: usize, scale: Option<f64>) -> Result<Vec<u8>, JsError> {
        let img = self.render(frame, scale.unwrap_or(1.0))?;
        self.png_bytes(&img)
    }

    /// A sprite sheet of all frames. `sheetType`: horizontal, vertical, rows, columns or
    /// packed; `columns` applies to rows/columns sheets; `array` picks the JSON-array layout.
    /// `title` names the frames in the JSON like the CLI does (`{title} {frame}.aseprite`).
    pub fn sheet(
        &self,
        sheet_type: Option<String>,
        columns: Option<u32>,
        array: Option<bool>,
        title: Option<String>,
    ) -> Result<SpriteSheet, JsError> {
        let title = title.unwrap_or_else(|| "Sprite".into());
        let s = &self.inner;
        let sheet_type = match sheet_type.as_deref() {
            None => SheetType::Horizontal,
            Some(t) => SheetType::parse(t).ok_or_else(|| JsError::new("unknown sheet type"))?,
        };
        let opts = SheetOptions {
            sheet_type,
            columns: if sheet_type == SheetType::Rows {
                columns.unwrap_or(0)
            } else {
                0
            },
            rows: if sheet_type == SheetType::Columns {
                columns.unwrap_or(0)
            } else {
                0
            },
            ..SheetOptions::default()
        };
        let many = s.frames.len() > 1;
        let items: Vec<SheetItem> = (0..s.frames.len())
            .map(|f| {
                let name = if many {
                    format!("{title} {f}.aseprite")
                } else {
                    format!("{title}.aseprite")
                };
                SheetItem::new(
                    render_frame(s, f, &RenderOptions::default()),
                    name,
                    s.frames[f].duration_ms,
                )
            })
            .collect();
        let sheet = build_sheet(&items, &opts);
        let indexed = s.color_mode == ColorMode::Indexed && !s.palette.is_empty();
        let meta = JsonMeta {
            image: Some(format!("{title}.png")),
            format: if indexed { "I8" } else { "RGBA8888" }.into(),
            size: (sheet.image.width, sheet.image.height),
            scale: 1.0,
            frame_tags: Some(json_tags(s, 0)),
            layers: Some(json_layers(s, |i| s.layers[i].visible)),
            slices: Some(json_slices(s, 1.0)),
        };
        let format = if array.unwrap_or(false) {
            DataFormat::JsonArray
        } else {
            DataFormat::JsonHash
        };
        Ok(SpriteSheet {
            png: self.png_bytes(&sheet.image)?,
            json: write_json(&sheet.frames, &meta, format),
        })
    }

    /// Writes the sprite back as `.aseprite` bytes.
    #[wasm_bindgen(js_name = toAseprite)]
    pub fn to_aseprite(&self) -> Result<Vec<u8>, JsError> {
        self.inner.to_bytes().map_err(err)
    }
}
