//! End-to-end tests: build `.aseprite` files with `aseprite-io`, run the `hsprite` binary.

use std::path::{Path, PathBuf};
use std::process::Command;

use aseprite::{AsepriteFile, BlendMode, Color, ColorMode, LayerOptions, LoopDirection, Pixels};

const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];

fn solid(w: u16, h: u16, c: [u8; 4]) -> Pixels {
    let data = (0..w as usize * h as usize).flat_map(|_| c).collect();
    Pixels::new(data, w, h, ColorMode::Rgba).unwrap()
}

fn tmp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hsprite-test-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// 4x4, three frames, layers: bg (red), hidden "secret" (green), "top" (blue 2x2 at 1,1),
/// tag "walk" = frames 1..2.
fn fixture(dir: &Path) -> PathBuf {
    let mut f = AsepriteFile::new(4, 4, ColorMode::Rgba);
    let bg = f.add_layer("bg");
    let secret = f.add_layer_with(
        "secret",
        LayerOptions {
            visible: false,
            ..Default::default()
        },
    );
    let top = f.add_layer("top");
    for _ in 0..3 {
        f.add_frame(100);
    }
    for frame in 0..3 {
        f.set_cel(bg, frame, solid(4, 4, RED), 0, 0).unwrap();
        f.set_cel(secret, frame, solid(4, 4, GREEN), 0, 0).unwrap();
    }
    f.set_cel(top, 0, solid(2, 2, BLUE), 1, 1).unwrap();
    f.set_cel(top, 1, solid(2, 2, BLUE), 2, 2).unwrap();
    f.add_tag("walk", 1..=2, LoopDirection::Forward).unwrap();
    let path = dir.join("hero.aseprite");
    let mut bytes = Vec::new();
    f.write_to(&mut bytes).unwrap();
    std::fs::write(&path, bytes).unwrap();
    path
}

fn hsprite(args: &[&str]) -> (bool, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_hsprite"))
        .args(args)
        .output()
        .unwrap();
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn pixel(path: &Path, x: u32, y: u32) -> [u8; 4] {
    let img = hs_export::read_png(&std::fs::read(path).unwrap()).unwrap();
    let c = img.get(x, y);
    [c.r, c.g, c.b, c.a]
}

fn size(path: &Path) -> (u32, u32) {
    let img = hs_export::read_png(&std::fs::read(path).unwrap()).unwrap();
    (img.width, img.height)
}

fn s(p: &Path) -> &str {
    p.to_str().unwrap()
}

#[test]
fn save_as_png_sequence_one_based() {
    let dir = tmp("seq");
    let src = fixture(&dir);
    let out = dir.join("out.png");
    let (ok, _, err) = hsprite(&["-b", s(&src), "--save-as", s(&out)]);
    assert!(ok, "{err}");
    for n in 1..=3 {
        assert!(
            dir.join(format!("out{n}.png")).exists(),
            "missing out{n}.png"
        );
    }
    assert_eq!(pixel(&dir.join("out1.png"), 1, 1), BLUE);
    assert_eq!(pixel(&dir.join("out1.png"), 0, 0), RED);
    assert_eq!(
        pixel(&dir.join("out3.png"), 1, 1),
        RED,
        "hidden layer must not show"
    );
}

#[test]
fn frame_placeholder_and_scale() {
    let dir = tmp("scale");
    let src = fixture(&dir);
    let pattern = dir.join("f-{frame001}.png");
    let (ok, _, err) = hsprite(&["-b", s(&src), "--scale", "2", "--save-as", s(&pattern)]);
    assert!(ok, "{err}");
    let first = dir.join("f-001.png");
    assert_eq!(size(&first), (8, 8));
    assert_eq!(pixel(&first, 2, 2), BLUE);
    assert!(dir.join("f-003.png").exists());
}

#[test]
fn tag_selects_frames() {
    let dir = tmp("tag");
    let src = fixture(&dir);
    let out = dir.join("walk-{frame}.png");
    let (ok, _, err) = hsprite(&["-b", "--tag", "walk", s(&src), "--save-as", s(&out)]);
    assert!(ok, "{err}");
    assert!(!dir.join("walk-0.png").exists());
    assert_eq!(pixel(&dir.join("walk-1.png"), 2, 2), BLUE);
    assert!(dir.join("walk-2.png").exists());
}

#[test]
fn layer_filter_and_all_layers() {
    let dir = tmp("layers");
    let src = fixture(&dir);
    let only = dir.join("only.png");
    let (ok, _, err) = hsprite(&[
        "-b",
        "--oneframe",
        "--layer",
        "secret",
        s(&src),
        "--save-as",
        s(&only),
    ]);
    assert!(ok, "{err}");
    assert_eq!(
        pixel(&only, 0, 0),
        GREEN,
        "--layer forces the layer visible"
    );
    assert_eq!(pixel(&only, 1, 1), GREEN);

    let all = dir.join("all.png");
    let (ok, _, err) = hsprite(&[
        "-b",
        "--oneframe",
        "--all-layers",
        s(&src),
        "--save-as",
        s(&all),
    ]);
    assert!(ok, "{err}");
    assert_eq!(pixel(&all, 0, 0), GREEN);
    assert_eq!(pixel(&all, 1, 1), BLUE);
}

#[test]
fn split_layers_with_placeholder() {
    let dir = tmp("split");
    let src = fixture(&dir);
    let out = dir.join("{layer}.png");
    let (ok, _, err) = hsprite(&["-b", "--oneframe", s(&src), "--save-as", s(&out)]);
    assert!(ok, "{err}");
    assert!(dir.join("bg.png").exists());
    assert!(dir.join("top.png").exists());
    assert!(
        !dir.join("secret.png").exists(),
        "hidden layers are not split"
    );
    assert_eq!(pixel(&dir.join("top.png"), 0, 0), [0, 0, 0, 0]);
}

#[test]
fn list_options() {
    let dir = tmp("list");
    let src = fixture(&dir);
    let (ok, out, err) = hsprite(&["-b", "--list-layers", "--list-tags", s(&src)]);
    assert!(ok, "{err}");
    assert_eq!(out, "bg\nsecret\ntop\nwalk\n");
}

#[test]
fn info_json() {
    let dir = tmp("info");
    let src = fixture(&dir);
    let (ok, out, err) = hsprite(&["info", s(&src), "--json"]);
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["width"], 4);
    assert_eq!(v["frames"].as_array().unwrap().len(), 3);
    assert_eq!(v["layers"][1]["visible"], false);
    assert_eq!(v["tags"][0]["name"], "walk");
}

