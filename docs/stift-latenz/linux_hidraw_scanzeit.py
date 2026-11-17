#!/usr/bin/env python3
"""Compares the pen's scan time (report 20, 100 µs steps) with the arrival time.

Once beforehand: sudo setfacl -m u:$USER:r /dev/hidrawN  (N see /sys/class/hidraw/*/device/uevent,
HID_NAME=WCOM4A00:00 056A:4A00). Usage: linux_hidraw_scanzeit.py /dev/hidrawN 60
Report 20: byte 1 tip bit, bytes 2-3 X, 4-5 Y, 6-7 pressure, 20-21 scan time.
"""
import collections, os, select, struct, sys, time

fd = os.open(sys.argv[1], os.O_RDONLY); end = time.monotonic() + float(sys.argv[2])
p = select.poll(); p.register(fd, select.POLLIN); P = []
print("JETZT den Stift schnell bewegen.", flush=True)
while time.monotonic() < end:
    if not p.poll(200):
        continue
    b = os.read(fd, 256); t = time.monotonic() * 1000
    if b[0] == 20 and len(b) >= 22:
        P.append((t, struct.unpack_from("<H", b, 20)[0]))
aa = []; ss = []
for a, b in zip(P, P[1:]):
    da = b[0] - a[0]; ds = ((b[1] - a[1]) & 0xFFFF) * 0.1
    if da <= 60 and ds <= 60:
        aa.append(da); ss.append(ds)


def hist(name, v):
    c = collections.Counter(round(x * 2) / 2 for x in v)
    print(name, "n=%d Mittel %.2f" % (len(v), sum(v) / len(v)), " ".join("%.1f:%.0f%%" % (k, 100 * n / len(v)) for k, n in c.most_common(8)))


hist("Ankunft-Abstand ms", aa); hist("Scan-Abstand    ms", ss)
