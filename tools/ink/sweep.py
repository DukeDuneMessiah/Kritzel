#!/usr/bin/env python3
"""Compares settings of examples/ink_frames.rs in parallel and prints one line per attempt.

py -3.12 tools/ink/sweep.py target/ink-lab/rows/test.txt "{'a':['--set','doubt=0.5'],'b':['--model','x.bin']}" [latency]
"""
import concurrent.futures as cf
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
EXE = ROOT / "target/ink-lab/release/examples/ink_frames.exe"
BANDS = ("25-80", "80-200", "200-450", "alle")


def run(logs, arguments, latency):
    command = [str(EXE), "--quick", "--latency", str(latency), *arguments, *logs]
    out = subprocess.run(command, cwd=ROOT, capture_output=True, text=True, encoding="utf-8").stdout
    rows = {}
    for line in out.splitlines():
        match = re.match(r"\s*(<25|25-80|80-200|200-450|450-800|>800|alle)\s+(\d+)\s+(.*)", line)
        if match:
            rows[match.group(1)] = [float(x) for x in re.findall(r"[-\d.]+", match.group(3))]
    return rows


def show(name, rows):
    # lead lag50 lag95 over95 over99 flick95 back95 cross95 sideflick95
    cells = [
        f"{b}: L{rows[b][0]:4.1f} r{rows[b][1]:4.2f}/{rows[b][2]:5.2f} o{rows[b][3]:4.2f}/{rows[b][4]:4.2f}"
        f" f{rows[b][5]:5.2f} q{rows[b][7]:4.2f}"
        for b in BANDS
    ]
    print(f"{name:30} " + " | ".join(cells))


def main():
    logs = (ROOT / sys.argv[1]).read_text().split()
    experiments = eval(sys.argv[2])
    latency = int(sys.argv[3]) if len(sys.argv) > 3 else 26
    with cf.ThreadPoolExecutor(8) as pool:
        futures = {name: pool.submit(run, logs, args, latency) for name, args in experiments.items()}
        for name, future in futures.items():
            show(name, future.result())


main()
