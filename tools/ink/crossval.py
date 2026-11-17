#!/usr/bin/env python3
"""Trains feature variants in parallel on part of the recordings and measures on the rest.

py -3.12 tools/ink/crossval.py name "--drop 106:121 --over 2" [more pairs]
Test data: the most recent OneNote recording and the rest according to --test (substring of the file names).
"""
import argparse
import concurrent.futures as cf
import json
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
ROWS = ROOT / "target/ink-lab/rows"
RUNS = ROOT / "target/ink-lab/crossval"


def run(name, options, test, epochs, hidden):
    logs = sorted(p for p in ROWS.glob("*-h.f32") if p.name != "train-h.f32" and p.name != "test-h.f32")
    train, valid = [], []
    for log in logs:
        (valid if test in log.name else train).append(log)
    both = [str(p) for p in train] + [str(p).replace("-h.f32", "-n.f32") for p in train]
    out = RUNS / name
    command = [
        "py", "-3.12", str(ROOT / "docs/stift-latenz/train_context_model.py"),
        "--rows-train", *both, "--rows-valid", *[str(p) for p in valid],
        "--epochs", str(epochs), "--jerk", "0.7", "--multi-horizon", "--near",
        "--h1", str(hidden[0]), "--h2", str(hidden[1]), "--out", str(out), *options.split(),
    ]
    RUNS.mkdir(parents=True, exist_ok=True)
    with open(RUNS / f"{name}.log", "w") as log:
        subprocess.run(command, cwd=ROOT, stdout=log, stderr=log, check=False)
    manifest = json.loads((out / "manifest.json").read_text())
    return " | ".join(
        f"{h}: {r['error_mm']['mean']:.3f} o{r['overshoot_mm']['p95']:.2f} r{r['interior_lag_mm']['p95']:.2f} j{r['tail_second_difference_mm']['p95']:.2f}"
        for h, r in manifest["valid_by_horizon"].items()
        if h in ("10", "20", "40")
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--test", default="r3-15min")
    parser.add_argument("--epochs", type=int, default=30)
    parser.add_argument("--h1", type=int, default=128)
    parser.add_argument("--h2", type=int, default=64)
    parser.add_argument("pairs", nargs="+")
    args = parser.parse_args()
    names, options = args.pairs[0::2], args.pairs[1::2]
    with cf.ThreadPoolExecutor(8) as pool:
        futures = {
            n: pool.submit(run, n, o, args.test, args.epochs, (args.h1, args.h2)) for n, o in zip(names, options)
        }
        for name, future in futures.items():
            print(f"{name:26} {future.result()}", flush=True)


main()
