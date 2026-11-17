#!/usr/bin/env python3
"""
Paper template generator for note-taking apps.

Generates page templates as vector PDF and SVG in any size, orientation,
style and background colour. All geometry is defined in millimetres with a
top-left origin; renderers convert as needed.

Usage examples:
    python paper_templates.py                          # full default set
    python paper_templates.py --bg "#E6F0FF" --name ice --sizes A4 A5
    python paper_templates.py --styles dotted cornell --orientations portrait
    python paper_templates.py --list

Requires: reportlab (pip install reportlab) for PDF output.
"""
from __future__ import annotations

import argparse
import math
import os
from dataclasses import dataclass, field

# --------------------------------------------------------------------------
# Page sizes (portrait, mm)
# --------------------------------------------------------------------------
SIZES = {
    "A3": (297.0, 420.0),
    "A4": (210.0, 297.0),
    "A5": (148.0, 210.0),
    "A6": (105.0, 148.0),
    "B5": (176.0, 250.0),
    "Letter": (215.9, 279.4),
    "Legal": (215.9, 355.6),
}
DEFAULT_SIZES = ["A4", "A5", "A6", "B5", "Letter"]

# --------------------------------------------------------------------------
# Colour handling
# --------------------------------------------------------------------------
def _hex_to_rgb(h: str):
    h = h.lstrip("#")
    if len(h) == 3:
        h = "".join(c * 2 for c in h)
    return tuple(int(h[i:i + 2], 16) / 255 for i in (0, 2, 4))


def _rgb_to_hex(rgb):
    return "#" + "".join(f"{round(max(0, min(1, c)) * 255):02X}" for c in rgb)


def _mix(a, b, t):
    return tuple(x + (y - x) * t for x, y in zip(a, b))


def _luminance(rgb):
    def lin(c):
        return c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4
    r, g, b = (lin(c) for c in rgb)
    return 0.2126 * r + 0.7152 * g + 0.0722 * b


@dataclass
class Theme:
    name: str
    bg: str
    line: str = ""
    major: str = ""
    accent: str = ""

    def __post_init__(self):
        """Derive line colours from the background unless given explicitly."""
        bg = _hex_to_rgb(self.bg)
        if _luminance(bg) > 0.35:          # light paper -> darken
            line = _mix(bg, (0.10, 0.12, 0.16), 0.20)
            major = _mix(bg, (0.10, 0.12, 0.16), 0.38)
            accent = _mix(bg, (0.85, 0.30, 0.25), 0.55)
        else:                               # dark paper -> lighten
            line = _mix(bg, (0.92, 0.93, 0.95), 0.16)
            major = _mix(bg, (0.92, 0.93, 0.95), 0.30)
            accent = _mix(bg, (0.95, 0.45, 0.40), 0.45)
        self.line = self.line or _rgb_to_hex(line)
        self.major = self.major or _rgb_to_hex(major)
        self.accent = self.accent or _rgb_to_hex(accent)

    def color(self, role):
        return {"line": self.line, "major": self.major, "accent": self.accent}[role]


PRESET_THEMES = {
    "white": Theme("white", "#FFFFFF"),
    "paper": Theme("paper", "#FAF5E8"),
    "dark": Theme("dark", "#26272B"),
}

# --------------------------------------------------------------------------
# Geometry primitives (mm, top-left origin)
# --------------------------------------------------------------------------
@dataclass
class Line:
    x1: float; y1: float; x2: float; y2: float
    role: str = "line"; width: float = 0.2; dash: tuple | None = None


@dataclass
class Dot:
    x: float; y: float; r: float = 0.35; role: str = "line"


@dataclass
class Rect:
    x: float; y: float; w: float; h: float
    role: str = "major"; width: float = 0.25


@dataclass
class Page:
    w: float
    h: float
    items: list = field(default_factory=list)

    def hline(self, y, x1=0.0, x2=None, **kw):
        self.items.append(Line(x1, y, self.w if x2 is None else x2, y, **kw))

    def vline(self, x, y1=0.0, y2=None, **kw):
        self.items.append(Line(x, y1, x, self.h if y2 is None else y2, **kw))


def _grid(length, step, margin):
    """Grid positions centred on the page with at least `margin` on each side."""
    n = int(math.floor((length - 2 * margin) / step + 1e-9))
    start = (length - n * step) / 2
    return [start + i * step for i in range(n + 1)]


