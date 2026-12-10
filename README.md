# headless-sprite *(working name)*

A headless pixel-art engine that reads `.aseprite` files, renders them exactly like Aseprite, and
exports them — as a single small Rust binary (`hsprite`), with no Aseprite installation required.
It also comes with an MCP server for AI agents, Lua scripting (Aseprite API subset), and Python
and WebAssembly bindings.

> **Status: early development.** Reading, rendering, PNG/GIF/APNG export, sprite sheets with
> Aseprite-compatible JSON, writing `.aseprite`, palettes, color-mode conversion, an MCP server,
> Lua scripts (Aseprite API subset), Python and WebAssembly bindings work. Not released yet.
> See [ROADMAP.md](ROADMAP.md) and [PLAN.md](PLAN.md).

**[Try it in the browser →](https://thebrunopetkovic.github.io/headless-sprite/)** Open, play and export `.aseprite`
files with the WebAssembly build; nothing is uploaded.

## Why

Every tool that automates `.aseprite` files today — game build pipelines and the many pixel-art
MCP servers — shells out to a locally installed Aseprite in batch mode, which needs a license or a
self-compiled build on every machine and CI runner. `hsprite` aims to be a drop-in replacement for
`aseprite -b`, in one ~1 MB binary that runs anywhere.

## Quick start

```sh
cargo install --path crates/hs-cli      # installs `hsprite`

hsprite info hero.aseprite              # layers, frames, tags, slices
hsprite info hero.aseprite --json

hsprite render hero.aseprite -o hero.png --scale 4
hsprite render hero.aseprite -o walk_{frame01}.png --tag walk

# sprite sheet + JSON for a game engine (packed, trimmed, tags/layers/slices in the JSON)
hsprite sheet art/*.aseprite -o atlas.png --data atlas.json --trim --padding 1

# aseprite -b compatible (options are processed left to right, like Aseprite)
hsprite -b hero.aseprite --sheet hero.png --data hero.json --format json-array --list-tags
hsprite -b hero.aseprite --scale 2 --save-as out/hero.png        # hero1.png, hero2.png, …
hsprite -b hero.aseprite --save-as hero.gif
hsprite -b --split-layers hero.aseprite --save-as {layer}-{frame}.png
hsprite -b --list-layers --list-tags hero.aseprite
```

Implemented `aseprite -b` options: `--save-as` (PNG, GIF, APNG, `.aseprite`), `--sheet`,
`--data`, `--format`, `--sheet-type`, `--sheet-pack`, `--sheet-width/height/columns/rows`,
`--border-padding`, `--shape-padding`, `--inner-padding`, `--trim`, `--trim-sprite`,
`--extrude`, `--merge-duplicates`, `--ignore-empty`, `--split-layers`, `--split-tags`,
`--split-slices`, `--crop`, `--slice`, `--scale`, `--layer`, `--ignore-layer`, `--all-layers`,
`--tag`, `--frame-range`, `--oneframe`, `--filename-format`, `--tagname-format`,
`--split-grid`, `--trim-by-grid`, `--palette`, `--color-mode`, `--dithering-algorithm`,
`--dithering-matrix`, `--script`, `--script-param`, `--export-tileset`, `--list-layers`,
`--list-layer-hierarchy`, `--list-tags`, `--list-slices`. Options that are not implemented yet
fail with a clear message that names the milestone (`hsprite --help` lists everything).

## For AI agents (MCP)

```sh
claude mcp add hsprite -- hsprite mcp
```

`hsprite mcp` gives agents tools to create sprites, draw with text pixel maps and shapes, look at
the result (`render_preview` returns an image), lint, diff and export sheets/GIFs/`.aseprite`.
See [docs/mcp.md](docs/mcp.md).

![A slime drawn and animated through the MCP tools](docs/demo/slime.gif)

## Lua scripts

Scripts written for `aseprite -b --script` run without Aseprite, as long as they stay within the
headless part of the API (`app`, `Sprite`, `Layer`, `Cel`, `Image`, `app.useTool`, a subset of
`app.command`, `json`, …):

```sh
hsprite -b hero.aseprite --script-param scale=2 --script tools/outline.lua --save-as out.png
```

Existing tools that call Aseprite (for example MCP servers that generate Lua) can point
`ASEPRITE_PATH` at `hsprite`. See [docs/lua.md](docs/lua.md) for what is supported.

## Python and WebAssembly

```python
import headless_sprite as hs          # crates/hs-py (maturin wheel)
s = hs.Sprite.open("hero.aseprite")
open("hero.png", "wb").write(s.render_png(0, scale=4))
```

```js
import init, { Sprite } from "./pkg/hs_wasm.js";   // crates/hs-wasm (wasm-pack)
const sprite = new Sprite(bytes);
const png = sprite.renderPng(0, 4);
```

Documentation for everything is collected in an [mdBook](book/) (`mdbook serve book`).

## Compatibility

Rendering is checked against output from real Aseprite (see [corpus/README.md](corpus/README.md)):

- ✅ 21/21 frames of the Aseprite 1.2.25 test files are pixel-identical (indexed, grayscale,
  RGBA, linked cels, hidden layers, groups).
- ✅ Sprite sheets and JSON data for the same files match Aseprite's `--sheet --data` output
  (default, `json-hash` and `json-array` with tags, layers and slices): sheet pixels identical,
  JSON identical apart from `meta.app/version/format`
  ([details](docs/decisions/0003-sprite-sheets.md)).
- ✅ All 19 sprites from Aseprite's own test suite load and render, including tilemaps.
- ⏳ All 19 blend modes, opacity, z-index: implemented, waiting for expected output from a real
  Aseprite run (`corpus/regen.sh`).

## Workspace

| Crate | What it does |
|---|---|
| `hs-core` | Document model (`Sprite`, layers, frames, cels, tags, slices, tilesets), edits, palettes and color modes; reads and writes files via [`aseprite-io`](https://crates.io/crates/aseprite-io) |
| `hs-draw` | Drawing: pixels, lines, rectangles, ellipses, bucket fill, outline, replace color, rotation |
| `hs-mcp` | MCP server (`hsprite mcp`) |
| `hs-script` | Lua 5.4 with a subset of Aseprite's scripting API |
| `hs-wasm` | WebAssembly bindings (browser, Node) |
| `hs-py` | Python bindings (`headless_sprite`, built with maturin) |
| `hs-render` | Deterministic CPU compositor: 19 blend modes, opacity, groups, z-index, indexed color, tilemaps |
| `hs-export` | PNG and GIF, sprite-sheet layout, Aseprite-format JSON, file-name templates; golden tests |
| `hs-cli` | The `hsprite` binary |
| `tools/corpus-gen` | Writes the generated golden-test inputs |

```sh
cargo test --workspace
```

## Clean room

This project is an independent implementation based only on the public file-format specification,
public documentation, and black-box testing. It is not affiliated with or endorsed by Igara Studio
or the Aseprite project. See [CLEANROOM.md](CLEANROOM.md).

## License

MIT OR Apache-2.0
