#!/usr/bin/env python3
"""Play WCOM4A00 reports in a normal Wayland window and match actual presentation IDs."""
import argparse
from bisect import bisect_right
import csv
import math
import os
from pathlib import Path
import shutil
import subprocess
import tempfile


MODES = {
    "standard": {},
    "replay": {"KRITZEL_INK_REPLAY": "1"},
    "composite": {"KRITZEL_INK_LAB_COMPOSITE": "1"},
    "composite-replay": {"KRITZEL_INK_LAB_COMPOSITE": "1", "KRITZEL_INK_REPLAY": "1"},
    "opaque-replay": {"KRITZEL_INK_LAB_COMPOSITE": "near-opaque", "KRITZEL_INK_REPLAY": "1"},
    "fast": {"KRITZEL_FAST_WINDOW": "1", "KRITZEL_INK_REPLAY": "1"},
    "fast-noccs": {"KRITZEL_FAST_WINDOW": "1", "KRITZEL_INK_REPLAY": "1", "INTEL_DEBUG": "noccs"},
    "fast-gl": {"KRITZEL_FAST_WINDOW": "1", "KRITZEL_INK_REPLAY": "1", "WGPU_BACKEND": "gl"},
    "fast-ui-4": {"KRITZEL_FAST_WINDOW": "1", "KRITZEL_INK_REPLAY": "1", "KRITZEL_INK_LAB_UI_MS": "4"},
    "fast-ui-20": {"KRITZEL_FAST_WINDOW": "1", "KRITZEL_INK_REPLAY": "1", "KRITZEL_INK_LAB_UI_MS": "20"},
    "fast-ui-33": {"KRITZEL_FAST_WINDOW": "1", "KRITZEL_INK_REPLAY": "1", "KRITZEL_INK_LAB_UI_MS": "33"},
    "fast-unpaced": {"KRITZEL_FAST_WINDOW": "1", "KRITZEL_INK_REPLAY": "1",
                     "KRITZEL_INK_LAB_UNPACED": "1"},
    "deadline": {"KRITZEL_INK_LAB_COMPOSITE": "near-opaque", "KRITZEL_INK_REPLAY": "1",
                 "KRITZEL_INK_LAB_DEADLINE": "1"},
    "mailbox-replay": {"KRITZEL_PRESENT": "mailbox", "KRITZEL_INK_REPLAY": "1"},
    "short-replay": {"KRITZEL_INK_LAB_SWAPCHAIN": "1", "KRITZEL_INK_REPLAY": "1"},
    "opaque-two": {"KRITZEL_INK_LAB_COMPOSITE": "near-opaque", "KRITZEL_INK_REPLAY": "1",
                   "KRITZEL_INK_LAB_SWAPCHAIN": "2"},
    "opaque-three": {"KRITZEL_INK_LAB_COMPOSITE": "near-opaque", "KRITZEL_INK_REPLAY": "1",
                     "KRITZEL_INK_LAB_SWAPCHAIN": "3"},
    "long-replay": {"KRITZEL_INK_LAB_SWAPCHAIN": "6", "KRITZEL_INK_REPLAY": "1"},
    "sync": {"KRITZEL_SYNC_PRESENT": "1"},
    "subsurface": {"KRITZEL_INK_LAB_SUBSURFACE": "1"},
    "stroke": {"KRITZEL_INK_LAB_SUBSURFACE": "stroke", "KRITZEL_FAST_WINDOW": "1"},
    "stroke-throttle": {"KRITZEL_INK_LAB_SUBSURFACE": "stroke", "KRITZEL_FAST_WINDOW": "1",
                        "KRITZEL_INK_LAB_CHILD_THROTTLE": "1"},
    "dma": {"KRITZEL_INK_LAB_SUBSURFACE": "dma"},
    "full": {"KRITZEL_INK_LAB_FULLSCREEN": "1"},
    "full-tear": {"KRITZEL_INK_LAB_FULLSCREEN": "1", "KRITZEL_INK_LAB_HIDE_CURSOR": "1", "INTEL_DEBUG": "noccs",
                  "KRITZEL_VRR_PACING": "0"},
    "full-tear-ccs": {"KRITZEL_INK_LAB_FULLSCREEN": "1", "KRITZEL_INK_LAB_HIDE_CURSOR": "1",
                      "KRITZEL_VRR_PACING": "0"},
    "full-nocursor": {"KRITZEL_INK_LAB_FULLSCREEN": "1", "KRITZEL_INK_LAB_HIDE_CURSOR": "1"},
    "nocursor": {"KRITZEL_INK_LAB_HIDE_CURSOR": "1"},
    "unpaced-vrr": {"KRITZEL_VRR_PACING": "0"},
    "nofresh": {"KRITZEL_VRR_FRESH_MS": "0"},
    "debug": {"KRITZEL_VRR_DEBUG": "1"},
    "pause300": {"KRITZEL_VRR_PAUSE_MS": "300"},
    "pause100": {"KRITZEL_VRR_PAUSE_MS": "100"},
    "lead1": {"KRITZEL_VRR_LEAD_MS": "1"},
    "lead05": {"KRITZEL_VRR_LEAD_MS": "0.5"},
    "lead0": {"KRITZEL_VRR_LEAD_MS": "0"},
    "lead5": {"KRITZEL_VRR_LEAD_MS": "5", "KRITZEL_VRR_FRESH_MS": "0"},
    "lead8": {"KRITZEL_VRR_LEAD_MS": "8", "KRITZEL_VRR_FRESH_MS": "0"},
    "lead11": {"KRITZEL_VRR_LEAD_MS": "11", "KRITZEL_VRR_FRESH_MS": "0"},
    "fresh5": {"KRITZEL_VRR_FRESH_MS": "5"},
    "fast-unpaced-vrr": {"KRITZEL_FAST_WINDOW": "1", "KRITZEL_INK_REPLAY": "1", "KRITZEL_VRR_PACING": "0"},
    "full-noccs": {"KRITZEL_INK_LAB_FULLSCREEN": "1", "INTEL_DEBUG": "noccs"},
    "full-replay-noccs": {"KRITZEL_INK_LAB_FULLSCREEN": "1", "INTEL_DEBUG": "noccs",
                          "KRITZEL_INK_REPLAY": "1"},
}
ROOT = Path(__file__).resolve().parents[2]


