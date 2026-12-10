//! Exporters: PNG and GIF encoding, Aseprite-style file-name templates, sprite sheets and their
//! JSON data.

mod filename;
mod gif_io;
mod jpeg_io;
mod json;
mod png_io;
mod sheet;

pub use filename::{FilenameContext, expand_template, sequence_path};
pub use gif_io::write_gif;
pub use jpeg_io::{JPEG_QUALITY, encode_jpeg, write_jpeg};
pub use json::{
    DataFormat, JsonLayer, JsonMeta, JsonSlice, JsonSliceKey, JsonTag, blend_mode_json_name,
    json_layers, json_slices, json_tags, write_json,
};
pub use png_io::{
    encode_png, encode_png_indexed, palette_from_png, read_png, write_apng, write_bytes, write_png,
};
pub use sheet::{PlacedFrame, Rect, Sheet, SheetItem, SheetOptions, SheetType, build_sheet};

/// Errors produced while exporting.
#[derive(Debug, thiserror::Error)]
pub enum ExportError {
    #[error("cannot write {path}: {source}")]
    Io {
        path: std::path::PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("PNG encoding failed: {0}")]
    Png(String),
    #[error("JPEG encoding failed: {0}")]
    Jpeg(String),
}
