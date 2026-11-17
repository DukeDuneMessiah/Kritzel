#!/usr/bin/env python3
"""Summarizes a device recording: frame rate, presentations, latency, state of raw path and fullscreen.

py -3.12 tools/ink/trace_stats.py target/stift-traces/trace-*.csv
"""
import csv
import sys
from collections import Counter

import numpy as np


def num(row, key):
    try:
        return float(row.get(key, "nan"))
    except (TypeError, ValueError):
        return float("nan")


def pct(values, *qs):
    values = np.asarray(values, dtype=float)
    values = values[np.isfinite(values)]
    if not len(values):
        return "-"
    return " ".join(f"p{int(q)}={np.percentile(values, q):.2f}" for q in qs) + f" n={len(values)}"


for path in sys.argv[1:]:
    with open(path, newline="") as handle:
        rows = list(csv.DictReader(handle))
    t = np.array([num(r, "t_ms") for r in rows])
    print("==", path, len(rows), "Zeilen", f"{(t[-1] - t[0]) / 1000:.1f} s")
    active = [r for r in rows if num(r, "samples") > 0]
    pressed = [r for r in rows if num(r, "pressure") > 0 and num(r, "samples") > 0]
    print("Zeilen mit Eingabe:", len(active), "davon im Kontakt:", len(pressed))
    print("direct_active:", Counter(r.get("direct_active") for r in rows).most_common(3))
    print("direct_scanout:", Counter(r.get("direct_scanout") for r in rows).most_common(3))
    for key in ("dt_ms", "frame_ms", "samples", "predict_ms", "input_age_ms", "photon_ms", "expected_ms",
                "deadline_ms", "last_acquire_ms", "last_submit_ms", "last_present_ms"):
        print(f"  {key:18}", pct([num(r, key) for r in pressed], 50, 90, 99))
    print("  Bewegungsart:", Counter(r.get("predict_context") for r in pressed).most_common())

    # Frame rates and counters in individual sections with pen activity.
    if rows and "present_count" in rows[0]:
        window = 2000.0
        start = t[0]
        print("  Abschnitte (2 s): UI-Bilder/s Punkte/s Presents/s Nachzeichnungen/s Licht_ms direkt Kontakt%")
        index = 0
        lines = 0
        while start < t[-1] and lines < 400:
            end = start + window
            part = []
            while index < len(rows) and t[index] < end:
                part.append(rows[index])
                index += 1
            if part:
                contact = sum(num(r, "pressure") > 0 for r in part if num(r, "samples") > 0)
                seen = sum(num(r, "samples") for r in part)
                if seen > 0:
                    presents = num(part[-1], "present_count") - num(part[0], "present_count")
                    replays = num(part[-1], "ink_replay_frames_total") - num(part[0], "ink_replay_frames_total")
                    photon = np.nanmedian([num(r, "photon_ms") for r in part])
                    direct = np.nanmean([num(r, "direct_scanout") for r in part])
                    active_share = np.nanmean([num(r, "direct_active") for r in part])
                    print(
                        f"  {(start - t[0]) / 1000:6.1f}s  ui {len(part) / window * 1000:6.1f}  punkte {seen / window * 1000:6.1f}"
                        f"  presents {presents / window * 1000:6.1f}  nachz {replays / window * 1000:6.1f}"
                        f"  licht {photon:5.1f}  direkt {direct:4.2f}  roh {active_share:4.2f}  kontaktbilder {contact}"
                    )
                    lines += 1
            start = end
