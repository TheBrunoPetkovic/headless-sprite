# 0003 — Sprite sheets and JSON data

Status: implemented (2026-12-10)

## What is verified

Against output of real Aseprite 1.2.25 (`corpus/third-party/aseprite-test-data/1.2.25`, three
variants per file: default, `json-hash` and `json-array` with `--list-layers --list-tags
--list-slices`), `crates/hs-cli/tests/golden_sheet.rs` checks for all 13 files:

- the sheet PNG, pixel for pixel (horizontal layout, the CLI default);
- the JSON, value for value: frame names, `frame`, `rotated`, `trimmed`, `spriteSourceSize`,
  `sourceSize`, `duration`, `meta.image`, `meta.size`, `meta.scale`, `frameTags`, `layers`
  (including groups, user-data color and text) and `slices` (bounds, 9-patch center, pivot,
  color, text).

The text layout is also the same, apart from the intended differences below.

## Intended differences

| Field | Aseprite | hsprite | Why |
|---|---|---|---|
| `meta.app`, `meta.version` | `http://www.aseprite.org/`, `1.3.x` | this repository, `hsprite x.y.z` | the file was not made by Aseprite |
| `meta.format` | `I8` for indexed sprites (and an indexed PNG) | always `RGBA8888` (RGBA PNG) | indexed PNG output comes with color-mode work in M3 |
| `frameTags[].color` | added in Aseprite 1.3 | always written (1.3 layout) | we follow the current version |

## Rules taken from behaviour, not yet verified against Aseprite 1.3

| Rule | Status |
|---|---|
| `--list-layers` lists only layers that take part in the export (hidden layers are left out unless `--all-layers` applies to that file) | ✅ seen in 1.2.25 output |
| `--list-*` options also act globally for `--data`, wherever they appear | ✅ the 1.2.25 export script passes them after the file |
| Tag `"repeat"` is written as a string, only when > 0, before `"color"`; `"data"` comes last | **verify** |
| Tag colors of files saved by Aseprite < 1.3 (stored only in the deprecated RGB field, which `aseprite-io` skips) | known gap: we write `#000000ff`; fix upstream in `aseprite-io` |
| Default frame names: `{title} {frame}.{extension}`, `{title}.{extension}` for one-frame sprites, ` ({layer})`, ` #{tag}`, ` ({slice})` added for splits | ✅ first two seen in 1.2.25; split names **verify** |
| Tag frame numbers in a multi-file sheet are offset by the frames before that file | **verify** (old versions numbered from 0 per file) |
| `rows` / `columns` without a size: `ceil(sqrt(n))` cells per row/column | **verify** |
| Grid cells (`rows`, `columns`) use the largest frame size | **verify** |
| `--inner-padding` is included in the `frame` rectangle; `--extrude` is not | **verify** |
| A trimmed empty frame becomes 1×1 | **verify** |
| `packed` layout | positions differ from Aseprite by design; consumers read them from the JSON |

| `--split-grid`: one item per grid cell, named `… [n]` | **verify** |
| `--trim-by-grid`: opaque bounds grown outward to grid lines | **verify** |
| `--tagname-format` expands `{title}` and `{tag}` | **verify** |
| GIF/APNG play a tag in its direction (reverse, ping-pong) | **verify** |

## Not done yet

`--export-tileset`, indexed PNG output, `--preview`.
