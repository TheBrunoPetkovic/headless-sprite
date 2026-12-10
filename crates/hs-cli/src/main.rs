//! `hsprite` — headless pixel-art engine for `.aseprite` files.
//!
//! Two ways to call it:
//!
//! * **Aseprite batch compatible:** `hsprite -b sprite.aseprite --scale 2 --save-as out.png`.
//!   Options are processed left to right, exactly like `aseprite -b`.
//! * **Subcommands:** `hsprite info sprite.aseprite --json`, `hsprite render sprite.aseprite -o out.png`.

mod compat;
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
    hsprite [-b] [OPTIONS] [FILES]...        (aseprite -b compatible)

ASEPRITE-COMPATIBLE OPTIONS (implemented so far):
  Before a file (apply to the next file):
    --layer <name>              Only this layer (group/layer paths work)
    --ignore-layer <name>       Exclude this layer
    --all-layers                Include hidden layers
    --split-layers              Each visible layer separately
    --split-tags                Each tag separately
    --split-slices              Each slice separately
    --tag <name>                Only the frames of this tag
    --frame-range <from,to>     Only frames from..to (0-based, inclusive)
    --crop <x,y,w,h>            Only this rectangle
    --slice <name>              Only the area of this slice
    --oneframe                  Only the first frame
    --list-layers | --list-layer-hierarchy | --list-tags | --list-slices
                                Print them (or add them to --data)
  After a file:
    --save-as <file>            Save the last sprite: .png (one per frame), .gif, unchanged .aseprite
    --scale <factor>            Resize the sprites opened so far (nearest neighbour)
  Anywhere:
    --sheet <file.png>          Put every opened sprite into one sprite sheet
    --data <file.json>          Sheet data in Aseprite's JSON layout (empty value = stdout)
    --format json-hash|json-array
    --sheet-type horizontal|vertical|rows|columns|packed   (--sheet-pack = packed)
    --sheet-width|--sheet-height|--sheet-columns|--sheet-rows <n>
    --border-padding|--shape-padding|--inner-padding <px>
    --trim | --trim-sprite | --extrude | --merge-duplicates | --ignore-empty
    --filename-format <fmt>     {title} {layer} {group} {tag} {slice} {frame} {tagframe} ...
    -b, --batch                 Accepted for compatibility (hsprite never opens a window)
    -v, --verbose               Print what is being done
    --version                   Print version
    -h, -?, --help              Print this help

Scripts (--script) and color conversion (--color-mode, --palette) arrive in later milestones.
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        None => {
            print!("{HELP}");
            Ok(())
        }
        Some("info") => info::run(&args[1..]),
        Some("render") => render_cmd::run(&args[1..]),
        Some("sheet") => sheet_cmd::run(&args[1..]),
        Some("help") => {
            print!("{HELP}");
            Ok(())
        }
        Some(_) => compat::run(&args),
    };
    match result {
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
