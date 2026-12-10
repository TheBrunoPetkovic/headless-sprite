//! Every name listed in docs/lua.md must be readable on a real object.

use hs_script::{ScriptOptions, run};

#[test]
fn documented_api_exists() {
    let doc =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/lua.md")).unwrap();
    let start = doc.find("<!-- api:start -->").unwrap();
    let end = doc.find("<!-- api:end -->").unwrap();
    let mut checks = String::new();
    let mut count = 0;
    for line in doc[start..end].lines().skip(1) {
        let Some((object, names)) = line.split_once(':') else {
            continue;
        };
        for name in names.split_whitespace() {
            checks.push_str(&format!("check({object:?}, {name:?})\n"));
            count += 1;
        }
    }
    let code = format!(
        r#"
local spr = Sprite(8, 8)
local layer1, cel1 = spr.layers[1], spr.cels[1]
spr.gridBounds = Rectangle(0, 0, 4, 4)
app.command.NewLayer{{ tilemap = true }}
local tileset = app.activeLayer.tileset
app.activeLayer = layer1
local objects = {{
  ["app"] = app, ["app.fs"] = app.fs, ["app.pixelColor"] = app.pixelColor,
  Sprite = spr, Layer = layer1, Frame = spr.frames[1], Cel = cel1,
  Image = cel1.image, Tileset = tileset, Tile = spr:newTile(tileset), Tag = spr:newTag(1, 1), Slice = spr:newSlice(Rectangle(0, 0, 2, 2)),
  Palette = spr.palettes[1], Selection = spr.selection, Color = Color(1, 2, 3),
  Point = Point(1, 2), Size = Size(1, 2), Rectangle = Rectangle(1, 2, 3, 4), Brush = Brush(2),
  ImageSpec = spr.spec, Version = app.version,
}}
local missing = {{}}
-- Fields that are legitimately nil for the objects above.
local may_be_nil = {{
  ["Frame.previous"] = true, ["Frame.next"] = true, ["Layer.layers"] = true,
  ["Slice.center"] = true, ["Slice.pivot"] = true, ["Color.index"] = true, ["Layer.tileset"] = true, ["Image.cel"] = false,
}}
local function check(object, name)
  local o = objects[object]
  if o == nil then missing[#missing + 1] = object return end
  local ok, v = pcall(function() return o[name] end)
  -- Unknown fields read as nil, so a documented name must give a value (allowed nils below).
  if not ok or (v == nil and not may_be_nil[object .. "." .. name]) then
    missing[#missing + 1] = object .. "." .. name
  end
end
{checks}
print(table.concat(missing, " "))
"#
    );
    let out = std::rc::Rc::new(std::cell::RefCell::new(String::new()));
    let sink = out.clone();
    run(
        &code,
        "api_doc.lua",
        ScriptOptions {
            out: Box::new(move |s| sink.borrow_mut().push_str(s)),
            ..ScriptOptions::default()
        },
        Vec::new(),
    )
    .unwrap();
    assert!(count > 200, "only {count} names found");
    assert_eq!(out.borrow().trim(), "", "documented but missing");
}
