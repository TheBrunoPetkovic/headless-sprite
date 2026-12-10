//! MCP wiring: one tool per [`Engine`] operation.

use std::sync::{Arc, Mutex};

use base64::Engine as _;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{CallToolResult, ContentBlock, ServerCapabilities, ServerConfig};
use rmcp::{ServerHandler, tool, tool_handler, tool_router};

use crate::engine::*;

const INSTRUCTIONS: &str = "headless-sprite: create, draw, inspect and export pixel art and \
.aseprite files without Aseprite. Typical flow: sprite_new or sprite_open (returns a sprite id) → \
draw_pixel_map / draw_shapes → render_preview to look at the result → sprite_save (.aseprite) or \
export (PNG, GIF, APNG, sprite sheet + JSON). Frames and layer indices are 0-based; layers can \
also be named by name or path (group/layer). Colors are #rrggbb, #rrggbbaa, transparent, or @N \
for palette index N.";

/// Server settings.
#[derive(Clone, Default)]
pub struct ServeOptions {
    /// Expose `run_lua` (scripts can read and write files on this machine).
    pub allow_scripts: bool,
    /// The CLI, for exports from scripts.
    pub cli: Option<CliRunner>,
}

/// The MCP server. Cloning shares the open documents.
#[derive(Clone)]
pub struct SpriteServer {
    engine: Arc<Mutex<Engine>>,
    tool_router: rmcp::handler::server::router::tool::ToolRouter<Self>,
}

impl Default for SpriteServer {
    fn default() -> Self {
        Self::new()
    }
}

fn reply(r: EngineResult) -> CallToolResult {
    match r {
        Ok(v) => CallToolResult::success(vec![ContentBlock::text(
            serde_json::to_string_pretty(&v).unwrap_or_else(|_| v.to_string()),
        )]),
        Err(e) => CallToolResult::error(vec![ContentBlock::text(e)]),
    }
}

impl SpriteServer {
    pub fn new() -> Self {
        Self::with_options(ServeOptions::default())
    }

    pub fn with_options(opts: ServeOptions) -> Self {
        let mut engine = Engine::new();
        engine.cli = opts.cli;
        let mut tool_router = Self::tool_router();
        if !opts.allow_scripts {
            tool_router.remove_route("run_lua");
        }
        Self {
            engine: Arc::new(Mutex::new(engine)),
            tool_router,
        }
    }

    fn with<T>(&self, f: impl FnOnce(&mut Engine) -> T) -> T {
        // A panic in one call must not take the whole session down with a poisoned lock.
        let mut guard = self.engine.lock().unwrap_or_else(|p| p.into_inner());
        f(&mut guard)
    }

    fn run(&self, f: impl FnOnce(&mut Engine) -> EngineResult) -> CallToolResult {
        reply(self.with(f))
    }
}

