use std::path::PathBuf;

/// Errors produced while loading or querying a sprite.
#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error("cannot read {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("invalid .aseprite data: {0}")]
    Parse(String),
    #[error("unsupported: {0}")]
    Unsupported(String),
}