def _top_margin(p: Page):
    return max(12.0, min(25.0, p.h * 0.07))


def _ruled_lines(p: Page, spacing, top=None, bottom=None):
    top = _top_margin(p) if top is None else top
    bottom = p.h - max(8.0, p.h * 0.035) if bottom is None else bottom
    ys, y = [], top
    while y <= bottom + 1e-6:
        ys.append(y)
        y += spacing
    return ys

# --------------------------------------------------------------------------
# Styles
# --------------------------------------------------------------------------
def style_blank(p: Page):
    pass


def style_dotted(p: Page, step=5.0):
    for y in _grid(p.h, step, 5):
        for x in _grid(p.w, step, 5):
            p.items.append(Dot(x, y, 0.35, "major"))


def _ruled(p: Page, spacing):
    top = _top_margin(p)
    p.hline(top, role="major", width=0.3)
    for y in _ruled_lines(p, spacing)[1:]:
        p.hline(y, width=0.2)


def style_ruled_narrow(p: Page):
    _ruled(p, 6.35)          # 1/4 in, "college ruled"


def style_ruled_wide(p: Page):
    _ruled(p, 8.73)          # 11/32 in, "wide ruled"


def style_squared(p: Page, step=5.0):
    xs, ys = _grid(p.w, step, 5), _grid(p.h, step, 5)
    for x in xs:
        p.vline(x, ys[0], ys[-1], width=0.18)
    for y in ys:
        p.hline(y, xs[0], xs[-1], width=0.18)


def style_graph_mm(p: Page):
    """Engineering graph paper: 1 / 5 / 10 mm."""
    xs, ys = _grid(p.w, 10, 8), _grid(p.h, 10, 8)
    x0, x1, y0, y1 = xs[0], xs[-1], ys[0], ys[-1]
    nx, ny = int(round(x1 - x0)), int(round(y1 - y0))
    for i in range(nx + 1):
        role, w = ("major", 0.3) if i % 10 == 0 else ("major", 0.18) if i % 5 == 0 else ("line", 0.08)
        p.vline(x0 + i, y0, y1, role=role, width=w)
    for i in range(ny + 1):
        role, w = ("major", 0.3) if i % 10 == 0 else ("major", 0.18) if i % 5 == 0 else ("line", 0.08)
        p.hline(y0 + i, x0, x1, role=role, width=w)


