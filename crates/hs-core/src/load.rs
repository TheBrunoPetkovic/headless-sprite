//! Conversion from `aseprite-io` (the file-format layer) into the [`Sprite`] model.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use aseprite as ase;

use crate::{
    AniDir, BlendMode, Cel, CelContent, ColorMode, CoreError, Frame, Image, Layer, LayerKind,
    Result, Rgba, Slice, SliceKey, Sprite, Tag, Tilemap, Tileset,
};

const FLAG_LAYER_OPACITY_VALID: u32 = 1;
const FLAG_GROUP_BLEND_VALID: u32 = 2;

impl Sprite {
    /// Reads an `.aseprite` / `.ase` file from disk.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        let bytes = std::fs::read(path).map_err(|source| CoreError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        Self::from_bytes(&bytes)
    }

    /// Parses `.aseprite` / `.ase` bytes.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        crate::precheck::precheck(bytes)?;
        // The file-format layer can panic on some damaged inputs; never let that escape.
        std::panic::catch_unwind(|| {
            let file = ase::AsepriteFile::from_reader(bytes)
                .map_err(|e| CoreError::Parse(e.to_string()))?;
            Self::from_aseprite(&file)
        })
        .unwrap_or_else(|_| Err(CoreError::Parse("the file is damaged".into())))
    }

    /// Converts an already parsed `aseprite-io` file.
    pub fn from_aseprite(file: &ase::AsepriteFile) -> Result<Self> {
        let color_mode = match file.color_mode() {
            ase::ColorMode::Rgba => ColorMode::Rgba,
            ase::ColorMode::Grayscale => ColorMode::Grayscale,
            ase::ColorMode::Indexed => ColorMode::Indexed,
            other => {
                return Err(CoreError::Unsupported(format!("color mode {other:?}")));
            }
        };
        let width = file.width() as u32;
        let height = file.height() as u32;

        let palette = file
            .palette()
            .iter()
            .map(|c| Rgba::new(c.r, c.g, c.b, c.a))
            .collect();

        let layers = file
            .layers()
            .iter()
            .enumerate()
            .map(|(i, l)| Layer {
                id: i as u32 + 1,
                name: l.name.clone(),
                kind: match l.kind {
                    ase::LayerKind::Group => LayerKind::Group,
                    ase::LayerKind::Tilemap { tileset_index } => LayerKind::Tilemap {
                        tileset: tileset_index as usize,
                    },
                    _ => LayerKind::Image,
                },
                parent: l.parent,
                opacity: l.opacity,
                blend_mode: blend_mode(l.blend_mode),
                visible: l.visible,
                editable: l.editable,
                background: l.background,
                reference: l.reference_layer,
                collapsed: l.collapsed,
                color: user_color(&l.user_data),
                data: user_text(&l.user_data),
            })
            .collect::<Vec<_>>();

        let frames = file
            .frames()
            .iter()
            .map(|f| Frame {
                duration_ms: f.duration_ms as u32,
            })
            .collect::<Vec<_>>();

        let tags = file
            .tags()
            .iter()
            .map(|t| Tag {
                name: t.name.clone(),
                from: t.from_frame,
                to: t.to_frame,
                direction: match t.direction {
                    ase::LoopDirection::Reverse => AniDir::Reverse,
                    ase::LoopDirection::PingPong => AniDir::PingPong,
                    ase::LoopDirection::PingPongReverse => AniDir::PingPongReverse,
                    _ => AniDir::Forward,
                },
                repeat: t.repeat,
                color: user_color(&t.user_data),
                data: user_text(&t.user_data),
            })
            .collect();

        let slices = file
            .slices()
            .iter()
            .map(|s| Slice {
                name: s.name.clone(),
                keys: s
                    .keys
                    .iter()
                    .map(|k| SliceKey {
                        frame: k.frame as usize,
                        x: k.x,
                        y: k.y,
                        width: k.width,
                        height: k.height,
                        center: k
                            .nine_patch
                            .as_ref()
                            .map(|n| (n.center_x, n.center_y, n.center_width, n.center_height)),
                        pivot: k.pivot,
                    })
                    .collect(),
                color: user_color(&s.user_data),
                data: user_text(&s.user_data),
            })
            .collect();

        let tilesets = file
            .tilesets()
            .iter()
            .map(|t| tileset(t, color_mode))
            .collect();

        // Cels: shared images for linked cels.
        let mut cels = BTreeMap::new();
        let mut shared: BTreeMap<(usize, usize), CelContent> = BTreeMap::new();
        for (li, layer) in layers.iter().enumerate() {
            if layer.is_group() {
                continue;
            }
            let Some(lref) = file.layer_ref(li) else {
                continue;
            };
            for fi in 0..frames.len() {
                let Some(raw) = file.cel(lref, fi) else {
                    continue;
                };
                let (x, y, linked_from) = match &raw.kind {
                    ase::CelKind::Raw { x, y, .. }
                    | ase::CelKind::Compressed { x, y, .. }
                    | ase::CelKind::Tilemap { x, y, .. } => (*x as i32, *y as i32, None),
                    ase::CelKind::Linked { source_frame, x, y } => {
                        (*x as i32, *y as i32, Some(*source_frame))
                    }
                    _ => continue,
                };
                let source_frame = linked_from.unwrap_or(fi);
                let content = if let Some(c) = shared.get(&(li, source_frame)) {
                    c.clone()
                } else {
                    let Some(resolved) = file.resolve_cel(lref, fi) else {
                        continue;
                    };
                    let Some(c) = content(&resolved.kind, color_mode) else {
                        continue;
                    };
                    shared.insert((li, source_frame), c.clone());
                    c
                };
                cels.insert(
                    (li, fi),
                    Cel {
                        content,
                        x,
                        y,
                        opacity: raw.opacity,
                        z_index: raw.z_index,
                        linked_from,
                    },
                );
            }
        }

        let sprite = Sprite {
            width,
            height,
            color_mode,
            palette,
            transparent_index: file.transparent_index(),
            pixel_ratio: file.pixel_ratio(),
            grid: {
                let g = file.grid();
                let (w, h) = if g.width == 0 || g.height == 0 {
                    (16, 16)
                } else {
                    (g.width as u32, g.height as u32)
                };
                (g.x as i32, g.y as i32, w, h)
            },
            layers,
            frames,
            tags,
            slices,
            tilesets,
            cels,
            layer_opacity_valid: file.flags() & FLAG_LAYER_OPACITY_VALID != 0,
            group_blend_valid: file.flags() & FLAG_GROUP_BLEND_VALID != 0,
        };
        sprite.validate()?;
        Ok(sprite)
    }

    /// Checks the invariants the renderer and editors rely on.
    fn validate(&self) -> Result<()> {
        let bad = |m: String| Err(CoreError::Parse(m));
        if self.width == 0 || self.height == 0 || self.frames.is_empty() {
            return bad("empty canvas or no frames".into());
        }
        for (i, l) in self.layers.iter().enumerate() {
            if let Some(p) = l.parent
                && (p >= i || !self.layers[p].is_group())
            {
                return bad(format!("layer {i} has an invalid parent"));
            }
            if let LayerKind::Tilemap { tileset } = l.kind
                && tileset >= self.tilesets.len()
            {
                return bad(format!("layer {i} uses a missing tileset"));
            }
        }
        for (&(l, f), cel) in &self.cels {
            if l >= self.layers.len() || f >= self.frames.len() {
                return bad(format!("cel ({l}, {f}) is outside the sprite"));
            }
            if cel.linked_from.is_some_and(|src| src >= self.frames.len()) {
                return bad(format!("cel ({l}, {f}) links to a missing frame"));
            }
            match &cel.content {
                CelContent::Image(img) => {
                    let expected =
                        img.width as usize * img.height as usize * img.mode.bytes_per_pixel();
                    if img.data.len() != expected || img.mode != self.color_mode {
                        return bad(format!("cel ({l}, {f}) has inconsistent pixel data"));
                    }
                }
                CelContent::Tilemap(map) => {
                    if map.tiles.len() != map.width as usize * map.height as usize
                        || !matches!(self.layers[l].kind, LayerKind::Tilemap { .. })
                    {
                        return bad(format!("cel ({l}, {f}) has an inconsistent tilemap"));
                    }
                }
            }
        }
        for t in &self.tilesets {
            for tile in &t.tiles {
                let expected =
                    tile.width as usize * tile.height as usize * tile.mode.bytes_per_pixel();
                if tile.data.len() != expected {
                    return bad(format!("tileset '{}' has inconsistent tiles", t.name));
                }
            }
        }
        for t in &self.tags {
            if t.from > t.to || t.to >= self.frames.len() {
                return bad(format!("tag '{}' has an invalid frame range", t.name));
            }
        }
        Ok(())
    }
}

