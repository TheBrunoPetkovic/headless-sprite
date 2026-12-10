//! Golden tests: compare our renders with sprite sheets exported by real Aseprite.
//!
//! Data: `corpus/third-party/aseprite-test-data/1.2.25` (from the `aseprite-test-data` crate,
//! MIT OR Apache-2.0), exported with Aseprite 1.2.25 using `--sheet` / `--data`:
//! `basic/` uses default options, `hash/` adds `--all-layers`.

use std::path::{Path, PathBuf};

use hs_core::Sprite;
use hs_export::read_png;
use hs_render::{RenderOptions, RgbaImage, render_frame};

fn corpus_dir(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpus")
        .join(rel)
}

/// (frame index, x, y, w, h) for every frame listed in an Aseprite JSON hash file.
fn frame_rects(json: &serde_json::Value) -> Vec<(usize, i32, i32, u32, u32)> {
    let frames = json["frames"].as_object().expect("json-hash frames");
    let mut out: Vec<_> = frames
        .iter()
        .map(|(key, v)| {
            // Keys look like "complex 3.aseprite" (single-frame files have no number).
            let stem = key.trim_end_matches(".aseprite");
            let index = stem.rsplit(' ').next().unwrap().parse().unwrap_or(0);
            let r = &v["frame"];
            (
                index,
                r["x"].as_i64().unwrap() as i32,
                r["y"].as_i64().unwrap() as i32,
                r["w"].as_u64().unwrap() as u32,
                r["h"].as_u64().unwrap() as u32,
            )
        })
        .collect();
    out.sort();
    out
}

/// Number of differing pixels (fully transparent pixels compare equal regardless of RGB).
fn diff(a: &RgbaImage, b: &RgbaImage) -> (usize, u8, Option<(u32, u32)>) {
    assert_eq!((a.width, a.height), (b.width, b.height));
    let (mut count, mut max, mut first) = (0, 0u8, None);
    for y in 0..a.height {
        for x in 0..a.width {
            let (p, q) = (a.get(x, y), b.get(x, y));
            if p.a == 0 && q.a == 0 {
                continue;
            }
            let d = [
                p.r.abs_diff(q.r),
                p.g.abs_diff(q.g),
                p.b.abs_diff(q.b),
                p.a.abs_diff(q.a),
            ]
            .into_iter()
            .max()
            .unwrap();
            if d > 0 {
                count += 1;
                max = max.max(d);
                first.get_or_insert((x, y));
            }
        }
    }
    (count, max, first)
}

/// Compares every `*.aseprite` in `src_dir` with `<expected_dir>/<name>.png` + `.json`.
/// Returns the number of frames compared.
fn check_dir(
    src_dir: &Path,
    expected_dir: &Path,
    opts: &RenderOptions,
    skip_missing: bool,
) -> usize {
    let mut failures = Vec::new();
    let mut checked = 0;
    let mut sources: Vec<_> = std::fs::read_dir(src_dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "aseprite"))
        .collect();
    sources.sort();
    for src in sources {
        let name = src.file_name().unwrap().to_string_lossy().into_owned();
        let sheet_path = expected_dir.join(format!("{name}.png"));
        if !sheet_path.exists() && skip_missing {
            eprintln!("skip {name}: no expected output (run corpus/regen.sh)");
            continue;
        }
        let sprite = Sprite::open(&src).unwrap();
        let sheet = read_png(&std::fs::read(&sheet_path).unwrap()).unwrap();
        let json: serde_json::Value = serde_json::from_slice(
            &std::fs::read(expected_dir.join(format!("{name}.json"))).unwrap(),
        )
        .unwrap();
        for (frame, x, y, w, h) in frame_rects(&json) {
            let expected = sheet.crop(x, y, w, h);
            let actual = render_frame(&sprite, frame, opts);
            let (count, max, first) = diff(&actual, &expected);
            checked += 1;
            if count > 0 {
                let (fx, fy) = first.unwrap();
                failures.push(format!(
                    "{name} frame {frame}: {count} px differ (max Δ {max}); first at \
                     ({fx},{fy}) ours {:?} aseprite {:?}",
                    actual.get(fx, fy),
                    expected.get(fx, fy)
                ));
            }
        }
    }
    eprintln!("{}: {checked} frames compared", expected_dir.display());
    assert!(
        failures.is_empty(),
        "{} of {checked} frames differ:\n{}",
        failures.len(),
        failures.join("\n")
    );
    checked
}

fn all_layers() -> RenderOptions {
    RenderOptions {
        include_hidden: true,
        ..Default::default()
    }
}

#[test]
fn matches_aseprite_1_2_25_default_export() {
    let root = corpus_dir("third-party/aseprite-test-data/1.2.25");
    let n = check_dir(
        &root.join("_src"),
        &root.join("basic"),
        &RenderOptions::default(),
        false,
    );
    assert!(n > 0);
}

#[test]
fn matches_aseprite_1_2_25_all_layers_export() {
    let root = corpus_dir("third-party/aseprite-test-data/1.2.25");
    let n = check_dir(&root.join("_src"), &root.join("hash"), &all_layers(), false);
    assert!(n > 0);
}

#[test]
fn matches_aseprite_generated_corpus() {
    let root = corpus_dir("generated");
    check_dir(
        &root,
        &root.join("expected/basic"),
        &RenderOptions::default(),
        true,
    );
    check_dir(
        &root,
        &root.join("expected/all-layers"),
        &all_layers(),
        true,
    );
}

/// Sprites from Aseprite's own test suite: no expected output, but every frame must load and
/// render without panicking.
#[test]
fn aseprite_test_sprites_render() {
    let dir = corpus_dir("third-party/aseprite-sprites");
    let mut count = 0;
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "aseprite") {
            continue;
        }
        let sprite = Sprite::open(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        for f in 0..sprite.frames.len() {
            let img = render_frame(&sprite, f, &all_layers());
            assert_eq!((img.width, img.height), (sprite.width, sprite.height));
        }
        count += 1;
    }
    assert_eq!(count, 19);
}
