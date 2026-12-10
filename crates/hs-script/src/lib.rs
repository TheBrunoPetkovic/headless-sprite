//! Lua 5.4 scripting for headless-sprite, with a subset of Aseprite's Lua API.
//!
//! Scripts written for `aseprite -b --script` run unchanged as long as they stay within the
//! supported subset: `app` (active sprite/layer/frame/cel/image, `open`, `transaction`,
//! `useTool`, `command.*` subset, `pixelColor`, `fs`, `params`), `Sprite`, `Layer`, `Frame`,
//! `Cel`, `Image`, `Tag`, `Slice`, `Palette`, `Selection`, `Color`, `Point`, `Size`,
//! `Rectangle`, `Brush`, `ImageSpec`, `Version` and `json`. UI objects (`Dialog`, `Editor`,
//! events, …) do not exist. See `docs/lua.md` for the full list.

mod app;
mod commands;
mod doc;
mod export;
mod image;
mod types;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::Path;
use std::rc::Rc;

use hs_core::Sprite;
use mlua::Lua;

pub use app::{API_VERSION, ASEPRITE_VERSION};
pub use doc::CliHook;

/// A sprite handed to a script (it becomes `app.sprites`; the last one is active).
#[derive(Clone, Debug)]
pub struct OpenSprite {
    pub sprite: Sprite,
    pub filename: String,
}

/// How a script talks to the outside world.
pub struct ScriptOptions {
    /// `app.params` (from `--script-param key=value`).
    pub params: BTreeMap<String, String>,
    /// Runs `aseprite -b`-style arguments; used for `saveAs` to image formats and
    /// `app.command.ExportSpriteSheet`, so they match the CLI exactly.
    pub cli: Option<CliHook>,
    /// Receives everything the script prints.
    pub out: Box<dyn FnMut(&str)>,
}

impl Default for ScriptOptions {
    fn default() -> Self {
        Self {
            params: BTreeMap::new(),
            cli: None,
            out: Box::new(|s| print!("{s}")),
        }
    }
}

/// Runs a script file. Returns the given sprites as the script left them.
pub fn run_file(
    path: &Path,
    opts: ScriptOptions,
    sprites: Vec<OpenSprite>,
) -> Result<Vec<OpenSprite>, String> {
    let code = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    run(&code, &path.to_string_lossy(), opts, sprites)
}

/// Runs Lua source. `name` is used in error messages.
pub fn run(
    code: &str,
    name: &str,
    opts: ScriptOptions,
    sprites: Vec<OpenSprite>,
) -> Result<Vec<OpenSprite>, String> {
    let lua = Lua::new();
    let state = Rc::new(RefCell::new(doc::AppState {
        docs: Vec::new(),
        active: None,
        layer: None,
        frame: 0,
        fg: types::Color::rgb(hs_core::Rgba::new(0, 0, 0, 255)),
        bg: types::Color::rgb(hs_core::Rgba::new(255, 255, 255, 255)),
        params: opts.params,
        out: opts.out,
        cli: opts.cli,
    }));
    lua.set_app_data(state.clone());
    let docs: Vec<doc::Doc> = sprites
        .into_iter()
        .map(|mut s| {
            unique_layer_ids(&mut s.sprite);
            Rc::new(RefCell::new(doc::DocData {
                sprite: s.sprite,
                filename: s.filename,
                selection: None,
                modified: false,
            }))
        })
        .collect();
    {
        let mut a = state.borrow_mut();
        a.docs = docs.clone();
        a.activate(docs.last().cloned());
    }
    app::install(&lua).map_err(|e| e.to_string())?;
    let result = lua.load(code).set_name(format!("@{name}")).exec();
    match result {
        Ok(()) => {}
        Err(e) if e.to_string().contains(app::EXIT_MARKER) => {}
        Err(e) => return Err(clean_error(&e)),
    }
    drop(lua);
    Ok(docs
        .into_iter()
        .map(|d| {
            let d = d.borrow();
            OpenSprite {
                sprite: d.sprite.clone(),
                filename: d.filename.clone(),
            }
        })
        .collect())
}

/// Scripts refer to layers by id; make sure ids are unique and non-zero.
fn unique_layer_ids(s: &mut Sprite) {
    let mut seen = std::collections::HashSet::new();
    if s.layers.iter().all(|l| l.id != 0 && seen.insert(l.id)) {
        return;
    }
    for (i, l) in s.layers.iter_mut().enumerate() {
        l.id = i as u32 + 1;
    }
}

/// The innermost message plus the Lua traceback, without mlua's wrapper text.
fn clean_error(e: &mlua::Error) -> String {
    match e {
        mlua::Error::CallbackError { traceback, cause } => {
            format!("{}\n{traceback}", clean_error(cause))
        }
        mlua::Error::RuntimeError(m) => m.clone(),
        mlua::Error::SyntaxError { message, .. } => message.clone(),
        mlua::Error::WithContext { context, cause } => format!("{context}: {}", clean_error(cause)),
        other => other.to_string(),
    }
}
