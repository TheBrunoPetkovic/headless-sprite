# headless-sprite for Python

Python bindings (`import headless_sprite`), built with [maturin](https://www.maturin.rs).

```sh
pip install maturin
maturin build --release -m crates/hs-py/Cargo.toml -o dist
pip install dist/headless_sprite-*.whl
```

```python
import headless_sprite as hs

s = hs.Sprite.open("hero.aseprite")
print(s.width, s.height, s.color_mode, s.frame_count, s.layers, s.tags)
open("frame0.png", "wb").write(s.render_png(0, scale=4))
rgba = s.render_rgba(0)  # raw bytes, e.g. for numpy / Pillow

# Lua with Aseprite's scripting API (subset, see docs/lua.md)
print(s.run_lua('print(#app.activeSprite.layers)'))
s.save("edited.aseprite")

# The whole aseprite -b compatible CLI
hs.run(["-b", "hero.aseprite", "--sheet", "sheet.png", "--data", "sheet.json"])
```

The crate is not part of the Cargo workspace because it needs a Python toolchain to build;
CI builds and tests the wheel on Linux, macOS and Windows.
