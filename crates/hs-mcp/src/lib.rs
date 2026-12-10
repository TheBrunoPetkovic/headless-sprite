//! MCP server for headless-sprite (`hsprite mcp`).
//!
//! AI agents (Claude, Cursor, …) use it to create, draw, inspect and export pixel art and
//! `.aseprite` files. The tools are thin wrappers around [`Engine`], which can also be used on
//! its own.

mod engine;
mod server;

pub use engine::*;
pub use server::{ServeOptions, SpriteServer};

/// Serves MCP over stdin/stdout until the client disconnects.
pub fn serve_stdio(opts: ServeOptions) -> std::io::Result<()> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    rt.block_on(async {
        use rmcp::ServiceExt;
        let service = SpriteServer::with_options(opts)
            .serve(rmcp::transport::stdio())
            .await
            .map_err(std::io::Error::other)?;
        service.waiting().await.map_err(std::io::Error::other)?;
        Ok(())
    })
}
