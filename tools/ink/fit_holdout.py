#!/usr/bin/env python3
"""Builds a model from cross-validation runs, using only data without the test recording.

py -3.12 tools/ink/fit_holdout.py output.bin r3-15min run1 run2 ...
"""
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
ROWS = ROOT / "target/ink-lab/rows"
out, test, *runs = sys.argv[1:]
rows = [str(p) for p in sorted(ROWS.glob("*-h.f32")) if test not in p.name]
nets = [str(ROOT / "target/ink-lab/crossval" / r / "context-model.bin") for r in runs]
subprocess.run(
    ["py", "-3.12", str(ROOT / "docs/stift-latenz/fit_ink_head.py"), "--rows", *rows, "--nets", *nets, "--out", out],
    cwd=ROOT,
    check=True,
)