fn content(kind: &ase::CelKind, mode: ColorMode) -> Option<CelContent> {
    match kind {
        ase::CelKind::Raw { pixels, .. } | ase::CelKind::Compressed { pixels, .. } => {
            Image::from_raw(
                pixels.width as u32,
                pixels.height as u32,
                mode,
                pixels.data.clone(),
            )
            .map(|img| CelContent::Image(Arc::new(img)))
        }
        ase::CelKind::Tilemap {
            width,
            height,
            tile_id_bitmask,
            x_flip_bitmask,
            y_flip_bitmask,
            d_flip_bitmask,
            tiles,
            ..
        } => {
            // Normalise to one bit layout so equal tilemaps compare equal.
            let canon = Tilemap::canonical_masks();
            let tiles = tiles
                .iter()
                .map(|&v| {
                    let mut out = v & *tile_id_bitmask & canon.0;
                    if v & *x_flip_bitmask != 0 {
                        out |= canon.1;
                    }
                    if v & *y_flip_bitmask != 0 {
                        out |= canon.2;
                    }
                    if v & *d_flip_bitmask != 0 {
                        out |= canon.3;
                    }
                    out
                })
                .collect();
            Some(CelContent::Tilemap(Arc::new(Tilemap {
                width: *width as u32,
                height: *height as u32,
                tiles,
                tile_id_mask: canon.0,
                x_flip_mask: canon.1,
                y_flip_mask: canon.2,
                d_flip_mask: canon.3,
            })))
        }
        _ => None,
    }
}

