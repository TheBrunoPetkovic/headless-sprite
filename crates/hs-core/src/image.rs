use crate::{ColorMode, Rgba};

/// A raw pixel buffer in the sprite's color mode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub mode: ColorMode,
    /// `width * height * mode.bytes_per_pixel()` bytes, row-major.
    pub data: Vec<u8>,
}

impl Image {
    /// Creates a fully transparent image (all bytes zero).
    pub fn new(width: u32, height: u32, mode: ColorMode) -> Self {
        let len = width as usize * height as usize * mode.bytes_per_pixel();
        Self {
            width,
            height,
            mode,
            data: vec![0; len],
        }
    }

    /// Wraps existing bytes; returns `None` if the length does not match.
    pub fn from_raw(width: u32, height: u32, mode: ColorMode, data: Vec<u8>) -> Option<Self> {
        let len = width as usize * height as usize * mode.bytes_per_pixel();
        (data.len() == len).then_some(Self {
            width,
            height,
            mode,
            data,
        })
    }

    /// Converts one pixel to RGBA.
    ///
    /// `palette` is used for indexed images. `transparent_index` is the palette entry that is
    /// treated as fully transparent (pass `None` for background layers, where it is opaque).
    #[inline]
    pub fn rgba_at(&self, x: u32, y: u32, palette: &[Rgba], transparent_index: Option<u8>) -> Rgba {
        let i = (y as usize * self.width as usize + x as usize) * self.mode.bytes_per_pixel();
        match self.mode {
            ColorMode::Rgba => Rgba::new(
                self.data[i],
                self.data[i + 1],
                self.data[i + 2],
                self.data[i + 3],
            ),
            ColorMode::Grayscale => {
                let v = self.data[i];
                Rgba::new(v, v, v, self.data[i + 1])
            }
            ColorMode::Indexed => {
                let idx = self.data[i];
                if Some(idx) == transparent_index {
                    Rgba::TRANSPARENT
                } else {
                    palette
                        .get(idx as usize)
                        .copied()
                        .unwrap_or(Rgba::TRANSPARENT)
                }
            }
        }
    }
}

/// Tile references of a tilemap cel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tilemap {
    /// Width in tiles.
    pub width: u32,
    /// Height in tiles.
    pub height: u32,
    /// Raw 32-bit tile values, row-major.
    pub tiles: Vec<u32>,
    pub tile_id_mask: u32,
    pub x_flip_mask: u32,
    pub y_flip_mask: u32,
    pub d_flip_mask: u32,
}

impl Tilemap {
    /// The bit layout used in memory: (tile id, x flip, y flip, diagonal flip).
    pub const fn canonical_masks() -> (u32, u32, u32, u32) {
        (0x1fff_ffff, 0x8000_0000, 0x4000_0000, 0x2000_0000)
    }

    /// Tile index and (x flip, y flip, diagonal flip) for the tile at column `tx`, row `ty`.
    pub fn tile(&self, tx: u32, ty: u32) -> (u32, bool, bool, bool) {
        let v = self.tiles[(ty * self.width + tx) as usize];
        (
            v & self.tile_id_mask,
            v & self.x_flip_mask != 0,
            v & self.y_flip_mask != 0,
            v & self.d_flip_mask != 0,
        )
    }
}
