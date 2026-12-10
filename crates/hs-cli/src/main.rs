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
    hsprite [-b] [OPTIONS] [FILES]...        (aseprite -b compatible)

ASEPRITE-COMPATIBLE OPTIONS (implemented so far):
    -b, --batch                 Accepted for compatibility (hsprite never opens a window)
    --save-as <file>            Save the last sprite (.png sequence, or unchanged .aseprite)
    --scale <factor>            Resize previously opened sprites (nearest neighbour)
    --layer <name>              Only this layer in the next file (group/layer paths work)
    --ignore-layer <name>       Exclude this layer in the next file
    --all-layers                Include hidden layers in the next file
    --split-layers              Save each visible layer of the next file separately
    --tag <name>                Only the frames of this tag in the next file
    --frame-range <from,to>     Only frames from..to (0-based, inclusive) in the next file
    --ignore-empty              Skip empty frames when saving
    --oneframe                  Only load the first frame
    --list-layers               Print the layers of the next file
    --list-layer-hierarchy      Print the layers of the next file with their groups
    --list-tags                 Print the tags of the next file
    --list-slices               Print the slices of the next file
    --filename-format <fmt>     Template for output names ({title}, {layer}, {tag}, {frame}, ...)
    -v, --verbose               Print what is being done
    --version                   Print version
    -h, -?, --help              Print this help

Sheets, JSON data, GIF, scripts and color conversion arrive in later milestones.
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
