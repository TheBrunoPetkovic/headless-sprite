//! Sprite sheets + JSON compared with output of real Aseprite 1.2.25
//! (`corpus/third-party/aseprite-test-data/1.2.25`, made by its `reexport.cmd`).

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

fn corpus() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus/third-party/aseprite-test-data/1.2.25")
}

fn hsprite(args: &[&str]) {
    let out = Command::new(env!("CARGO_BIN_EXE_hsprite"))
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// Drops fields that legitimately differ: who wrote the file and tag colors (added in
/// Aseprite 1.3).
fn normalize(mut v: Value) -> Value {
    let meta = v["meta"].as_object_mut().unwrap();
    for k in ["app", "version"] {
        meta.remove(k);
    }
    if let Some(tags) = meta.get_mut("frameTags").and_then(Value::as_array_mut) {
        for t in tags {
            t.as_object_mut().unwrap().remove("color");
        }
    }
    v
}

/// Arguments used by `corpus/regen.sh` for the `generated/expected/layout` variant.
const LAYOUT_ARGS: &[&str] = &[
    "--format",
    "json-array",
    "--sheet-type",
    "rows",
    "--sheet-columns",
    "2",
    "--shape-padding",
    "1",
    "--border-padding",
    "2",
    "--inner-padding",
    "1",
    "--trim",
];

fn check(variant: &str, extra: &[&str]) {
    let n = check_dir(&corpus(), "_src", variant, &[], extra);
    assert_eq!(n, 13, "all 1.2.25 files compared");
}

/// Runs hsprite on every `<root>/<src>/*.aseprite` that has `<root>/<variant>/<name>.json` and
/// compares sheet and JSON. `pre` goes before the file name, `post` after it.
fn check_dir(root: &Path, src_dir: &str, variant: &str, pre: &[&str], post: &[&str]) -> usize {
    let out_dir = std::env::temp_dir().join(format!(
        "hs-golden-sheet-{}-{}",
        std::process::id(),
        variant.replace('/', "-")
    ));
    std::fs::create_dir_all(&out_dir).unwrap();
    let mut names: Vec<_> = std::fs::read_dir(root.join(src_dir))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".aseprite"))
        .filter(|n| root.join(variant).join(format!("{n}.json")).exists())
        .collect();
    names.sort();
    for name in &names {
        let src = root.join(src_dir).join(name);
        let sheet = out_dir.join(format!("{name}.png"));
        let data = out_dir.join(format!("{name}.json"));
        let mut args = vec!["-b"];
        args.extend_from_slice(pre);
        args.extend([
            src.to_str().unwrap(),
            "--sheet",
            sheet.to_str().unwrap(),
            "--data",
            data.to_str().unwrap(),
        ]);
        args.extend_from_slice(post);
        hsprite(&args);

        let ours: Value = serde_json::from_slice(&std::fs::read(&data).unwrap()).unwrap();
        let theirs: Value = serde_json::from_slice(
            &std::fs::read(root.join(variant).join(format!("{name}.json"))).unwrap(),
        )
        .unwrap();
        assert_eq!(
            normalize(ours),
            normalize(theirs),
            "{variant}/{name}: JSON differs"
        );

        let a = hs_export::read_png(&std::fs::read(&sheet).unwrap()).unwrap();
        let b = hs_export::read_png(
            &std::fs::read(root.join(variant).join(format!("{name}.png"))).unwrap(),
        )
        .unwrap();
        assert_eq!(
            (a.width, a.height),
            (b.width, b.height),
            "{variant}/{name}: sheet size"
        );
        for y in 0..a.height {
            for x in 0..a.width {
                let (p, q) = (a.get(x, y), b.get(x, y));
                assert!(
                    p == q || (p.a == 0 && q.a == 0),
                    "{variant}/{name}: pixel ({x},{y}) ours {p:?} aseprite {q:?}"
                );
            }
        }
    }
    names.len()
}

#[test]
fn sheet_default_matches_aseprite() {
    check("basic", &[]);
}

#[test]
fn sheet_json_hash_with_lists_matches_aseprite() {
    check(
        "hash",
        &[
            "--format",
            "json-hash",
            "--list-layers",
            "--list-tags",
            "--list-slices",
            "--all-layers",
        ],
    );
}

#[test]
fn sheet_json_array_with_lists_matches_aseprite() {
    check(
        "array",
        &[
            "--format",
            "json-array",
            "--list-layers",
            "--list-tags",
            "--list-slices",
            "--all-layers",
        ],
    );
}

/// Layout options on the generated corpus; skipped until `corpus/regen.sh` has been run.
#[test]
fn sheet_layout_options_match_aseprite() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus/generated");
    let pre = [
        "--list-layers",
        "--list-tags",
        "--list-slices",
        "--split-layers",
    ];
    let n = check_dir(&root, ".", "expected/layout", &pre, LAYOUT_ARGS);
    if n == 0 {
        eprintln!("skipped: no corpus/generated/expected/layout (run corpus/regen.sh)");
    }
}

/// Third-party sprites (tilemaps, color modes); skipped until `corpus/regen.sh` has been run.
#[test]
fn third_party_sprites_match_aseprite() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus/generated");
    let pre = ["--list-layers", "--list-tags", "--list-slices"];
    let n = check_dir(
        &root,
        "../third-party/aseprite-sprites",
        "expected/sprites",
        &pre,
        &["--format", "json-array"],
    );
    if n == 0 {
        eprintln!("skipped: no corpus/generated/expected/sprites (run corpus/regen.sh)");
    }
}

/// `--export-tileset`; skipped until `corpus/regen.sh` has been run.
#[test]
fn export_tileset_matches_aseprite() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus/generated");
    let n = check_dir(
        &root,
        "../third-party/aseprite-sprites",
        "expected/tileset",
        &["--export-tileset"],
        &["--format", "json-array"],
    );
    if n == 0 {
        eprintln!("skipped: no corpus/generated/expected/tileset (run corpus/regen.sh)");
    }
}
