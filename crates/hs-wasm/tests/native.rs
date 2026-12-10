//! The bindings also work natively (success paths; errors need a JS host).

use hs_wasm::Sprite;

fn corpus(name: &str) -> Vec<u8> {
    std::fs::read(format!(
        "{}/../../corpus/third-party/aseprite-test-data/1.2.25/_src/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
}

#[test]
fn info_render_sheet_roundtrip() {
    let dir = format!(
        "{}/../../corpus/third-party/aseprite-test-data/1.2.25/_src",
        env!("CARGO_MANIFEST_DIR")
    );
    let name = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".aseprite"))
        .min()
        .unwrap();
    let s = Sprite::new(&corpus(&name)).unwrap_or_else(|_| panic!("load {name}"));
    let info: serde_json::Value = serde_json::from_str(&s.info()).unwrap();
    assert_eq!(info["width"], s.width());
    assert_eq!(info["frames"].as_array().unwrap().len(), s.frame_count());
    let rgba = s.render_rgba(0).unwrap_or_else(|_| panic!("render"));
    assert_eq!(rgba.len() as u32, s.width() * s.height() * 4);
    let png = s.render_png(0, Some(2.0)).unwrap_or_else(|_| panic!("png"));
    assert_eq!(&png[1..4], b"PNG");
    let sheet = s
        .sheet(
            Some("rows".into()),
            Some(2),
            Some(true),
            Some("hero".into()),
        )
        .unwrap_or_else(|_| panic!("sheet"));
    let json: serde_json::Value = serde_json::from_str(&sheet.json()).unwrap();
    assert_eq!(json["frames"].as_array().unwrap().len(), s.frame_count());
    let layer = s
        .render_layer_rgba(0, 0)
        .unwrap_or_else(|_| panic!("layer"));
    assert_eq!(layer.len(), rgba.len());
    let bytes = s.to_aseprite().unwrap_or_else(|_| panic!("save"));
    let again = Sprite::new(&bytes).unwrap_or_else(|_| panic!("reload"));
    assert_eq!(again.info(), s.info());
}
