#!/usr/bin/env python3
"""Puts all device recordings side by side, Linux and Windows: what does the pen path cost on which system?

    python3 tools/ink/vergleich.py           (py -3.12 on Windows)

Reads trainingsdaten/vergleich/<system>/*.csv. Only lines in contact count; values are medians in ms.
The columns come from the same code and are therefore comparable. Movements and window state may differ.
"""
import csv
import statistics
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2] / "trainingsdaten/vergleich"


def number(row, key):
    try:
        value = float(row.get(key, "nan"))
    except (TypeError, ValueError):
        return float("nan")
    return value


def median(rows, key):
    values = [number(row, key) for row in rows]
    values = [value for value in values if value == value]
    return statistics.median(values) if values else float("nan")


print(f"{'System':8} {'Aufnahme':42} {'s':>4} {'Kontakt':>8} {'Licht':>6} {'Mittel':>7} {'Stichtag':>9} {'Vorlauf':>8} {'UI/s':>5} {'Bilder/s':>9} {'Roh %':>6}")
for system in ("linux", "windows"):
    for path in sorted((ROOT / system).glob("*.csv")):
        with open(path, newline="") as handle:
            rows = list(csv.DictReader(handle))
        if len(rows) < 2:
            continue
        pressed = [row for row in rows if number(row, "pressure") > 0 and number(row, "samples") > 0]
        seconds = (number(rows[-1], "t_ms") - number(rows[0], "t_ms")) / 1000
        images = number(rows[-1], "present_count") - number(rows[0], "present_count")
        raw = 100 * sum(row.get("direct_active") == "1" for row in pressed) / max(len(pressed), 1)
        print(
            f"{system:8} {path.stem[:42]:42} {seconds:4.0f} {len(pressed):8d} {median(pressed, 'photon_ms'):6.1f}"
            f" {median(pressed, 'expected_ms'):7.1f} {median(pressed, 'deadline_ms'):9.1f} {median(pressed, 'predict_ms'):8.1f}"
            f" {len(rows) / seconds:5.0f} {images / seconds:9.0f} {raw:6.0f}"
        )
