#!/usr/bin/env python3
"""Shows how often the UI runs a pass when idle, while hovering and in contact, plus an excerpt with raw values.

py -3.12 tools/ink/trace_passes.py target/stift-traces/trace.csv [start_time_s]
"""
import csv
import sys

import numpy as np

path = sys.argv[1]
start = float(sys.argv[2]) if len(sys.argv) > 2 else None
fields = ["t_ms", "samples", "dt_ms", "frame_ms", "pressure", "hover_x", "present_count", "predict_ms", "last_acquire_ms"]
rows = []
with open(path, newline="") as handle:
    for row in csv.DictReader(handle):
        rows.append([float(row[f]) if row[f] not in ("", "NaN") else np.nan for f in fields])
data = np.array(rows)
t, samples, dt, frame, pressure, hover, presents, predict, acquire = data.T
seconds = np.floor((t - t[0]) / 1000).astype(int)
counts = np.bincount(seconds)
inputs = np.bincount(seconds, weights=samples)
contact = np.bincount(seconds, weights=(pressure > 0) * samples)
print("Sekunden gesamt", len(counts), "Durchläufe je Sekunde (Median) nach Zustand:")
for name, mask in (
    ("Ruhe (keine Punkte)", inputs == 0),
    ("nur wenig Eingabe (<20 Punkte/s)", (inputs > 0) & (inputs < 20)),
    ("Kontakt (>=20 Punkte/s)", contact >= 20),
):
    if mask.any():
        print(f"  {name:36} {np.median(counts[mask]):8.0f}  ({mask.sum()} s)")
print("Hover-Zeilen (hover_x gesetzt):", int(np.isfinite(hover).sum()), "von", len(t))
print("Zeilen ohne Punkte:", int((samples == 0).sum()), "mit Punkten:", int((samples > 0).sum()))
quiet = (samples == 0)
print("Abstand der Durchläufe ohne Punkte: p50 %.2f p90 %.2f ms" % (np.nanpercentile(dt[quiet], 50), np.nanpercentile(dt[quiet], 90)))
print("Rechenzeit je Durchlauf ohne Punkte: p50 %.3f p90 %.3f ms" % (np.nanpercentile(frame[quiet], 50), np.nanpercentile(frame[quiet], 90)))
if start is None:
    busiest = np.argmax(contact)
    start = float(busiest)
index = np.searchsorted(t - t[0], start * 1000)
print(f"\nAusschnitt ab {start:.1f} s: t_ms dt frame punkte druck presents vorlauf acquire")
for row in data[index : index + 40]:
    print(
        f"{row[0]:10.2f} {row[2]:7.2f} {row[3]:6.3f} {int(row[1]):2d} {row[4]:5.2f} {row[6]:8.0f} {row[7]:6.1f} {row[8]:6.2f}"
    )
