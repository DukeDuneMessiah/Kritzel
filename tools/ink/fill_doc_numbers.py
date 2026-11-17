#!/usr/bin/env python3
"""Enters the measured values from kontext-2026-11-07 (local-only) into the table of the prediction docs."""
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
BASE = ROOT / "docs/stift-latenz/kontext-2026-11-07"
DOC = ROOT / "docs/stift-latenz/PREDICTION_AND_PIPELINE_2026-11-07.md"


def row(name):
    data = json.loads((BASE / name).read_text(encoding="utf-8"))
    return next(r for r in data["current"] if r["speed_mm_s"] == "alle")


def german(value):
    return f"{value:.2f}".replace(".", ",")


text = DOC.read_text(encoding="utf-8")
for suffix, name in (("R3", "frames-r3-26ms.json"), ("R2", "frames-r2-26ms.json")):
    r = row(name)
    for key, value in (
        ("RUECK50", r["lag_mm"]["p50"]),
        ("RUECK95", r["lag_mm"]["p95"]),
        ("OVER95", r["overshoot_mm"]["p95"]),
        ("OVER99", r["overshoot_mm"]["p99"]),
        ("FLACK", r["flicker_mm"]["p95"]),
        ("QUER", r["cross_mm"]["p95"]),
    ):
        text = text.replace(f"{key}_{suffix}", f"**{german(value)}**")
r = row("frames-r3-12ms.json")
text = text.replace("R12_R3", german(r["lag_mm"]["p50"])).replace("F12_R3", german(r["flicker_mm"]["p95"]))
print("Overshoot P95 bei 12 ms:", r["overshoot_mm"]["p95"])
DOC.write_text(text, encoding="utf-8")
