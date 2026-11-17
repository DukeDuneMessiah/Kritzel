#!/usr/bin/env python3
"""Measures on unseen recordings what several averaged networks bring compared with a single one.

py -3.12 tools/ink/ensemble.py r3-15min net1.bin net2.bin ...
"""
import json
from pathlib import Path
import struct
import sys

import numpy as np

ROOT = Path(__file__).resolve().parents[2]
ROWS = ROOT / "target/ink-lab/rows"
HZ = np.array([10.0, 20.0, 30.0, 40.0, 60.0, 80.0])


def read_net(path):
    raw = Path(path).read_bytes()
    _, inputs, h1, h2, output, _ = struct.unpack("<4s5I", raw[:24])
    weights = np.frombuffer(raw[24:], dtype="<f4").astype(np.float64)
    shapes = [(inputs,), (inputs,), (inputs, h1), (h1,), (h1, h2), (h2,), (h2, output), (output,)]
    arrays, offset = [], 0
    for shape in shapes:
        n = int(np.prod(shape))
        arrays.append(weights[offset : offset + n].reshape(shape))
        offset += n
    return arrays


def report(name, out, rows, inputs):
    scale, c, s, speed = rows[:, inputs : inputs + 4].T
    contact = rows[:, inputs + 6]
    truth = rows[:, inputs + 8 :].reshape(-1, 6, 2)
    cells = []
    for h in (0, 1, 3):
        time = HZ[h]
        p = np.column_stack((out[:, h * 2] * scale + speed * time, out[:, h * 2 + 1] * scale))
        e = p - truth[:, h]
        world = np.column_stack((p[:, 0] * c - p[:, 1] * s, p[:, 0] * s + p[:, 1] * c))
        same = (contact[2:] == contact[1:-1]) & (contact[1:-1] == contact[:-2])
        jerk = np.linalg.norm(world[2:] - 2 * world[1:-1] + world[:-2], axis=1)[same]
        norm = np.maximum(np.linalg.norm(truth[:, h], axis=1), 0.05)
        along = (e * truth[:, h]).sum(axis=1) / norm
        cells.append(
            f"{int(time)}: {np.linalg.norm(e, axis=1).mean():.3f}"
            f" o{np.percentile(np.maximum(along, 0), 95):.2f} r{np.percentile(np.maximum(-along, 0), 95):.2f}"
            f" j{np.percentile(jerk, 95):.2f}"
        )
    print(f"{name:12} " + " | ".join(cells))


def main():
    test = sys.argv[1]
    columns = int(json.loads(next(ROWS.glob("*-h.f32.json")).read_text())["columns"])
    inputs = columns - 20
    rows = np.concatenate(
        [np.fromfile(p, dtype="<f4").reshape(-1, columns) for p in sorted(ROWS.glob("*-h.f32")) if test in p.name]
    ).astype(np.float64)
    outs = []
    for path in sys.argv[2:]:
        mean, std, w1, b1, w2, b2, w3, b3 = read_net(path)
        x = np.clip((rows[:, :inputs] - mean) / std, -8, 8)
        out = np.tanh(np.tanh(x @ w1 + b1) @ w2 + b2) @ w3 + b3
        outs.append(out)
        report(Path(path).parent.name, out, rows, inputs)
    for n in range(2, len(outs) + 1):
        report(f"Mittel {n}", np.mean(outs[:n], axis=0), rows, inputs)


main()
