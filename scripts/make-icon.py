#!/usr/bin/env python3
"""Render the Pomo app icon as PNG(s) without third-party dependencies.

Usage: make-icon.py SIZE OUTPUT.png
"""

import math
import struct
import sys
import zlib


def clamp01(value: float) -> float:
    return 0.0 if value < 0.0 else 1.0 if value > 1.0 else value


def over(dst, src):
    """Composite a straight-alpha RGBA source over a straight-alpha RGBA dst."""
    sa = src[3]
    if sa <= 0.0:
        return dst
    da = dst[3]
    out_a = sa + da * (1.0 - sa)
    if out_a <= 0.0:
        return (0.0, 0.0, 0.0, 0.0)
    out = tuple(
        (src[i] * sa + dst[i] * da * (1.0 - sa)) / out_a for i in range(3)
    )
    return out + (out_a,)


def disc_alpha(x, y, cx, cy, radius, px):
    dist = math.hypot(x - cx, y - cy)
    return clamp01((radius - dist) * px + 0.5)


def ellipse_alpha(x, y, cx, cy, a, b, angle, px):
    dx, dy = x - cx, y - cy
    ca, sa = math.cos(angle), math.sin(angle)
    u = dx * ca + dy * sa
    v = -dx * sa + dy * ca
    dist = math.hypot(u / a, v / b)
    return clamp01((1.0 - dist) * min(a, b) * px + 0.5)


def render(size: int):
    px = float(size)
    rows = []
    for row in range(size):
        pixels = bytearray()
        y = (row + 0.5) / px
        for col in range(size):
            x = (col + 0.5) / px
            out = (0.0, 0.0, 0.0, 0.0)

            # Tomato body: vertical gradient from bright red to a deeper red.
            body = disc_alpha(x, y, 0.5, 0.575, 0.365, px)
            if body > 0.0:
                shade = clamp01((y - 0.22) / 0.72)
                color = (
                    236.0 - 38.0 * shade,
                    74.0 - 26.0 * shade,
                    79.0 - 26.0 * shade,
                    body,
                )
                out = over(out, color)

                # Soft highlight in the upper left.
                dist = math.hypot(x - 0.40, y - 0.47)
                glow = clamp01(1.0 - dist / 0.15) ** 2 * body
                if glow > 0.0:
                    out = over(out, (255.0, 173.0, 168.0, glow * 0.5))

            # Stem.
            stem = ellipse_alpha(x, y, 0.5, 0.245, 0.028, 0.085, 0.0, px)
            if stem > 0.0:
                out = over(out, (63.0, 122.0, 66.0, stem))

            # Four leaves angled out from the stem.
            for angle in (-0.62, 0.62):
                leaf = ellipse_alpha(x, y, 0.545, 0.283, 0.105, 0.045, angle, px)
                if leaf > 0.0:
                    out = over(out, (76.0, 168.0, 92.0, leaf))
            for angle in (-0.62, 0.62):
                leaf = ellipse_alpha(x, y, 0.455, 0.283, 0.105, 0.045, -angle, px)
                if leaf > 0.0:
                    out = over(out, (58.0, 148.0, 78.0, leaf))

            r, g, b, a = out
            pixels += bytes(
                (
                    int(round(r)),
                    int(round(g)),
                    int(round(b)),
                    int(round(a * 255.0)),
                )
            )
        rows.append(bytes(pixels))
    return rows


def write_png(path: str, size: int):
    raw = b"".join(b"\x00" + row for row in render(size))

    def chunk(tag: bytes, data: bytes) -> bytes:
        payload = tag + data
        return (
            struct.pack(">I", len(data))
            + payload
            + struct.pack(">I", zlib.crc32(payload) & 0xFFFFFFFF)
        )

    header = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    png = (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", header)
        + chunk(b"IDAT", zlib.compress(raw, 9))
        + chunk(b"IEND", b"")
    )
    with open(path, "wb") as handle:
        handle.write(png)


def main() -> int:
    if len(sys.argv) != 3:
        print("usage: make-icon.py SIZE OUTPUT.png", file=sys.stderr)
        return 2
    write_png(sys.argv[2], int(sys.argv[1]))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
