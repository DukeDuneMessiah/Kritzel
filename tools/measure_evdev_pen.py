#!/usr/bin/env python3
"""Timing measurement on the Linux pen device before libinput/KWin. Prints only timing statistics."""
import argparse
import fcntl
import json
import os
from pathlib import Path
import platform
import re
import selectors
import struct
import time

EVENT = struct.Struct("@llHHi")
EV_SYN, EV_KEY = 0, 1
SYN_REPORT, SYN_DROPPED = 0, 3
BTN_TOOL_PEN, BTN_TOUCH = 0x140, 0x14A


def ioctl_code(direction: int, number: int, size: int) -> int:
    # asm-generic ABI (x86_64 / aarch64).
    return (direction << 30) | (size << 16) | (ord("E") << 8) | number


def key_bits(fd: int, request: int) -> bytearray:
    bits = bytearray(96)
    fcntl.ioctl(fd, ioctl_code(2, request, len(bits)), bits, True)
    return bits


def has_bit(bits: bytearray, index: int) -> bool:
    return bool(bits[index // 8] & (1 << (index % 8)))


def measure(path: Path, seconds: float) -> dict:
    device = path.resolve(strict=True)
    if device.parent != Path("/dev/input") or not re.fullmatch(r"event\d+", device.name):
        raise ValueError("Ein Stiftgerät unter /dev/input/eventN angeben.")
    fd = os.open(device, os.O_RDONLY | os.O_NONBLOCK | os.O_CLOEXEC)
    try:
        if not has_bit(key_bits(fd, 0x20 + EV_KEY), BTN_TOOL_PEN):
            raise ValueError("Dieses evdev-Gerät meldet kein BTN_TOOL_PEN.")
        fcntl.ioctl(fd, ioctl_code(1, 0xA0, 4), struct.pack("i", time.CLOCK_MONOTONIC))
        down = has_bit(key_bits(fd, 0x18), BTN_TOUCH)
        dropped = 0
        resync = False
        ages = []
        end = time.monotonic() + seconds
        with selectors.DefaultSelector() as ready:
            ready.register(fd, selectors.EVENT_READ)
            while (left := end - time.monotonic()) > 0 and ready.select(left):
                try:
                    data = os.read(fd, 128 * EVENT.size)
                except BlockingIOError:
                    continue
                received = time.clock_gettime_ns(time.CLOCK_MONOTONIC)
                if not data:
                    break
                for sec, usec, kind, code, value in EVENT.iter_unpack(data):
                    if kind == EV_SYN and code == SYN_DROPPED:
                        dropped += 1
                        resync = True
                    elif kind == EV_SYN and code == SYN_REPORT:
                        if resync:
                            down = has_bit(key_bits(fd, 0x18), BTN_TOUCH)
                            resync = False
                        elif down:
                            ages.append((received - (sec * 1_000_000 + usec) * 1_000) / 1_000_000)
                    elif not resync and kind == EV_KEY and code == BTN_TOUCH:
                        down = value != 0
        ages.sort()
        return {
            "contact_reports": len(ages),
            "syn_dropped": dropped,
            "kernel_event_to_read_ms": {
                name: round(ages[int(q * (len(ages) - 1))], 4) if ages else None
                for name, q in (("p50", .5), ("p95", .95), ("p99", .99), ("max", 1.))
            },
        }
    finally:
        os.close(fd)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("device", type=Path)
    parser.add_argument("--seconds", type=float, default=10)
    args = parser.parse_args()
    if platform.system() != "Linux" or platform.machine() not in {"x86_64", "aarch64"}:
        parser.error("Benötigt Linux x86_64 oder aarch64.")
    if not 0 < args.seconds <= 120:
        parser.error("Messdauer muss zwischen 0 und 120 Sekunden liegen.")
    try:
        print(json.dumps(measure(args.device, args.seconds), indent=2))
    except (OSError, ValueError) as error:
        parser.exit(1, f"{error}\n")


if __name__ == "__main__":
    main()
