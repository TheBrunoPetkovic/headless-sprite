//! `hsprite` — headless pixel-art engine for `.aseprite` files (library behind the binary).
//!
//! Two ways to call it:
//!
//! * **Aseprite batch compatible:** `hsprite -b sprite.aseprite --scale 2 --save-as out.png`.
//!   Options are processed left to right, exactly like `aseprite -b`.
//! * **Subcommands:** `hsprite info sprite.aseprite --json`, `hsprite render sprite.aseprite -o out.png`.

pub mod compat;
mod info;
mod render_cmd;
mod select;
mod sheet_cmd;

use std::process::ExitCode;

/// Error with an exit code: 1 = runtime failure, 2 = usage error.
#[derive(Debug)]
pub struct CliError {
    pub code: u8,
    pub message: String,
}

impl CliError {
    pub fn usage(msg: impl Into<String>) -> Self {
        Self {
            code: 2,
            message: msg.into(),
        }
    }
    pub fn runtime(msg: impl Into<String>) -> Self {
        Self {
            code: 1,
            message: msg.into(),
        }
    }
    pub fn not_yet(option: &str, milestone: &str) -> Self {
        Self::usage(format!(
            "{option} is not implemented yet (planned for {milestone}, see ROADMAP.md)"
        ))
    }
}

impl<E: std::fmt::Display> From<E> for CliError
where
    E: std::error::Error,
{
    fn from(e: E) -> Self {
        Self::runtime(e.to_string())
    }
}

pub type CliResult<T = ()> = Result<T, CliError>;

const HELP: &str = "\
hsprite — headless pixel-art engine for .aseprite files

USAGE:
    hsprite info <file> [--json]
    hsprite render <file> -o <out.png> [--frame N | --all-frames] [--scale F]
                   [--layer NAME]... [--ignore-layer NAME]... [--all-layers]
    hsprite sheet <files>... -o <sheet.png> [--data <json>] [...]   (see `hsprite sheet --help`)
    hsprite mcp [--allow-scripts]            MCP server on stdin/stdout (for AI agents);
                                             --allow-scripts adds the run_lua tool
    hsprite [-b] [OPTIONS] [FILES]...        (aseprite -b compatible)

ASEPRITE-COMPATIBLE OPTIONS (implemented so far):
  Before a file (apply to the next file):
    --layer <name>              Only this layer (group/layer paths work)
    --ignore-layer <name>       Exclude this layer
    --all-layers                Include hidden layers
    --split-layers              Each visible layer separately
    --split-tags                Each tag separately
    --split-slices              Each slice separately
    --split-grid                Each grid cell separately
    --tag <name>                Only the frames of this tag
    --frame-range <from,to>     Only frames from..to (0-based, inclusive)
    --crop <x,y,w,h>            Only this rectangle
    --slice <name>              Only the area of this slice
    --oneframe                  Only the first frame
    --list-layers | --list-layer-hierarchy | --list-tags | --list-slices
                                Print them (or add them to --data)
  After a file:
    --save-as <file>            Save the last sprite: .png (one per frame), .gif, .apng, .aseprite
    --scale <factor>            Resize the sprites opened so far (nearest neighbour)
    --palette <file>            Replace the palette of the last sprite (.gpl .pal .hex .png .aseprite)
    --color-mode rgb|grayscale|indexed
                                Convert the sprites opened so far
    --dithering-algorithm none|ordered   --dithering-matrix bayer8x8|bayer4x4|bayer2x2
  Anywhere:
    --sheet <file.png>          Put every opened sprite into one sprite sheet
    --data <file.json>          Sheet data in Aseprite's JSON layout (empty value = stdout)
    --format json-hash|json-array
    --sheet-type horizontal|vertical|rows|columns|packed   (--sheet-pack = packed)
    --sheet-width|--sheet-height|--sheet-columns|--sheet-rows <n>
    --border-padding|--shape-padding|--inner-padding <px>
    --trim | --trim-sprite | --extrude | --merge-duplicates | --ignore-empty
    --filename-format <fmt>     {title} {layer} {group} {tag} {slice} {frame} {tagframe} ...
    --tagname-format <fmt>      Tag names in the JSON data
    --trim-by-grid              Trim to whole grid cells
    -b, --batch                 Accepted for compatibility (hsprite never opens a window)
    -v, --verbose               Print what is being done
    --version                   Print version
    -h, -?, --help              Print this help

Scripts:
    --script-param <key=value>  Value for app.params in the next script
    --script <file.lua>         Run a Lua script (Aseprite API subset, see docs/lua.md);
                                sprites opened before it are app.sprites, the last is active
";

/// Runs `hsprite` with these arguments (without the program name), like the binary does.
pub fn run(args: &[String]) -> CliResult {
    match args.first().map(String::as_str) {
        None => {
            print!("{HELP}");
            Ok(())
        }
        Some("info") => info::run(&args[1..]),
        Some("render") => render_cmd::run(&args[1..]),
        Some("sheet") => sheet_cmd::run(&args[1..]),
        Some("mcp") => {
            let allow_scripts = args[1..].iter().any(|a| a == "--allow-scripts");
            if let Some(bad) = args[1..].iter().find(|a| *a != "--allow-scripts") {
                Err(CliError::usage(format!("unknown mcp option '{bad}'")))
            } else {
                hs_mcp::serve_stdio(hs_mcp::ServeOptions {
                    allow_scripts,
                    cli: Some(std::sync::Arc::new(|a: &[String]| {
                        compat::run(a).map_err(|e| e.message)
                    })),
                })
                .map_err(|e| CliError::runtime(e.to_string()))
            }
        }
        Some("help") => {
            print!("{HELP}");
            Ok(())
        }
        Some(_) => compat::run(args),
    }
}

/// The `hsprite` binary: runs and reports errors on stderr.
pub fn main_with(args: &[String]) -> ExitCode {
    match run(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("hsprite: {}", e.message);
            ExitCode::from(e.code)
        }
    }
}

pub fn print_help() {
    print!("{HELP}");
}

pub fn print_version() {
    println!("hsprite {}", env!("CARGO_PKG_VERSION"));
}