def style_isometric(p: Page, step=5.0):
    dy = step * math.sqrt(3) / 2
    rows = int((p.h - 10) // dy)
    y = (p.h - rows * dy) / 2
    for r in range(rows + 1):
        off = step / 2 if r % 2 else 0
        x = 5 + off
        while x <= p.w - 5 + 1e-6:
            p.items.append(Dot(x, y, 0.35, "major"))
            x += step
        y += dy


def style_cornell(p: Page, spacing=7.1):
    landscape = p.w > p.h
    header = max(15.0, p.h * (0.10 if landscape else 0.08))
    cue_w = p.w * (0.25 if landscape else 0.30)
    summary_top = p.h * (0.78 if landscape else 0.80)
    p.hline(header, role="major", width=0.35)
    p.hline(summary_top, role="major", width=0.35)
    p.vline(cue_w, header, summary_top, role="major", width=0.35)
    y = header + spacing
    while y < summary_top - 2:
        p.hline(y, width=0.2)
        y += spacing


def style_legal(p: Page, spacing=8.73):
    top = max(20.0, min(32.0, p.h * 0.10))
    margin = min(32.0, p.w * 0.15)
    for y in _ruled_lines(p, spacing, top=top + spacing):
        p.hline(y, width=0.2)
    p.hline(top, role="accent", width=0.25)
    p.hline(top + 1.2, role="accent", width=0.25)
    p.vline(margin, role="accent", width=0.25)
    p.vline(margin + 1.5, role="accent", width=0.25)


def _staves(p: Page, n_lines, line_gap, gap_factor, top=None):
    staff_h = line_gap * (n_lines - 1)
    side = max(10.0, p.w * 0.07)
    top = max(14.0, p.h * 0.06) if top is None else top
    bottom = p.h - max(10.0, p.h * 0.05)
    gap = staff_h * gap_factor
    avail = bottom - top
    n = int((avail + gap) // (staff_h + gap))
    if n < 1:
        return
    # spread leftover space evenly between staves
    gap = (avail - n * staff_h) / max(1, n - 1) if n > 1 else gap
    for s in range(n):
        y0 = top + s * (staff_h + gap)
        for i in range(n_lines):
            p.hline(y0 + i * line_gap, side, p.w - side, role="major", width=0.18)
        # barline at start of each staff
        p.vline(side, y0, y0 + staff_h, role="major", width=0.25)
        p.vline(p.w - side, y0, y0 + staff_h, role="major", width=0.25)


def style_music(p: Page):
    staff_h = max(6.0, min(8.0, min(p.w, p.h) / 26))
    _staves(p, 5, staff_h / 4, 1.7)


def style_guitar_tab(p: Page):
    _staves(p, 6, 2.6, 1.0)


def style_checklist(p: Page, spacing=8.73):
    top = _top_margin(p)
    p.hline(top, role="major", width=0.3)
    side = max(8.0, p.w * 0.05)
    box = min(4.0, spacing * 0.48)
    for y in _ruled_lines(p, spacing)[1:]:
        p.hline(y, width=0.2)
        p.items.append(Rect(side, y - spacing / 2 - box / 2, box, box, "major", 0.25))


def style_handwriting(p: Page):
    """Primary-style 4-line handwriting guides (ascender / x-height / base / descender)."""
    asc, xh, desc, gap = 9.0, 4.5, 3.5, 5.0   # mm
    group = asc + desc
    top = _top_margin(p)
    bottom = p.h - max(8.0, p.h * 0.035)
    side = max(8.0, p.w * 0.05)
    y = top
    while y + group <= bottom:
        base = y + asc
        p.hline(y, side, p.w - side, role="line", width=0.2)
        p.hline(base - xh, side, p.w - side, role="line", width=0.2, dash=(1.2, 1.2))
        p.hline(base, side, p.w - side, role="major", width=0.3)
        p.hline(base + desc, side, p.w - side, role="line", width=0.15)
        y += group + gap


STYLES = {
    # requested
    "blank": style_blank,
    "dotted": style_dotted,
    "ruled-narrow": style_ruled_narrow,
    "ruled-wide": style_ruled_wide,
    "squared": style_squared,
    "cornell": style_cornell,
    "legal": style_legal,
    "music": style_music,
    # extras
    "graph-mm": style_graph_mm,
    "isometric": style_isometric,
    "checklist": style_checklist,
    "guitar-tab": style_guitar_tab,
    "handwriting": style_handwriting,
}

# --------------------------------------------------------------------------
# Renderers
# --------------------------------------------------------------------------
def _f(v):
    return f"{v:.3f}".rstrip("0").rstrip(".")


def render_svg(p: Page, theme: Theme, path: str, title: str):
    """SVG in mm. Colours are CSS custom properties with baked-in fallbacks, so an
    app inlining the SVG can recolour it by setting --paper-bg / --paper-line /
    --paper-major / --paper-accent on a parent element."""
    # group lines by (role, width, dash) into single paths for compact output
    groups: dict = {}
    dots: dict = {}
    rects: dict = {}
    for it in p.items:
        if isinstance(it, Line):
            groups.setdefault((it.role, it.width, it.dash), []).append(
                f"M{_f(it.x1)} {_f(it.y1)}L{_f(it.x2)} {_f(it.y2)}")
        elif isinstance(it, Dot):
            dots.setdefault((it.role, it.r), []).append(f"M{_f(it.x)} {_f(it.y)}h0")
        elif isinstance(it, Rect):
            rects.setdefault((it.role, it.width), []).append(
                f"M{_f(it.x)} {_f(it.y)}h{_f(it.w)}v{_f(it.h)}h{_f(-it.w)}z")

    css = (f".bg{{fill:var(--paper-bg,{theme.bg})}}"
           f".line{{stroke:var(--paper-line,{theme.line})}}"
           f".major{{stroke:var(--paper-major,{theme.major})}}"
           f".accent{{stroke:var(--paper-accent,{theme.accent})}}"
           "path{fill:none}")
    out = [
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{_f(p.w)}mm" height="{_f(p.h)}mm" '
        f'viewBox="0 0 {_f(p.w)} {_f(p.h)}">',
        f"<title>{title}</title>",
        f"<style>{css}</style>",
        f'<rect class="bg" id="background" width="{_f(p.w)}" height="{_f(p.h)}"/>',
        '<g id="pattern">',
    ]
    for (role, w, dash), ds in groups.items():
        da = f' stroke-dasharray="{_f(dash[0])} {_f(dash[1])}"' if dash else ""
        out.append(f'<path class="{role}" stroke-width="{_f(w)}"{da} d="{"".join(ds)}"/>')
    for (role, r), ds in dots.items():
        out.append(f'<path class="{role}" stroke-width="{_f(r * 2)}" stroke-linecap="round" '
                   f'd="{"".join(ds)}"/>')
    for (role, w), ds in rects.items():
        out.append(f'<path class="{role}" stroke-width="{_f(w)}" d="{"".join(ds)}"/>')
    out.append("</g></svg>")
    with open(path, "w", encoding="utf-8") as fh:
        fh.write("\n".join(out))


def render_pdf(p: Page, theme: Theme, path: str, title: str):
    from reportlab.pdfgen import canvas
    from reportlab.lib.colors import HexColor
    from reportlab.lib.units import mm

    c = canvas.Canvas(path, pagesize=(p.w * mm, p.h * mm), pageCompression=1)
    c.setTitle(title)
    c.setCreator("paper_templates.py")
    c.setFillColor(HexColor(theme.bg))
    c.rect(0, 0, p.w * mm, p.h * mm, stroke=0, fill=1)
    c.setLineCap(0)

    def Y(y):
        return (p.h - y) * mm

    for it in p.items:
        if isinstance(it, Line):
            c.setStrokeColor(HexColor(theme.color(it.role)))
            c.setLineWidth(it.width * mm)
            c.setDash([d * mm for d in it.dash] if it.dash else [])
            c.line(it.x1 * mm, Y(it.y1), it.x2 * mm, Y(it.y2))
        elif isinstance(it, Rect):
            c.setDash([])
            c.setStrokeColor(HexColor(theme.color(it.role)))
            c.setLineWidth(it.width * mm)
            c.rect(it.x * mm, Y(it.y + it.h), it.w * mm, it.h * mm, stroke=1, fill=0)
    dots = [it for it in p.items if isinstance(it, Dot)]
    if dots:
        c.setFillColor(HexColor(theme.color(dots[0].role)))
        for d in dots:
            c.circle(d.x * mm, Y(d.y), d.r * mm, stroke=0, fill=1)
    c.showPage()
    c.save()


def build_page(size, orientation, style):
    w, h = SIZES[size]
    if orientation == "landscape":
        w, h = h, w
    p = Page(w, h)
    STYLES[style](p)
    return p

# --------------------------------------------------------------------------
# CLI
# --------------------------------------------------------------------------
def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--out", default="output")
    ap.add_argument("--sizes", nargs="+", default=DEFAULT_SIZES, choices=list(SIZES))
    ap.add_argument("--orientations", nargs="+", default=["portrait", "landscape"],
                    choices=["portrait", "landscape"])
    ap.add_argument("--styles", nargs="+", default=list(STYLES), choices=list(STYLES))
    ap.add_argument("--themes", nargs="+", default=list(PRESET_THEMES), choices=list(PRESET_THEMES))
    ap.add_argument("--bg", help="custom background colour (hex); replaces --themes")
    ap.add_argument("--name", default="custom", help="name for the custom theme")
    ap.add_argument("--formats", nargs="+", default=["pdf", "svg"], choices=["pdf", "svg"])
    ap.add_argument("--list", action="store_true", help="list sizes, styles and themes")
    a = ap.parse_args()

    if a.list:
        print("Sizes:  ", ", ".join(f"{k} {v[0]}x{v[1]}mm" for k, v in SIZES.items()))
        print("Styles: ", ", ".join(STYLES))
        print("Themes: ", ", ".join(f"{t.name} {t.bg}" for t in PRESET_THEMES.values()))
        return

    themes = [Theme(a.name, a.bg)] if a.bg else [PRESET_THEMES[t] for t in a.themes]
    n = 0
    for size in a.sizes:
        for ori in a.orientations:
            for style in a.styles:
                page = build_page(size, ori, style)
                for theme in themes:
                    title = f"{style} – {size} {ori} – {theme.name}"
                    for fmt in a.formats:
                        d = os.path.join(a.out, fmt, size, ori)
                        os.makedirs(d, exist_ok=True)
                        fp = os.path.join(d, f"{size}_{ori}_{style}_{theme.name}.{fmt}")
                        (render_pdf if fmt == "pdf" else render_svg)(page, theme, fp, title)
                        n += 1
    print(f"Wrote {n} files to {a.out}/")


if __name__ == "__main__":
    main()
