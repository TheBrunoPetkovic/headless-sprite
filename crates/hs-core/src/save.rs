//! Conversion from [`Sprite`] back to the `.aseprite` file format (via `aseprite-io`).

use std::path::Path;

use aseprite as ase;

use crate::{
    AniDir, BlendMode, CelContent, ColorMode, CoreError, Image, LayerKind, Result, Rgba, Sprite,
};

const FLAG_LAYER_OPACITY_VALID: u32 = 1;
const FLAG_GROUP_BLEND_VALID: u32 = 2;

impl Sprite {
    /// Encodes the sprite as `.aseprite` bytes.
    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        let file = self.to_aseprite()?;
        let mut out = Vec::new();
        file.write_to(&mut out)
            .map_err(|e| CoreError::Parse(e.to_string()))?;
        self.patch_header(&mut out);
        Ok(out)
    }

    /// Writes the sprite to an `.aseprite` / `.ase` file, creating parent directories.
    pub fn save(&self, path: impl AsRef<Path>) -> Result<()> {
        let path = path.as_ref();
        let bytes = self.to_bytes()?;
        let io = |source| CoreError::Io {
            path: path.to_path_buf(),
            source,
        };
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir).map_err(io)?;
        }
        std::fs::write(path, bytes).map_err(io)
    }

    /// Header fields that `aseprite-io` does not let us set: flags, pixel ratio and grid.
    /// Offsets come from the public file-format specification (128-byte header).
    fn patch_header(&self, out: &mut [u8]) {
        if out.len() < 128 {
            return;
        }
        let mut flags = u32::from_le_bytes([out[14], out[15], out[16], out[17]]);
        flags &= !(FLAG_LAYER_OPACITY_VALID | FLAG_GROUP_BLEND_VALID);
        if self.layer_opacity_valid {
            flags |= FLAG_LAYER_OPACITY_VALID;
        }
        if self.group_blend_valid {
            flags |= FLAG_GROUP_BLEND_VALID;
        }
        out[14..18].copy_from_slice(&flags.to_le_bytes());
        out[34] = self.pixel_ratio.0;
        out[35] = self.pixel_ratio.1;
        let (gx, gy, gw, gh) = self.grid;
        out[36..38].copy_from_slice(&(gx as i16).to_le_bytes());
        out[38..40].copy_from_slice(&(gy as i16).to_le_bytes());
        out[40..42].copy_from_slice(&(gw as u16).to_le_bytes());
        out[42..44].copy_from_slice(&(gh as u16).to_le_bytes());
    }

    /// Builds the `aseprite-io` representation.
    pub fn to_aseprite(&self) -> Result<ase::AsepriteFile> {
        let too_big = |what: &str| CoreError::Unsupported(format!("{what} larger than 65535"));
        let w = u16::try_from(self.width).map_err(|_| too_big("width"))?;
        let h = u16::try_from(self.height).map_err(|_| too_big("height"))?;
        let mode = match self.color_mode {
            ColorMode::Rgba => ase::ColorMode::Rgba,
            ColorMode::Grayscale => ase::ColorMode::Grayscale,
            ColorMode::Indexed => ase::ColorMode::Indexed,
        };
        let mut f = ase::AsepriteFile::new(w, h, mode);
        let err = |e: ase::AsepriteError| CoreError::Parse(e.to_string());

        if !self.palette.is_empty() {
            let colors: Vec<ase::Color> = self
                .palette
                .iter()
                .map(|c| ase::Color {
                    r: c.r,
                    g: c.g,
                    b: c.b,
                    a: c.a,
                    name: None,
                })
                .collect();
            f.set_palette(&colors).map_err(err)?;
        }
        f.set_transparent_index(self.transparent_index);

        for (id, ts) in self.tilesets.iter().enumerate() {
            let mut pixels = Vec::new();
            for t in &ts.tiles {
                pixels.extend_from_slice(&t.data);
            }
            f.add_tileset(ase::Tileset {
                id: id as u32,
                // 2 = tiles embedded in this file, 4 = tile 0 is the empty tile.
                flags: ase::TilesetFlags(2 | 4),
                name: ts.name.clone(),
                tile_count: ts.tiles.len() as u32,
                tile_width: ts.tile_width as u16,
                tile_height: ts.tile_height as u16,
                base_index: 1,
                data: ase::TilesetData::Embedded {
                    pixels,
                    original_compressed: None,
                },
                user_data: None,
                tile_user_data: Vec::new(),
            });
        }
        for fr in &self.frames {
            f.add_frame(u16::try_from(fr.duration_ms).unwrap_or(u16::MAX));
        }

        // Layers in file order; parents always come before their children.
        let mut layer_refs: Vec<Option<ase::LayerRef>> = Vec::with_capacity(self.layers.len());
        let mut group_refs: Vec<Option<ase::GroupRef>> = Vec::with_capacity(self.layers.len());
        for (i, l) in self.layers.iter().enumerate() {
            let opts = ase::LayerOptions {
                opacity: l.opacity,
                blend_mode: blend(l.blend_mode),
                visible: l.visible,
                editable: l.editable,
                lock_movement: false,
                background: l.background,
                collapsed: l.collapsed,
                prefer_linked_cels: false,
                reference_layer: l.reference,
            };
            let parent = match l.parent {
                Some(p) => Some(group_refs[p].ok_or_else(|| {
                    CoreError::Unsupported(format!("layer {i}: parent {p} is not a group"))
                })?),
                None => None,
            };
            let ud = user_data(l.color, l.data.as_deref());
            match l.kind {
                LayerKind::Group => {
                    let g = match parent {
                        Some(p) => f.add_group_in_with(&l.name, p, opts),
                        None => f.add_group_with(&l.name, opts),
                    };
                    if let Some(ud) = ud {
                        f.set_group_user_data(g, ud);
                    }
                    layer_refs.push(None);
                    group_refs.push(Some(g));
                }
                LayerKind::Image => {
                    let r = match parent {
                        Some(p) => f.add_layer_in_with(&l.name, p, opts),
                        None => f.add_layer_with(&l.name, opts),
                    };
                    if let Some(ud) = ud {
                        f.set_layer_user_data(r, ud);
                    }
                    layer_refs.push(Some(r));
                    group_refs.push(None);
                }
                LayerKind::Tilemap { tileset } => {
                    if parent.is_some() {
                        return Err(CoreError::Unsupported(
                            "saving tilemap layers inside groups".into(),
                        ));
                    }
                    let r = f.add_tilemap_layer(&l.name, tileset as u32);
                    if let Some(ud) = ud {
                        f.set_layer_user_data(r, ud);
                    }
                    layer_refs.push(Some(r));
                    group_refs.push(None);
                }
            }
        }

        for (&(li, fi), cel) in &self.cels {
            let Some(Some(layer)) = layer_refs.get(li).copied() else {
                continue;
            };
            if fi >= self.frames.len() {
                continue;
            }
            let x = clamp16(cel.x);
            let y = clamp16(cel.y);
            if let Some(src) = cel.linked_from
                && src != fi
                && self.cels.contains_key(&(li, src))
            {
                f.set_linked_cel_with(
                    layer,
                    fi,
                    src,
                    ase::LinkedCelOptions {
                        x,
                        y,
                        opacity: cel.opacity,
                        z_index: cel.z_index,
                        user_data: None,
                        extra: None,
                    },
                )
                .map_err(err)?;
                continue;
            }
            match &cel.content {
                CelContent::Image(img) => {
                    f.set_cel_with(
                        layer,
                        fi,
                        ase::CelOptions {
                            pixels: pixels(img, mode)?,
                            x,
                            y,
                            opacity: cel.opacity,
                            z_index: cel.z_index,
                        },
                    )
                    .map_err(err)?;
                }
                CelContent::Tilemap(map) => {
                    // Re-encode to aseprite-io's standard bit masks.
                    let tiles = map
                        .tiles
                        .iter()
                        .map(|&v| {
                            let mut out = v & map.tile_id_mask & 0x1fff_ffff;
                            if v & map.x_flip_mask != 0 {
                                out |= 0x2000_0000;
                            }
                            if v & map.y_flip_mask != 0 {
                                out |= 0x4000_0000;
                            }
                            if v & map.d_flip_mask != 0 {
                                out |= 0x8000_0000;
                            }
                            out
                        })
                        .collect();
                    f.set_tilemap_cel(layer, fi, tiles, map.width as u16, map.height as u16, x, y)
                        .map_err(err)?;
                }
            }
        }

        for t in &self.tags {
            if t.from >= self.frames.len() || t.to >= self.frames.len() || t.from > t.to {
                continue;
            }
            let dir = match t.direction {
                AniDir::Forward => ase::LoopDirection::Forward,
                AniDir::Reverse => ase::LoopDirection::Reverse,
                AniDir::PingPong => ase::LoopDirection::PingPong,
                AniDir::PingPongReverse => ase::LoopDirection::PingPongReverse,
            };
            let idx = f
                .add_tag_with(&t.name, t.from..=t.to, dir, t.repeat)
                .map_err(err)?;
            if let Some(ud) = user_data(t.color, t.data.as_deref()) {
                f.set_tag_user_data(idx, ud);
            }
        }

        for s in &self.slices {
            let has_nine_patch = s.keys.iter().any(|k| k.center.is_some());
            let has_pivot = s.keys.iter().any(|k| k.pivot.is_some());
            f.add_slice(ase::Slice {
                name: s.name.clone(),
                keys: s
                    .keys
                    .iter()
                    .map(|k| ase::SliceKey {
                        frame: k.frame as u32,
                        x: k.x,
                        y: k.y,
                        width: k.width,
                        height: k.height,
                        nine_patch: if has_nine_patch {
                            let (x, y, w, h) = k.center.unwrap_or((0, 0, k.width, k.height));
                            Some(ase::NinePatch {
                                center_x: x,
                                center_y: y,
                                center_width: w,
                                center_height: h,
                            })
                        } else {
                            None
                        },
                        pivot: if has_pivot {
                            Some(k.pivot.unwrap_or((0, 0)))
                        } else {
                            None
                        },
                    })
                    .collect(),
                has_nine_patch,
                has_pivot,
                user_data: user_data(s.color, s.data.as_deref()),
            });
        }
        Ok(f)
    }
}

