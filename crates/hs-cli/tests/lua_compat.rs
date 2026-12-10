//! Workflows in the style of existing Aseprite MCP servers: each step is a separate
//! `hsprite --batch [file] --script step.lua` run, exactly as those servers call Aseprite.

use std::path::{Path, PathBuf};
use std::process::Command;

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("hs-luacompat-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Runs a script (optionally with a file opened first); returns stdout.
fn step(dir: &Path, file: Option<&Path>, script: &str) -> String {
    let lua = dir.join("step.lua");
    std::fs::write(&lua, script).unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_hsprite"));
    cmd.arg("--batch");
    if let Some(f) = file {
        cmd.arg(f);
    }
    let out = cmd.arg("--script").arg(&lua).output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(out.status.success(), "script failed:\n{script}\n{stderr}");
    assert!(!stdout.contains("ERROR:"), "{stdout}");
    stdout
}

fn lua_path(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

fn pixel(path: &Path, x: u32, y: u32) -> [u8; 4] {
    let img = hs_export_read(path);
    let i = ((y * img.0 + x) * 4) as usize;
    [img.1[i], img.1[i + 1], img.1[i + 2], img.1[i + 3]]
}

fn hs_export_read(path: &Path) -> (u32, Vec<u8>) {
    let dec = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).unwrap()));
    let mut r = dec.read_info().unwrap();
    let mut buf = vec![0; r.output_buffer_size().unwrap()];
    let info = r.next_frame(&mut buf).unwrap();
    assert_eq!(
        info.color_type,
        png::ColorType::Rgba,
        "test expects RGBA PNGs"
    );
    (info.width, buf)
}

const FIND_LAYER: &str = r#"
local function find_layer(spr, path)
  local function search(layers, name)
    for _, l in ipairs(layers) do
      if l.name == name then return l end
      if l.isGroup then
        local r = search(l.layers, name)
        if r then return r end
      end
    end
  end
  return search(spr.layers, path)
end
"#;

