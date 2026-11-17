#!/usr/bin/env python3
"""Compares prediction models for the pen tip offline on Windows recordings.

Usage: python -I vorhersage_vergleich.py stift-desktop-*.log stift-onenote-*.log

Report 20 (22 bytes): x = bytes 2-3, y = bytes 4-5, pressure = bytes 6-7 (16 bits each, little endian),
scan time = bytes 20-21 (0.1 ms, wraps after 6.5 s). The layout was derived from the data
(variation per field), not documented. Coordinate unit about 0.01 mm
(x range up to ~29500 for 302 mm width), only rough.

Error = distance between the predicted position and the one actually measured later
(linearly interpolated between samples). Only stretches with pressure > 0 and gap-free
sampling (scan interval at most 8 ms).
"""
import math
import statistics as st
import sys

UNITS_PER_MM = 97.0
DT = 7.5  # ms


def lade(pfad):
    rows = []
    for zeile in open(pfad):
        p = zeile.split()
        if p[0] == "HID" and p[3] == "20":
            h = bytes.fromhex(p[5])
            rows.append((h[2] | h[3] << 8, h[4] | h[5] << 8, h[6] | h[7] << 8, h[20] | h[21] << 8))
    strecken, cur, prev = [], [], None
    for x, y, pr, c in rows:
        if prev is not None and ((c - prev) & 0xFFFF) not in (74, 75, 76):
            if len(cur) > 12:
                strecken.append(cur)
            cur = []
        prev = c
        if pr > 0:
            cur.append((x / UNITS_PER_MM, y / UNITS_PER_MM))
        else:
            if len(cur) > 12:
                strecken.append(cur)
            cur = []
    if len(cur) > 12:
        strecken.append(cur)
    return strecken


def linfit(pts, n):
    """Line through the last n points, value and slope at the last point (per sampling step)."""
    pts = pts[-n:]
    m = len(pts)
    ts = list(range(-m + 1, 1))
    tm = sum(ts) / m
    out = []
    for k in (0, 1):
        v = [p[k] for p in pts]
        vm = sum(v) / m
        b = sum((t - tm) * (x - vm) for t, x in zip(ts, v)) / sum((t - tm) ** 2 for t in ts)
        out.append((vm - b * tm, b))
    return out


def quadfit(pts, n):
    """Parabola through the last n points (least squares), evaluated at t = h steps."""
    pts = pts[-n:]
    m = len(pts)
    ts = [t for t in range(-m + 1, 1)]
    # Normal equations 3x3
    S = [sum(t ** k for t in ts) for k in range(5)]
    A = [[S[0], S[1], S[2]], [S[1], S[2], S[3]], [S[2], S[3], S[4]]]
    res = []
    for k in (0, 1):
        v = [p[k] for p in pts]
        b = [sum(x * t ** j for t, x in zip(ts, v)) for j in range(3)]
        res.append(solve3(A, b))
    return res


def solve3(A, b):
    M = [r[:] + [b[i]] for i, r in enumerate(A)]
    for i in range(3):
        piv = max(range(i, 3), key=lambda r: abs(M[r][i]))
        M[i], M[piv] = M[piv], M[i]
        if abs(M[i][i]) < 1e-12:
            return [0.0, 0.0, 0.0]
        for r in range(3):
            if r != i:
                f = M[r][i] / M[i][i]
                M[r] = [a - f * c for a, c in zip(M[r], M[i])]
    return [M[i][3] / M[i][i] for i in range(3)]


class Kalman:
    """Constant acceleration, each axis independent. q = process noise, r = measurement noise."""

    def __init__(self, q, r):
        self.q, self.r = q, r

    def lauf(self, pts, h):
        out = [None] * len(pts)
        for k in (0, 1):
            x = [pts[0][k], 0.0, 0.0]
            P = [[1, 0, 0], [0, 100, 0], [0, 0, 100]]
            res = []
            for i, p in enumerate(pts):
                # Prediction (dt = 1 step)
                F = [[1, 1, 0.5], [0, 1, 1], [0, 0, 1]]
                x = [sum(F[a][b] * x[b] for b in range(3)) for a in range(3)]
                FP = [[sum(F[a][c] * P[c][b] for c in range(3)) for b in range(3)] for a in range(3)]
                P = [[sum(FP[a][c] * F[b][c] for c in range(3)) for b in range(3)] for a in range(3)]
                # Noise on the acceleration (discrete white-noise jerk model)
                q = self.q
                Q = [[q / 20, q / 8, q / 6], [q / 8, q / 3, q / 2], [q / 6, q / 2, q]]
                P = [[P[a][b] + Q[a][b] for b in range(3)] for a in range(3)]
                # Korrektur
                S = P[0][0] + self.r
                K = [P[a][0] / S for a in range(3)]
                inn = p[k] - x[0]
                x = [x[a] + K[a] * inn for a in range(3)]
                P = [[P[a][b] - K[a] * P[0][b] for b in range(3)] for a in range(3)]
                res.append(x[:])
            for i, s in enumerate(res):
                if out[i] is None:
                    out[i] = []
                out[i].append(s)
        return out


