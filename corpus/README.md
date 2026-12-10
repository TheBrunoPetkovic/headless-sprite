# Golden corpus

hsprite must render exactly what Aseprite renders. These files are the proof.

| Directory | Inputs | Expected output made by | Status |
|---|---|---|---|
| `third-party/aseprite-test-data/1.2.25/` | 13 real `.aseprite` files (`_src/`) | Aseprite 1.2.25 `--sheet --data` (`basic/`, and `--all-layers` in `hash/`, `array/`) | ✅ 21/21 frames pixel-identical; ✅ sheets + JSON (3 variants × 13 files) identical |
| `third-party/aseprite-sprites/` | 20 sprites from Aseprite's own test suite (MIT) | — (parse/render smoke tests only) | ✅ all load and render |
| `generated/` | Files written by `tools/corpus-gen`: every blend mode at 3 opacities, layer × cel opacity, z-index, grayscale | Real Aseprite via `regen.sh` → `generated/expected/{basic,all-layers,layout}` | ⏳ waiting for `regen.sh` run |

Golden tests live in `crates/hs-export/tests/golden.rs` (rendering) and
`crates/hs-cli/tests/golden_sheet.rs` (sheets and JSON). Generated files without expected
output are skipped with a note, so the suite stays green until `regen.sh` has been run.

## Regenerating expected output

You need a legally obtained copy of Aseprite (Steam, itch.io or aseprite.org):

```sh
ASEPRITE="/Applications/Aseprite.app/Contents/MacOS/aseprite" ./corpus/regen.sh
cargo test -p hs-export --test golden
```

Commit the new files in `generated/expected/` together with `ASEPRITE_VERSION`.

## Licenses

- `third-party/aseprite-test-data/`: MIT OR Apache-2.0, from the `aseprite-test-data` crate
  (MaulingMonkey). See the license files in that directory.
- `third-party/aseprite-sprites/`: MIT, © Igara Studio S.A. and David Capello, taken from the
  `aseprite-io` crate's fixtures. See `LICENSE` in that directory.
- `generated/`: produced by this repository's tools, MIT OR Apache-2.0.
