# Lua scripting

`hsprite` runs Lua 5.4 scripts written for Aseprite's scripting API, without Aseprite:

```sh
hsprite -b sprite.aseprite --script-param size=32 --script my-script.lua
```

Sprites opened before `--script` are `app.sprites` and the last one is `app.activeSprite`.
Options after the script (`--save-as`, `--sheet`, …) see the script's changes. The MCP server
offers the same as the `run_lua` tool when started with `hsprite mcp --allow-scripts`.

Only the **headless** part of the API exists: there is no `Dialog`, `Editor`, `Window`,
`app.events`, `Plugin` or undo history. Scripts that create UI fail with a clear error.

## Supported API

The lists below are checked by a test (`crates/hs-script/tests/api_doc.rs`): every name must be
readable on a real object. Anything not listed is not implemented yet.

<!-- api:start -->
app: activeSprite activeLayer activeFrame activeCel activeImage activeTag sprite layer frame cel image tag sprites fgColor bgColor site range params version apiVersion isUIAvailable uiScale open exit transaction useTool alert refresh undo redo command pixelColor fs preferences
app.fs: pathSeparator fileName fileExtension fileTitle filePath filePathAndTitle normalizePath joinPath isFile isDirectory fileSize listFiles makeDirectory makeAllDirectories currentPath tempPath appPath userConfigPath userDocsPath
app.pixelColor: rgba rgbaR rgbaG rgbaB rgbaA graya grayaV grayaA tile tileI tileF
Sprite: width height bounds colorMode spec filename isModified layers frames cels tags slices palettes selection transparentColor pixelRatio gridBounds tilesets saveAs saveCopyAs close resize crop loadPalette setPalette assignColorSpace convertColorSpace flatten newLayer newGroup deleteLayer newFrame newEmptyFrame deleteFrame newCel deleteCel newTag deleteTag newSlice deleteSlice newTile
Layer: name opacity blendMode isVisible isEditable isImage isGroup isTilemap isBackground isTransparent isReference isCollapsed isExpanded color data sprite parent layers stackIndex cels cel tileset
Frame: frameNumber sprite duration previous next
Cel: sprite layer frame frameNumber image bounds position opacity zIndex color data
Image: width height colorMode spec bounds rowStride bytesPerPixel bytes cel getPixel putPixel drawPixel clear drawImage drawSprite clone isEmpty isEqual isPlain shrinkBounds resize flip saveAs pixels
Tag: sprite name fromFrame toFrame frames aniDir repeats color data
Slice: sprite name bounds center pivot color data
Palette: frame getColor setColor resize saveAs
Selection: bounds isEmpty origin deselect select selectAll add intersect contains
Color: red green blue alpha r g b a index gray hue saturation value rgbaPixel grayPixel
Point: x y
Size: width height w h
Rectangle: x y width height w h origin size isEmpty contains intersects intersect union
Brush: size type angle
Tileset: name grid tile getTile
Tile: index image data color
ImageSpec: width height colorMode transparentColor
Version: major minor patch prereleaseLabel prereleaseNumber
<!-- api:end -->

Constructors: `Sprite(w, h[, colorMode])`, `Sprite(spec)`, `Sprite(sprite)`, `Sprite{fromFile=}`,
`Image(w, h[, colorMode])` (`ColorMode.TILEMAP` for tile maps), `Image(spec)`, `Image(image)`, `Image(sprite[, frame])`,
`Image{fromFile=}` (PNG), `Color(r, g, b[, a])`, `Color{r=, g=, b=, a=}`, `Color{h=, s=, v=}`,
`Color{h=, s=, l=}`, `Color{gray=}`, `Color(index)`, `Color{index=}`, `Point`, `Size`,
`Rectangle`, `Palette(n)`, `Palette{fromFile=}`, `Selection([rect])`, `Brush(size)`,
`Brush{size=, type=}`, `ImageSpec{…}`, `Version("1.3")`.

Constants: `ColorMode`, `BlendMode`, `AniDir`, `FlipType`, `Ink`, `BrushType`,
`SpriteSheetType`, `SpriteSheetDataFormat`, `MouseButton`, `RangeType`, `SelectionMode`,
`TileFlags`.