#[test]
fn canvas_layers_drawing_frames_and_export() {
    let dir = tmp("flow");
    let file = dir.join("hero.aseprite");
    let f = lua_path(&file);

    step(
        &dir,
        None,
        &format!("local spr = Sprite(32, 32)\nspr:saveAs(\"{f}\")\nprint(\"OK\")"),
    );
    step(
        &dir,
        Some(&file),
        &format!(
            r#"{FIND_LAYER}
local spr = app.activeSprite
if not spr then print("ERROR:No active sprite") return end
app.transaction(function()
  local grp = spr:newGroup()
  grp.name = "char"
  local lyr = spr:newLayer()
  lyr.name = "body"
  lyr.parent = grp
end)
spr:saveAs(spr.filename)
print("OK")"#
        ),
    );
    // Draw a rectangle with useTool on a named layer.
    step(
        &dir,
        Some(&file),
        &format!(
            r#"{FIND_LAYER}
local spr = app.activeSprite
local layer = find_layer(spr, "body")
if not layer then print("ERROR:Layer not found") return end
app.activeLayer = layer
app.activeFrame = spr.frames[1]
app.transaction(function()
  app.useTool{{ tool="filled_rectangle", color=Color{{r=208, g=70, b=72, a=255}},
    points={{Point(8, 8), Point(23, 23)}} }}
end)
spr:saveAs(spr.filename)
print("OK")"#
        ),
    );
    // Pixel-level drawing through cel images, the most common pattern.
    step(
        &dir,
        Some(&file),
        &format!(
            r#"{FIND_LAYER}
local spr = app.activeSprite
local layer = find_layer(spr, "body")
local cel = layer:cel(1)
if not cel then cel = spr:newCel(layer, 1) end
local img = cel.image:clone()
local pos = cel.position
local function px(x, y, c)
  img:drawPixel(x - pos.x, y - pos.y, c)
end
app.transaction(function()
  px(10, 10, Color(255, 255, 255))
  px(11, 10, Color(0, 0, 0))
  cel.image = img
end)
spr:saveAs(spr.filename)
print("OK")"#
        ),
    );
    // Frames and a tag.
    step(
        &dir,
        Some(&file),
        r#"local spr = app.activeSprite
app.transaction(function()
  spr:newFrame()
  spr:newFrame()
  local t = spr:newTag(1, 3)
  t.name = "idle"
  for i, fr in ipairs(spr.frames) do fr.duration = 0.15 end
end)
spr:saveAs(spr.filename)
print("OK")"#,
    );
    // Info, the way servers read sprites back.
    let info = step(
        &dir,
        Some(&file),
        r#"local spr = app.activeSprite
local function dump(layers, depth)
  for _, l in ipairs(layers) do
    print(string.rep(" ", depth) .. l.name .. (l.isGroup and "/" or ""))
    if l.isGroup then dump(l.layers, depth + 1) end
  end
end
print(spr.width .. "x" .. spr.height, #spr.frames, spr.colorMode == ColorMode.RGB)
dump(spr.layers, 0)
for _, t in ipairs(spr.tags) do print(t.name, t.fromFrame.frameNumber, t.toFrame.frameNumber) end
print(spr.frames[2].duration)"#,
    );
    assert_eq!(
        info,
        "32x32\t3\ttrue\nLayer 1\nchar/\n body\nidle\t1\t3\n0.15\n"
    );
    // Export: a frame as PNG and a sheet, through the same exporters as the CLI.
    let png = dir.join("hero.png");
    let sheet = dir.join("sheet.png");
    let data = dir.join("sheet.json");
    step(
        &dir,
        Some(&file),
        &format!(
            r#"local spr = app.activeSprite
local copy = Sprite(spr)
while #copy.frames > 1 do copy:deleteFrame(#copy.frames) end
copy:saveCopyAs("{}")
app.activeSprite = spr
app.command.ExportSpriteSheet{{ ui=false, askOverwrite=false, type=SpriteSheetType.ROWS, columns=2,
  textureFilename="{}", dataFilename="{}", dataFormat=SpriteSheetDataFormat.JSON_HASH }}
print("OK")"#,
            lua_path(&png),
            lua_path(&sheet),
            lua_path(&data)
        ),
    );
    assert_eq!(pixel(&png, 8, 8), [208, 70, 72, 255]);
    assert_eq!(pixel(&png, 10, 10), [255, 255, 255, 255]);
    assert_eq!(pixel(&png, 11, 10), [0, 0, 0, 255]);
    assert_eq!(pixel(&png, 7, 7), [0, 0, 0, 0]);
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&data).unwrap()).unwrap();
    assert_eq!(json["meta"]["size"]["w"], 64);
    assert_eq!(json["meta"]["size"]["h"], 64);
    assert_eq!(json["frames"].as_object().unwrap().len(), 3);
    assert_eq!(json["meta"]["frameTags"][0]["name"], "idle");
    // Frame 2 (a copy made by newFrame) has the same pixels.
    assert_eq!(pixel(&sheet, 32 + 8, 8), [208, 70, 72, 255]);
}

#[test]
fn palette_and_pixel_reads() {
    let dir = tmp("pal");
    let file = dir.join("p.aseprite");
    let f = lua_path(&file);
    step(
        &dir,
        None,
        &format!(
            r#"local spr = Sprite(4, 4, ColorMode.INDEXED)
local pal = Palette(4)
pal:setColor(0, Color{{r=0, g=0, b=0, a=0}})
pal:setColor(1, Color(255, 0, 0))
pal:setColor(2, Color(0, 255, 0))
pal:setColor(3, Color(0, 0, 255))
spr:setPalette(pal)
local img = spr.cels[1].image
img:putPixel(0, 0, 1)
img:putPixel(1, 0, 2)
img:putPixel(2, 0, Color{{index=3}})
spr:saveAs("{f}")
print("OK")"#
        ),
    );
    let out = step(
        &dir,
        Some(&file),
        r#"local spr = app.activeSprite
local pal = spr.palettes[1]
local cel = spr.layers[1]:cel(1)
local img = cel.image
local row = {}
local pos = cel.position
for x = 0, spr.width - 1 do
  local v = 0
  local ix, iy = x - pos.x, 0 - pos.y
  if ix >= 0 and iy >= 0 and ix < img.width and iy < img.height then v = img:getPixel(ix, iy) end
  local c = pal:getColor(v)
  row[#row + 1] = string.format("%d:%02x%02x%02x", v, c.red, c.green, c.blue)
end
print(#pal, table.concat(row, " "))"#,
    );
    assert_eq!(out.trim(), "4\t1:ff0000 2:00ff00 3:0000ff 0:000000");
}
