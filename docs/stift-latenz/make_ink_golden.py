#!/usr/bin/env python3
"""Generates the reference values for tests/predict.rs and checks the Rust inference against a second one in NumPy.

Rust computes features and output for fixed real strokes. This script independently recomputes them from the same
features and the shipped weights. If the two differ, the model format or the inference is wrong.
"""
import hashlib
import json
from pathlib import Path
import struct
import subprocess

import numpy as np

ROOT = Path(__file__).resolve().parents[2]
HZ = np.array([10.0, 20.0, 30.0, 40.0, 60.0, 80.0])
fixture_path = ROOT / "kritzel-core/tests/golden/ink_model.json"
model = ROOT / "kritzel-core/src/ink_model.bin"
output = ROOT / "target/ink-lab/golden.json"
output.parent.mkdir(parents=True, exist_ok=True)
subprocess.run(
    ["cargo", "run", "--release", "-p", "kritzel-core", "--features", "ink-calibration", "--example", "ink_frames",
     "--", "--golden", str(fixture_path), str(output)],
    cwd=ROOT,
    check=True,
)
produced = json.loads(output.read_text(encoding="utf-8"))

raw = model.read_bytes()
magic, inputs, h1, h2, out_size, nets = struct.unpack("<4s5I", raw[:24])
assert magic == b"INK3"
weights = np.frombuffer(raw[24:], dtype="<f4").astype(np.float64)
mean, std = weights[:inputs], weights[inputs : 2 * inputs]
offset = 2 * inputs
networks = []
for _ in range(nets):
    shapes = [(inputs, h1), (h1,), (h1, h2), (h2,), (h2, out_size), (out_size,)]
    arrays = []
    for shape in shapes:
        n = int(np.prod(shape))
        arrays.append(weights[offset : offset + n].reshape(shape))
        offset += n
    networks.append(arrays)

worst = 0.0
for entry in produced["expected"]:
    features = np.clip((np.array(entry["features"]) - mean) / std, -8, 8)
    outs = [np.tanh(np.tanh(features @ w1 + b1) @ w2 + b2) @ w3 + b3 for w1, b1, w2, b2, w3, b3 in networks]
    out = np.mean(outs, axis=0)
    scale, c, s, speed = entry["state"]
    for result in entry["horizons"]:
        h = result["horizon_ms"]
        x = np.interp(h, np.r_[0, HZ], np.r_[0, out[0::2] * scale + speed * HZ])
        y = np.interp(h, np.r_[0, HZ], np.r_[0, out[1::2] * scale])
        worst = max(worst, abs(x * c - y * s - result["dx"]), abs(x * s + y * c - result["dy"]))
if worst > 0.003:
    raise SystemExit(f"Rust und NumPy weichen um {worst:.4f} mm ab")

fixture = {
    "source": produced["source"],
    "model_sha256": hashlib.sha256(raw).hexdigest(),
    "scope": "Inferenz des Modells bei 40 und 60 ms, unabhängig von der Reichweitenregel. Mit NumPy gegengerechnet.",
    "strokes": produced["strokes"],
    "expected": [
        {"stroke": e["stroke"], "point": e["point"], **result} for e in produced["expected"] for result in e["horizons"]
    ],
}
fixture_path.write_text(json.dumps(fixture, separators=(",", ":")) + "\n", encoding="utf-8")
print(f"{len(fixture['expected'])} Vergleichswerte, grösste Abweichung {worst:.6f} mm, {fixture['model_sha256']}")
