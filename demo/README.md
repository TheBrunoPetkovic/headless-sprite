# Web demo

`index.html` plays and exports `.aseprite` files in the browser with the WebAssembly build
(`crates/hs-wasm`). It is published to GitHub Pages by `.github/workflows/pages.yml`.

Local build:

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version <version of wasm-bindgen in Cargo.lock>
cargo build -p hs-wasm --target wasm32-unknown-unknown --release
mkdir -p site/pkg site/samples
wasm-bindgen --target web --out-dir site/pkg target/wasm32-unknown-unknown/release/hs_wasm.wasm
cp demo/index.html site/ && cp demo/samples/* site/samples/
python3 -m http.server -d site
```

The sample sprites are made by `samples/make-samples.lua` with hsprite itself:

```sh
hsprite -b --script-param out=demo/samples --script demo/samples/make-samples.lua
```
