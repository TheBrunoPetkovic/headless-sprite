-- Builds the demo sprites with hsprite's Lua API (no Aseprite needed):
--   hsprite -b --script-param out=demo/samples --script demo/samples/make-samples.lua
local out = app.params.out or "."

local function px(img, x, y, c) img:drawPixel(x, y, c) end

-- 1. Spinning coin: 16×16, 8 frames.
do
  local spr = Sprite(16, 16)
  spr.layers[1].name = "coin"
  for i = 2, 8 do spr:newEmptyFrame() end
  local widths = { 12, 10, 7, 3, 1, 3, 7, 10 }
  local gold, dark, light, edge = Color(247, 196, 54), Color(171, 104, 26), Color(255, 241, 150), Color(90, 50, 20)
  for f = 1, 8 do
    local cel = spr:newCel(spr.layers[1], f)
    local img = cel.image
    local w = widths[f]
    local x0 = 8 - math.floor((w + 1) / 2)
    app.useTool{ tool="filled_ellipse", color=gold, points={ Point(x0, 2), Point(x0 + w, 13) }, cel=cel }
    app.useTool{ tool="ellipse", color=edge, points={ Point(x0, 2), Point(x0 + w, 13) }, cel=cel }
    if w >= 7 then
      app.useTool{ tool="line", color=dark, points={ Point(8, 5), Point(8, 10) }, cel=cel }
      px(img, x0 + 2, 4, light); px(img, x0 + 2, 5, light); px(img, x0 + 3, 4, light)
    elseif w >= 3 then
      app.useTool{ tool="line", color=light, points={ Point(x0 + 1, 4), Point(x0 + 1, 11) }, cel=cel }
    end
    spr.frames[f].duration = 0.08
  end
  local t = spr:newTag(1, 8)
  t.name = "spin"
  spr:saveAs(out .. "/coin.aseprite")
end

-- 2. Campfire: 32×32, 6 frames, three layers (logs, fire, glow with additive blending).
do
  local spr = Sprite(32, 32)
  local logs = spr.layers[1]
  logs.name = "logs"
  local fire = spr:newLayer()
  fire.name = "fire"
  local glow = spr:newLayer()
  glow.name = "glow"
  glow.blendMode = BlendMode.ADDITION
  glow.opacity = 70
  for i = 2, 6 do spr:newEmptyFrame() end

  local bark, barkDark, ember = Color(120, 72, 40), Color(74, 42, 26), Color(255, 120, 40)
  local flame = { Color(255, 236, 140), Color(255, 180, 50), Color(236, 90, 30), Color(170, 40, 30) }
  for f = 1, 6 do
    -- Logs (same every frame, drawn per frame to keep cels simple).
    local lc = spr:newCel(logs, f)
    app.useTool{ tool="line", color=barkDark, brush=Brush(3), points={ Point(7, 27), Point(24, 22) }, cel=lc }
    app.useTool{ tool="line", color=bark, brush=Brush(3), points={ Point(7, 22), Point(24, 27) }, cel=lc }
    app.useTool{ tool="line", color=ember, points={ Point(12, 25), Point(19, 25) }, cel=lc }

    -- Flames: stacked ellipses that sway with the frame.
    local fc = spr:newCel(fire, f)
    local sway = { 0, 1, 1, 0, -1, -1 }
    local height = { 14, 16, 15, 13, 15, 16 }
    for k = 1, 4 do
      local s = sway[f] * (k - 1) // 2
      local w = 12 - (k - 1) * 3
      local h = height[f] - (k - 1) * 3
      local x0 = 16 - w // 2 + s
      app.useTool{ tool="filled_ellipse", color=flame[5 - k],
        points={ Point(x0, 24 - h), Point(x0 + w - 1, 24) }, cel=fc }
    end
    -- Sparks.
    local img = fc.image
    local sparks = { {10, 8}, {21, 6}, {14, 4}, {19, 9}, {11, 5}, {22, 10} }
    local sp = sparks[f]
    px(img, sp[1], sp[2], flame[1])
    px(img, (sp[1] + 7) % 24 + 4, (sp[2] + 3) % 10 + 2, flame[2])

    -- Glow.
    local gc = spr:newCel(glow, f)
    local r = (f % 2 == 0) and 10 or 9
    app.useTool{ tool="filled_ellipse", color=Color(140, 60, 10),
      points={ Point(16 - r, 18 - r), Point(15 + r, 17 + r) }, cel=gc }
    spr.frames[f].duration = 0.1
  end
  local t = spr:newTag(1, 6)
  t.name = "burn"
  spr:saveAs(out .. "/campfire.aseprite")
end

print("ok")
