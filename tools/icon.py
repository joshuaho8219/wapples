#!/usr/bin/env python3
"""Draws assets/wapples.ico: the liquid W on a glass tile. Needs numpy and Pillow."""
import io, struct, sys
import numpy as np
from PIL import Image

SIZES = [16, 20, 24, 32, 40, 48, 64, 128, 256]


def bezier(p0, p1, p2, p3, n=60):
    t = np.linspace(0, 1, n)[:, None]
    p0, p1, p2, p3 = map(np.array, (p0, p1, p2, p3))
    return (1 - t) ** 3 * p0 + 3 * (1 - t) ** 2 * t * p1 + 3 * (1 - t) * t**2 * p2 + t**3 * p3


def bowl(m):
    """One half of the W on the 24-unit grid; m mirrors it."""
    f = lambda x, y: (24 - x, y) if m else (x, y)
    a = bezier(f(4, 7.4), f(4, 13.4), f(5, 16.8), f(8, 16.8))
    b = bezier(f(8, 16.8), f(10.8, 16.8), f(12, 14.2), f(12, 10.2))
    return np.vstack([a, b])


def stroke_distance(px, py, pts):
    d = np.full(px.shape, 1e9)
    for (x0, y0), (x1, y1) in zip(pts[:-1], pts[1:]):
        vx, vy = x1 - x0, y1 - y0
        t = np.clip(((px - x0) * vx + (py - y0) * vy) / max(vx * vx + vy * vy, 1e-9), 0, 1)
        d = np.minimum(d, np.hypot(px - x0 - t * vx, py - y0 - t * vy))
    return d


def mix(a, b, t):
    return a + (b - a) * t[..., None]


def draw(n):
    ss = 4 if n >= 64 else 8
    N = n * ss
    y, x = np.mgrid[0:N, 0:N]
    u, v = (x + 0.5) / N, (y + 0.5) / N
    # Tile outline: a superellipse, filling more of the frame at small sizes.
    half = 0.5 if n < 32 else 0.47
    r = ((np.abs(u - 0.5) / half) ** 5 + (np.abs(v - 0.5) / half) ** 5) ** 0.2
    inside = r <= 1
    hexc = lambda h: np.array([(h >> 16) & 255, (h >> 8) & 255, h & 255], float) / 255
    t = np.clip((u + v) / 2, 0, 1)
    col = np.where((t < 0.5)[..., None], mix(hexc(0xFFB38A), hexc(0xC46BDD), t * 2), mix(hexc(0xC46BDD), hexc(0x3F7DF2), t * 2 - 1))
    glow = np.exp(-(((u - 0.28) / 0.35) ** 2 + ((v - 0.16) / 0.26) ** 2))
    col = col + (1 - col) * (0.38 * glow)[..., None]
    # Glass edge, lit from the upper left.
    rim = np.clip((r - 0.93) / 0.07, 0, 1) * np.clip(1.15 - (u + v), 0, 1)
    col = col + (1 - col) * (0.55 * rim)[..., None]
    k = 24 / 0.86
    gx, gy = (u - 0.5) * k + 12, (v - 0.5) * k + 12.1
    w = 1.75 if n >= 32 else 2.0
    if n >= 48:
        sd = np.minimum(stroke_distance(gx, gy - 0.7, bowl(False)), stroke_distance(gx, gy - 0.7, bowl(True)))
        col = col * (1 - 0.24 * np.clip(1 - (sd - w) / 1.7, 0, 1))[..., None]
    d = np.minimum(stroke_distance(gx, gy, bowl(False)), stroke_distance(gx, gy, bowl(True)))
    ink = np.clip((w - d) * N / k + 0.5, 0, 1)
    white = mix(np.array([1.0, 1.0, 1.0]), np.array([0.90, 0.93, 1.0]), np.clip((gy - 7) / 11, 0, 1))
    col = col * (1 - ink[..., None]) + white * ink[..., None]
    a = inside.astype(float)
    out = np.dstack([col * a[..., None], a]).reshape(n, ss, n, ss, 4).mean((1, 3))
    rgb = np.where(out[..., 3:] > 0, out[..., :3] / np.maximum(out[..., 3:], 1e-6), 0)
    return Image.fromarray((np.dstack([rgb, out[..., 3]]).clip(0, 1) * 255 + 0.5).astype("uint8"), "RGBA")


def main(path):
    pngs = []
    for n in SIZES:
        b = io.BytesIO()
        draw(n).save(b, "PNG")
        pngs.append(b.getvalue())
    head, off = struct.pack("<HHH", 0, 1, len(SIZES)), 6 + 16 * len(SIZES)
    for n, p in zip(SIZES, pngs):
        head += struct.pack("<BBBBHHII", n % 256, n % 256, 0, 0, 1, 32, len(p), off)
        off += len(p)
    open(path, "wb").write(head + b"".join(pngs))


main(sys.argv[1] if len(sys.argv) > 1 else "assets/wapples.ico")
