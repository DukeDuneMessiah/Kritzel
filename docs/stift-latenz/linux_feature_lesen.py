#!/usr/bin/env python3
"""Reads the feature reports of the pen chip on Linux, for comparison with Windows. Writes nothing.

Beforehand: sudo setfacl -m u:$USER:r /dev/hidrawN. Usage: linux_feature_lesen.py /dev/hidrawN
A read access; with undocumented vendor fields a side effect cannot be ruled out entirely.
"""
import fcntl, os, sys

GROESSEN = {2: 2, 3: 64, 4: 16, 5: 9, 7: 257, 8: 136, 9: 64, 10: 257, 11: 64, 12: 2, 13: 8, 14: 3, 15: 8, 16: 64, 17: 10, 18: 64, 27: 257}
fd = os.open(sys.argv[1], os.O_RDONLY)
for rid, n in GROESSEN.items():
    b = bytearray(n); b[0] = rid
    try:
        fcntl.ioctl(fd, 0xC0004807 | (n << 16), b)  # HIDIOCGFEATURE(n)
        print(f"FEAT id={rid} {b.hex()}")
    except OSError as e:
        print(f"FEAT id={rid} fehler={e}")