fn tileset(t: &ase::Tileset, mode: ColorMode) -> Tileset {
    let (tw, th) = (t.tile_width as u32, t.tile_height as u32);
    let tile_len = tw as usize * th as usize * mode.bytes_per_pixel();
    let tiles = match &t.data {
        ase::TilesetData::Embedded { pixels, .. } if tile_len > 0 => pixels
            .chunks_exact(tile_len)
            .take(t.tile_count as usize)
            .filter_map(|chunk| Image::from_raw(tw, th, mode, chunk.to_vec()))
            .map(Arc::new)
            .collect(),
        _ => Vec::new(),
    };
    Tileset {
        name: t.name.clone(),
        tile_width: tw,
        tile_height: th,
        tiles,
    }
}

fn blend_mode(m: ase::BlendMode) -> BlendMode {
    use ase::BlendMode as B;
    match m {
        B::Multiply => BlendMode::Multiply,
        B::Screen => BlendMode::Screen,
        B::Overlay => BlendMode::Overlay,
        B::Darken => BlendMode::Darken,
        B::Lighten => BlendMode::Lighten,
        B::ColorDodge => BlendMode::ColorDodge,
        B::ColorBurn => BlendMode::ColorBurn,
        B::HardLight => BlendMode::HardLight,
        B::SoftLight => BlendMode::SoftLight,
        B::Difference => BlendMode::Difference,
        B::Exclusion => BlendMode::Exclusion,
        B::Hue => BlendMode::Hue,
        B::Saturation => BlendMode::Saturation,
        B::Color => BlendMode::Color,
        B::Luminosity => BlendMode::Luminosity,
        B::Addition => BlendMode::Addition,
        B::Subtract => BlendMode::Subtract,
        B::Divide => BlendMode::Divide,
        _ => BlendMode::Normal,
    }
}

fn user_color(ud: &Option<ase::UserData>) -> Option<Rgba> {
    ud.as_ref()
        .and_then(|u| u.color.as_ref())
        .map(|c| Rgba::new(c.r, c.g, c.b, c.a))
}

fn user_text(ud: &Option<ase::UserData>) -> Option<String> {
    ud.as_ref().and_then(|u| u.text.clone())
}
