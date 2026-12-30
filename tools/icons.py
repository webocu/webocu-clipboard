#!/usr/bin/env python3
"""The app icons, stdlib only (make icons, in the build container).

pkg/icon.png (80x80) and pkg/largeIcon.png (130x130), the sizes appinfo.json wants. The webocu
apps' tile (the dark gradient in a box rounded at 0.22 of its side) with an amber clipboard: a sheet
of paper with three lines of text on it, and the metal clip at the top.
"""
import os
import struct
import sys
import zlib

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BG_TOP = (16, 24, 40)
BG_BOTTOM = (8, 11, 18)
BOARD_TOP = (255, 196, 64)
BOARD_BOTTOM = (255, 122, 26)
PAPER = (250, 246, 236)
INK = (96, 100, 112)
CLIP_TOP = (226, 230, 238)
CLIP_BOTTOM = (150, 158, 172)
SS = 4  # supersampling for the edges


def in_box(px, py, n, r):
    cx = min(max(px, r), n - r)
    cy = min(max(py, r), n - r)
    return (px - cx) ** 2 + (py - cy) ** 2 <= r * r


def mix(a, b, t):
    return tuple(a[i] + (b[i] - a[i]) * t for i in range(3))


def in_rrect(x, y, x0, y0, x1, y1, r):
    """(x, y) in the box from (x0, y0) to (x1, y1) rounded at r, all in fractions of the side."""
    if not (x0 <= x <= x1 and y0 <= y <= y1):
        return False
    cx = min(max(x, x0 + r), x1 - r)
    cy = min(max(y, y0 + r), y1 - r)
    return (x - cx) ** 2 + (y - cy) ** 2 <= r * r


def colour(px, py, n):
    """The colour at a sample point, or None outside the tile."""
    if not in_box(px, py, n, n * 0.22):
        return None
    bg = mix(BG_TOP, BG_BOTTOM, py / n)
    x, y = px / n, py / n
    # The clip, over the board's top edge, with its hole.
    if in_rrect(x, y, 0.37, 0.13, 0.63, 0.28, 0.045):
        if in_rrect(x, y, 0.45, 0.165, 0.55, 0.205, 0.02):
            return bg
        return mix(CLIP_TOP, CLIP_BOTTOM, (y - 0.13) / 0.15)
    if not in_rrect(x, y, 0.22, 0.19, 0.78, 0.86, 0.075):
        return bg
    # The sheet, and its lines of text (the last one shorter).
    if in_rrect(x, y, 0.30, 0.31, 0.70, 0.79, 0.035):
        for top, right in ((0.42, 0.62), (0.52, 0.62), (0.62, 0.53)):
            if in_rrect(x, y, 0.38, top, right, top + 0.045, 0.0225):
                return INK
        return PAPER
    return mix(BOARD_TOP, BOARD_BOTTOM, (x + y - 0.41) / 1.23)


def draw(size):
    n = size * SS
    rows = []
    for y in range(size):
        row = bytearray()
        for x in range(size):
            acc, cover = [0.0, 0.0, 0.0], 0
            for sy in range(SS):
                for sx in range(SS):
                    c = colour(x * SS + sx + 0.5, y * SS + sy + 0.5, n)
                    if c is not None:
                        cover += 1
                        for i in range(3):
                            acc[i] += c[i]
            if cover:
                row += bytes(int(round(acc[i] / cover)) for i in range(3))
                row.append(int(round(255 * cover / (SS * SS))))
            else:
                row += b"\0\0\0\0"
        rows.append(bytes(row))
    return rows


def png(size, rows):
    def chunk(kind, data):
        body = kind + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body) & 0xFFFFFFFF)

    raw = b"".join(b"\0" + r for r in rows)
    ihdr = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b"")


def main():
    for name, size in (("icon.png", 80), ("largeIcon.png", 130)):
        path = os.path.join(ROOT, "pkg", name)
        with open(path, "wb") as f:
            f.write(png(size, draw(size)))
        print(path, size)


if __name__ == "__main__":
    sys.exit(main())