def modelle():
    def halten(pts, i, h):
        return pts[i]

    def mk_lin(n, g=1.0):
        def f(pts, i, h):
            if i < n - 1:
                return pts[i]
            fit = linfit(pts[: i + 1], n)
            return tuple(a + g * b * h for a, b in fit)
        return f

    def mk_quad(n, g=1.0):
        def f(pts, i, h):
            if i < n - 1:
                return pts[i]
            c = quadfit(pts[: i + 1], n)
            return tuple(a + g * (b * h + cc * h * h) for a, b, cc in c)
        return f

    ms = {"halten (kein Modell)": halten}
    for n in (2, 3, 4):
        ms[f"linear, letzte {n}"] = mk_lin(n)
    for g in (0.5, 0.7):
        ms[f"linear 3, Daempfung {g}"] = mk_lin(3, g)
    for n in (5, 6):
        ms[f"Parabel, letzte {n}"] = mk_quad(n)
        ms[f"Parabel {n}, Daempfung 0.7"] = mk_quad(n, 0.7)
    return ms


def kalman_modell(q, r):
    cache = {}

    def f(pts, i, h):
        key = id(pts)
        if key not in cache:
            cache.clear()
            cache[key] = Kalman(q, r).lauf(pts, h)
        s = cache[key][i]
        return tuple(s[k][0] + s[k][1] * h + 0.5 * s[k][2] * h * h for k in (0, 1))

    return f


def auswerten(strecken, f, h_ms):
    h = h_ms / DT
    hi = int(math.ceil(h))
    fehler, kurve = [], []
    for pts in strecken:
        for i in range(6, len(pts) - hi - 1):
            ziel_t = i + h
            a = int(ziel_t)
            fr = ziel_t - a
            ziel = tuple(pts[a][k] * (1 - fr) + pts[a + 1][k] * fr for k in (0, 1))
            pr = f(pts, i, h)
            e = math.dist(pr, ziel)
            fehler.append(e)
            # Curvature: change of direction over the last 3 points
            v1 = (pts[i][0] - pts[i - 2][0], pts[i][1] - pts[i - 2][1])
            v2 = (pts[i + 2][0] - pts[i][0], pts[i + 2][1] - pts[i][1])
            n1, n2 = math.hypot(*v1), math.hypot(*v2)
            if n1 > 0.3 and n2 > 0.3:
                c = (v1[0] * v2[0] + v1[1] * v2[1]) / (n1 * n2)
                if c < 0.8:
                    kurve.append(e)
    return fehler, kurve


def main():
    strecken = []
    for p in sys.argv[1:]:
        strecken += lade(p)
    n = sum(len(s) for s in strecken)
    v = [math.dist(s[i], s[i - 1]) / DT for s in strecken for i in range(1, len(s))]
    print(f"{len(strecken)} Strecken, {n} Punkte, Tempo Median {st.median(v)*1000/10:.1f} cm/s")
    ms = modelle()
    for q in (0.002, 0.02, 0.2):
        ms[f"Kalman q={q}"] = kalman_modell(q, 0.05)
    for h in (7.5, 15.0, 22.5):
        print(f"\nHorizont {h} ms (Fehler in mm, Median / p95 / Mittel; Kurven = Richtungswechsel)")
        zeilen = []
        for name, f in ms.items():
            e, k = auswerten(strecken, f, h)
            zeilen.append((st.mean(e), name, st.median(e), sorted(e)[int(0.95 * len(e))], st.mean(k) if k else float("nan"), len(k)))
        for m, name, med, p95, km, nk in sorted(zeilen):
            print(f"  {name:28s} {med:5.2f} / {p95:5.2f} / {m:5.2f}   Kurven {km:5.2f} (n={nk})")


if __name__ == "__main__":
    main()
