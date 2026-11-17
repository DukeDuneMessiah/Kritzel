#!/usr/bin/env python3
"""Reproduces the unchanged predictor; changes neither weights nor app settings.

Requirement: numpy and `cargo build --release -p kritzel-core --example predict_lab`.
    py -3.12 docs/stift-latenz/prediction_audit.py

Rust replay: real production model with causal online learning, existing lab evaluation limits.
Python comparison: the same shipped weights frozen, only long strokes as in the training script.
Both are position comparisons from HID logs, not an input-to-photon measurement and not a new holdout proof.
"""

import argparse
import hashlib
import importlib.util
import json
import math
import os
from pathlib import Path
import struct
import subprocess

import numpy as np

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
TRAIN = HERE / "stift-aufnahme100b-20261104-185833.log"
TEST = [HERE / "stift-aufnahme100d-20261104-203717.log",
        HERE / "stift-aufnahme100e-mittel-20261104-212632.log"]
HORIZONS = (40, 60, 70, 80)


def coverage(path):
    """Contact segments including short contacts; gap rule as in the previous lab."""
    lengths, current, previous = [], 0, None
    for line in path.read_text(encoding="utf-8").splitlines():
        parts = line.split()
        if len(parts) < 6 or parts[0] != "HID" or parts[3] != "20":
            continue
        data = bytes.fromhex(parts[5])
        pressure = int.from_bytes(data[6:8], "little")
        tick = int.from_bytes(data[20:22], "little")
        gap = previous is not None and not 74 <= ((tick - previous) & 65535) <= 76
        previous = tick
        if gap or pressure == 0:
            if current:
                lengths.append(current)
            current = 0
        if pressure > 0:
            current += 1
    if current:
        lengths.append(current)
    return {"contacts_or_gap_segments": len(lengths), "contact_samples": sum(lengths),
            "segments_le12": sum(n <= 12 for n in lengths),
            "segments_le30": sum(n <= 30 for n in lengths),
            "rust_scored_points_by_horizon": {
                str(h): sum(max(0, n - math.ceil(h / 7.5) - 1 - 8)
                            for n in lengths if n > 12) for h in HORIZONS}}


def stats(values):
    return {"mean": float(np.mean(values)), "p95": float(np.percentile(values, 95)),
            "p99": float(np.percentile(values, 99))}


def frozen_report(training, blob):
    """Offline inference only; no renewed fitting to the evaluated files."""
    nr, nh, k, version = struct.unpack_from("<4I", blob)
    assert (nr, nh, k, version) == (4, 6, 24, 1)
    weights = np.frombuffer(blob, dtype="<f8", offset=32, count=nr * 2 * k * 2 * nh)
    weights = weights.reshape(nr, 2 * k, 2 * nh)
    strokes = [s for p in TEST for s in training.lade(str(p))]
    features, truth, heading, ids, speed = training.daten(strokes)
    membership = training.glieder(speed)
    predicted = sum(membership[:, r:r+1] * (features @ weights[r]) for r in range(nr))
    output = {"scored_long_stroke_points": len(features), "horizons": {}}
    for horizon in HORIZONS:
        # The Rust predictor interpolates 70 ms between 60 and 80 ms in the same way.
        def at(table):
            return np.column_stack([
                [np.interp(horizon, training.HZ, row[axis::2]) for row in table]
                for axis in range(2)])
        p, y = at(predicted), at(truth)
        error = p - y
        overshoot = np.maximum(np.sum(error * y, axis=1) /
                               np.maximum(np.linalg.norm(y, axis=1), 1e-6), 0)
        c, s = np.cos(heading), np.sin(heading)
        world = np.column_stack((p[:, 0] * c - p[:, 1] * s,
                                 p[:, 0] * s + p[:, 1] * c))
        consecutive = (ids[2:, 0] == ids[:-2, 0]) & (ids[2:, 1] == ids[:-2, 1] + 2)
        jerk = np.linalg.norm(world[2:] - 2 * world[1:-1] + world[:-2], axis=1)
        output["horizons"][str(horizon)] = {
            "error_mm": stats(np.linalg.norm(error, axis=1)),
            "overshoot_along_future_displacement_mm": stats(overshoot),
            "tail_second_difference_mm": stats(jerk[consecutive])}
    return output


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--lab", type=Path, default=ROOT / "target/release/examples" /
                        ("predict_lab.exe" if os.name == "nt" else "predict_lab"))
    parser.add_argument("--out", type=Path, default=HERE / "auswertung-2026-11-05")
    args = parser.parse_args()
    if not args.lab.is_file():
        parser.error("Zuerst das Rust-Beispiel im Release-Modus bauen.")
    args.out.mkdir(parents=True, exist_ok=True)
    prior = HERE / "legacy/predict_prior.bin"
    inputs = [TRAIN, *TEST, HERE / "vorhersage_training.py", Path(__file__).resolve(),
              ROOT / "kritzel-core/src/predict.rs", ROOT / "kritzel-core/examples/predict_lab.rs",
              prior, ROOT / "kritzel-desktop/src/editor.rs", ROOT / "kritzel-desktop/src/pen.rs"]
    report = {"input_sha256": {p.relative_to(ROOT).as_posix(): hashlib.sha256(p.read_bytes()).hexdigest()
                               for p in inputs},
              "lab_binary_sha256": hashlib.sha256(args.lab.read_bytes()).hexdigest(),
              "numpy_version": np.__version__,
              "scope": "HID-Positionsreplay; keine physische Latenzmessung; Prior-Trainingssplit ungesichert",
              "coverage": {p.name: coverage(p) for p in [TRAIN, *TEST]}, "rust_runs": {}}
    for horizon in HORIZONS:
        env = {k: v for k, v in os.environ.items() if not k.startswith("LAB_")}
        env["LAB_L"] = str(horizon)
        command = [str(args.lab.resolve()), "--train", str(TRAIN), "--test", *map(str, TEST)]
        run = subprocess.run(command, env=env, cwd=ROOT, text=True, capture_output=True, check=True)
        name = f"rust-replay-{horizon}ms.txt"
        (args.out / name).write_text(run.stdout, encoding="utf-8")
        report["rust_runs"][str(horizon)] = {"output": name, "online_learning": True,
                                               "test_logs": [p.name for p in TEST]}
    spec = importlib.util.spec_from_file_location("training_reference", HERE / "vorhersage_training.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    report["frozen_prior"] = frozen_report(module, prior.read_bytes())
    (args.out / "baseline.json").write_text(json.dumps(report, ensure_ascii=False, indent=2,
                                                       allow_nan=False) + "\n", encoding="utf-8")
    print(f"Vier Rust-Replays, eingefrorener Prior und Abdeckung: {args.out}")


if __name__ == "__main__":
    main()
