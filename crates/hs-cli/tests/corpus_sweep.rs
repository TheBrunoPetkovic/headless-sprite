//! Every corpus file through the main code paths: info, sheets, saving edited copies, and Lua.

use std::path::{Path, PathBuf};
use std::process::Command;

fn corpus_files() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus");
    let mut out = Vec::new();
    let mut stack = vec![root];
    while let Some(dir) = stack.pop() {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|e| e == "aseprite" || e == "ase") {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

fn hsprite(args: &[&str]) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_hsprite"))
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "hsprite {args:?} failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn render(path: &Path, frame: usize) -> hs_render::RgbaImage {
    let s = hs_core::Sprite::open(path).unwrap();
    hs_render::render_frame(&s, frame, &hs_render::RenderOptions::default())
}

#[test]
fn every_corpus_file_survives_every_path() {
    let files = corpus_files();
    assert!(files.len() >= 50, "{}", files.len());
    let dir = std::env::temp_dir().join(format!("hs-sweep-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join("walk.lua");
    std::fs::write(
        &script,
        r#"
local spr = app.activeSprite
local n = 0
local function walk(layers)
  for _, l in ipairs(layers) do
    local _ = l.name, l.opacity, l.blendMode, l.isVisible, l.stackIndex, l.parent
    if l.isGroup then walk(l.layers) end
    for _, cel in ipairs(l.cels) do
      if l.isImage then
        local img = cel.image
        for it in img:pixels() do n = n + (it() ~= 0 and 1 or 0) end
      end
    end
  end
end
walk(spr.layers)
for _, t in ipairs(spr.tags) do local _ = t.name, t.fromFrame, t.toFrame, t.aniDir end
for _, s in ipairs(spr.slices) do local _ = s.name, s.bounds, s.center, s.pivot end
for _, f in ipairs(spr.frames) do local _ = f.duration end
print(spr.width, spr.height, #spr.frames, n)
spr:saveAs(app.params.out)
"#,
    )
    .unwrap();

    for (i, f) in files.iter().enumerate() {
        let src = f.to_str().unwrap();
        let name = f.file_name().unwrap().to_string_lossy();
        let sprite = hs_core::Sprite::open(f).unwrap();
        let frames = sprite.frames.len();

        // info, both ways.
        let info = hsprite(&["info", src, "--json"]);
        let v: serde_json::Value = serde_json::from_str(&info).unwrap();
        assert_eq!(v["width"], sprite.width, "{name}");

        // Sheet with every list, split by layers.
        let sheet = dir.join(format!("{i}.png"));
        let data = dir.join(format!("{i}.json"));
        hsprite(&[
            "-b",
            "--list-layers",
            "--list-tags",
            "--list-slices",
            "--split-layers",
            src,
            "--sheet",
            sheet.to_str().unwrap(),
            "--data",
            data.to_str().unwrap(),
            "--sheet-pack",
            "--trim",
        ]);
        let _: serde_json::Value = serde_json::from_slice(&std::fs::read(&data).unwrap()).unwrap();

        // An edited copy (scaled ×2) renders as the original scaled ×2.
        let scaled = dir.join(format!("{i}-x2.aseprite"));
        hsprite(&[
            "-b",
            src,
            "--scale",
            "2",
            "--save-as",
            scaled.to_str().unwrap(),
        ]);
        for frame in 0..frames.min(3) {
            assert_eq!(
                render(&scaled, frame),
                render(f, frame).scale(2.0),
                "{name} frame {frame}: scaled copy differs"
            );
        }

        // Lua walks everything and saves; the saved file renders the same.
        let out = dir.join(format!("{i}-lua.aseprite"));
        let printed = hsprite(&[
            "-b",
            src,
            "--script-param",
            &format!("out={}", out.to_str().unwrap()),
            "--script",
            script.to_str().unwrap(),
        ]);
        assert!(printed.starts_with(&format!("{}\t{}\t{frames}\t", sprite.width, sprite.height)));
        for frame in 0..frames.min(3) {
            assert_eq!(
                render(&out, frame),
                render(f, frame),
                "{name} frame {frame}: Lua save"
            );
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}
