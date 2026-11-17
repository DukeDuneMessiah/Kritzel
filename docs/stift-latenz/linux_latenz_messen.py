#!/usr/bin/env python3
"""Measures the time from the pen (kernel) to the cursor plane. Start once with sudo.

Records the raw pen data and the i915 tracepoint for plane updates and writes
both to ~/kritzel-latenz.log. Changes nothing permanently: the trace settings
are reset at the end. Evaluation: linux_latenz_auswerten.py
"""
import fcntl, os, pwd, re, select, struct, sys, time

SECS = 15
T = "/sys/kernel/tracing"
EVENTS = ["i915/intel_plane_update_arm", "i915/intel_crtc_flip_done"]


def put(path, text):
    with open(f"{T}/{path}", "w") as f:
        f.write(text)


def pen_device():
    name = None
    for line in open("/proc/bus/input/devices"):
        if line.startswith("N: Name="):
            name = line.split("=", 1)[1].strip().strip('"')
        if line.startswith("H: Handlers=") and name == "Wacom HID 4A00 Pen":
            return "/dev/input/" + re.search(r"event\d+", line)[0]
    sys.exit("Stift nicht gefunden")


if os.geteuid() != 0:
    sys.exit("Bitte mit sudo starten")
user = pwd.getpwuid(int(os.environ.get("SUDO_UID", "0")))
out_path = os.path.join(user.pw_dir, "kritzel-latenz.log")
clock_before = re.search(r"\[(\S+)\]", open(f"{T}/trace_clock").read())[1]

pen = os.open(pen_device(), os.O_RDONLY | os.O_NONBLOCK)
fcntl.ioctl(pen, 0x400445A0, struct.pack("i", 1))  # EVIOCSCLOCKID: CLOCK_MONOTONIC
try:
    put("trace_clock", "mono")
    put("trace", "")
    for e in EVENTS:
        put(f"events/{e}/enable", "1")
    pipe = os.open(f"{T}/trace_pipe", os.O_RDONLY | os.O_NONBLOCK)
    print(f"JETZT den Stift {SECS} Sekunden schnell über dem Display bewegen (Zickzack, Kreise).", flush=True)
    x = y = None
    rest = b""
    end = time.monotonic() + SECS
    with open(out_path, "w") as out:
        while time.monotonic() < end:
            ready, _, _ = select.select([pen, pipe], [], [], 0.2)
            if pen in ready:
                data = os.read(pen, 24 * 64)
                for off in range(0, len(data) - 23, 24):
                    sec, usec, typ, code, val = struct.unpack_from("llHHi", data, off)
                    if typ == 3 and code == 0:
                        x = val
                    elif typ == 3 and code == 1:
                        y = val
                    elif typ == 0 and code == 0 and x is not None:
                        out.write(f"RAW {sec * 1000 + usec / 1000:.3f} {x} {y}\n")
            if pipe in ready:
                try:
                    rest += os.read(pipe, 65536)
                except BlockingIOError:
                    continue
                *lines, rest = rest.split(b"\n")
                for line in lines:
                    out.write("TRACE " + line.decode(errors="replace") + "\n")
finally:
    for e in EVENTS:
        put(f"events/{e}/enable", "0")
    put("trace_clock", clock_before)
os.chown(out_path, user.pw_uid, user.pw_gid)
print("Fertig.")
