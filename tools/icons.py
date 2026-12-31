#!/usr/bin/env python3
"""The app icons (make icons, in the build container, with Pillow).

pkg/icon.png (80x80) and pkg/largeIcon.png (130x130), the sizes appinfo.json wants: the webocu tile
assets/webocu_icon_455x455.png with an amber clipboard over its middle, as the other webocu apps put
their emblem there. The clipboard is a board with a sheet of paper, three lines of text and the
metal clip at the top, edged in the tile's grey so it stands off the yellow quadrant.
"""
import os
import sys

from PIL import Image, ImageDraw

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
TILE = os.path.join(ROOT, "assets", "webocu_icon_455x455.png")
N = 455  # the clipboard's coordinates below are in the tile's pixels
CENTRE, SCALE = 228, 0.92  # the gap between the quadrants, and the clipboard's size round it
SS = 4  # supersampling for the edges
EDGE = (64, 64, 64, 255)  # the tile's grey
BOARD_TOP = (255, 200, 70)
BOARD_BOTTOM = (255, 128, 28)
PAPER = (250, 246, 236, 255)
INK = (96, 100, 112, 255)
CLIP = (214, 219, 228, 255)
CLIP_SHADE = (170, 177, 190, 255)
CLIP_RIM = (150, 158, 172, 255)


def box(x0, y0, x1, y1):
    return [round((CENTRE + (v - CENTRE) * SCALE) * SS) for v in (x0, y0, x1, y1)]


def radius(r):
    return r * SCALE * SS


def clipboard():
    layer = Image.new("RGBA", (N * SS, N * SS))
    d = ImageDraw.Draw(layer)
    # The grey edge round the board and the clip.
    d.rounded_rectangle(box(151, 145, 305, 325), radius(27), fill=EDGE)
    d.rounded_rectangle(box(187, 129, 269, 179), radius(20), fill=EDGE)
    # The board, amber from top to bottom.
    x0, y0, x1, y1 = box(158, 152, 298, 318)
    board = Image.new("RGBA", layer.size)
    bd = ImageDraw.Draw(board)
    for y in range(y0, y1 + 1):
        t = (y - y0) / (y1 - y0)
        bd.line([(x0, y), (x1, y)], fill=tuple(round(a + (b - a) * t) for a, b in zip(BOARD_TOP, BOARD_BOTTOM)))
    mask = Image.new("L", layer.size)
    ImageDraw.Draw(mask).rounded_rectangle([x0, y0, x1, y1], radius(20), fill=255)
    layer.paste(board, (0, 0), mask)
    # The sheet, and its lines of text (the last one shorter).
    d.rounded_rectangle(box(173, 174, 283, 304), radius(9), fill=PAPER)
    for top, right in ((200, 266), (225, 266), (250, 236)):
        d.rounded_rectangle(box(190, top, right, top + 13), radius(6.5), fill=INK)
    # The clip: lighter at the top, a rim, and its hole.
    d.rounded_rectangle(box(194, 136, 262, 172), radius(13), fill=CLIP)
    d.rectangle(box(196, 158, 260, 170), fill=CLIP_SHADE)
    d.rounded_rectangle(box(194, 136, 262, 172), radius(13), outline=CLIP_RIM, width=2 * SS)
    d.rounded_rectangle(box(216, 145, 240, 156), radius(5.5), fill=EDGE)
    return layer.resize((N, N), Image.LANCZOS)


def main():
    icon = Image.open(TILE).convert("RGBA")
    icon.alpha_composite(clipboard())
    for name, size in (("icon.png", 80), ("largeIcon.png", 130)):
        path = os.path.join(ROOT, "pkg", name)
        icon.resize((size, size), Image.LANCZOS).save(path, optimize=True)
        print(path, size)


if __name__ == "__main__":
    sys.exit(main())