#[test]
fn render_subcommand() {
    let dir = tmp("render");
    let src = fixture(&dir);
    let out = dir.join("r.png");
    let (ok, _, err) = hsprite(&[
        "render",
        s(&src),
        "-o",
        s(&out),
        "--frame",
        "1",
        "--scale",
        "3",
    ]);
    assert!(ok, "{err}");
    assert_eq!(size(&out), (12, 12));
    assert_eq!(pixel(&out, 6, 6), BLUE);
}

#[test]
fn group_blend_mode_and_palette_file() {
    // Indexed sprite inside a group with a non-normal blend mode.
    let dir = tmp("indexed");
    let mut f = AsepriteFile::new(2, 1, ColorMode::Indexed);
    f.set_palette(&[
        Color {
            r: 0,
            g: 0,
            b: 0,
            a: 255,
            name: None,
        },
        Color {
            r: 255,
            g: 0,
            b: 0,
            a: 255,
            name: None,
        },
        Color {
            r: 0,
            g: 0,
            b: 255,
            a: 255,
            name: None,
        },
    ])
    .unwrap();
    let g = f.add_group("group");
    let a = f.add_layer_in("a", g);
    let b = f.add_layer_in_with(
        "b",
        g,
        LayerOptions {
            blend_mode: BlendMode::Addition,
            ..Default::default()
        },
    );
    f.add_frame(100);
    f.set_cel(
        a,
        0,
        Pixels::new(vec![1, 1], 2, 1, ColorMode::Indexed).unwrap(),
        0,
        0,
    )
    .unwrap();
    f.set_cel(
        b,
        0,
        Pixels::new(vec![0, 2], 2, 1, ColorMode::Indexed).unwrap(),
        0,
        0,
    )
    .unwrap();
    let src = dir.join("idx.aseprite");
    let mut bytes = Vec::new();
    f.write_to(&mut bytes).unwrap();
    std::fs::write(&src, bytes).unwrap();

    let out = dir.join("idx.png");
    let (ok, _, err) = hsprite(&["-b", s(&src), "--save-as", s(&out)]);
    assert!(ok, "{err}");
    assert_eq!(pixel(&out, 0, 0), RED, "index 0 is transparent");
    assert_eq!(
        pixel(&out, 1, 0),
        [255, 0, 255, 255],
        "red + blue (addition)"
    );
}

#[test]
fn not_yet_options_fail_clearly() {
    let dir = tmp("later");
    let src = fixture(&dir);
    let (ok, _, err) = hsprite(&["-b", s(&src), "--sheet", "x.png"]);
    assert!(!ok);
    assert!(err.contains("not implemented yet"), "{err}");
}

#[test]
fn save_unchanged_aseprite_copies_bytes() {
    let dir = tmp("copy");
    let src = fixture(&dir);
    let out = dir.join("copy.aseprite");
    let (ok, _, err) = hsprite(&["-b", s(&src), "--save-as", s(&out)]);
    assert!(ok, "{err}");
    assert_eq!(std::fs::read(&src).unwrap(), std::fs::read(&out).unwrap());
}

#[test]
fn render_all_frames_naming() {
    let dir = tmp("render-all");
    let src = fixture(&dir);
    let out = dir.join("anim.png");
    let (ok, _, err) = hsprite(&["render", s(&src), "-o", s(&out), "--all-frames"]);
    assert!(ok, "{err}");
    for f in 0..3 {
        assert!(dir.join(format!("anim-{f}.png")).exists());
    }
    let tpl = dir.join("t_{frame01}.png");
    let (ok, _, err) = hsprite(&["render", s(&src), "-o", s(&tpl), "--tag", "walk"]);
    assert!(ok, "{err}");
    assert!(dir.join("t_02.png").exists() && dir.join("t_03.png").exists());
}
