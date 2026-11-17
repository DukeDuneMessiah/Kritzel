"""Combines several trained networks into the INK3 model and adds the error heads.

Per horizon, two linear heads in log(mm): expected total error and expected spread along the trajectory.
Both see the last hidden layer of the first network and how far the networks disagree.
See trainingsdaten/README.md.
"""
import argparse
import json
from pathlib import Path
import struct

import numpy as np

HZ = np.array([10.0, 20.0, 30.0, 40.0, 60.0, 80.0])


def ridge(X, y, lam):
    return np.linalg.solve(X.T @ X + lam * np.eye(X.shape[1]), X.T @ y)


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
    return (inputs, h1, h2, output), arrays


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--rows", nargs="+", required=True)
    parser.add_argument("--nets", nargs="+", required=True)
    parser.add_argument("--out", required=True)
    args = parser.parse_args()
    columns = int(json.loads(Path(args.rows[0] + ".json").read_text())["columns"])
    rows = np.concatenate([np.fromfile(p, dtype="<f4").reshape(-1, columns) for p in args.rows]).astype(np.float64)
    inputs = columns - 20
    features = rows[:, :inputs]
    scale, _, _, speed = rows[:, inputs : inputs + 4].T
    truth = rows[:, inputs + 8 : inputs + 20].reshape(-1, 6, 2)
    nets = [read_net(p) for p in args.nets]
    dimensions = nets[0][0]
    mean, std = nets[0][1][:2]
    x = np.clip((features - mean) / std, -8, 8)
    outs, first_hidden = [], None
    for _, (m, s, w1, b1, w2, b2, w3, b3) in nets:
        if not (np.allclose(m, mean) and np.allclose(s, std)):
            raise ValueError("Die Netze wurden mit unterschiedlicher Eingabeskalierung trainiert.")
        hidden = np.tanh(np.tanh(x @ w1 + b1) @ w2 + b2)
        if first_hidden is None:
            first_hidden = hidden
        outs.append(hidden @ w3 + b3)
    out = np.mean(outs, axis=0)
    print("Zeilen", len(rows), "Merkmale", inputs, "Netze", len(nets))
    size = first_hidden.shape[1] + 2
    error_heads, doubt_heads = np.zeros((6, size)), np.zeros((6, size))
    for h, time in enumerate(HZ):
        predicted = np.column_stack((out[:, h * 2] * scale + speed * time, out[:, h * 2 + 1] * scale))
        spread = np.sqrt(
            np.mean([((o[:, h * 2 : h * 2 + 2] - out[:, h * 2 : h * 2 + 2]) ** 2).sum(axis=1) for o in outs], axis=0)
        ) * scale
        X = np.column_stack((first_hidden, np.log(spread + 0.03), np.ones(len(rows))))
        error = np.linalg.norm(predicted - truth[:, h], axis=1)
        # Along the predicted direction: this is how the client pulls the tip back.
        direction = predicted / np.maximum(np.linalg.norm(predicted, axis=1, keepdims=True), 0.05)
        along = ((truth[:, h] - predicted) * direction).sum(axis=1)
        error_heads[h] = ridge(X, np.log(error + 0.03), 1.0)
        doubt_heads[h] = ridge(X, np.log(np.abs(along) + 0.03), 1.0)
        estimate = X @ error_heads[h]
        groups = np.array_split(np.argsort(estimate), 5)
        over, lag = np.maximum(-along, 0), np.maximum(along, 0)
        print(
            f"{int(time):3d} ms  Fehler {error.mean():.3f}  Over95 {np.percentile(over, 95):.2f}"
            f"  Rück95 {np.percentile(lag, 95):.2f}  r={np.corrcoef(estimate, np.log(error + 0.03))[0, 1]:.3f}"
            f"  Streuung-Gewicht {error_heads[h][-2]:.2f}  Fünftel " + " ".join(f"{error[g].mean():.2f}" for g in groups)
        )
    weights = [mean, std]
    for _, (_, _, w1, b1, w2, b2, w3, b3) in nets:
        weights += [w1.ravel(), b1, w2.ravel(), b2, w3.ravel(), b3]
    weights += [error_heads.ravel(), doubt_heads.ravel()]
    header = struct.pack("<4s5I", b"INK3", *dimensions, len(nets))
    Path(args.out).write_bytes(header + np.concatenate(weights).astype("<f4").tobytes())


main()
