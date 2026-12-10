#!/usr/bin/env python3
"""Draws and animates a 16x16 slime through `hsprite mcp`, the way an AI agent would.

Usage: python3 examples/mcp-demo.py [path/to/hsprite] [output-dir]
Writes slime.aseprite, slime.gif (8x zoom) and slime-sheet.png + slime-sheet.json.
"""
import json
import os
import subprocess
import sys

exe = sys.argv[1] if len(sys.argv) > 1 else "hsprite"
out = sys.argv[2] if len(sys.argv) > 2 else "."
os.makedirs(out, exist_ok=True)

server = subprocess.Popen([exe, "mcp"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
next_id = 0


def request(method, params):
    global next_id
    next_id += 1
    server.stdin.write(json.dumps({"jsonrpc": "2.0", "id": next_id, "method": method, "params": params}) + "\n")
    server.stdin.flush()
    while True:
        msg = json.loads(server.stdout.readline())
        if msg.get("id") == next_id:
            return msg


def call(tool, **args):
    result = request("tools/call", {"name": tool, "arguments": args})["result"]
    text = result["content"][0].get("text", "")
    if result.get("isError"):
        sys.exit(f"{tool}: {text}")
    try:
        return json.loads(text)
    except ValueError:
        return result


request("initialize", {"protocolVersion": "2025-06-18", "capabilities": {},
                       "clientInfo": {"name": "demo", "version": "0"}})
server.stdin.write(json.dumps({"jsonrpc": "2.0", "method": "notifications/initialized"}) + "\n")

# A 16-color palette (DawnBringer-style colors).
palette = ["#000000", "#222034", "#45283c", "#663931", "#8f563b", "#df7126", "#d9a066", "#eec39a",
           "#fbf236", "#99e550", "#6abe30", "#37946e", "#4b692f", "#524b24", "#323c39", "#ffffff"]
sprite = call("sprite_new", width=16, height=16, frames=4, duration=120, palette=palette)["sprite"]
call("layer_add", sprite=sprite, name="shadow")
call("layer_set", sprite=sprite, layer="shadow", move_up=False)
call("layer_set", sprite=sprite, layer="Layer 1", name="body")

# (width, height) of the body per frame: rest, squash, rest, stretch.
shapes = [(10, 8), (12, 7), (10, 8), (8, 10)]
for frame, (w, h) in enumerate(shapes):
    x = (16 - w) // 2
    y = 15 - h
    eye_y = y + h // 2 - 1
    call("draw_shapes", sprite=sprite, layer="body", frame=frame, shapes=[
        {"type": "ellipse", "x": x, "y": y, "width": w, "height": h, "color": "#6abe30", "filled": True},
        {"type": "line", "x0": x + 2, "y0": y + h - 2, "x1": x + w - 3, "y1": y + h - 2, "color": "#37946e"},
        {"type": "outline", "color": "#222034"},
        {"type": "pixel", "x": x + 2, "y": y + 2, "color": "#ffffff"},
        {"type": "pixel", "x": x + 3, "y": y + 1, "color": "#99e550"},
    ])
    call("draw_pixel_map", sprite=sprite, layer="body", frame=frame, x=5, y=eye_y - 1,
         rows=["#....#", "#....#"], legend={"#": "#222034"})
    sw = w + 2
    call("draw_shapes", sprite=sprite, layer="shadow", frame=frame, shapes=[
        {"type": "line", "x0": (16 - sw) // 2, "y0": 15, "x1": (16 - sw) // 2 + sw - 1, "y1": 15,
         "color": "#323c39"},
    ])

call("tag_set", sprite=sprite, name="bounce", direction="forward")
print("lint:", json.dumps(call("lint", sprite=sprite)["issues"], indent=1))
call("sprite_save", sprite=sprite, path=os.path.join(out, "slime.aseprite"))
call("export", sprite=sprite, path=os.path.join(out, "slime.gif"), scale=8)
call("export", sprite=sprite, path=os.path.join(out, "slime-sheet.png"), scale=4,
     sheet={"type": "horizontal"}, data=os.path.join(out, "slime-sheet.json"))
print(call("get_pixel_map", sprite=sprite, frame=0)["rows"])
server.stdin.close()
server.wait()
