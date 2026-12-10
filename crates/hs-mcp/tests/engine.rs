//! Engine operations, without MCP.

use std::collections::BTreeMap;

use hs_mcp::*;
use serde_json::{Value, json};

fn tmp(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("hs-mcp-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn from<T: serde::de::DeserializeOwned>(v: Value) -> T {
    serde_json::from_value(v).unwrap()
}

fn new_sprite(e: &mut Engine, w: u32, h: u32) -> String {
    let info = e
        .sprite_new(from(json!({ "width": w, "height": h })))
        .unwrap();
    info["sprite"].as_str().unwrap().to_string()
}

fn legend(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

#[test]
fn pixel_map_round_trip() {
    let mut e = Engine::new();
    let id = new_sprite(&mut e, 4, 3);
    e.draw_pixel_map(DrawPixelMapParams {
        sprite: id.clone(),
        layer: None,
        frame: None,
        x: None,
        y: None,
        rows: vec!["R.B".into(), ".R.".into()],
        legend: legend(&[("R", "#ff0000"), ("B", "#0000ff")]),
    })
    .unwrap();
    let map = e.get_pixel_map(from(json!({ "sprite": id }))).unwrap();
    assert_eq!(map["rows"], json!(["A.B.", ".A..", "...."]));
    assert_eq!(map["legend"]["A"], "#ff0000");
    assert_eq!(map["legend"]["B"], "#0000ff");
}

#[test]
fn unknown_legend_character_changes_nothing() {
    let mut e = Engine::new();
    let id = new_sprite(&mut e, 2, 1);
    let r = e.draw_pixel_map(from(json!({
        "sprite": id, "rows": ["RX"], "legend": { "R": "#ff0000" }
    })));
    assert!(r.unwrap_err().contains("'X'"));
    let map = e.get_pixel_map(from(json!({ "sprite": id }))).unwrap();
    assert_eq!(map["rows"], json!([".."]));
}

#[test]
fn shapes_layers_frames_tags_save_and_reopen() {
    let dir = tmp("shapes");
    let mut e = Engine::new();
    let id = new_sprite(&mut e, 8, 8);
    e.layer_add(from(json!({ "sprite": id, "name": "fx" })))
        .unwrap();
    e.draw_shapes(from(json!({ "sprite": id, "layer": "Layer 1", "shapes": [
        { "type": "rect", "x": 0, "y": 0, "width": 8, "height": 8, "color": "#000000" },
        { "type": "fill", "x": 3, "y": 3, "color": "#00ff00" },
        { "type": "line", "x0": 0, "y0": 0, "x1": 7, "y1": 7, "color": "#ffffff" }
    ]})))
    .unwrap();
    e.draw_shapes(from(json!({ "sprite": id, "layer": "fx", "shapes": [
        { "type": "pixel", "x": 6, "y": 1, "color": "#ff0000" }
    ]})))
    .unwrap();
    e.frame_add(from(json!({ "sprite": id, "copy_from": 0, "count": 2 })))
        .unwrap();
    e.tag_set(from(
        json!({ "sprite": id, "name": "idle", "from": 0, "to": 2, "direction": "pingpong" }),
    ))
    .unwrap();
    // Drawing on a linked frame changes every frame that shares the cel.
    e.draw_shapes(from(
        json!({ "sprite": id, "layer": "fx", "frame": 2, "shapes": [
            { "type": "pixel", "x": 1, "y": 6, "color": "#ff0000" }
        ]}),
    ))
    .unwrap();

    let path = dir.join("out.aseprite");
    e.sprite_save(from(json!({ "sprite": id, "path": path })))
        .unwrap();
    let reopened = e.sprite_open(from(json!({ "path": path }))).unwrap();
    let id2 = reopened["sprite"].as_str().unwrap().to_string();
    assert_eq!(reopened["frames"], json!([100, 100, 100]));
    assert_eq!(reopened["tags"][0]["direction"], "pingpong");
    assert_eq!(reopened["layers"][1]["path"], "fx");
    let d = e.diff(from(json!({ "sprite": id, "other": id2 }))).unwrap();
    assert_eq!(d["identical"], true, "{d}");

    let map = e
        .get_pixel_map(from(json!({ "sprite": id2, "frame": 0 })))
        .unwrap();
    let rows: Vec<String> = from(map["rows"].clone());
    let at = |x: usize, y: usize| rows[y].chars().nth(x).unwrap();
    let legend = &map["legend"];
    assert_eq!(legend[at(3, 4).to_string()], "#00ff00");
    assert_eq!(legend[at(2, 2).to_string()], "#ffffff");
    assert_eq!(
        legend[at(1, 6).to_string()],
        "#ff0000",
        "linked frame 0 got the pixel"
    );
}

#[test]
fn export_sheet_gif_and_png_sequence() {
    let dir = tmp("export");
    let mut e = Engine::new();
    let id = e
        .sprite_new(from(
            json!({ "width": 4, "height": 4, "frames": 3, "background": "#336699" }),
        ))
        .unwrap()["sprite"]
        .as_str()
        .unwrap()
        .to_string();
    let sheet = dir.join("sheet.png");
    let data = dir.join("sheet.json");
    let r = e
        .export(from(json!({ "sprite": id, "path": sheet, "data": data,
            "sheet": { "type": "rows", "columns": 2 }, "scale": 2 })))
        .unwrap();
    assert_eq!(r["size"], json!([16, 16]));
    let json: Value = serde_json::from_str(&std::fs::read_to_string(&data).unwrap()).unwrap();
    assert_eq!(json["frames"].as_object().unwrap().len(), 3);
    assert_eq!(json["meta"]["image"], "sheet.png");

    e.export(from(json!({ "sprite": id, "path": dir.join("anim.gif") })))
        .unwrap();
    assert!(dir.join("anim.gif").exists());
    let r = e
        .export(from(json!({ "sprite": id, "path": dir.join("f.png") })))
        .unwrap();
    assert_eq!(r["written"].as_array().unwrap().len(), 3);
    assert!(dir.join("f1.png").exists() && dir.join("f3.png").exists());
}

#[test]
fn preview_is_a_png() {
    let mut e = Engine::new();
    let id = new_sprite(&mut e, 16, 8);
    let p = e
        .render_preview(from(json!({ "sprite": id, "scale": 3 })))
        .unwrap();
    assert_eq!(&p.png[1..4], b"PNG");
    assert_eq!(p.info["width"], 48);
    assert_eq!(p.info["height"], 24);
}

#[test]
fn indexed_palette_and_color_mode() {
    let mut e = Engine::new();
    let id = new_sprite(&mut e, 4, 4);
    e.draw_shapes(from(json!({ "sprite": id, "shapes": [
        { "type": "rect", "x": 0, "y": 0, "width": 2, "height": 4, "color": "#fe0101", "filled": true },
        { "type": "rect", "x": 2, "y": 0, "width": 2, "height": 4, "color": "#0000ff", "filled": true }
    ]}))).unwrap();
    e.palette_set(from(
        json!({ "sprite": id, "colors": ["#000000", "#ff0000", "#0000ff"] }),
    ))
    .unwrap();
    let lint = e.lint(from(json!({ "sprite": id }))).unwrap();
    assert!(lint["issues"].to_string().contains("off-palette"), "{lint}");
    e.color_mode_set(from(json!({ "sprite": id, "mode": "indexed" })))
        .unwrap();
    let map = e.get_pixel_map(from(json!({ "sprite": id }))).unwrap();
    assert_eq!(map["legend"]["A"], "#ff0000");
    // Palette index colors.
    e.draw_shapes(from(json!({ "sprite": id, "shapes": [
        { "type": "pixel", "x": 0, "y": 0, "color": "@2" }
    ]})))
    .unwrap();
    let map = e
        .get_pixel_map(from(json!({ "sprite": id, "width": 1, "height": 1 })))
        .unwrap();
    assert_eq!(map["legend"]["A"], "#0000ff");
    let lint = e.lint(from(json!({ "sprite": id }))).unwrap();
    assert!(
        !lint["issues"].to_string().contains("off-palette"),
        "{lint}"
    );
}

#[test]
fn lint_finds_problems() {
    let mut e = Engine::new();
    let id = new_sprite(&mut e, 5, 5);
    e.layer_add(from(json!({ "sprite": id, "name": "Layer 1" })))
        .unwrap();
    e.draw_shapes(from(json!({ "sprite": id, "layer": "0", "shapes": [
        { "type": "pixel", "x": 2, "y": 2, "color": "#ff000080" }
    ]})))
    .unwrap();
    let lint = e.lint(from(json!({ "sprite": id }))).unwrap();
    let kinds: Vec<&str> = lint["issues"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["kind"].as_str().unwrap())
        .collect();
    for k in [
        "duplicate-layer-name",
        "empty-layer",
        "semi-transparent",
        "orphan-pixel",
    ] {
        assert!(kinds.contains(&k), "{k} missing in {kinds:?}");
    }
}

#[test]
fn layer_set_and_errors() {
    let mut e = Engine::new();
    let id = new_sprite(&mut e, 2, 2);
    e.layer_add(from(json!({ "sprite": id, "name": "top" })))
        .unwrap();
    let r = e
        .layer_set(from(
            json!({ "sprite": id, "layer": "top", "move_up": false,
            "blend_mode": "multiply", "opacity": 128 }),
        ))
        .unwrap();
    assert_eq!(r["index"], 0);
    let info = e.info(&id).unwrap();
    assert_eq!(info["layers"][0]["path"], "top");
    assert_eq!(info["layers"][0]["blendMode"], "multiply");
    assert!(
        e.layer_set(from(json!({ "sprite": id, "layer": "nope" })))
            .is_err()
    );
    assert!(e.info("s999").unwrap_err().contains("no sprite"));
    assert!(
        e.tag_set(from(
            json!({ "sprite": id, "name": "t", "from": 0, "to": 5 })
        ))
        .is_err()
    );
    assert!(
        e.get_pixel_map(from(json!({ "sprite": id, "frame": 3 })))
            .is_err()
    );
}