fn clamp16(v: i32) -> i16 {
    v.clamp(i16::MIN as i32, i16::MAX as i32) as i16
}

fn pixels(img: &Image, mode: ase::ColorMode) -> Result<ase::Pixels> {
    let (w, h) = (
        u16::try_from(img.width).map_err(|_| CoreError::Unsupported("cel too wide".into()))?,
        u16::try_from(img.height).map_err(|_| CoreError::Unsupported("cel too tall".into()))?,
    );
    ase::Pixels::new(img.data.clone(), w, h, mode).map_err(|e| CoreError::Parse(e.to_string()))
}

fn user_data(color: Option<Rgba>, text: Option<&str>) -> Option<ase::UserData> {
    if color.is_none() && text.is_none() {
        return None;
    }
    Some(ase::UserData {
        text: text.map(str::to_string),
        color: color.map(|c| ase::Color {
            r: c.r,
            g: c.g,
            b: c.b,
            a: c.a,
            name: None,
        }),
        properties: Vec::new(),
    })
}

fn blend(m: BlendMode) -> ase::BlendMode {
    use ase::BlendMode as B;
    match m {
        BlendMode::Normal => B::Normal,
        BlendMode::Multiply => B::Multiply,
        BlendMode::Screen => B::Screen,
        BlendMode::Overlay => B::Overlay,
        BlendMode::Darken => B::Darken,
        BlendMode::Lighten => B::Lighten,
        BlendMode::ColorDodge => B::ColorDodge,
        BlendMode::ColorBurn => B::ColorBurn,
        BlendMode::HardLight => B::HardLight,
        BlendMode::SoftLight => B::SoftLight,
        BlendMode::Difference => B::Difference,
        BlendMode::Exclusion => B::Exclusion,
        BlendMode::Hue => B::Hue,
        BlendMode::Saturation => B::Saturation,
        BlendMode::Color => B::Color,
        BlendMode::Luminosity => B::Luminosity,
        BlendMode::Addition => B::Addition,
        BlendMode::Subtract => B::Subtract,
        BlendMode::Divide => B::Divide,
    }
}
