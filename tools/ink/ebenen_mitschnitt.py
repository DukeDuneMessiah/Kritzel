#!/usr/bin/env python3
"""Records what sits on the GPU's planes while a recording runs. Read-only, without a window.

    python3 tools/ink/ebenen_mitschnitt.py output.txt [/dev/dri/card1]

Runs until SIGTERM or SIGINT. Then a summary: how often which image (size, format) was on which plane.
This shows whether KWin puts the cursor tip on the hardware plane: then a 256 x 256 image sits there instead of 64 x 64.
"""
import fcntl, os, signal, struct, sys, time
from collections import Counter

out = sys.argv[1]
card = sys.argv[2] if len(sys.argv) > 2 else "/dev/dri/card1"
fd = os.open(card, os.O_RDWR)
GETPLANERESOURCES, GETPLANE, GETFB2 = 0xC01064B5, 0xC02064B6, 0xC06864CE


def planes():
    buf = bytearray(struct.pack("QI4x", 0, 0))
    fcntl.ioctl(fd, GETPLANERESOURCES, buf)
    count = struct.unpack_from("QI", buf)[1]
    ids = (struct.calcsize("I") * count) * b"\0"
    ids = bytearray(ids)
    import ctypes
    array = (ctypes.c_uint32 * count).from_buffer(ids)
    buf = bytearray(struct.pack("QI4x", ctypes.addressof(array), count))
    fcntl.ioctl(fd, GETPLANERESOURCES, buf)
    return list(array)


def plane(pid):
    buf = bytearray(32)
    struct.pack_into("I", buf, 0, pid)
    fcntl.ioctl(fd, GETPLANE, buf)
    return struct.unpack_from("IIIII", buf, 0)  # id, crtc, fb, possible, gamma


def framebuffer(fb):
    buf = bytearray(104)
    struct.pack_into("I", buf, 0, fb)
    try:
        fcntl.ioctl(fd, GETFB2, buf)
    except OSError:
        return None
    _, w, h, fmt, _ = struct.unpack_from("5I", buf, 0)
    return w, h, struct.pack("I", fmt).decode("ascii", "replace")


ids = [p for p in planes() if plane(p)[1] or True]
seen, timeline, stop = Counter(), [], False


def finish(*_):
    global stop
    stop = True


signal.signal(signal.SIGTERM, finish)
signal.signal(signal.SIGINT, finish)
start = time.monotonic()
while not stop:
    now = time.monotonic() - start
    for pid in ids:
        _, crtc, fb, _, _ = plane(pid)
        if fb:
            info = framebuffer(fb)
            if info:
                seen[(pid, *info)] += 1
                if info[0] == info[1] and info[0] in (128, 256):
                    timeline.append(now)
    time.sleep(0.02)
with open(out, "w") as handle:
    handle.write(f"Dauer {time.monotonic() - start:.1f} s, Abfrage alle 20 ms\n")
    for (pid, w, h, fmt), n in seen.most_common():
        handle.write(f"Ebene {pid}: {w}x{h} {fmt} in {n} Abfragen\n")
    handle.write(f"Abfragen mit 128er oder 256er Bild auf einer Ebene: {len(timeline)}\n")
