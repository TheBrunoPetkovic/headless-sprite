//! Scripts in the style of existing Aseprite MCP servers and plug-ins.

use std::cell::RefCell;
use std::rc::Rc;

use hs_script::{OpenSprite, ScriptOptions, run};

fn tmp(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("hs-script-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Runs a script; returns (printed output, sprites).
fn lua(code: &str, sprites: Vec<OpenSprite>) -> (String, Vec<OpenSprite>) {
    let out = Rc::new(RefCell::new(String::new()));
    let sink = out.clone();
    let opts = ScriptOptions {
        out: Box::new(move |s| sink.borrow_mut().push_str(s)),
        ..ScriptOptions::default()
    };
    let r = run(code, "test.lua", opts, sprites).unwrap_or_else(|e| panic!("script failed: {e}"));
    let text = out.borrow().clone();
    (text, r)
}

fn lua_err(code: &str) -> String {
    let opts = ScriptOptions {
        out: Box::new(|_| {}),
        ..ScriptOptions::default()
    };
    run(code, "test.lua", opts, Vec::new()).unwrap_err()
}

#[test]
fn create_draw_and_save() {
    let dir = tmp("create");
    let path = dir.join("out.aseprite");
    let code = format!(
        r#"
local spr = Sprite(16, 16)
assert(app.activeSprite == spr)
assert(#spr.layers == 1 and spr.layers[1].name == "Layer 1")
assert(app.activeCel ~= nil)
app.transaction(function()
  app.useTool{{ tool="pencil", color=Color{{r=255,g=0,b=0}}, points={{Point(1,1), Point(4,1)}} }}
  app.useTool{{ tool="filled_rectangle", color=Color(0,0,255), points={{Point(2,4), Point(5,6)}} }}
  app.useTool{{ tool="paint_bucket", color=Color(0,255,0), points={{Point(10,10)}} }}
end)
local img = app.activeCel.image
print(img:getPixel(1,1) == app.pixelColor.rgba(255,0,0,255))
print(app.pixelColor.rgbaB(img:getPixel(3,5)))
print(app.pixelColor.rgbaG(img:getPixel(15,15)))
spr:saveAs("{}")
print(spr.filename)
"#,
        path.to_string_lossy().replace('\\', "/")
    );
    let (out, _) = lua(&code, Vec::new());
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines[0], "true");
    assert_eq!(lines[1], "255");
    assert_eq!(lines[2], "255");
    let saved = hs_core::Sprite::open(&path).unwrap();
    assert_eq!((saved.width, saved.height), (16, 16));
}

#[test]
fn layers_frames_tags_and_cels() {
    let code = r#"
local spr = Sprite(8, 8)
local bg = spr.layers[1]
bg.name = "bg"
local top = spr:newLayer()
top.name = "top"
top.opacity = 128
top.blendMode = BlendMode.MULTIPLY
local g = spr:newGroup()
g.name = "grp"
print(#spr.layers, spr.layers[2].name, top.stackIndex)
local f2 = spr:newFrame()
local f3 = spr:newEmptyFrame()
f2.duration = 0.25
print(#spr.frames, f2.frameNumber, spr.frames[2].duration)
local tag = spr:newTag(1, 3)
tag.name = "walk"
tag.aniDir = AniDir.PING_PONG
print(spr.tags[1].name, spr.tags[1].fromFrame.frameNumber, spr.tags[1].toFrame.frameNumber, tag.frames)
local cel = spr:newCel(top, 2)
cel.image:drawPixel(0, 0, Color(255, 255, 0))
cel.position = Point(3, 4)
print(top:cel(2).position.x, top:cel(2).position.y, top:cel(1) == nil)
local img = Image(2, 2)
img:putPixel(1, 1, app.pixelColor.rgba(1, 2, 3, 255))
local c2 = spr:newCel(bg, 3, img, Point(5, 5))
print(c2.bounds.x, c2.bounds.width, c2.image:getPixel(1, 1) == app.pixelColor.rgba(1,2,3))
spr:deleteCel(c2)
print(bg:cel(3))
spr:deleteFrame(3)
spr:deleteLayer(g)
print(#spr.frames, #spr.layers, top.isVisible, top.blendMode == BlendMode.MULTIPLY)
"#;
    let (out, _) = lua(code, Vec::new());
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines[0], "3\ttop\t2");
    assert_eq!(lines[1], "3\t2\t0.25");
    assert_eq!(lines[2], "walk\t1\t3\t3");
    assert_eq!(lines[3], "3\t4\ttrue");
    assert_eq!(lines[4], "5\t2\ttrue");
    assert_eq!(lines[5], "nil");
    assert_eq!(lines[6], "2\t2\ttrue\ttrue");
}

#[test]
fn active_sprite_from_host_and_pixels_iterator() {
    let mut s = hs_core::Sprite::new(4, 2, hs_core::ColorMode::Rgba);
    s.add_layer("only", hs_core::LayerKind::Image, None)
        .unwrap();
    s.canvas_cel_mut(0, 0).unwrap();
    let code = r#"
local spr = app.activeSprite
print(spr.filename, spr.width, spr.height, app.activeLayer.name)
local img = app.activeImage
for it in img:pixels() do
  it(app.pixelColor.rgba(it.x * 10, it.y * 10, 0, 255))
end
local n = 0
for it in img:pixels(Rectangle(1, 0, 2, 2)) do n = n + 1 end
print(n, app.pixelColor.rgbaR(img:getPixel(3, 1)), app.pixelColor.rgbaG(img:getPixel(3, 1)))
"#;
    let (out, sprites) = lua(
        code,
        vec![OpenSprite {
            sprite: s,
            filename: "in.aseprite".into(),
        }],
    );
    assert_eq!(out.lines().next().unwrap(), "in.aseprite\t4\t2\tonly");
    assert_eq!(out.lines().nth(1).unwrap(), "4\t30\t10");
    // The change is visible to the host.
    let cel = sprites[0].sprite.cel(0, 0).unwrap();
    let hs_core::CelContent::Image(img) = &cel.content else {
        panic!()
    };
    assert_eq!(&img.data[(4 + 3) * 4..(4 + 3) * 4 + 4], &[30, 10, 0, 255]);
}

#[test]
fn commands_and_color_modes() {
    let code = r#"
local spr = Sprite(4, 4)
app.useTool{ tool="filled_rectangle", color=Color(200, 10, 10), points={Point(0,0), Point(1,3)} }
app.useTool{ tool="filled_rectangle", color=Color(10, 10, 200), points={Point(2,0), Point(3,3)} }
app.command.SpriteSize{ ui=false, scale=2 }
print(spr.width, spr.height)
app.command.CanvasSize{ ui=false, left=1, top=0, right=1, bottom=2 }
print(spr.width, spr.height)
app.command.RotateCanvas{ angle=90 }
print(spr.width, spr.height)
local pal = Palette(3)
pal:setColor(0, Color(0,0,0))
pal:setColor(1, Color(200,10,10))
pal:setColor(2, Color(10,10,200))
spr:setPalette(pal)
app.command.ChangePixelFormat{ format="indexed" }
print(spr.colorMode == ColorMode.INDEXED, #spr.palettes[1])
local l2 = spr:newLayer()
app.useTool{ tool="pencil", color=Color{index=2}, points={Point(0,0)} }
app.command.FlattenLayers()
print(#spr.layers, spr.layers[1].name)
app.command.ChangePixelFormat{ format="rgb" }
app.command.AutocropSprite()
print(spr.width, spr.height)
"#;
    let (out, _) = lua(code, Vec::new());
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines[0], "8\t8");
    assert_eq!(lines[1], "10\t10");
    assert_eq!(lines[2], "10\t10");
    assert_eq!(lines[3], "true\t3");
    assert_eq!(lines[4], "1\tFlattened");
    assert_eq!(lines[5], "10\t9");
}

#[test]
fn json_params_version_and_fs() {
    let opts_params: std::collections::BTreeMap<String, String> =
        [("size".to_string(), "32".to_string())].into();
    let out = Rc::new(RefCell::new(String::new()));
    let sink = out.clone();
    let code = r#"
local t = json.decode('{"a": [1, 2, 3], "b": {"c": "d"}, "n": null}')
print(t.a[2], t.b.c, t.n)
local s = json.encode({ x = 1 })
print(s)
print(app.params.size, tonumber(app.params.size) * 2)
print(app.version >= Version("1.2.40"), app.apiVersion > 0)
print(app.fs.fileTitle("/a/b/walk.aseprite"), app.fs.fileExtension("x.png"), app.fs.joinPath("a", "b"))
local r = Rectangle(0, 0, 4, 4)
print(r:contains(Point(3, 3)), r:intersects(Rectangle(5, 5, 1, 1)), r:union(Rectangle(4, 4, 2, 2)).width)
local c = Color{ h=120, s=1, v=1 }
print(c.red, c.green, c.blue, Color(255, 0, 0) == Color{ r=255 })
"#;
    run(
        code,
        "t.lua",
        ScriptOptions {
            params: opts_params,
            out: Box::new(move |s| sink.borrow_mut().push_str(s)),
            cli: None,
        },
        Vec::new(),
    )
    .unwrap();
    let out = out.borrow().clone();
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines[0], "2\td\tnil");
    assert_eq!(lines[1], r#"{"x":1}"#);
    assert_eq!(lines[2], "32\t64");
    assert_eq!(lines[3], "true\ttrue");
    assert_eq!(
        lines[4],
        format!("walk\tpng\ta{}b", std::path::MAIN_SEPARATOR)
    );
    assert_eq!(lines[5], "true\tfalse\t6");
    assert_eq!(lines[6], "0\t255\t0\ttrue");
}

#[test]
fn errors_are_reported() {
    let e = lua_err("app.command.Undo()");
    assert!(e.contains("undo"), "{e}");
    let e = lua_err("local s = Sprite(2, 2)\napp.useTool{ tool='spray', points={Point(0,0)} }");
    assert!(e.contains("spray"), "{e}");
    let e = lua_err("error('boom')");
    assert!(e.contains("boom") && e.contains("test.lua"), "{e}");
    let e = lua_err("local s = Sprite(2, 2)\ns.layers[1]:cel(5)");
    assert!(e.contains("out of range"), "{e}");
    // app.exit() ends the script quietly.
    let (out, _) = lua("print('a')\napp.exit()\nprint('b')", Vec::new());
    assert_eq!(out, "a\n");
}

#[test]
fn linked_frames_stay_linked_when_drawing_through_cel_image() {
    let mut s = hs_core::Sprite::new(2, 1, hs_core::ColorMode::Rgba);
    s.add_layer("l", hs_core::LayerKind::Image, None).unwrap();
    s.canvas_cel_mut(0, 0).unwrap();
    s.insert_frame(1, 100, Some(0)).unwrap();
    let code = r#"
local spr = app.activeSprite
spr.layers[1]:cel(2).image:drawPixel(1, 0, Color(9, 9, 9))
print(spr.layers[1]:cel(1).image:getPixel(1, 0) == app.pixelColor.rgba(9, 9, 9))
"#;
    let (out, sprites) = lua(
        code,
        vec![OpenSprite {
            sprite: s,
            filename: "x.aseprite".into(),
        }],
    );
    assert_eq!(out.trim(), "true");
    assert_eq!(sprites[0].sprite.cel(0, 1).unwrap().linked_from, Some(0));
}

#[test]
fn layer_parent_moves_into_groups() {
    let code = r#"
local spr = Sprite(4, 4)
local g = spr:newGroup()
g.name = "body"
local arm = spr:newLayer()
arm.name = "arm"
arm.parent = g
local leg = spr:newLayer()
leg.name = "leg"
leg.parent = g
print(#spr.layers, #g.layers, g.layers[1].name, g.layers[2].name, arm.parent.name)
arm.parent = spr
print(#spr.layers, #g.layers, spr.layers[#spr.layers].name)
local ok = pcall(function() g.parent = g end)
print(ok)
"#;
    let (out, _) = lua(code, Vec::new());
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines[0], "2\t2\tarm\tleg\tbody");
    assert_eq!(lines[1], "3\t1\tarm");
    assert_eq!(lines[2], "false");
}

#[test]
fn bad_arguments_are_lua_errors_not_crashes() {
    let code = r#"
local spr = Sprite(4, 4)
local cel = spr.cels[1]
local img = cel.image
local calls = {
  function() return Image(-1, 5) end,
  function() return Image(1e9, 1e9) end,
  function() return Image(65535, 65535) end,
  function() return Sprite(65535, 65535) end,
  function() return Image{ width = 65535, height = 65535 } end,
  function() img:resize(65535, 65535) end,
  function() app.command.SpriteSize{ scale = 5000 } end,
  function() return Sprite(0, 0) end,
  function() return Sprite(70000, 1) end,
  function() return img:getPixel(1e20, -1e20) end,
  function() img:putPixel(-5, 99, Color(1, 2, 3)) end,
  function() img:putPixel(0, 0, "nonsense") end,
  function() return spr:newCel(nil) end,
  function() return spr:newCel(spr.layers[1], 99) end,
  function() spr:resize(0, 0) end,
  function() spr:resize(-3, 5) end,
  function() app.command.SpriteSize{ scale = 0 } end,
  function() app.command.CanvasSize{ left = -100 } end,
  function() spr:crop(0, 0, 0, 0) end,
  function() img:resize(0, 1) end,
  function() return Color(1e9) end,
  function() return spr.palettes[1]:getColor(-1) end,
  function() spr.palettes[1]:setColor(1000, Color(1, 1, 1)) end,
  function() app.activeFrame = 99 end,
  function() spr.frames[1].duration = -1 end,
  function() img:drawImage(img) end,
  function() cel.image = cel.image end,
  function() img:drawImage(nil) end,
  function() app.useTool{ points = {} } end,
  function() app.useTool{ tool = "pencil", points = { Point(1e9, -1e9), Point(-1e9, 1e9) } } end,
  function() app.useTool{ tool = "filled_ellipse", points = { Point(0, 0), Point(100000, 100000) } } end,
  function() spr:deleteLayer(spr.layers[1]); return spr.layers[1].name end,
  function() return cel.image:getPixel(0, 0) end,
  function() spr:newTag(5, 1) end,
  function() json.decode("{bad") end,
  function() return Rectangle{}:union(Rectangle(1, 1, 1, 1)) end,
  function() app.command.RotateCanvas{ angle = 45 } end,
  function() spr:deleteFrame(1) end,
  function() spr.layers[1].stackIndex = 1e9 end,
  function() return Version("x.y") < Version("1") end,
  function() app.activeSprite = 5 end,
  function() spr:saveAs("/nonexistent-dir-hs/\0bad.aseprite") end,
}
local errors = 0
for i, f in ipairs(calls) do
  local ok = pcall(f)
  if not ok then errors = errors + 1 end
end
print(#calls, errors)
"#;
    let (out, _) = lua(code, Vec::new());
    let mut parts = out.split_whitespace();
    let total: usize = parts.next().unwrap().parse().unwrap();
    let errors: usize = parts.next().unwrap().parse().unwrap();
    assert!(total > 30);
    assert!(errors >= 15, "{out}");
}

#[test]
fn tilemap_layers_tilesets_and_tiles() {
    let dir = tmp("tilemap");
    let path = dir.join("map.aseprite");
    let code = format!(
        r#"
        local spr = Sprite(32, 32)
        spr.gridBounds = Rectangle(0, 0, 8, 8)
        app.command.NewLayer{{ tilemap = true }}
        local map = app.activeLayer
        map.name = "Map"
        assert(map.isTilemap and not map.isImage)
        local ts = map.tileset
        assert(#ts == 1, "tile 0 is the empty tile")
        local tile = spr:newTile(ts)
        assert(tile.index == 1 and #ts == 2)
        local img = tile.image:clone()
        img:drawPixel(1, 1, Color(255, 0, 0))
        tile.image = img
        local tiles = Image(4, 4, ColorMode.TILEMAP)
        assert(tiles.colorMode == ColorMode.TILEMAP)
        tiles:putPixel(2, 1, app.pixelColor.tile(1, 0))
        local cel = spr:newCel(map, 1, tiles, Point(0, 0))
        assert(cel.image.width == 4 and cel.image.height == 4)
        assert(app.pixelColor.tileI(cel.image:getPixel(2, 1)) == 1)
        -- Editing the cel image in place writes tile values back.
        cel.image:putPixel(0, 0, 1)
        spr:saveAs("{}")
        local back = app.open("{}")
        local l = back.layers[2]
        assert(l.isTilemap and #l.tileset == 2)
        assert(app.pixelColor.tileI(l:cel(1).image:getPixel(0, 0)) == 1)
        print(l.tileset:tile(1).image:getPixel(1, 1))
        local ok = pcall(function() l:cel(1).image = Image(4, 4) end)
        assert(not ok, "a tilemap cel needs a tilemap image")
        "#,
        path.to_string_lossy().replace('\\', "/"),
        path.to_string_lossy().replace('\\', "/")
    );
    let (out, _) = lua(&code, Vec::new());
    assert_eq!(out.trim(), "4278190335");
    let s = hs_core::Sprite::open(&path).unwrap();
    let flat = hs_render::render_frame(&s, 0, &hs_render::RenderOptions::default());
    // Tile 1 is drawn at map cells (2,1) and (0,0): its red pixel lands at (17,9) and (1,1).
    let red = hs_core::Rgba::new(255, 0, 0, 255);
    assert_eq!(flat.get(17, 9), red);
    assert_eq!(flat.get(1, 1), red);
    assert_eq!(flat.get(9, 9).a, 0);
}

#[test]
fn filters_and_inside_outline() {
    let code = r#"
        local spr = Sprite(8, 8)
        local function fill()
            local img = Image(8, 8)
            img:drawPixel(0, 0, Color(0, 0, 0, 0))
            for y = 2, 5 do for x = 2, 5 do img:drawPixel(x, y, Color(200, 0, 0)) end end
            app.activeCel.image = img
        end
        fill()
        app.command.Outline{ ui = false, color = Color(0, 255, 0), place = "inside", matrix = "circle" }
        local img = app.activeCel.image
        local function px(x, y)
            local v = img:getPixel(x - app.activeCel.position.x, y - app.activeCel.position.y)
            local pc = app.pixelColor
            return pc.rgbaR(v) .. "," .. pc.rgbaG(v) .. "," .. pc.rgbaB(v)
        end
        print(px(2, 3), px(3, 3))
        fill()
        spr.selection = Selection(Rectangle(0, 0, 4, 8))
        app.command.HueSaturation{ ui = false, hue = 120, saturation = 0, lightness = 0, alpha = 0 }
        img = app.activeCel.image
        print(px(3, 3), px(4, 3))
        spr.selection:deselect()
        app.command.BrightnessContrast{ ui = false, brightness = 100, contrast = 0 }
        img = app.activeCel.image
        print(px(4, 3))
        fill()
        app.command.ConvolutionMatrix{ ui = false, fromResource = "blur-3x3" }
        img = app.activeCel.image
        print(px(3, 3), px(2, 2))
        local ok, err = pcall(function() app.command.ConvolutionMatrix{ fromResource = "nope" } end)
        print(ok, tostring(err):find("unknown matrix") ~= nil)
    "#;
    let (out, _) = lua(code, Vec::new());
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(
        lines[0], "0,255,0\t200,0,0",
        "inside outline recolors only the edge"
    );
    assert_eq!(
        lines[1], "0,200,0\t200,0,0",
        "hue shift stays inside the selection"
    );
    assert_eq!(lines[2], "255,255,255");
    // A flat area stays flat under blur, and transparent neighbours don't darken the edge.
    assert_eq!(lines[3], "200,0,0\t200,0,0");
    assert_eq!(lines[4], "false\ttrue");
}
