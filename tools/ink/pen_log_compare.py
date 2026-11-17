#!/usr/bin/env python3
"""Compares what arrives from the compositor on Linux with the raw reports of the same pen.

    python3 tools/ink/pen_log_compare.py trainingsdaten/vergleich/linux/NAME.log [windows.log ...]

The first file comes from KRITZEL_PEN_LOG; further ones are training recordings (raw reports only) for comparison.
Only reads files, opens no devices. Without NumPy, so that it runs on any system.
"""
import bisect
import statistics
import sys
from collections import Counter

X_MAX, Y_MAX, P_MAX = 30160, 18850, 4095
WIDTH, HEIGHT = 1920, 1200
COUNTS_PER_PX = X_MAX / WIDTH
MM_PER_PX = 0.162


def pct(values, *qs):
    values = sorted(v for v in values if v == v)
    if not values:
        return "-"
    pick = lambda q: values[min(len(values) - 1, int(len(values) * q / 100))]
    return " ".join(f"p{q}={pick(q):.2f}" for q in qs) + f" n={len(values)}"


def hist(values, step=1.0, top=9):
    counted = Counter(round(v / step) * step for v in values)
    total = sum(counted.values()) or 1
    return " ".join(f"{k:g}:{100 * n / total:.1f}%" for k, n in counted.most_common(top))


def read(path):
    raw, wayland = [], []
    for line in open(path, encoding="utf-8-sig", errors="replace"):
        p = line.split()
        if len(p) >= 6 and p[0] == "HID" and p[3] == "20":
            b = bytes.fromhex(p[5])
            if len(b) < 22:
                continue
            get = lambda i: int.from_bytes(b[i:i + 2], "little")
            raw.append(dict(t=float(p[1]), flags=b[1], x=get(2), y=get(4), p=get(6), scan=get(20)))
        elif len(p) >= 3 and p[0] == "WL":
            wayland.append((float(p[1]), p[2], p[3:]))
    return raw, wayland


def raw_summary(name, raw):
    print(f"== {name}: {len(raw)} Rohberichte")
    contact = [r for r in raw if r["p"] > 0]
    arrival, scan = [], []
    for a, b in zip(raw, raw[1:]):
        step = (b["scan"] - a["scan"]) & 0xFFFF
        if a["p"] > 0 and b["p"] > 0 and b["t"] - a["t"] < 60 and step <= 600:
            arrival.append(b["t"] - a["t"])
            scan.append(step / 10)
    print("  Abtastabstand ms    ", hist(scan, 0.5, 4))
    print("  Ankunftsabstand ms  ", hist(arrival, 1.0), "|", pct(arrival, 50, 95, 99))
    print("  Druck im Kontakt    ", pct([r["p"] / P_MAX for r in contact], 10, 50, 90))
    print("  Flags im Kontakt    ", Counter(f"{r['flags']:02x}" for r in contact).most_common(4))
    still = []
    for a, b in zip(contact, contact[1:]):
        if b["t"] - a["t"] < 20:
            still.append(((b["x"] - a["x"]) ** 2 + (b["y"] - a["y"]) ** 2) ** 0.5 / 97)
    print("  Weg je Bericht mm   ", pct(still, 50, 90, 99))
    print("  Gleiche Position    ", f"{100 * sum(s == 0 for s in still) / max(len(still), 1):.2f} % der Kontaktberichte")


