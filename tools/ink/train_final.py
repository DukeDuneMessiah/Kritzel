#!/usr/bin/env python3
"""Trains the shipped model on all recordings and writes it together with the manifest.

py -3.12 tools/ink/train_final.py --seeds 1 3 5 --epochs 100
Beforehand: cargo run --release -p kritzel-core --features ink-calibration --example ink_frames (see trainingsdaten/README.md)
and tools/ink/export_rows.sh for the features.
"""
import argparse
import concurrent.futures as cf
import hashlib
import json
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[2]
ROWS = ROOT / "target/ink-lab/rows"
OUT = ROOT / "target/ink-lab/final"


def train(seed, args, rows):
    out = OUT / f"seed{seed}"
    command = [
        "py", "-3.12", str(ROOT / "docs/stift-latenz/train_context_model.py"),
        "--rows-train", *rows, "--epochs", str(args.epochs), "--jerk", str(args.jerk), "--multi-horizon", "--near",
        "--h1", str(args.h1), "--h2", str(args.h2), "--seed", str(seed), "--over", str(args.over), "--out", str(out),
    ]
    with open(OUT / f"seed{seed}.log", "w") as log:
        subprocess.run(command, cwd=ROOT, stdout=log, stderr=log, check=True)
    return out / "context-model.bin"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--seeds", type=int, nargs="+", required=True)
    parser.add_argument("--epochs", type=int, default=100)
    parser.add_argument("--jerk", type=float, default=0.7)
    parser.add_argument("--over", type=float, default=1.0)
    parser.add_argument("--h1", type=int, default=128)
    parser.add_argument("--h2", type=int, default=64)
    args = parser.parse_args()
    OUT.mkdir(parents=True, exist_ok=True)
    hovered = [str(p) for p in sorted(ROWS.glob("*-h.f32"))]
    rows = hovered + [p.replace("-h.f32", "-n.f32") for p in hovered]
    with cf.ThreadPoolExecutor(len(args.seeds)) as pool:
        nets = list(pool.map(lambda seed: train(seed, args, rows), args.seeds))
    target = ROOT / "kritzel-core/src/ink_model.bin"
    subprocess.run(
        ["py", "-3.12", str(ROOT / "docs/stift-latenz/fit_ink_head.py"), "--rows", *hovered,
         "--nets", *[str(n) for n in nets], "--out", str(target)],
        cwd=ROOT,
        check=True,
    )
    corpus = json.loads((ROOT / "trainingsdaten/corpus.json").read_text(encoding="utf-8"))
    manifest = {
        "recipe": "ink3_ensemble_error_heads",
        "format": "INK3",
        "model_sha256": hashlib.sha256(target.read_bytes()).hexdigest(),
        "seeds": args.seeds,
        "epochs": args.epochs,
        "jerk": args.jerk,
        "near": True,
        "over": args.over,
        "hidden": [args.h1, args.h2],
        "train": {r["file"]: r["sha256"] for r in corpus["recordings"] if r["status"] == "included"},
        "selection_scope": "Einstellungen auf der jüngsten Aufnahme gewählt, die das Teilmodell nicht kannte; das ausgelieferte Modell enthält alle Aufnahmen.",
    }
    path = ROOT / "docs/stift-latenz/kontext-2026-11-07/training-manifest.json"
    path.write_text(json.dumps(manifest, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    print(manifest["model_sha256"])


main()
