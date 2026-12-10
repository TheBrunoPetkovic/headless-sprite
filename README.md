<h3 align="center">
  <a href="https://thebrunopetkovic.github.io/headless-sprite/">Website and live demo: thebrunopetkovic.github.io/headless-sprite</a>
</h3>

<p align="center">
  <a href="https://thebrunopetkovic.github.io/headless-sprite/"><img src="demo/social.png" alt="headless-sprite: let your agents create the sprites" width="720"></a>
</p>

<p align="center">
  <a href="docs/mcp.md">MCP server</a> ·
  <a href="docs/lua.md">Lua API</a> ·
  <a href="ROADMAP.md">Roadmap</a>
  <br><br>
  <a href="https://thebrunopetkovic.github.io/headless-sprite/"><img src="https://img.shields.io/badge/website-live%20demo-ff9f2e" alt="Website: live demo"></a>
  <a href="https://github.com/TheBrunoPetkovic/headless-sprite/actions/workflows/ci.yml"><img src="https://github.com/TheBrunoPetkovic/headless-sprite/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <img src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue" alt="License: MIT OR Apache-2.0">
</p>

# headless-sprite

**Let your agents create the sprites.** headless-sprite is a pixel-art engine for AI agents and
scripts: they draw, animate, check and export real `.aseprite` files without an editor window.
One small Rust binary, `hsprite`.