def main():
    raw, events = read(sys.argv[1])
    raw_summary("Linux roh", raw)

    poses = []
    down, tick = False, None
    for t, kind, rest in events:
        if kind == "down":
            down = True
        elif kind in ("up", "out", "removed"):
            down = False
        elif kind == "pose":
            poses.append(dict(t=t, x=float(rest[0]), y=float(rest[1]), p=float(rest[2]), down=down, tick=None))
        elif kind == "frame" and poses and poses[-1]["tick"] is None:
            poses[-1]["tick"] = int(rest[0])
    contact = [p for p in poses if p["down"]]
    print(f"== Linux Compositor: {len(poses)} Positionen, davon {len(contact)} im Kontakt, "
          f"{sum(e[1] == 'down' for e in events)} Striche")

    # Window position: the most frequent offset at which raw point and position match.
    times = [r["t"] for r in raw]
    offsets = Counter()
    for pose in poses[::5]:
        i = bisect.bisect_right(times, pose["t"]) - 1
        if i >= 0 and pose["t"] - times[i] < 8:
            r = raw[i]
            offsets[(round(r["x"] / COUNTS_PER_PX - pose["x"]), round(r["y"] / COUNTS_PER_PX - pose["y"]))] += 1
    origin = offsets.most_common(1)[0][0] if offsets else (0, 0)
    print("  Fensterlage px      ", origin, "Treffer", offsets.most_common(1)[0][1] if offsets else 0, "von", len(poses[::5]))

    # Match each position to the raw report whose location fits best, among the newest ones before arrival.
    matched = []
    last_index = -1
    for pose in poses:
        hi = bisect.bisect_right(times, pose["t"] + 2)
        lo = bisect.bisect_left(times, pose["t"] - 80)
        best, best_d = None, 1e9
        for i in range(max(lo, last_index), hi):
            r = raw[i]
            d = ((r["x"] / COUNTS_PER_PX - origin[0] - pose["x"]) ** 2 + (r["y"] / COUNTS_PER_PX - origin[1] - pose["y"]) ** 2) ** 0.5
            if d < best_d - 1e-6:
                best, best_d = i, d
        if best is None:
            continue
        pose["raw"], pose["error"] = best, best_d
        last_index = best
        matched.append(pose)
    errors = [p["error"] for p in matched]
    print("  Ortsfehler zu roh px", pct(errors, 50, 90, 99, 100))
    delay = [p["t"] - raw[p["raw"]]["t"] for p in matched if p["error"] < 2]
    print("  Compositor später ms", pct(delay, 5, 50, 90, 99), "|", hist(delay, 1.0, 7))
    in_contact = [p for p in matched if p["down"] and p["error"] < 2]
    used = {p["raw"] for p in in_contact}
    first, last = (min(used), max(used)) if used else (0, 0)
    skipped = 0
    for a, b in zip(in_contact, in_contact[1:]):
        gap = b["raw"] - a["raw"]
        if 1 < gap <= 6 and raw[b["raw"]]["t"] - raw[a["raw"]]["t"] < 60:
            skipped += gap - 1
    print("  Rohberichte ohne eigene Position:", skipped, "von", len(in_contact))

    # Repeated positions: same coordinate although the raw point has already moved on.
    repeats, moved_repeats = 0, 0
    for a, b in zip(contact, contact[1:]):
        if a["x"] == b["x"] and a["y"] == b["y"] and b["t"] - a["t"] < 25:
            repeats += 1
    print("  Wiederholte Position im Kontakt:", repeats, f"= {100 * repeats / max(len(contact), 1):.2f} %")

    # Time: what the predictor sees as the interval on Linux.
    dt = []
    zero = 0
    for a, b in zip(contact, contact[1:]):
        if a["tick"] is None or b["tick"] is None or b["t"] - a["t"] > 60:
            continue
        step = b["tick"] - a["tick"]
        dt.append(step)
        zero += step <= 0
    print("  Zeitstempelabstand  ", hist(dt, 1.0, 12))
    print("  Abstand 0 ms        ", zero, f"= {100 * zero / max(len(dt), 1):.2f} %, jeweils Neustart der Vorhersage")
    print("  Ankunftsalter Kernel", pct([p["t"] - p["tick"] for p in poses if p["tick"] is not None], 5, 50, 90, 99))

    # Druck
    print("  Druck Compositor    ", pct([p["p"] for p in contact], 10, 50, 90))
    print("  Druck genau 0,5     ", sum(p["p"] == 0.5 for p in contact), "im Kontakt,", sum(p["p"] == 0.5 for p in poses), "gesamt")
    print("  Druck genau 0       ", sum(p["p"] == 0 for p in contact), "im Kontakt")
    pairs = [(raw[p["raw"]]["p"] / P_MAX, p["p"]) for p in in_contact]
    for lo, hi in ((0, .05), (.05, .1), (.1, .2), (.2, .3), (.3, .5), (.5, .7), (.7, 1.01)):
        part = [w for r, w in pairs if lo <= r < hi]
        if part:
            print(f"    roh {lo:4.2f}-{hi:4.2f}: Compositor Median {statistics.median(part):.3f}, n={len(part)}")

    # Start and end of a contact
    starts, ends = [], []
    previous = None
    for t, kind, _ in events:
        if kind == "down":
            i = bisect.bisect_right(times, t) - 1
            j = i
            while j > 0 and raw[j]["p"] > 0 and t - raw[j]["t"] < 200:
                j -= 1
            starts.append(t - raw[j + 1]["t"] if j + 1 <= i else float("nan"))
        elif kind == "up":
            i = bisect.bisect_right(times, t) - 1
            j = i
            while j > 0 and raw[j]["p"] == 0 and t - raw[j]["t"] < 200:
                j -= 1
            ends.append(t - raw[j + 1]["t"] if j + 1 <= i else float("nan"))
    print("  Aufsetzen später ms ", pct(starts, 50, 90, 99))
    print("  Abheben später ms   ", pct(ends, 50, 90, 99))

    # Speed from both sources: jitter of the stream as the predictor sees it.
    def velocity_noise(points):
        noise = []
        for a, b, c in zip(points, points[1:], points[2:]):
            if c[0] - a[0] > 40:
                continue
            first = ((b[1] - a[1]) ** 2 + (b[2] - a[2]) ** 2) ** 0.5
            second = ((c[1] - b[1]) ** 2 + (c[2] - b[2]) ** 2) ** 0.5
            noise.append(abs(second - first) * MM_PER_PX)
        return noise

    window = [(p["t"], p["x"], p["y"]) for p in contact]
    direct = [(raw[p["raw"]]["t"], raw[p["raw"]]["x"] / COUNTS_PER_PX, raw[p["raw"]]["y"] / COUNTS_PER_PX) for p in in_contact]
    print("  Wegänderung je Bericht mm: Compositor", pct(velocity_noise(window), 50, 95, 99))
    print("                             roh       ", pct(velocity_noise(direct), 50, 95, 99))

    for path in sys.argv[2:]:
        other, _ = read(path)
        raw_summary(path.rsplit("/", 1)[-1], other)


if __name__ == "__main__":
    main()
