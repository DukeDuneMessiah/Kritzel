#!/usr/bin/env python3
"""Evaluates ~/kritzel-latenz.log: offset between the raw pen and the cursor plane."""
import bisect, math, os, re

raw = []; cur = []
for l in open(os.path.expanduser("~/kritzel-latenz.log"), errors="ignore"):
    if l.startswith("RAW"):
        a = l.split(); raw.append((float(a[1]), float(a[2]), float(a[3])))
    elif "cursor A" in l and "plane_update_arm" in l:
        m = re.search(r"\s(\d+\.\d+):", l); d = re.findall(r"(\d+)x(\d+)([+-]\d+)([+-]\d+)", l)
        s = re.search(r"scanline=(\d+)", l); f = re.search(r"frame=(\d+)", l)
        if m and d:
            cur.append((float(m[1]) * 1000, int(d[-1][2]), int(d[-1][3]), int(s[1]), int(f[1])))
print("raw", len(raw), "cursor", len(cur))
dt = sorted(b[0] - a[0] for a, b in zip(cur, cur[1:]) if b[0] - a[0] < 200)
print("Cursor-Updates: Abstand median %.1f ms, %.0f/s" % (dt[len(dt) // 2], 1000 * len(dt) / sum(dt)))
fd = [b[4] - a[4] for a, b in zip(cur, cur[1:]) if b[0] - a[0] < 200]
print("Bilder zwischen Updates: 1=%d 2=%d 3+=%d" % (fd.count(1), fd.count(2), sum(x >= 3 for x in fd)))
ru = [raw[0]]
for r in raw[1:]:
    if r[1:] != ru[-1][1:]:
        ru.append(r)
T = [r[0] for r in ru]


def at(t):
    i = bisect.bisect_left(T, t)
    if i <= 0 or i >= len(T):
        return None
    a, b = ru[i - 1], ru[i]
    if b[0] - a[0] > 60:
        return None
    f = (t - a[0]) / (b[0] - a[0])
    return (a[1] + f * (b[1] - a[1]), a[2] + f * (b[2] - a[2]))


def fit(x, y):
    mx, my = sum(x) / len(x), sum(y) / len(y)
    sxx = sum((v - mx) ** 2 for v in x); sxy = sum((v - mx) * (w - my) for v, w in zip(x, y))
    return sxy / sxx, my - sxy / sxx * mx


res = {}
for k10 in range(-100, 1001, 5):
    k = k10 / 10; q = []; c2 = []
    for c in cur:
        p = at(c[0] - k)
        if p:
            q.append(p); c2.append(c)
    if len(q) < 20:
        continue
    m, bx = fit([a[0] for a in q], [c[1] for c in c2]); n, by = fit([a[1] for a in q], [c[2] for c in c2])
    e = [(m * a[0] + bx - c[1]) ** 2 + (n * a[1] + by - c[2]) ** 2 for a, c in zip(q, c2)]
    res[k] = math.sqrt(sum(e) / len(e))
b = min(res, key=res.get)
print("Versatz Stift (Kernel) bis Cursor-Plane: %.1f ms, Fehler %.1f Pixel" % (b, res[b]))