def excerpt(source, target, seconds):
    start = None
    points = 0
    with source.open() as inp, target.open("w") as out:
        for line in inp:
            fields = line.split()
            if len(fields) != 6 or fields[0] != "HID" or fields[3:5] != ["20", "22"]:
                continue
            at = float(fields[1])
            start = at if start is None else start
            out.write(line)
            down = int(fields[5][2:4], 16) & 5
            points += bool(down)
            if at - start >= seconds * 1000 and not down:
                break
    if points < 100:
        raise SystemExit("Der gewählte Ausschnitt enthält zu wenige Kontaktberichte.")


def percentile(values, p):
    values = sorted(values)
    return values[min(len(values) - 1, int(len(values) * p))]


def summarize(log, trace):
    points = {}
    shown = []
    inputs = {}
    for line in log.read_text().splitlines():
        fields = line.split()
        if fields and fields[0] == "LP":
            capture, count, seq, replay = fields[1:]
            points[int(count)] = (float(capture), int(seq), replay == "1")
        elif fields and fields[0] == "PS":
            flip, count, _, sync, zero = fields[1:]
            shown.append((float(flip), int(count), sync == "1", zero == "1"))
        elif fields and fields[0] == "LI":
            arrival, capture, seq, down = fields[1:]
            inputs[int(seq)] = (float(arrival), float(capture), down == "1")
    visible = [(flip - capture, seq, replay, sync, zero, count >= 1 << 31)
               for flip, count, sync, zero in shown if count in points
               for capture, seq, replay in [points[count]] if 0 <= flip - capture < 500]
    if len(visible) < 100:
        raise SystemExit(f"{log}: {len(visible)} Stiftbilder, Test ungültig. Fensterfokus und ink-lab-Build prüfen.")
    ages = [row[0] for row in visible]
    pct = lambda count: 100 * count / len(visible)
    with trace.open() as stream:
        acquire = [value for row in csv.DictReader(stream) if row.get("raw_down") == "1"
                   and math.isfinite(value := float(row.get("last_acquire_ms") or "nan"))]
    gpu_wait = f" Acquire-p95 {percentile(acquire, .95):.2f}" if acquire else ""
    child = sum(v[5] for v in visible)
    child_info = f" Unterfläche {pct(child):.1f} %." if child else ""
    print(f"{log.parent.name}: {len(visible)} Stiftbilder, Punktalter p50/p90/p99 "
          f"{percentile(ages, .5):.2f}/{percentile(ages, .9):.2f}/{percentile(ages, .99):.2f} ms,"
          f" Replay {pct(sum(v[2] for v in visible)):.1f} %,"
          f" VSync {pct(sum(v[3] for v in visible)):.1f} %,"
          f" ZeroCopy {pct(sum(v[4] for v in visible)):.1f} %." + child_info + gpu_wait,
          flush=True)
    compare_contacts(inputs, points, shown)