`json.encode` / `json.decode` and the standard Lua libraries (`string`, `table`, `math`, `io`,
`os`, `utf8`, `coroutine`, `package`) are available.

### `app.useTool`

`tool`: `pencil`, `eraser`, `line`, `rectangle`, `filled_rectangle`, `ellipse`,
`filled_ellipse`, `paint_bucket`. Parameters: `color`, `points`, `brush` (size), `layer`,
`frame`, `cel`, `button` (`MouseButton.RIGHT` uses `app.bgColor`), `contiguous`, `tolerance`.

Differences from Aseprite: brushes are square (identical for size 1), inks other than simple
replace are ignored, and `freehandAlgorithm`/pixel-perfect strokes are not implemented.

### `app.command`

| Command | Parameters |
|---------|------------|
| `ChangePixelFormat` | `format` (`rgb`, `grayscale`, `indexed`), `dithering` (`none`, `ordered`), `ditheringMatrix` |
| `SpriteSize` | `width`, `height`, `scale`, `scaleX`, `scaleY`, `lockRatio` |
| `CanvasSize` | `left`, `top`, `right`, `bottom` or `bounds` |
| `CropSprite` | `bounds` (default: the selection) |
| `AutocropSprite`, `TrimSprite` | – |
| `Flip` | `target` (`canvas` for the whole sprite, otherwise the active cel), `orientation` |
| `RotateCanvas` | `angle` (90, 180, -90/270) |
| `FlattenLayers`, `MergeDownLayer` | – |
| `NewLayer` | `name`, `group`, `tilemap` (a new tileset sized by `sprite.gridBounds`) |
| `RemoveLayer`, `NewFrame` (`content="empty"`), `RemoveFrame` | – |
| `GotoFrame` (`frame`), `GotoFirstFrame`, `GotoLastFrame`, `GotoNextFrame`, `GotoPreviousFrame` | – |
| `InvertColor`, `Outline` (`color`, `matrix`, `place`), `ReplaceColor` (`from`, `to`) | active cel |
| `HueSaturation` (`hue`, `saturation`, `lightness`, `alpha`), `BrightnessContrast` (`brightness`, `contrast`) | active cel, inside the selection |
| `ConvolutionMatrix` | `fromResource` (`blur-3x3` … `misc-rock-edges`), active cel, inside the selection |
| `ColorQuantization` | `maxColors` |
| `LoadPalette` | `filename` |
| `BackgroundFromLayer`, `LayerFromBackground` | – |
| `SaveFile`, `SaveFileAs`, `SaveFileCopyAs` | `filename` |
| `ExportSpriteSheet` | `type`, `columns`, `rows`, `width`, `height`, `textureFilename`, `dataFilename`, `dataFormat`, `filenameFormat`, `tagnameFormat`, `borderPadding`, `shapePadding`, `innerPadding`, `trim`, `trimSprite`, `trimByGrid`, `extrude`, `ignoreEmpty`, `mergeDuplicates`, `layer`, `tag`, `splitLayers`, `splitTags`, `splitGrid`, `listLayers`, `listTags`, `listSlices` |

Other commands raise `app.command.X is not supported by hsprite yet`.

## Behaviour notes

* Saving (`saveAs`, `SaveFile…`) to `.png`, `.gif` or `.apng` goes through the same exporter as
  `--save-as`, and `ExportSpriteSheet` through `--sheet`, so file names and JSON match the CLI.
* Cels are trimmed to their visible pixels when a sprite is saved; use `cel.position` when
  reading pixels back. Fully transparent cels are kept (see ADR 0005).
* `Brush` fields (`size`, `type`, `angle`) can be set.
* `app.version` reports `1.3.0` (the API level hsprite follows) and `app.apiVersion` 25.
* `app.transaction` just runs the function; there is no undo.
* `HueSaturation`, `BrightnessContrast` and `ConvolutionMatrix` use our own formulas and
  kernels (listed in `crates/hs-draw/src/filters.rs`). They have not been compared with
  Aseprite's filters, so expect similar but not identical pixels.
* Tilemap cel images hold one tile value per pixel (`app.pixelColor.tileI` reads the index).
  Changing them, or `tile.image`, edits the sprite directly.
* Every script runs in a fresh Lua state, like separate `aseprite -b` runs.
