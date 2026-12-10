# Command line

`hsprite` accepts Aseprite's batch-mode options, processed left to right exactly like
`aseprite -b`, plus a few friendlier subcommands.

```sh
hsprite -b hero.aseprite --scale 2 --save-as hero-{frame}.png
hsprite -b --split-layers hero.aseprite --sheet sheet.png --data sheet.json --format json-array
hsprite -b hero.aseprite --palette db32.gpl --color-mode indexed --save-as hero-indexed.aseprite
hsprite -b hero.aseprite --script-param size=32 --script tools/outline.lua --save-as out.png
hsprite -b --export-tileset map.aseprite --sheet tiles.png --data tiles.json

hsprite info hero.aseprite --json
hsprite render hero.aseprite -o hero.gif --scale 4
hsprite sheet *.aseprite -o atlas.png --data atlas.json
hsprite mcp [--allow-scripts]
```

Run `hsprite --help` for the full list of options.
