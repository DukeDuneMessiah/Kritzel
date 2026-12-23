#!/usr/bin/env python3
"""Draws the few signs the bundled Inter lacks and a fallback font shows badly (kritzel-desktop/assets/signs.ttf).

π: the fallback draws it with two straight legs, which reads like an "n" on a key. ₛ (`Tₛ`): no bundled font has it, it
showed as an empty box. Both are drawn for Kritzel (no other font is involved) to sit beside Inter: 2048 units, x height
1118.
Usage: python3 tools/signs_font.py
"""
from pathlib import Path

from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen

OUT = Path(__file__).resolve().parent.parent / "kritzel-desktop/assets/signs.ttf"

# One closed outline, clockwise: "L" a straight line to a point, "Q" a curve (control point, end point).
PI = [
    ("M", (70, 836)),
    ("Q", (120, 1118), (400, 1118)),
    ("L", (1240, 1118)),
    ("L", (1240, 946)),
    ("L", (1016, 946)),
    ("L", (1016, 322)),
    ("Q", (1016, 146), (1118, 146)),
    ("Q", (1170, 146), (1232, 170)),
    ("L", (1232, 12)),
    ("Q", (1160, -18), (1070, -18)),
    ("Q", (828, -18), (828, 268)),
    ("L", (828, 946)),
    ("L", (580, 946)),
    ("Q", (572, 372), (468, 0)),
    ("L", (272, 0)),
    ("Q", (392, 420), (400, 946)),
    ("Q", (262, 946), (226, 836)),
]

# The index s as the line of a pen (thickness below), sitting as low as Inter's ₀.
S_LINE = [(505, 330), (450, 420), (315, 455), (165, 415), (130, 300), (200, 215), (330, 175), (470, 120), (520, 0),
          (460, -110), (310, -150), (155, -110), (90, -10)]
S_PEN = 122


def pen_line(points, width):
    """Outline of a pen line through the points: a Catmull-Rom curve, widened to both sides."""
    ends = [points[0], *points, points[-1]]
    curve = []
    for a, b, c, d in zip(ends, ends[1:], ends[2:], ends[3:]):
        for i in range(6):
            t = i / 6
            curve.append(tuple(
                0.5 * (2 * q + (r - p) * t + (2 * p - 5 * q + 4 * r - s) * t**2 + (3 * q - p - 3 * r + s) * t**3)
                for p, q, r, s in zip(a, b, c, d)))
    curve.append(points[-1])
    sides = ([], [])
    for i, (x, y) in enumerate(curve):
        (x0, y0), (x1, y1) = curve[max(i - 1, 0)], curve[min(i + 1, len(curve) - 1)]
        dx, dy = x1 - x0, y1 - y0
        k = width / 2 / (dx * dx + dy * dy) ** 0.5
        sides[0].append((round(x - dy * k), round(y + dx * k)))
        sides[1].append((round(x + dy * k), round(y - dx * k)))
    ring = sides[0] + sides[1][::-1]
    return [("M", ring[0]), *(("L", p) for p in ring[1:])]


def draw(steps):
    pen = TTGlyphPen(None)
    for op, *pts in steps:
        if op == "M":
            pen.moveTo(pts[0])
        elif op == "L":
            pen.lineTo(pts[0])
        else:
            pen.qCurveTo(*pts)
    pen.closePath()
    return pen.glyph()


empty = TTGlyphPen(None).glyph()
fb = FontBuilder(2048, isTTF=True)
fb.setupGlyphOrder([".notdef", "pi", "s.sub"])
fb.setupCharacterMap({ord("π"): "pi", ord("ₛ"): "s.sub"})
fb.setupGlyf({".notdef": empty, "pi": draw(PI), "s.sub": draw(pen_line(S_LINE, S_PEN))})
fb.setupHorizontalMetrics({".notdef": (1024, 0), "pi": (1320, 70), "s.sub": (640, 29)})
# The vertical metrics of Inter, so a line with a π is as high as one without.
fb.setupHorizontalHeader(ascent=1984, descent=-494)
fb.setupNameTable({"familyName": "Kritzel Signs", "styleName": "Regular"})
fb.setupOS2(sTypoAscender=1984, sTypoDescender=-494, usWinAscent=1984, usWinDescent=494, sxHeight=1118)
fb.setupPost()
fb.save(OUT)
print(OUT, OUT.stat().st_size, "bytes")
