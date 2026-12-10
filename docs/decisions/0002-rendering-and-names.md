# 0002 — Rendering rules and output names (open questions)

Status: implemented, partly unverified (2026-12-10)

Everything here comes from the public spec, the public CLI docs, or observed behaviour reported
publicly. Items marked **verify** are checked once `corpus/regen.sh` has been run with real
Aseprite; if the golden test disagrees, the golden test wins.

## Compositing

| Rule | Source | Status |
|---|---|---|
| Layers are drawn in file order, bottom first; children of a group in file order | spec, layer chunk | ✅ verified on the 1.2.25 corpus (few overlaps; more in `z-index`) |
| Hidden layers are skipped unless `--all-layers` | CLI docs | ✅ verified |
| Indexed: the transparent index is transparent except on the background layer | spec, header | ✅ verified |
| Linked cels share the source cel's pixels | spec, cel chunk | ✅ verified |
| Layer opacity applies only when header flag 1 is set | spec | **verify** (`layer-opacity`) |
| Group blend mode and opacity apply only when header flag 2 is set; then the group is composited in isolation, otherwise its children are drawn straight onto the canvas | spec + behaviour | ✅ pass-through verified; isolated mode **verify** |
| Final opacity = cel opacity × layer opacity (rounded 8-bit multiply) | spec | **verify** (`layer-opacity`) |
| Cel order = position among siblings + z-index, ties broken by z-index | spec NOTE.5 | **verify** (`z-index`) |
| Blend formulas: W3C Compositing and Blending Level 1, plus Addition, Subtract, Divide | W3C | **verify** (`blend-*`, 19 modes × 3 opacities) |
| Reference layers are never exported | behaviour | **verify** |
| Tile flips: x, then y, then diagonal (transpose) | assumption | **verify** (needs a flipped-tile file) |
| `--layer` makes the selected layer visible even if hidden | behaviour | **verify** |

## `--save-as` file names

| Case | hsprite does | Status |
|---|---|---|
| Single frame | writes the path as given | from docs |
| Several frames, no placeholder, stem ends in digits (`img000.png`) | those digits set the start and padding: `img000`, `img001`, … | from docs / forum |
| Several frames, no digits (`walk.png`) | 1-based number appended: `walk1.png`, `walk2.png` | from forum reports, **verify** |
| `{frame}` | 0-based frame index | **verify** |
| `{frame001}`, `{frame1}` | start value and zero padding from the digits | from docs |
| `{layer}` in the name | implies `--split-layers` | from docs |
| `--split-layers` without `{layer}` | `name (Layer) 1.png`, … | from docs example, **verify** |
| `--tag` + `{frame}` | absolute frame index | **verify** |

The modern `hsprite render` subcommand uses its own simpler rule: `<stem>-<frame>.<ext>` with the
0-based frame index, or any `{…}` placeholders you put in `-o`.
