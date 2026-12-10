//! The `hsprite` binary. Everything lives in the library (`hs_cli`).

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    hs_cli::main_with(&args)
}