#[tool_router]
impl SpriteServer {
    #[tool(
        description = "Create a new sprite. Returns its id and info. It starts with one \
        pixel layer ('Layer 1')."
    )]
    fn sprite_new(&self, Parameters(p): Parameters<NewParams>) -> CallToolResult {
        self.run(|e| e.sprite_new(p))
    }

    #[tool(description = "Open an .aseprite/.ase file. Returns its id and info.")]
    fn sprite_open(&self, Parameters(p): Parameters<PathParams>) -> CallToolResult {
        self.run(|e| e.sprite_open(p))
    }

    #[tool(
        description = "Describe a sprite: size, color mode, frames (durations), layers, \
        tags, slices and palette."
    )]
    fn sprite_info(&self, Parameters(p): Parameters<SpriteParams>) -> CallToolResult {
        self.run(|e| e.info(&p.sprite))
    }

    #[tool(description = "List the open sprites.")]
    fn sprite_list(&self) -> CallToolResult {
        self.run(|e| e.sprite_list())
    }

    #[tool(description = "Save a sprite as .aseprite/.ase (opens in Aseprite).")]
    fn sprite_save(&self, Parameters(p): Parameters<SaveParams>) -> CallToolResult {
        self.run(|e| e.sprite_save(p))
    }

    #[tool(description = "Close a sprite (unsaved changes are lost).")]
    fn sprite_close(&self, Parameters(p): Parameters<SpriteParams>) -> CallToolResult {
        self.run(|e| e.sprite_close(p))
    }

    #[tool(description = "Add a pixel layer or a group on top of its siblings.")]
    fn layer_add(&self, Parameters(p): Parameters<LayerAddParams>) -> CallToolResult {
        self.run(|e| e.layer_add(p))
    }

    #[tool(
        description = "Change a layer: rename, show/hide, opacity, blend mode, move up/down, \
        or remove."
    )]
    fn layer_set(&self, Parameters(p): Parameters<LayerSetParams>) -> CallToolResult {
        self.run(|e| e.layer_set(p))
    }

    #[tool(description = "Add frames, optionally as linked copies of an existing frame.")]
    fn frame_add(&self, Parameters(p): Parameters<FrameAddParams>) -> CallToolResult {
        self.run(|e| e.frame_add(p))
    }

    #[tool(description = "Set the duration of one frame or all frames, or remove a frame.")]
    fn frame_set(&self, Parameters(p): Parameters<FrameSetParams>) -> CallToolResult {
        self.run(|e| e.frame_set(p))
    }

    #[tool(description = "Create, replace or remove an animation tag (frame range).")]
    fn tag_set(&self, Parameters(p): Parameters<TagSetParams>) -> CallToolResult {
        self.run(|e| e.tag_set(p))
    }

    #[tool(
        description = "Draw pixels from a text map: one string per row, one character per \
        pixel, with a legend from characters to colors. '.' and space leave pixels unchanged. \
        The best way to draw sprites precisely."
    )]
    fn draw_pixel_map(&self, Parameters(p): Parameters<DrawPixelMapParams>) -> CallToolResult {
        self.run(|e| e.draw_pixel_map(p))
    }

    #[tool(
        description = "Read pixels as a text map with a legend ('.' = transparent). Without \
        a layer it reads the rendered frame. At most 128×128 pixels per call."
    )]
    fn get_pixel_map(&self, Parameters(p): Parameters<GetPixelMapParams>) -> CallToolResult {
        self.run(|e| e.get_pixel_map(p))
    }

    #[tool(
        description = "Draw shapes on a layer: pixel, line, rect, ellipse, fill (paint \
        bucket), replace (color), outline, clear. Applied in order."
    )]
    fn draw_shapes(&self, Parameters(p): Parameters<DrawShapesParams>) -> CallToolResult {
        self.run(|e| e.draw_shapes(p))
    }

    #[tool(
        description = "Set the palette from colors, a palette file (.gpl, .pal, .hex, .png, \
        .aseprite), or the sprite's own colors (median cut)."
    )]
    fn palette_set(&self, Parameters(p): Parameters<PaletteSetParams>) -> CallToolResult {
        self.run(|e| e.palette_set(p))
    }

    #[tool(
        description = "Convert the sprite to rgb, grayscale or indexed (uses the palette; \
        one is generated if empty), optionally with ordered dithering."
    )]
    fn color_mode_set(&self, Parameters(p): Parameters<ColorModeParams>) -> CallToolResult {
        self.run(|e| e.color_mode_set(p))
    }

    #[tool(
        description = "Render a frame and return it as a PNG image (zoomed, on a \
        checkerboard) so you can see what you drew."
    )]
    fn render_preview(&self, Parameters(p): Parameters<PreviewParams>) -> CallToolResult {
        match self.with(|e| e.render_preview(p)) {
            Ok(preview) => CallToolResult::success(vec![
                ContentBlock::image(
                    base64::engine::general_purpose::STANDARD.encode(&preview.png),
                    "image/png",
                ),
                ContentBlock::text(preview.info.to_string()),
            ]),
            Err(e) => CallToolResult::error(vec![ContentBlock::text(e)]),
        }
    }

    #[tool(
        description = "Export to PNG (one frame, a numbered sequence, or a sprite sheet with \
        Aseprite-compatible JSON), animated GIF/APNG, or .aseprite. Can limit to a frame or tag \
        and scale."
    )]
    fn export(&self, Parameters(p): Parameters<ExportParams>) -> CallToolResult {
        self.run(|e| e.export(p))
    }

    #[tool(
        description = "Check a sprite for common problems: empty layers/frames, duplicate \
        names, cels outside the canvas, semi-transparent or off-palette pixels, isolated \
        pixels, bad tags."
    )]
    fn lint(&self, Parameters(p): Parameters<SpriteParams>) -> CallToolResult {
        self.run(|e| e.lint(p))
    }

    #[tool(
        description = "Compare the rendered frames of a sprite with another open sprite or \
        a .aseprite/.png file: number of differing pixels and their bounds per frame."
    )]
    fn diff(&self, Parameters(p): Parameters<DiffParams>) -> CallToolResult {
        self.run(|e| e.diff(p))
    }

    #[tool(
        description = "Run a Lua script that uses Aseprite's scripting API (app, Sprite, Layer, \
        Cel, Image, app.useTool, app.command subset, json) on a sprite; its changes are kept \
        and printed output is returned. Only available when the server was started with \
        --allow-scripts."
    )]
    fn run_lua(&self, Parameters(p): Parameters<RunLuaParams>) -> CallToolResult {
        self.run(|e| e.run_lua(p))
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for SpriteServer {
    fn get_info(&self) -> ServerConfig {
        let mut info = ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_instructions(INSTRUCTIONS);
        info.server_info.name = "headless-sprite".into();
        info.server_info.version = env!("CARGO_PKG_VERSION").into();
        info
    }
}
