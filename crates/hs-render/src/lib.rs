//! Deterministic CPU compositor for [`hs_core::Sprite`].
//!
//! Blend formulas follow the W3C *Compositing and Blending Level 1* specification, extended with
//! Addition, Subtract and Divide. Exact parity with Aseprite's output is verified against the
//! golden corpus (see `corpus/README.md`); differences found there are fixed here.

mod blend;
mod compose;
mod image;

pub use blend::{blend_pixel, mul_un8};
pub use compose::{RenderOptions, layer_is_rendered, render_frame};
pub use image::RgbaImage;