def compare_contacts(inputs, points, shown):
    """Compare each visible stroke with a hypothetical 1.6 ms deadline on the same VBlank."""
    starts = {}
    samples = {}
    arrivals = []
    previous_down = False
    for seq, (arrival, capture, down) in sorted(inputs.items()):
        if down and not previous_down:
            contact = seq
            starts[contact] = capture
        if down:
            samples[seq] = (contact, capture)
        arrivals.append((arrival, seq))
        previous_down = down
    arrivals.sort()
    first_visible = {}
    ideal = []
    measured = []
    sample_at_flip = {}
    for flip, count, sync, _ in shown:
        # Frames without VSync (tearing) count too: their reported time is the flip itself.
        if count not in points:
            continue
        _, seq, _ = points[count]
        if seq not in samples:
            continue
        sample_at_flip[flip] = max(seq, sample_at_flip.get(flip, 0))
    for flip, seq in sorted(sample_at_flip.items()):
        contact, capture = samples[seq]
        first_visible.setdefault(contact, flip - starts[contact])
        idx = bisect_right(arrivals, (flip - 1.6, float("inf"))) - 1
        if idx < 0 or (candidate := samples.get(arrivals[idx][1])) is None or candidate[0] != contact:
            continue
        measured.append(flip - capture)
        ideal.append(flip - candidate[1])
    if first_visible:
        first = list(first_visible.values())
        print(f"  Aufsetzen p50/p90 {percentile(first, .5):.2f}/{percentile(first, .9):.2f} ms "
              f"({len(first)}/{len(starts)} Kontakte)", flush=True)
    if ideal:
        print(f"  Gleiche Bildwechsel, Punktalter p50/p90 {percentile(measured, .5):.2f}/"
              f"{percentile(measured, .9):.2f} ms, bei modelliertem 1,6-ms-Stichtag "
              f"{percentile(ideal, .5):.2f}/{percentile(ideal, .9):.2f} ms (n={len(ideal)})", flush=True)


def run(binary, source, directory, mode, seconds):
    directory.mkdir()
    book = directory / "Lab.kritzel"
    shutil.copyfile(ROOT / "claude/beispiele/beispiel-endlosblatt-web-v79.kritzel", book)
    env = dict(os.environ)
    for key in ("DISPLAY", "APPDATA", "INTEL_DEBUG", "KRITZEL_LINUX_TEARING",
                "KRITZEL_EVDEV_PEN", "KRITZEL_HIDRAW_PEN", "KRITZEL_PEN_CALIBRATION",
                "KRITZEL_COMPOSITOR_PACING", "KRITZEL_SYNC_PRESENT", "KRITZEL_VRR_PACING", "KRITZEL_VRR_FRESH_MS",
                "KRITZEL_VRR_LEAD_MS", "KRITZEL_VRR_DEBUG", "KRITZEL_VRR_PAUSE_MS"):
        env.pop(key, None)
    trace = directory / "trace.csv"
    log = directory / "present.log"
    env.update({
        "XDG_CONFIG_HOME": str(directory / "config"),
        "XDG_DATA_HOME": str(directory / "data"),
        "KRITZEL_INK_LAB_LOG": str(source),
        "KRITZEL_INK_LAB_COMPOSITE": "0",
        "KRITZEL_INK_LAB_SWAPCHAIN": "4",
        "KRITZEL_INK_LAB_SUBSURFACE": "0",
        "KRITZEL_INK_LAB_CHILD_THROTTLE": "0",
        "KRITZEL_INK_LAB_DEADLINE": "0",
        "KRITZEL_INK_LAB_UNPACED": "0",
        "KRITZEL_INK_LAB_FULLSCREEN": "0",
        "KRITZEL_INK_LAB_HIDE_CURSOR": "0",
        "KRITZEL_INK_LAB_UI_MS": "12",
        "KRITZEL_FAST_WINDOW": "0",
        "KRITZEL_INK_REPLAY": "0",
        "KRITZEL_CURSOR_TIP": "0",
        "KRITZEL_PRESENT": "immediate",
        "KRITZEL_PEN_LOG": str(log),
        "KRITZEL_TRACE": str(trace),
        "WGPU_BACKEND": "vulkan",
    })
    env.update(MODES[mode])
    with (directory / "run.log").open("w") as output:
        subprocess.run([binary, book], env=env, stdout=output, stderr=subprocess.STDOUT,
                       check=True, timeout=seconds + 30)
    summarize(log, trace)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("recording", type=Path)
    parser.add_argument("modes", nargs="+", choices=MODES)
    parser.add_argument("--seconds", type=int, choices=range(4, 61), default=16, metavar="4..60")
    parser.add_argument("--binary", type=Path, default=ROOT / "target/release/kritzel-desktop")
    args = parser.parse_args()
    work = Path(tempfile.mkdtemp(prefix="kritzel-window-lab-"))
    print(work, flush=True)
    source = work / "input.log"
    excerpt(args.recording, source, args.seconds)
    binary = work / "kritzel-desktop"
    shutil.copy2(args.binary, binary)
    for number, mode in enumerate(args.modes, 1):
        run(binary, source, work / f"{number:02d}-{mode}", mode, args.seconds)


if __name__ == "__main__":
    main()
