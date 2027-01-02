#!/usr/bin/env python3
"""Packs the orange into assets/wapples.ico. Needs Pillow, and the artwork written out first:

    cargo run --example artwork -- /tmp/art && python3 tools/icon.py /tmp/art
"""
import io, pathlib, struct, sys
from PIL import Image

SIZES = [16, 20, 24, 32, 40, 48, 64, 128, 256]
source = pathlib.Path(sys.argv[1])
target = pathlib.Path(__file__).parent.parent / "assets" / "wapples.ico"

images = []
for n in SIZES:
    data = (source / f"fruit-{n}x{n}.bgra").read_bytes()
    out = io.BytesIO()
    Image.frombytes("RGBa", (n, n), data, "raw", "BGRa").convert("RGBA").save(out, "PNG", optimize=True)
    images.append((n, out.getvalue()))
head, body = struct.pack("<HHH", 0, 1, len(images)), b""
for n, png in images:
    head += struct.pack("<BBBBHHII", n % 256, n % 256, 0, 0, 1, 32, len(png), 6 + 16 * len(images) + len(body))
    body += png
target.write_bytes(head + body)
print(f"{target}: {len(head + body)} bytes")
