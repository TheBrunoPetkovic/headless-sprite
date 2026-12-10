use std::collections::BTreeMap;
use std::sync::Arc;

use crate::{BlendMode, ColorMode, Image, Rgba, Tilemap};

/// What kind of layer this is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayerKind {
    /// A regular pixel layer.
    Image,
    /// A group that contains other layers.
    Group,
    /// A tilemap layer referencing `Sprite::tilesets[tileset]`.
    Tilemap { tileset: usize },
}

/// One layer. Layers are stored flat, in file order (bottom-most first); `parent` gives the tree.
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    /// Stable identity within the sprite (survives reordering; not stored in files).
    pub id: u32,
    pub name: String,
    pub kind: LayerKind,
    pub parent: Option<usize>,
    pub opacity: u8,
    pub blend_mode: BlendMode,
    pub visible: bool,
    pub editable: bool,
    pub background: bool,
    pub reference: bool,
    pub collapsed: bool,
    /// User-data color.
    pub color: Option<Rgba>,
    /// User-data text.
    pub data: Option<String>,
}

impl Layer {
    pub fn new(name: impl Into<String>, kind: LayerKind) -> Self {
        Self {
            id: 0,
            name: name.into(),
            kind,
            parent: None,
            opacity: 255,
            blend_mode: BlendMode::Normal,
            visible: true,
            editable: true,
            background: false,
            reference: false,
            collapsed: false,
            color: None,
            data: None,
        }
    }

    pub fn is_group(&self) -> bool {
        self.kind == LayerKind::Group
    }
}

/// Pixel content of a cel.
#[derive(Clone, Debug, PartialEq)]
pub enum CelContent {
    Image(Arc<Image>),
    Tilemap(Arc<Tilemap>),
}

/// The content of one layer in one frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Cel {
    pub content: CelContent,
    pub x: i32,
    pub y: i32,
    pub opacity: u8,
    /// Ordering offset relative to the layer stack (see the file-format spec, NOTE.5).
    pub z_index: i16,
    /// For linked cels: the frame whose content this cel shares.
    pub linked_from: Option<usize>,
}

/// One animation frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame {
    pub duration_ms: u32,
}

/// Animation direction of a tag.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AniDir {
    #[default]
    Forward,
    Reverse,
    PingPong,
    PingPongReverse,
}

impl AniDir {
    /// Name used in sprite-sheet JSON (`forward`, `reverse`, `pingpong`, `pingpong_reverse`).
    pub fn name(self) -> &'static str {
        match self {
            AniDir::Forward => "forward",
            AniDir::Reverse => "reverse",
            AniDir::PingPong => "pingpong",
            AniDir::PingPongReverse => "pingpong_reverse",
        }
    }
}

/// A named frame range.
#[derive(Clone, Debug, PartialEq)]
pub struct Tag {
    pub name: String,
    pub from: usize,
    pub to: usize,
    pub direction: AniDir,
    /// 0 = repeat forever.
    pub repeat: u16,
    pub color: Option<Rgba>,
    pub data: Option<String>,
}

/// A named rectangle, keyed by frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Slice {
    pub name: String,
    pub keys: Vec<SliceKey>,
    pub color: Option<Rgba>,
    pub data: Option<String>,
}

/// A slice's bounds from `frame` onward.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SliceKey {
    pub frame: usize,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    /// 9-patch center rectangle, relative to the slice: (x, y, width, height).
    pub center: Option<(i32, i32, u32, u32)>,
    /// Pivot point, relative to the slice.
    pub pivot: Option<(i32, i32)>,
}

/// A set of equally sized tiles.
#[derive(Clone, Debug, PartialEq)]
pub struct Tileset {
    pub name: String,
    pub tile_width: u32,
    pub tile_height: u32,
    pub tiles: Vec<Arc<Image>>,
}

