//! Exporters: PNG encoding and Aseprite-style file-name templates.
//!
//! Sprite sheets, JSON data, GIF and APNG follow in milestone M2.

mod filename;
mod png_io;

pub use filename::{FilenameContext, expand_template, sequence_path};
pub use png_io::{encode_png, read_png, write_png};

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
}