- **Engine for existing Aseprite MCP servers.** Servers that drive the `aseprite` binary run
  unchanged when `ASEPRITE_PATH` points at `hsprite`, on machines without Aseprite.
  [Tested servers](#run-aseprite-mcp-servers-without-aseprite).
- **Its own MCP server for AI agents.** Agents draw with text pixel maps and shapes, look at a rendered
  preview, lint their work and export it. `claude mcp add hsprite -- hsprite mcp`
- **CLI for pipelines.** Sprite sheets with JSON, PNG, GIF and APNG, layers, tags, slices,
  palettes and color modes. Compatible with `aseprite -b` build scripts.
- **Lua scripting.** `--script` runs Lua written against the familiar Aseprite scripting API
  (`app`, `Sprite`, `Layer`, `Cel`, `Image`, `app.useTool`, `app.command`, `json`, …).
- **Python and WebAssembly.** `import headless_sprite`, or render sprites in the browser with no
  server. [The website](https://thebrunopetkovic.github.io/headless-sprite/) runs on it.

> **Status: preview.** Everything above works and is tested on Linux, macOS and Windows, but there
> is no release yet: install from source. See [what has been verified](#compatibility).

## Run Aseprite MCP servers without Aseprite

Most Aseprite MCP servers work by calling `aseprite -b --script …` and need a licensed Aseprite
installed wherever the agent runs. Point them at `hsprite` instead:

```jsonc
// in your MCP client config, next to the server's own command
"env": { "ASEPRITE_PATH": "/path/to/hsprite" }          // `which hsprite` prints the path
```

We check this by running each server's own tests (or every tool, when the tests mock Aseprite)
with `hsprite` in place of Aseprite:

| Server | What ran | Result |
|---|---|---|
| [diivi/aseprite-mcp](https://github.com/diivi/aseprite-mcp) | its test suite | 181 of 182 passed, 1 skipped (needs a TrueType font) |
| [rkdfx/aseprite-mcp](https://github.com/rkdfx/aseprite-mcp) | every tool, with pixel checks | 20 of 20 |

Filters (`HueSaturation`, `BrightnessContrast`, `ConvolutionMatrix`) and JPEG output are our own
implementations and are close to Aseprite's but not pixel-identical. Details and the choices we
could not verify without Aseprite: [ADR 0005](docs/decisions/0005-mcp-server-compat.md). If a
server you use fails, please open an issue with the script it sent.

## Why

Pixel art lives in editors made for a mouse and a keyboard. Agents and build scripts have neither.
`hsprite` gives them the whole workflow (create, draw, look, fix, export) from a binary that runs
anywhere: your laptop, a CI runner, a server, or a browser tab. The files stay standard
`.aseprite` files, so an artist can pick up where the agent left off.

## Install

```sh
cargo install --git https://github.com/TheBrunoPetkovic/headless-sprite hs-cli
```

This needs a [Rust toolchain](https://rustup.rs) and installs the `hsprite` command. Pre-built
binaries, `pip install` and npm packages are planned.

## AI agents (MCP)

```sh
claude mcp add hsprite -- hsprite mcp                    # Claude Code
hsprite mcp --allow-scripts                              # also expose run_lua
```

Tools: `sprite_new`, `sprite_open`, `sprite_save`, `layer_add`, `layer_set`, `frame_add`,
`frame_set`, `tag_set`, `draw_pixel_map`, `get_pixel_map`, `draw_shapes`, `palette_set`,
`color_mode_set`, `render_preview` (returns an image), `export`, `lint`, `diff`, `run_lua`.
Setup for Codex, Cursor and Claude Desktop is in [docs/mcp.md](docs/mcp.md).

<img src="docs/demo/slime.gif" alt="A slime drawn and animated through the MCP tools" width="128">

## Command line

```sh
hsprite info hero.aseprite                       # layers, frames, tags, slices (--json too)
hsprite render hero.aseprite -o hero.gif --scale 4
hsprite sheet art/*.aseprite -o atlas.png --data atlas.json --trim --padding 1

# aseprite -b compatible
hsprite -b hero.aseprite --sheet hero.png --data hero.json --format json-array --list-tags
hsprite -b --split-tags hero.aseprite --scale 8 --save-as "{tag}.gif"
hsprite -b hero.aseprite --palette db16.gpl --color-mode indexed --save-as hero-16.aseprite
hsprite -b hero.aseprite --script-param size=32 --script outline.lua --save-as out.png
```

<details>
<summary>Supported <code>aseprite -b</code> options</summary>

`--save-as` (PNG, GIF, APNG, JPEG, `.aseprite`), `--sheet`, `--data`, `--format`, `--sheet-type`,
`--sheet-pack`, `--sheet-width/height/columns/rows`, `--border-padding`, `--shape-padding`,
`--inner-padding`, `--trim`, `--trim-sprite`, `--trim-by-grid`, `--extrude`, `--merge-duplicates`,
`--ignore-empty`, `--split-layers`, `--split-tags`, `--split-slices`, `--split-grid`, `--crop`,
`--slice`, `--scale`, `--layer`, `--ignore-layer`, `--all-layers`, `--tag`, `--frame-range`,
`--oneframe`, `--filename-format`, `--tagname-format`, `--list-layers`,
`--list-layer-hierarchy`, `--list-tags`, `--list-slices`, `--palette`, `--color-mode`,
`--dithering-algorithm`, `--dithering-matrix`, `--script`, `--script-param`, `--export-tileset`.

Options that are not implemented fail with a clear message; `hsprite --help` lists everything.
</details>

## Lua, Python, browser

```lua
-- hsprite -b --script coin.lua
local spr = Sprite(16, 16)
app.useTool{ tool="filled_ellipse", color=Color(247, 196, 54), points={ Point(2, 2), Point(13, 13) } }
spr:saveAs("coin.aseprite")
```

Tools that generate Aseprite Lua can point `ASEPRITE_PATH` at `hsprite`, as long as their scripts
stay within [the supported API](docs/lua.md) (layers, cels, images, tilemaps, `app.useTool`, the
common `app.command`s and filters).

```python
import headless_sprite as hs                     # crates/hs-py, built with maturin
s = hs.Sprite.open("hero.aseprite")
open("hero.png", "wb").write(s.render_png(0, scale=4))
```

```js
import init, { Sprite } from "./pkg/hs_wasm.js"; // crates/hs-wasm, built with wasm-bindgen
await init();
const png = new Sprite(bytes).renderPng(0, 4);
```

## Compatibility

Output is compared with real Aseprite output, pixel by pixel and JSON field by field
([corpus](corpus/README.md)):

| | |
|---|---|
| ✅ | All frames of Aseprite 1.2.25's own test files render pixel-identically (RGBA, grayscale, indexed, groups, hidden layers, linked cels). |
| ✅ | Sprite sheets and JSON (`--sheet --data`, hash and array, tags, layers, slices) match Aseprite's output for the same files. |
| ✅ | All 19 sprites from Aseprite's test suite load and render, including tilemaps. |
| ✅ | Existing Aseprite MCP servers run on `hsprite` ([results](#run-aseprite-mcp-servers-without-aseprite)). |
| ⏳ | Blend modes, layer opacity, z-index, tile flips, `--export-tileset`, filters and JPEG are implemented but not yet compared with Aseprite. `corpus/regen.sh` produces the reference output with a real Aseprite; contributions welcome. |

Damaged or hostile files are rejected with an error instead of crashing; every test run fuzzes
thousands of corrupted sprites ([details](docs/decisions/0004-robustness.md)).

## Project layout

| Crate | What it does |
|---|---|
| `hs-core` | Document model, editing, palettes and color modes; reads and writes `.aseprite` |
| `hs-render` | Deterministic compositor: 19 blend modes, opacity, groups, z-index, indexed color, tilemaps |
| `hs-export` | PNG, GIF, APNG, sprite-sheet layout, Aseprite-format JSON, file-name templates |
| `hs-draw` | Pixels, lines, rectangles, ellipses, bucket fill, outline, color replace, filters |
| `hs-cli` | The `hsprite` binary (also usable as a library) |
| `hs-mcp` | MCP server |
| `hs-script` | Lua 5.4 with a subset of Aseprite's scripting API |
| `hs-wasm`, `hs-py` | WebAssembly and Python bindings |

```sh
cargo test --workspace
```

The website lives in [`demo/`](demo/) and is deployed to GitHub Pages on every push.

## Clean room and trademarks

headless-sprite is an independent implementation written from Aseprite's public file-format
specification, its public documentation and black-box testing, never its source code
([CLEANROOM.md](CLEANROOM.md)). It is not affiliated with or endorsed by Igara Studio. Aseprite is
a trademark of Igara Studio. If you make pixel art, [buy Aseprite](https://www.aseprite.org).

## License

MIT or Apache-2.0, at your option.
