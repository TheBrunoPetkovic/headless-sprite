# headless-sprite *(working name)*

A headless pixel-art engine that reads `.aseprite` files, renders them exactly like Aseprite, and
exports them — as a single small Rust binary (`hsprite`), with no Aseprite installation required.
An MCP server for AI agents and a Lua scripting subset are on the roadmap.

> **Status: early development (milestone M1).** Reading, rendering and PNG export work.
> Sprite sheets + JSON, GIF, writing `.aseprite`, MCP and Lua are not done yet.
> See [ROADMAP.md](ROADMAP.md) and [PLAN.md](PLAN.md).

## Why

Every tool that automates `.aseprite` files today — game build pipelines and the many pixel-art
MCP servers — shells out to a locally installed Aseprite in batch mode, which needs a license or a
self-compiled build on every machine and CI runner. `hsprite` aims to be a drop-in replacement for
`aseprite -b`, in one ~0.7 MB binary that runs anywhere.

## Quick start

```sh
cargo install --path crates/hs-cli      # installs `hsprite`

hsprite info hero.aseprite              # layers, frames, tags, slices
hsprite info hero.aseprite --json

hsprite render hero.aseprite -o hero.png --scale 4
hsprite render hero.aseprite -o walk_{frame01}.png --tag walk

# aseprite -b compatible (options are processed left to right, like Aseprite)
hsprite -b hero.aseprite --scale 2 --save-as out/hero.png        # hero1.png, hero2.png, …
hsprite -b --split-layers hero.aseprite --save-as {layer}-{frame}.png
hsprite -b --list-layers --list-tags hero.aseprite
```

Implemented `aseprite -b` options: `--save-as` (PNG; unchanged `.aseprite`), `--scale`,
`--layer`, `--ignore-layer`, `--all-layers`, `--split-layers`, `--tag`, `--frame-range`,
`--oneframe`, `--ignore-empty`, `--filename-format`, `--list-layers`, `--list-layer-hierarchy`,
`--list-tags`, `--list-slices`. Options that are not implemented yet fail with a clear message
that names the milestone.

## Compatibility

Rendering is checked against output from real Aseprite (see [corpus/README.md](corpus/README.md)):

- ✅ 21/21 frames of the Aseprite 1.2.25 test files are pixel-identical (indexed, grayscale,
  RGBA, linked cels, hidden layers, groups).
- ✅ All 19 sprites from Aseprite's own test suite load and render, including tilemaps.
- ⏳ All 19 blend modes, opacity, z-index: implemented, waiting for expected output from a real
  Aseprite run (`corpus/regen.sh`).

## Workspace

| Crate | What it does |
|---|---|
| `hs-core` | Document model (`Sprite`, layers, frames, cels, tags, slices, tilesets); loads files via [`aseprite-io`](https://crates.io/crates/aseprite-io) |
| `hs-render` | Deterministic CPU compositor: 19 blend modes, opacity, groups, z-index, indexed color, tilemaps |
| `hs-export` | PNG, Aseprite-style file-name templates; golden tests |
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
