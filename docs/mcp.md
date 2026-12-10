# MCP server

`hsprite mcp` runs a [Model Context Protocol](https://modelcontextprotocol.io) server on
stdin/stdout. AI agents use it to create, draw, inspect and export pixel art and `.aseprite`
files — no Aseprite install, no GUI.

## Setup

Claude Code:

```sh
claude mcp add hsprite -- hsprite mcp
```

Codex CLI (`~/.codex/config.toml`):

```toml
[mcp_servers.hsprite]
command = "hsprite"
args = ["mcp"]
```

Cursor, Claude Desktop and other clients (`mcpServers` JSON):

```json
{ "mcpServers": { "hsprite": { "command": "hsprite", "args": ["mcp"] } } }
```

## Tools

| Tool | What it does |
|------|--------------|
| `sprite_new` | New sprite: size, color mode, frames, frame duration, palette, background |
| `sprite_open` / `sprite_save` / `sprite_close` / `sprite_list` / `sprite_info` | Documents |
| `layer_add` / `layer_set` | Add layers and groups; rename, hide, opacity, blend mode, move, remove |
| `frame_add` / `frame_set` | Add frames (optionally linked copies), durations, remove |
| `tag_set` | Create, replace or remove animation tags |
| `draw_pixel_map` | Draw from a text pixel map (see below) |
| `get_pixel_map` | Read pixels as a text pixel map |
| `draw_shapes` | `pixel`, `line`, `rect`, `ellipse`, `fill`, `replace`, `outline`, `clear` |
| `palette_set` | Palette from colors, a file (`.gpl` `.pal` `.hex` `.png` `.aseprite`) or the sprite's colors |
| `color_mode_set` | Convert to rgb / grayscale / indexed, with optional ordered dithering |
| `render_preview` | Returns the rendered frame as a PNG image, zoomed, on a checkerboard |
| `export` | PNG, numbered PNG sequence, sprite sheet + Aseprite JSON, GIF, APNG, `.aseprite` |
| `lint` | Empty layers/frames, duplicate names, off-canvas cels, semi-transparent, off-palette and isolated pixels, bad tags |
| `diff` | Pixel differences against another sprite or a `.aseprite`/`.png` file |

Frames and layer indices are 0-based. Layers can be given by index, name or path (`group/layer`).
Colors are `#rgb`, `#rrggbb`, `#rrggbbaa`, `transparent`, or `@N` for palette index N.

## Pixel maps

`draw_pixel_map` and `get_pixel_map` use the same format: one string per row, one character per
pixel, plus a legend from characters to colors.

```json
{
  "sprite": "s1", "x": 4, "y": 2,
  "rows": [
    ".##.",
    "#oo#",
    ".##."
  ],
  "legend": { "#": "#222034", "o": "#df7126" }
}
```

* When drawing, `.` and space leave pixels unchanged; map a character to `transparent` to erase.
  Characters that are not in the legend are an error, and nothing is drawn.
* When reading, `.` is transparent and colors get letters in order of appearance (`A`, `B`, …).
  Without `layer` the rendered frame is read; at most 128×128 pixels per call.

## Demo

[`examples/mcp-demo.py`](../examples/mcp-demo.py) talks to `hsprite mcp` over JSON-RPC like an
agent would: it creates a 16×16 sprite with a palette, draws a slime with ellipses, outlines and
a pixel map on four frames, adds a shadow layer and a tag, lints it, and exports
[`demo/slime.gif`](demo/slime.gif), a sprite sheet with JSON, and `slime.aseprite`.

![slime](demo/slime.gif)

## Under another Aseprite MCP server

Servers that run the `aseprite` binary (`aseprite -b --script …`) usually read its location from
`ASEPRITE_PATH`. Set it to `hsprite` in the server's environment and it runs without Aseprite:

```json
{
  "mcpServers": {
    "aseprite": {
      "command": "…the server's own command…",
      "env": { "ASEPRITE_PATH": "/path/to/hsprite" }
    }
  }
}
```

Tested servers and the known differences are in
[ADR 0005](decisions/0005-mcp-server-compat.md).
