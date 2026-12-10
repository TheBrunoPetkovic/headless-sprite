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
fn tag_after_the_file_applies_to_the_next_save() {
    // The order MCP servers use: `file --tag t --scale 2 --save-as out`.
    let dir = tmp("tag-after");
    let src = fixture(&dir);
    let out = dir.join("after-{frame}.png");
    let (ok, _, err) = hsprite(&[
        "-b",
        s(&src),
        "--tag",
        "walk",
        "--scale",
        "2",
        "--save-as",
        s(&out),
    ]);
    assert!(ok, "{err}");
    assert!(!dir.join("after-0.png").exists());
    assert_eq!(size(&dir.join("after-1.png")), (8, 8));
    assert!(dir.join("after-2.png").exists());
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
    assert_eq!(out, "bg\ntop\nwalk\n", "hidden layers are not listed");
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
        // Indexed output is limited to the palette, so the blended color must be in it.
        Color {
            r: 255,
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
    let (ok, _, err) = hsprite(&["-b", s(&src), "--shell"]);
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

fn json(path: &Path) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

#[test]
fn sheet_rows_with_tags_and_padding() {
    let dir = tmp("sheet-rows");
    let src = fixture(&dir);
    let (sheet, data) = (dir.join("s.png"), dir.join("s.json"));
    let (ok, _, err) = hsprite(&[
        "-b",
        "--list-tags",
        s(&src),
        "--sheet",
        s(&sheet),
        "--data",
        s(&data),
        "--sheet-type",
        "rows",
        "--sheet-columns",
        "2",
        "--shape-padding",
        "1",
        "--border-padding",
        "2",
        "--format",
        "json-array",
    ]);
    assert!(ok, "{err}");
    let v = json(&data);
    let frames = v["frames"].as_array().unwrap();
    assert_eq!(frames.len(), 3);
    assert_eq!(frames[0]["filename"], "hero 0.aseprite");
    assert_eq!(frames[1]["frame"]["x"], 7);
    assert_eq!(frames[2]["frame"]["y"], 7);
    assert_eq!(v["meta"]["size"]["w"], 13);
    assert_eq!(v["meta"]["frameTags"][0]["from"], 1);
    assert_eq!(
        pixel(&sheet, 7 + 3, 2 + 3),
        BLUE,
        "frame 1 has blue at (2,2)"
    );
}

#[test]
fn sheet_trim_and_merge_duplicates() {
    let dir = tmp("sheet-trim");
    let src = fixture(&dir);
    let data = dir.join("t.json");
    let sheet = dir.join("t.png");
    let (ok, _, err) = hsprite(&[
        "-b",
        "--layer",
        "top",
        s(&src),
        "--sheet",
        s(&sheet),
        "--data",
        s(&data),
        "--trim",
        "--ignore-empty",
        "--merge-duplicates",
    ]);
    assert!(ok, "{err}");
    let v = json(&data);
    let f = v["frames"].as_object().unwrap();
    assert_eq!(f.len(), 2, "frame 2 of 'top' is empty");
    let a = &f["hero 0.aseprite"];
    let b = &f["hero 1.aseprite"];
    assert_eq!(a["trimmed"], true);
    assert_eq!(
        a["spriteSourceSize"],
        serde_json::json!({"x": 1, "y": 1, "w": 2, "h": 2})
    );
    assert_eq!(b["spriteSourceSize"]["x"], 2);
    assert_eq!(a["frame"], b["frame"], "identical pixels share a cell");
    assert_eq!(size(&sheet), (2, 2));
}

#[test]
fn sheet_split_layers_names() {
    let dir = tmp("sheet-split");
    let src = fixture(&dir);
    let data = dir.join("l.json");
    let (ok, _, err) = hsprite(&[
        "-b",
        "--split-layers",
        "--oneframe",
        s(&src),
        "--data",
        s(&data),
        "--list-layers",
    ]);
    assert!(ok, "{err}");
    let v = json(&data);
    let names: Vec<_> = v["frames"].as_object().unwrap().keys().cloned().collect();
    assert_eq!(names, vec!["hero (bg) 0.aseprite", "hero (top) 0.aseprite"]);
    let layers: Vec<_> = v["meta"]["layers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["name"].clone())
        .collect();
    assert_eq!(layers, vec!["bg", "top"]);
}

#[test]
fn data_to_stdout_and_filename_format() {
    let dir = tmp("stdout");
    let src = fixture(&dir);
    let (ok, out, err) = hsprite(&[
        "-b",
        s(&src),
        "--data",
        "",
        "--filename-format",
        "{title}-{tag}-{frame01}",
    ]);
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert!(v["frames"].get("hero--01").is_some(), "{out}");
    assert!(v["frames"].get("hero-walk-02").is_some(), "{out}");
}

#[test]
fn save_as_gif_and_split_tags() {
    let dir = tmp("gif");
    let src = fixture(&dir);
    let gif = dir.join("anim.gif");
    let (ok, _, err) = hsprite(&["-b", s(&src), "--save-as", s(&gif)]);
    assert!(ok, "{err}");
    let bytes = std::fs::read(&gif).unwrap();
    assert_eq!(&bytes[..6], b"GIF89a");

    let tpl = dir.join("{tag}-{tagframe}.png");
    let (ok, _, err) = hsprite(&["-b", s(&src), "--save-as", s(&tpl)]);
    assert!(ok, "{err}");
    assert!(dir.join("walk-0.png").exists() && dir.join("walk-1.png").exists());
}

#[test]
fn slice_and_crop() {
    let dir = tmp("crop");
    let src = fixture(&dir);
    let out = dir.join("c.png");
    let (ok, _, err) = hsprite(&[
        "-b",
        "--oneframe",
        "--crop",
        "1,1,2,3",
        s(&src),
        "--save-as",
        s(&out),
    ]);
    assert!(ok, "{err}");
    assert_eq!(size(&out), (2, 3));
    assert_eq!(pixel(&out, 0, 0), BLUE);
    assert_eq!(pixel(&out, 0, 2), RED);
}

#[test]
fn sheet_subcommand_packed() {
    let dir = tmp("sheet-cmd");
    let src = fixture(&dir);
    let (sheet, data) = (dir.join("p.png"), dir.join("p.json"));
    let (ok, _, err) = hsprite(&[
        "sheet",
        s(&src),
        s(&src),
        "-o",
        s(&sheet),
        "--data",
        s(&data),
        "--padding",
        "1",
    ]);
    assert!(ok, "{err}");
    let v = json(&data);
    assert_eq!(
        v["frames"].as_object().unwrap().len(),
        3,
        "same names from two files collapse in a hash"
    );
    assert_eq!(v["meta"]["frameTags"].as_array().unwrap().len(), 2);
    assert_eq!(
        v["meta"]["frameTags"][1]["from"], 4,
        "second file's tag is offset"
    );
    assert!(sheet.exists());
}

#[test]
fn trim_sprite_reports_offset() {
    let dir = tmp("trim-sprite");
    let src = fixture(&dir);
    let data = dir.join("ts.json");
    let (ok, _, err) = hsprite(&[
        "-b",
        "--layer",
        "top",
        s(&src),
        "--data",
        s(&data),
        "--trim-sprite",
    ]);
    assert!(ok, "{err}");
    let v = json(&data);
    let f = &v["frames"]["hero 0.aseprite"];
    assert_eq!(f["trimmed"], true);
    assert_eq!(
        f["spriteSourceSize"],
        serde_json::json!({"x": 1, "y": 1, "w": 3, "h": 3})
    );
    assert_eq!(f["sourceSize"], serde_json::json!({"w": 4, "h": 4}));
    assert_eq!(f["frame"]["w"], 3);
}

#[test]
fn apng_and_gif_from_render() {
    let dir = tmp("anim");
    let src = fixture(&dir);
    for name in ["a.apng", "a.gif"] {
        let out = dir.join(name);
        let (ok, _, err) = hsprite(&["render", s(&src), "-o", s(&out)]);
        assert!(ok, "{err}");
        assert!(std::fs::metadata(&out).unwrap().len() > 30);
    }
    let out = dir.join("c.apng");
    let (ok, _, err) = hsprite(&["-b", s(&src), "--save-as", s(&out)]);
    assert!(ok, "{err}");
    let dec = png::Decoder::new(std::io::Cursor::new(std::fs::read(&out).unwrap()));
    assert_eq!(
        dec.read_info()
            .unwrap()
            .info()
            .animation_control
            .unwrap()
            .num_frames,
        3
    );
}

#[test]
fn tagname_format_and_trim_by_grid() {
    let dir = tmp("tagname");
    let src = fixture(&dir);
    let data = dir.join("d.json");
    let (ok, _, err) = hsprite(&[
        "-b",
        "--list-tags",
        "--layer",
        "top",
        s(&src),
        "--data",
        s(&data),
        "--tagname-format",
        "{title}/{tag}",
        "--trim-by-grid",
    ]);
    assert!(ok, "{err}");
    let v = json(&data);
    assert_eq!(v["meta"]["frameTags"][0]["name"], "hero/walk");
    // Grid is 16x16 and the sprite is 4x4: grid trimming keeps the whole canvas.
    assert_eq!(v["frames"]["hero 0.aseprite"]["frame"]["w"], 4);
}

#[test]
fn split_grid_cells() {
    let dir = tmp("grid");
    let src = fixture(&dir);
    let data = dir.join("g.json");
    let (ok, _, err) = hsprite(&[
        "-b",
        "--oneframe",
        "--split-grid",
        s(&src),
        "--data",
        s(&data),
    ]);
    assert!(ok, "{err}");
    let v = json(&data);
    // One 16x16 grid cell covers the 4x4 sprite.
    assert_eq!(v["frames"].as_object().unwrap().len(), 1);
}

#[test]
fn color_mode_palette_and_saving_aseprite() {
    let dir = tmp("m3");
    let src = fixture(&dir);
    // RGB → indexed with a given palette, saved as .aseprite, then read back.
    let gpl = dir.join("p.gpl");
    std::fs::write(
        &gpl,
        "GIMP Palette\nName: p\n#\n0 0 0 \n255 0 0 \n0 0 255 \n0 255 0 \n",
    )
    .unwrap();
    let out = dir.join("indexed.aseprite");
    let (ok, _, err) = hsprite(&[
        "-b",
        s(&src),
        "--palette",
        s(&gpl),
        "--color-mode",
        "indexed",
        "--scale",
        "2",
        "--save-as",
        s(&out),
    ]);
    assert!(ok, "{err}");
    let (ok, info, err) = hsprite(&["info", s(&out), "--json"]);
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(&info).unwrap();
    assert_eq!(v["colorMode"], "indexed");
    assert_eq!(v["width"], 8);
    assert_eq!(v["palette"].as_array().unwrap().len(), 4);
    assert_eq!(v["tags"][0]["name"], "walk");

    // The saved file renders like the original (scaled).
    let png = dir.join("i.png");
    let (ok, _, err) = hsprite(&["-b", "--oneframe", s(&out), "--save-as", s(&png)]);
    assert!(ok, "{err}");
    assert_eq!(pixel(&png, 0, 0), RED);
    assert_eq!(pixel(&png, 3, 3), BLUE);

    // Grayscale with dithering options accepted.
    let gray = dir.join("g.png");
    let (ok, _, err) = hsprite(&[
        "-b",
        "--oneframe",
        s(&src),
        "--dithering-algorithm",
        "ordered",
        "--dithering-matrix",
        "bayer4x4",
        "--color-mode",
        "grayscale",
        "--save-as",
        s(&gray),
    ]);
    assert!(ok, "{err}");
    let p = pixel(&gray, 0, 0);
    assert!(p[0] == p[1] && p[1] == p[2], "{p:?}");
}

#[test]
fn unchanged_save_keeps_bytes_and_bad_palette_fails() {
    let dir = tmp("m3b");
    let src = fixture(&dir);
    let out = dir.join("same.aseprite");
    let (ok, _, err) = hsprite(&["-b", s(&src), "--save-as", s(&out)]);
    assert!(ok, "{err}");
    assert_eq!(std::fs::read(&src).unwrap(), std::fs::read(&out).unwrap());
    let bad = dir.join("bad.gpl");
    std::fs::write(&bad, "this is not a palette").unwrap();
    let (ok, _, err) = hsprite(&["-b", s(&src), "--palette", s(&bad)]);
    assert!(!ok);
    assert!(err.contains("palette"), "{err}");
}

#[test]
fn lua_script_edits_the_open_sprite_and_exports() {
    let dir = tmp("lua");
    let src = fixture(&dir);
    let script = dir.join("s.lua");
    std::fs::write(
        &script,
        r#"
local spr = app.activeSprite
print("size", spr.width, spr.height, app.params.color)
app.useTool{ tool="pencil", color=Color(0, 255, 0), points={Point(0, 0)}, layer=spr.layers[1], frame=1 }
app.command.ExportSpriteSheet{ ui=false, type=SpriteSheetType.HORIZONTAL,
  textureFilename=app.params.dir .. "/sheet.png", dataFilename=app.params.dir .. "/sheet.json",
  dataFormat=SpriteSheetDataFormat.JSON_ARRAY }
local s2 = Sprite(3, 3)
app.useTool{ tool="line", color=Color(255, 0, 0), points={Point(0, 0), Point(2, 2)} }
s2:saveAs(app.params.dir .. "/diag.png")
app.activeSprite = spr
"#,
    )
    .unwrap();
    let out = dir.join("after.png");
    let (ok, stdout, err) = hsprite(&[
        "-b",
        s(&src),
        "--script-param",
        "color=green",
        "--script-param",
        &format!("dir={}", s(&dir)),
        "--script",
        s(&script),
        "--save-as",
        s(&out),
    ]);
    assert!(ok, "{err}");
    assert!(stdout.starts_with("size\t4\t4\tgreen"), "{stdout}");
    // --save-as after the script sees its change.
    assert_eq!(pixel(&dir.join("after1.png"), 0, 0), [0, 255, 0, 255]);
    assert_eq!(pixel(&dir.join("after2.png"), 0, 0), RED);
    // The script's sheet went through the CLI exporter.
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("sheet.json")).unwrap()).unwrap();
    assert!(json["frames"].is_array());
    assert_eq!(json["meta"]["frameTags"][0]["name"], "walk");
    assert_eq!(pixel(&dir.join("sheet.png"), 0, 0), [0, 255, 0, 255]);
    assert_eq!(pixel(&dir.join("diag.png"), 2, 2), RED);
    assert_eq!(pixel(&dir.join("diag.png"), 2, 0), [0, 0, 0, 0]);
}

#[test]
fn lua_script_errors_fail_the_run() {
    let dir = tmp("luaerr");
    let script = dir.join("bad.lua");
    std::fs::write(&script, "local x = nil\nx.y = 1\n").unwrap();
    let (ok, _, err) = hsprite(&["-b", "--script", s(&script)]);
    assert!(!ok);
    assert!(err.contains("bad.lua:2"), "{err}");
}

#[test]
fn export_tileset_sheet_and_files() {
    let dir = tmp("tileset");
    let src = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpus/third-party/aseprite-sprites/2x2tilemap2x2tile.aseprite");
    let sheet = dir.join("tiles.png");
    let data = dir.join("tiles.json");
    let (ok, _, err) = hsprite(&[
        "-b",
        "--export-tileset",
        s(&src),
        "--sheet",
        s(&sheet),
        "--data",
        s(&data),
        "--format",
        "json-array",
    ]);
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&data).unwrap()).unwrap();
    let names: Vec<&str> = v["frames"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["filename"].as_str().unwrap())
        .collect();
    assert_eq!(names.len(), 5);
    assert_eq!(names[1], "2x2tilemap2x2tile (Tilemap 1) 1.aseprite");
    assert_eq!(v["meta"]["size"]["w"], 10);
    // A file without tilemaps is an error.
    let plain = fixture(&dir);
    let (ok, _, err) = hsprite(&["-b", "--export-tileset", s(&plain), "--sheet", s(&sheet)]);
    assert!(!ok);
    assert!(err.contains("tilemap"), "{err}");
}

#[test]
fn save_as_jpeg_sequence() {
    let dir = tmp("jpeg");
    let src = fixture(&dir);
    let out = dir.join("out.jpg");
    let (ok, _, err) = hsprite(&["-b", s(&src), "--save-as", s(&out)]);
    assert!(ok, "{err}");
    let bytes = std::fs::read(dir.join("out1.jpg")).unwrap();
    assert_eq!(&bytes[..2], &[0xff, 0xd8]);
    assert!(dir.join("out3.jpg").exists());
}
