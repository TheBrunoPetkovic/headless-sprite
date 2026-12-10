"""Smoke test for the Python module: python crates/hs-py/tests/test_basic.py <corpus dir>."""
import os
import sys
import tempfile

import headless_sprite as hs

corpus = sys.argv[1] if len(sys.argv) > 1 else os.path.join(
    os.path.dirname(__file__), "..", "..", "..", "corpus", "third-party", "aseprite-sprites"
)

s = hs.Sprite(8, 8)
assert (s.width, s.height, s.color_mode, s.frame_count) == (8, 8, "rgb", 1)
out = s.run_lua(
    'local spr = app.activeSprite\n'
    'app.useTool{ tool="filled_rectangle", color=Color(255, 0, 0), points={Point(0,0), Point(3,3)} }\n'
    'spr:newFrame()\n'
    'print(#spr.frames)'
)
assert out == "2\n", out
assert s.frame_count == 2
rgba = s.render_rgba(1)
assert len(rgba) == 8 * 8 * 4 and rgba[:4] == bytes([255, 0, 0, 255]), rgba[:4]
png = s.render_png(0, scale=4)
assert png[1:4] == b"PNG"

with tempfile.TemporaryDirectory() as d:
    path = os.path.join(d, "x.aseprite")
    s.save(path)
    again = hs.Sprite.open(path)
    assert again.frame_count == 2 and again.render_rgba(1) == rgba
    hs.run(["-b", path, "--sheet", os.path.join(d, "sheet.png"), "--data", os.path.join(d, "s.json")])
    assert os.path.exists(os.path.join(d, "s.json"))
    try:
        hs.run(["-b", os.path.join(d, "missing.aseprite")])
        raise AssertionError("expected an error")
    except RuntimeError as e:
        assert "missing" in str(e), e

n = 0
for name in sorted(os.listdir(corpus)):
    if name.endswith(".aseprite"):
        sp = hs.Sprite.open(os.path.join(corpus, name))
        for f in range(sp.frame_count):
            assert len(sp.render_rgba(f)) == sp.width * sp.height * 4
        n += 1
assert n > 10, n
print("ok", n, "corpus files")
