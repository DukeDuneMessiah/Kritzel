#!/usr/bin/env python3
"""Checks on unseen recordings how well the context announces the prediction error.

Compares the error estimate from the last hidden layer with one that additionally sees the context features
of the stroke and the strokes before it.
"""
import json
from pathlib import Path
import struct
import sys

import numpy as np

ROOT = Path(__file__).resolve().parents[2]
ROWS = ROOT / "target/ink-lab/rows"
HZ = np.array([10.0, 20.0, 30.0, 40.0, 60.0, 80.0])


def load(names):
    columns = 141
    return np.concatenate([np.fromfile(p, dtype="<f4").reshape(-1, columns) for p in names]).astype(np.float64)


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


def ridge(X, y, lam=1.0):
    return np.linalg.solve(X.T @ X + lam * np.eye(X.shape[1]), X.T @ y)


def main():
    net = sys.argv[1]
    test = sys.argv[2] if len(sys.argv) > 2 else "r3-15min"
    logs = sorted(ROWS.glob("*-h.f32"))
    train = load([p for p in logs if test not in p.name])
    valid = load([p for p in logs if test in p.name])
    mean, std, w1, b1, w2, b2, w3, b3 = read_net(net)
    inputs = 121
    drop = [(48, 64), (76, 84), (97, 106), (106, 121)]

    def prepare(rows):
        x = rows[:, :inputs].copy()
        context = rows[:, list(range(76, 84)) + list(range(97, 121))].copy()
        for lo, hi in drop:
            x[:, lo:hi] = 0.0
        x = np.clip((x - mean) / std, -8, 8)
        hidden = np.tanh(np.tanh(x @ w1 + b1) @ w2 + b2)
        out = hidden @ w3 + b3
        scale, _, _, speed = rows[:, inputs : inputs + 4].T
        truth = rows[:, inputs + 8 :].reshape(-1, 6, 2)
        errors = []
        for h, t in enumerate(HZ):
            p = np.column_stack((out[:, h * 2] * scale + speed * t, out[:, h * 2 + 1] * scale))
            errors.append(np.linalg.norm(p - truth[:, h], axis=1))
        return hidden, context, np.array(errors).T

    h_train, c_train, e_train = prepare(train)
    h_valid, c_valid, e_valid = prepare(valid)
    cm, cs = c_train.mean(0), c_train.std(0) + 0.05
    for h, t in enumerate(HZ):
        y_train, y_valid = np.log(e_train[:, h] + 0.03), np.log(e_valid[:, h] + 0.03)
        results = []
        for name, f_train, f_valid in (
            ("Zwischenschicht", h_train, h_valid),
            ("+Kontext", np.column_stack((h_train, (c_train - cm) / cs)), np.column_stack((h_valid, (c_valid - cm) / cs))),
        ):
            a = np.column_stack((f_train, np.ones(len(f_train))))
            b = np.column_stack((f_valid, np.ones(len(f_valid))))
            w = ridge(a, y_train, 10.0)
            estimate = b @ w
            corr = np.corrcoef(estimate, y_valid)[0, 1]
            order = np.argsort(estimate)
            groups = np.array_split(order, 5)
            results.append(f"{name}: r={corr:.3f} Fünftel " + " ".join(f"{e_valid[g, h].mean():.2f}" for g in groups))
        print(f"{int(t):3d} ms  mittel {e_valid[:, h].mean():.3f}  " + " | ".join(results))


main()
