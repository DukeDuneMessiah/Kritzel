#!/usr/bin/env python3
"""Read existing Acer/Wacom 22-byte HID logs; never open devices or record input.

Scan tick offset/unit match this repository's historical recorder/device only.
Inter-arrival intervals are not end-to-end latency measurements.
"""
import argparse
from collections import Counter
import json
from pathlib import Path
from statistics import median


def analyze(path: Path) -> dict:
    reports = Counter()
    scan_intervals = []
    arrival_intervals = []
    previous = None
    for line in path.read_text(encoding="utf-8-sig").splitlines():
        fields = line.split()
        if len(fields) != 6 or fields[0] != "HID":
            continue
        payload = bytes.fromhex(fields[5])
        reports[payload[0]] += 1
        if len(payload) != 22 or payload[0] != 20:
            continue
        contact = int.from_bytes(payload[6:8], "little") > 0
        tick = int.from_bytes(payload[20:22], "little")
        arrival = float(fields[1])
        if contact and previous is not None and previous[0]:
            scan_intervals.append(((tick - previous[1]) & 0xFFFF) / 10)
            arrival_intervals.append(arrival - previous[2])
        previous = (contact, tick, arrival)
    return {
        "file": path.name,
        "report_counts": dict(sorted(reports.items())),
        "consecutive_contact_intervals": len(scan_intervals),
        "median_scan_interval_ms": median(scan_intervals) if scan_intervals else None,
        "scan_interval_counts": scan_intervals and Counter(scan_intervals).most_common(),
        "median_recorder_interarrival_ms": median(arrival_intervals) if arrival_intervals else None,
        "scope": "Historical interval analysis, not app latency or input-to-photon latency",
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("logs", nargs="+", type=Path)
    args = parser.parse_args()
    print(json.dumps([analyze(path) for path in args.logs], indent=2, ensure_ascii=False))
