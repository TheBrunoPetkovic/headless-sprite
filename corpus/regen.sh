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
mkdir -p "$out/basic" "$out/all-layers"

"$ASEPRITE" --version > "$out/ASEPRITE_VERSION"

for src in generated/*.aseprite; do
  name="$(basename "$src")"
  echo "aseprite -b $name"
  "$ASEPRITE" -b "$src" --sheet "$out/basic/$name.png" --data "$out/basic/$name.json" --format json-hash
  "$ASEPRITE" -b --all-layers "$src" --sheet "$out/all-layers/$name.png" \
    --data "$out/all-layers/$name.json" --format json-hash
done

echo "Done. Expected outputs are in corpus/$out (made with $(cat "$out/ASEPRITE_VERSION"))."
