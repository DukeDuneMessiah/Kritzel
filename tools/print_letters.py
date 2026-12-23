#!/usr/bin/env python3
"""Writes the outlines of the app font for printed chart lettering (kritzel-core/src/print_letters.txt).

One letter per line: the character, its advance and its closed outlines, all in 1/400 of a digit height
(x to the right, y down, baseline 0). Usage: python3 tools/print_letters.py
"""
from pathlib import Path

from fontTools.pens.recordingPen import DecomposingRecordingPen
from fontTools.ttLib import TTFont

ROOT = Path(__file__).resolve().parent.parent
FONT = ROOT / "kritzel-desktop/assets/inter-500.ttf"
OUT = ROOT / "kritzel-core/src/print_letters.txt"
CHARS = [chr(c) for c in range(33, 127)] + list("äöüÄÖÜß°±²³·×÷–—‘’“”…€µ")
UNIT = 400

font = TTFont(FONT)
cmap, glyphs = font.getBestCmap(), font.getGlyphSet()
bounds = font["glyf"][cmap[ord("0")]]
digit = font["glyf"][cmap[ord("1")]].yMax
k = UNIT / digit


def outline(name):
    pen = DecomposingRecordingPen(glyphs)
    glyphs[name].draw(pen)
    rings, ring = [], []
    for op, args in pen.value:
        if op == "moveTo":
            ring = [args[0]]
        elif op == "lineTo":
            ring.append(args[0])
        elif op == "qCurveTo":
            # Implied on-curve points between two control points.
            ctrl, end = list(args[:-1]), args[-1]
            for i, c in enumerate(ctrl):
                to = end if i == len(ctrl) - 1 else tuple((a + b) / 2 for a, b in zip(c, ctrl[i + 1]))
                p = ring[-1]
                bend = abs(p[0] - 2 * c[0] + to[0]) + abs(p[1] - 2 * c[1] + to[1])
                n = max(1, min(6, round((bend / 60) ** 0.5 + 0.5)))
                for s in range(1, n + 1):
                    t = s / n
                    ring.append(tuple((1 - t) ** 2 * a + 2 * t * (1 - t) * b + t * t * e for a, b, e in zip(p, c, to)))
        elif op == "closePath":
            pts = []
            for x, y in ring:
                q = (round(x * k), round(-y * k))
                if not pts or pts[-1] != q:
                    pts.append(q)
            if len(pts) > 1 and pts[0] == pts[-1]:
                pts.pop()
            if len(pts) > 2:
                rings.append(pts)
    return rings


lines = []
for c in CHARS:
    name = cmap.get(ord(c))
    if name is None:
        continue
    rings = "|".join(" ".join(f"{x},{y}" for x, y in r) for r in outline(name))
    lines.append(f"{c} {round(font['hmtx'][name][0] * k)} {rings}")
OUT.write_text("\n".join(lines) + "\n", encoding="utf-8")
print(len(lines), "letters,", OUT.stat().st_size, "bytes")
