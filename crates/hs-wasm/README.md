# headless-sprite for WebAssembly

Read, render and export `.aseprite` files in the browser or Node, with no file system and no
Aseprite. Build with [wasm-pack](https://rustwasm.github.io/wasm-pack/):

```sh
wasm-pack build crates/hs-wasm --target web --release
```

```js
import init, { Sprite } from "./pkg/hs_wasm.js";
await init();
const sprite = new Sprite(new Uint8Array(await file.arrayBuffer()));
console.log(JSON.parse(sprite.info()));
const pixels = new ImageData(new Uint8ClampedArray(sprite.renderRgba(0)), sprite.width);
const png = sprite.renderPng(0, 4);              // Uint8Array, 4× zoom
const { png: sheetPng, json } = sprite.sheet("rows", 4, false);
const bytes = sprite.toAseprite();
```

Lua scripting and the MCP server are not part of the WebAssembly build.
