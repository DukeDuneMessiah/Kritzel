# HISTORICAL: the current trainer is train_context_model.py, see trainingsdaten/README.md.
#!/usr/bin/env python3
"""Trains the pen predictor from all recordings and writes kritzel-core/src/predict_prior.bin.

    python vorhersage_training.py --pruefen            # training without test recordings, numbers on the test recordings, writes nothing
    python vorhersage_training.py --schreiben          # training with ALL recordings, writes the weights

Model (see kritzel-core/src/predict.rs): last 24 positions relative to the current one, rotated into the direction of travel, linear
onto the displacement for +10..+80 ms, separate weights per speed range (25, 100, 300, 900 mm/s, softly blended). Ridge plus a
penalty on the jerk of the visible predicted piece. Do not round positions: winit delivers himetric, i.e. finer than a pixel.
Needs numpy. Test recordings: file names containing a part from --test (default 100d, 100e).
"""
import argparse
import glob
import os
import struct
import numpy as np

HIER = os.path.dirname(os.path.abspath(__file__))
ZIEL = os.path.join(HIER, "..", "..", "docs", "stift-latenz", "legacy", "predict_prior.bin")
STEP = 7.5
HZ = np.array([10.0, 20.0, 30.0, 40.0, 60.0, 80.0])
K = 24
ZENTREN = np.log(np.array([25.0, 100.0, 300.0, 900.0]))
UNIT = 1 / 97.0  # mm per digitizer unit, rough
LAMBDA, MU, PRIOR = 1.0, 3.0, 500.0


def lade(pfad):
    out, cur, prev = [], [], None
    for z in open(pfad, encoding="utf-8"):
        p = z.split()
        if len(p) < 6 or p[0] != "HID" or p[3] != "20":
            continue
        h = bytes.fromhex(p[5])
        x, y, pr, c = h[2] | h[3] << 8, h[4] | h[5] << 8, h[6] | h[7] << 8, h[20] | h[21] << 8
        gap = prev is not None and not (74 <= ((c - prev) & 0xFFFF) <= 76)
        prev = c
        if gap or pr == 0:
            if len(cur) > 30:
                out.append(np.array(cur))
            cur = []
        if pr > 0:
            cur.append((x * UNIT, y * UNIT))
    if len(cur) > 30:
        out.append(np.array(cur))
    return out


def glieder(sp):
    x = np.clip(np.log(np.maximum(sp, 1.0)), ZENTREN[0], ZENTREN[-1])
    m = np.zeros((len(sp), len(ZENTREN)))
    for i in range(len(ZENTREN) - 1):
        a, b = ZENTREN[i], ZENTREN[i + 1]
        t = (x - a) / (b - a)
        ein = (x >= a) & (x <= b)
        m[ein, i] = 1 - t[ein]
        m[ein, i + 1] = t[ein]
    return m / np.maximum(m.sum(1, keepdims=True), 1e-9)


def daten(strokes, start=3):
    hi = int(np.ceil(HZ[-1] / STEP)) + 1
    Fs, Ys, Hs, Ids, Sp = [], [], [], [], []
    for sid, s in enumerate(strokes):
        n = len(s)
        if n < start + hi + 2:
            continue
        idx = np.arange(start, n - hi)
        cur = s[idx]
        d = cur - s[np.maximum(idx - 3, 0)]
        h = np.arctan2(d[:, 1], d[:, 0])
        c, si = np.cos(h), np.sin(h)
        lag = np.maximum(idx[:, None] - np.arange(1, K + 1)[None, :], 0)
        ux, uy = s[lag, 0] - cur[:, 0][:, None], s[lag, 1] - cur[:, 1][:, None]
        f = np.zeros((len(idx), 2 * K))
        f[:, 0::2] = ux * c[:, None] + uy * si[:, None]
        f[:, 1::2] = -ux * si[:, None] + uy * c[:, None]
        y = np.zeros((len(idx), 2 * len(HZ)))
        for j, st in enumerate(HZ / STEP):
            a0 = idx + int(st)
            fr = st - int(st)
            t = s[a0] * (1 - fr) + s[a0 + 1] * fr - cur
            y[:, 2 * j] = t[:, 0] * c + t[:, 1] * si
            y[:, 2 * j + 1] = -t[:, 0] * si + t[:, 1] * c
        Fs.append(f)
        Ys.append(y)
        Hs.append(h)
        Ids.append(np.c_[np.full(len(idx), sid), idx])
        Sp.append(np.hypot(*(cur - s[np.maximum(idx - 4, 0)]).T) / (4 * STEP) * 1000)
    return np.vstack(Fs), np.vstack(Ys), np.concatenate(Hs), np.vstack(Ids), np.concatenate(Sp)


