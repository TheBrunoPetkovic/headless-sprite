//! `hsprite sheet <files>... -o sheet.png [--data sheet.json] [options]`
//!
//! A friendlier front end for the Aseprite-compatible sheet export: it translates its options
//! to the `aseprite -b` form and runs that, so both paths share one implementation.

use crate::{CliError, CliResult, compat};

pub const HELP: &str = "\
hsprite sheet <files>... -o <sheet.png> [options]

    -o, --output <png>       Sheet image
    --data <json>            Also write the JSON data (frames, tags, layers, slices)
    --type <t>               horizontal | vertical | rows | columns | packed   [default: packed]
    --format <f>             json-hash | json-array                          [default: json-hash]
    --columns <n>            Columns for --type rows
    --padding <px>           Space between frames
    --border <px>            Space around the sheet
    --inner-padding <px>     Space inside each frame
    --trim                   Remove transparent borders from each frame
    --extrude                Repeat edge pixels (prevents bleeding in games)
    --merge-duplicates       Store identical frames once
    --ignore-empty           Skip empty frames
    --scale <f>              Resize (nearest neighbour)
    --tag <name>             Only this tag's frames
    --layer <name>           Only this layer (repeatable)
    --all-layers             Include hidden layers
    --split-layers           Every layer as its own frames
    --split-tags             Every tag as its own frames
    --filename-format <fmt>  Names in the JSON, e.g. \"{title}-{tag}-{frame}\"
";

pub fn run(args: &[String]) -> CliResult {
    let mut files = Vec::new();
    let mut per_file: Vec<String> = Vec::new();
    let mut global: Vec<String> = vec![
        "--sheet-type".into(),
        "packed".into(),
        "--list-layers".into(),
        "--list-tags".into(),
        "--list-slices".into(),
    ];
    let mut out = None;
    let mut scale = None;

    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut value = |name: &str| {
            it.next()
                .cloned()
                .ok_or_else(|| CliError::usage(format!("{name} needs a value")))
        };
        match a.as_str() {
            "-h" | "--help" => {
                print!("{HELP}");
                return Ok(());
            }
            "-o" | "--output" => out = Some(value("-o")?),
            "--data" => global.extend(["--data".into(), value("--data")?]),
            "--type" => global.extend(["--sheet-type".into(), value("--type")?]),
            "--format" => global.extend(["--format".into(), value("--format")?]),
            "--columns" => global.extend(["--sheet-columns".into(), value("--columns")?]),
            "--padding" => global.extend(["--shape-padding".into(), value("--padding")?]),
            "--border" => global.extend(["--border-padding".into(), value("--border")?]),
            "--inner-padding" => {
                global.extend(["--inner-padding".into(), value("--inner-padding")?])
            }
            "--filename-format" => {
                global.extend(["--filename-format".into(), value("--filename-format")?])
            }
            "--trim" | "--extrude" | "--merge-duplicates" | "--ignore-empty" => {
                global.push(a.clone())
            }
            "--scale" => scale = Some(value("--scale")?),
            "--tag" => per_file.extend(["--tag".into(), value("--tag")?]),
            "--layer" => per_file.extend(["--layer".into(), value("--layer")?]),
            "--all-layers" | "--split-layers" | "--split-tags" => per_file.push(a.clone()),
            s if s.starts_with('-') => {
                return Err(CliError::usage(format!(
                    "sheet: unknown option {s} (see hsprite sheet --help)"
                )));
            }
            f => files.push(f.to_string()),
        }
    }
    if files.is_empty() {
        return Err(CliError::usage("sheet: missing input files"));
    }
    let out = out.ok_or_else(|| CliError::usage("sheet: missing -o <sheet.png>"))?;

    let mut argv = vec!["-b".to_string()];
    for f in files {
        argv.extend(per_file.iter().cloned());
        argv.push(f);
    }
    if let Some(s) = scale {
        argv.extend(["--scale".into(), s]);
    }
    argv.extend(global);
    argv.extend(["--sheet".into(), out]);
    compat::run(&argv)
}