/// A layered, animated pixel-art document.
#[derive(Clone, Debug, PartialEq)]
pub struct Sprite {
    pub width: u32,
    pub height: u32,
    pub color_mode: ColorMode,
    pub palette: Vec<Rgba>,
    /// Palette index treated as transparent in non-background layers (indexed sprites only).
    pub transparent_index: u8,
    pub pixel_ratio: (u8, u8),
    /// Grid: x, y offset and cell width, height.
    pub grid: (i32, i32, u32, u32),
    pub layers: Vec<Layer>,
    pub frames: Vec<Frame>,
    pub tags: Vec<Tag>,
    pub slices: Vec<Slice>,
    pub tilesets: Vec<Tileset>,
    /// Cels keyed by `(layer index, frame index)`.
    pub cels: BTreeMap<(usize, usize), Cel>,
    /// Header flag: layer opacity values are meaningful.
    pub layer_opacity_valid: bool,
    /// Header flag: group blend mode and opacity are meaningful (groups are composited in isolation).
    pub group_blend_valid: bool,
}

impl Sprite {
    /// Creates an empty sprite with one frame of 100 ms.
    pub fn new(width: u32, height: u32, color_mode: ColorMode) -> Self {
        Self {
            width,
            height,
            color_mode,
            palette: Vec::new(),
            transparent_index: 0,
            pixel_ratio: (1, 1),
            grid: (0, 0, 16, 16),
            layers: Vec::new(),
            frames: vec![Frame { duration_ms: 100 }],
            tags: Vec::new(),
            slices: Vec::new(),
            tilesets: Vec::new(),
            cels: BTreeMap::new(),
            layer_opacity_valid: true,
            group_blend_valid: true,
        }
    }

    /// Index of the layer with this [`Layer::id`].
    pub fn layer_by_id(&self, id: u32) -> Option<usize> {
        self.layers.iter().position(|l| l.id == id)
    }

    /// The cel of `layer` at `frame`, if any.
    pub fn cel(&self, layer: usize, frame: usize) -> Option<&Cel> {
        self.cels.get(&(layer, frame))
    }

    /// Direct children of `parent` (`None` = top level), bottom-most first.
    pub fn children(&self, parent: Option<usize>) -> Vec<usize> {
        (0..self.layers.len())
            .filter(|&i| self.layers[i].parent == parent)
            .collect()
    }

    /// `group/subgroup/layer` path of a layer.
    pub fn layer_path(&self, index: usize) -> String {
        let mut parts = vec![self.layers[index].name.as_str()];
        let mut cur = self.layers[index].parent;
        while let Some(p) = cur {
            parts.push(self.layers[p].name.as_str());
            cur = self.layers[p].parent;
        }
        parts.reverse();
        parts.join("/")
    }

    /// Nesting depth (0 = top level).
    pub fn layer_depth(&self, index: usize) -> usize {
        let mut depth = 0;
        let mut cur = self.layers[index].parent;
        while let Some(p) = cur {
            depth += 1;
            cur = self.layers[p].parent;
        }
        depth
    }

    /// Whether `ancestor` is `index` or one of its parents.
    pub fn is_ancestor_or_self(&self, ancestor: usize, index: usize) -> bool {
        let mut cur = Some(index);
        while let Some(i) = cur {
            if i == ancestor {
                return true;
            }
            cur = self.layers[i].parent;
        }
        false
    }

    /// Finds layers by name or by `group/layer` path.
    pub fn find_layers(&self, name_or_path: &str) -> Vec<usize> {
        (0..self.layers.len())
            .filter(|&i| {
                if name_or_path.contains('/') {
                    self.layer_path(i) == name_or_path
                } else {
                    self.layers[i].name == name_or_path
                }
            })
            .collect()
    }

    /// Visible, and every parent group visible too.
    pub fn is_effectively_visible(&self, index: usize) -> bool {
        let mut cur = Some(index);
        while let Some(i) = cur {
            if !self.layers[i].visible {
                return false;
            }
            cur = self.layers[i].parent;
        }
        true
    }

    /// Finds a tag by name.
    pub fn find_tag(&self, name: &str) -> Option<&Tag> {
        self.tags.iter().find(|t| t.name == name)
    }

    /// Finds a slice by name.
    pub fn find_slice(&self, name: &str) -> Option<&Slice> {
        self.slices.iter().find(|s| s.name == name)
    }

    /// Total animation length in milliseconds.
    pub fn duration_ms(&self) -> u64 {
        self.frames.iter().map(|f| f.duration_ms as u64).sum()
    }
}

impl Slice {
    /// The key in effect at `frame` (the last key whose frame is not after it).
    pub fn key_at(&self, frame: usize) -> Option<&SliceKey> {
        self.keys
            .iter()
            .rev()
            .find(|k| k.frame <= frame)
            .or(self.keys.first())
    }
}