def ruck(F, h, ids):
    """g = f_t - 2 f'_{t-1} + f'_{t-2}, predecessors rotated into the coordinate system of t."""
    i = np.where((ids[2:, 0] == ids[:-2, 0]) & (ids[2:, 1] == ids[:-2, 1] + 2))[0] + 2

    def rot(f, da):
        c, s = np.cos(da)[:, None], np.sin(da)[:, None]
        o = np.zeros_like(f)
        o[:, 0::2] = f[:, 0::2] * c - f[:, 1::2] * s
        o[:, 1::2] = f[:, 0::2] * s + f[:, 1::2] * c
        return o

    return F[i] - 2 * rot(F[i - 1], h[i - 1] - h[i]) + rot(F[i - 2], h[i - 2] - h[i]), i


def trainiere(F, Y, h, ids, sp):
    """Per speed range: weights W plus the sums A, b, B scaled to PRIOR points, for online learning."""
    G, gi = ruck(F, h, ids)
    m = glieder(sp)
    Ws, As, bs, Bs = [], [], [], []
    for r in range(len(ZENTREN)):
        w = m[:, r] + 1e-4
        wg = (m[gi, r] + 1e-4)[:, None]
        A = (F * w[:, None]).T @ F
        b = (F * w[:, None]).T @ Y
        B = MU * (G * wg).T @ G
        Ws.append(np.linalg.solve(A + LAMBDA * w.sum() / 1000 * np.eye(2 * K) + B, b))
        s = PRIOR / w.sum()
        As.append(A * s)
        bs.append(b * s)
        Bs.append(B * s)
    return np.array(Ws), np.array(As), np.array(bs), np.array(Bs)


def bericht(name, P, Y, h, ids, sp):
    teile = [f"{name:26s}"]
    for hz in (40.0, 60.0):
        j = int(np.where(HZ == hz)[0][0])
        e = P[:, 2 * j : 2 * j + 2] - Y[:, 2 * j : 2 * j + 2]
        err = np.hypot(e[:, 0], e[:, 1])
        tv = Y[:, 2 * j : 2 * j + 2]
        over = np.maximum((e * tv).sum(1) / np.maximum(np.hypot(tv[:, 0], tv[:, 1]), 1e-6), 0)
        c, s = np.cos(h), np.sin(h)
        gx = P[:, 2 * j] * c - P[:, 2 * j + 1] * s
        gy = P[:, 2 * j] * s + P[:, 2 * j + 1] * c
        ok = (ids[2:, 0] == ids[:-2, 0]) & (ids[2:, 1] == ids[:-2, 1] + 2)
        jerk = np.hypot(gx[2:] - 2 * gx[1:-1] + gx[:-2], gy[2:] - 2 * gy[1:-1] + gy[:-2])[ok]
        spj = sp[2:][ok]
        b = []
        for lo, hi in ((0, 60), (60, 250), (250, 1e9)):
            m, mj = (sp >= lo) & (sp < hi), (spj >= lo) & (spj < hi)
            b.append(f"{err[m].mean():5.2f}/{over[m].mean():4.2f}/{jerk[mj].mean():4.2f}")
        teile.append(f"{int(hz)} ms: {err.mean():5.2f} p95 {np.percentile(err, 95):5.2f} | langsam {b[0]} mittel {b[1]} schnell {b[2]}")
    print(" || ".join(teile), flush=True)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--pruefen", action="store_true")
    ap.add_argument("--schreiben", action="store_true")
    ap.add_argument("--test", nargs="*", default=["100d", "100e"])
    a = ap.parse_args()
    tr, te = [], []
    for f in sorted(glob.glob(os.path.join(HIER, "stift-*.log"))):
        name = os.path.basename(f)
        if "test" in name or "vergleich" in name:
            continue
        s = lade(f)
        print(f"{name}: {len(s)} Striche, {sum(map(len, s))} Punkte")
        (te if any(t in name for t in a.test) else tr).append(s)
    tr = [x for s in tr for x in s]
    te = [x for s in te for x in s]
    if a.pruefen:
        F, Y, h, ids, sp = daten(tr)
        Ft, Yt, ht, idst, spt = daten(te)
        Ws, *_ = trainiere(F, Y, h, ids, sp)
        mt = glieder(spt)
        P = sum(mt[:, r : r + 1] * (Ft @ Ws[r]) for r in range(len(ZENTREN)))
        print("Je Tempobereich: Fehler/Überschwingen/Ruck in mm. Ohne Online-Lernen.")
        bericht("keine Vorhersage", np.zeros_like(Yt), Yt, ht, idst, spt)
        bericht("Modell", P, Yt, ht, idst, spt)
    if a.schreiben:
        F, Y, h, ids, sp = daten(tr + te)
        Ws, As, bs, Bs = trainiere(F, Y, h, ids, sp)
        with open(ZIEL, "wb") as o:
            o.write(struct.pack("<4I", len(ZENTREN), len(HZ), K, 1))
            o.write(struct.pack("<d", PRIOR))
            o.write(struct.pack("<d", LAMBDA))
            for arr in (Ws, As, bs, Bs):
                o.write(arr.astype("<f8").tobytes())
        print(f"Geschrieben: {os.path.normpath(ZIEL)}, {os.path.getsize(ZIEL)} Byte, {len(F)} Punkte")


if __name__ == "__main__":
    main()
