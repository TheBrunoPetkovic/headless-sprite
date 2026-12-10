//! Document model for headless-sprite.
//!
//! [`Sprite`] is a format-independent representation of a layered, animated pixel-art document.
//! It is loaded from `.aseprite` / `.ase` files (via the `aseprite-io` crate) and consumed by the
//! renderer, exporters, the CLI and, later, the MCP server and Lua scripting.

mod color;
mod edit;
mod error;
mod image;
mod load;
mod palette;
mod precheck;
mod save;
mod sprite;

pub use color::{BlendMode, ColorMode, Rgba};
pub use error::CoreError;
pub use image::{Image, Tilemap};
pub use palette::{Dither, median_cut, nearest_index, palette_to_gpl, parse_palette};
pub use precheck::MAX_CANVAS_PIXELS;
pub use sprite::{
    AniDir, Cel, CelContent, Frame, Layer, LayerKind, Slice, SliceKey, Sprite, Tag, Tileset,
};

/// Convenience result type for this crate.
pub type Result<T, E = CoreError> = std::result::Result<T, E>;
