#!/usr/bin/env bash
# Regenerates corpus/generated/expected/ with a REAL, legally obtained Aseprite.
#
#   ASEPRITE=/path/to/aseprite ./corpus/regen.sh
#
# macOS default: /Applications/Aseprite.app/Contents/MacOS/aseprite
# Steam on macOS: ~/Library/Application Support/Steam/steamapps/common/Aseprite/Aseprite.app/Contents/MacOS/aseprite
#
# Never edit the expected files by hand, and never generate them with hsprite.
set -euo pipefail

cd "$(dirname "$0")"

ASEPRITE="${ASEPRITE:-/Applications/Aseprite.app/Contents/MacOS/aseprite}"
if [[ ! -x "$ASEPRITE" ]]; then
  echo "Aseprite not found at '$ASEPRITE'. Set ASEPRITE=/path/to/aseprite." >&2
  exit 1
fi

# Refresh the inputs first.
(cd .. && cargo run -q -p corpus-gen)

out=generated/expected
rm -rf "$out"
mkdir -p "$out/basic" "$out/all-layers" "$out/layout" "$out/sprites" "$out/tileset"

"$ASEPRITE" --version > "$out/ASEPRITE_VERSION"

for src in generated/*.aseprite; do
  name="$(basename "$src")"
  echo "aseprite -b $name"
  "$ASEPRITE" -b "$src" --sheet "$out/basic/$name.png" --data "$out/basic/$name.json" --format json-hash
  "$ASEPRITE" -b --all-layers "$src" --sheet "$out/all-layers/$name.png" \
    --data "$out/all-layers/$name.json" --format json-hash
done

# Sheet layout options, compared value by value in crates/hs-cli/tests/golden_sheet.rs.
# Keep these arguments in sync with LAYOUT_ARGS there.
for name in z-index.aseprite layer-opacity.aseprite blend-normal.aseprite; do
  echo "aseprite -b $name (layout)"
  "$ASEPRITE" -b --list-layers --list-tags --list-slices --split-layers "generated/$name" \
    --sheet "$out/layout/$name.png" --data "$out/layout/$name.json" --format json-array \
    --sheet-type rows --sheet-columns 2 --shape-padding 1 --border-padding 2 --inner-padding 1 \
    --trim
done

# Third-party sprites from Aseprite's test suite (tilemaps, color modes, user data, …).
# Compared in crates/hs-cli/tests/golden_sheet.rs.
for src in third-party/aseprite-sprites/*.aseprite; do
  name="$(basename "$src")"
  echo "aseprite -b $name (sprites)"
  "$ASEPRITE" -b --list-layers --list-tags --list-slices "$src" --sheet "$out/sprites/$name.png" \
    --data "$out/sprites/$name.json" --format json-array
done

# --export-tileset on the sprites that have tilemap layers.
for name in 2x2tilemap2x2tile.aseprite 2x3tilemap-indexed.aseprite 3x2tilemap-grayscale.aseprite; do
  echo "aseprite -b --export-tileset $name"
  "$ASEPRITE" -b --export-tileset "third-party/aseprite-sprites/$name" \
    --sheet "$out/tileset/$name.png" --data "$out/tileset/$name.json" --format json-array
done

echo "Done. Expected outputs are in corpus/$out (made with $(cat "$out/ASEPRITE_VERSION"))."
