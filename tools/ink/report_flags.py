"""Count Report-20 flag bytes and timing statistics across all pen logs."""
import glob
import sys
from collections import Counter

import numpy as np

root = sys.argv[1]
total = Counter()
arrivals = []
scans = []
speeds = []
for path in sorted(glob.glob(root + "/*.log")):
    flags = Counter()
    last = None
    lines = open(path, encoding="utf-8", errors="replace").read().splitlines()
    prev_arrival = prev_tick = prev_xy = None
    for line in lines:
        p = line.split()
        if len(p) < 6 or p[0] != "HID" or p[3] != "20":
            continue
        b = bytes.fromhex(p[5])
        flags[b[1]] += 1
        arrival = float(p[1])
        tick = int.from_bytes(b[20:22], "little")
        x, y = int.from_bytes(b[2:4], "little"), int.from_bytes(b[4:6], "little")
        pressure = int.from_bytes(b[6:8], "little")
        if prev_arrival is not None:
            delta = (tick - prev_tick) & 65535
            if 74 <= delta <= 76:
                arrivals.append(arrival - prev_arrival)
                scans.append(delta * 0.1)
                if pressure:
                    speeds.append(np.hypot(x - prev_xy[0], y - prev_xy[1]) / 97.0 / (delta * 1e-4))
        prev_arrival, prev_tick, prev_xy = arrival, tick, (x, y)
    total.update(flags)
    print(path.split("/")[-1].split("\\")[-1][:50], {hex(k): v for k, v in sorted(flags.items())})
print("ALL", {hex(k): v for k, v in sorted(total.items())})
arrivals = np.array(arrivals)
print("arrival dt pct 1,5,25,50,75,95,99:", np.percentile(arrivals, [1, 5, 25, 50, 75, 95, 99]).round(2))
hist, edges = np.histogram(arrivals, bins=np.arange(0, 21, 1.0))
print("arrival hist ms:", dict(zip(edges[:-1].astype(int).tolist(), hist.tolist())))
speeds = np.array(speeds)
print("speed mm/s pct 10,25,50,75,90,95,99:", np.percentile(speeds, [10, 25, 50, 75, 90, 95, 99]).round(0))
