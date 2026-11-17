#!/usr/bin/env python3
"""Compares in ONE window when Windows delivers the same pen position via two paths.

Red:  WM_POINTER, the path used by winit/egui and thus Kritzel.
Blue: Raw Input (raw HID report of the pen), the path without pointer processing.

Drawing is done directly with GDI, without a frame loop and without GPU buffers. If the red line is under the Windows cross here
but not in Kritzel, the lag is in Kritzel. The script also measures the time between the two paths.

    python windows_stift_vergleich.py --dauer 30 --label vergleich

Writes nothing to the device. Log: stift-<label>-<time>.log, evaluation at the end (needs numpy).
"""
import argparse
import ctypes
import sys
import threading
import time
from ctypes import wintypes as w

if sys.platform != "win32":
    sys.exit("Dieses Tool läuft nur unter Windows.")

k32 = ctypes.WinDLL("kernel32", use_last_error=True)
u32 = ctypes.WinDLL("user32", use_last_error=True)
gdi = ctypes.WinDLL("gdi32", use_last_error=True)
hid = ctypes.WinDLL("hid", use_last_error=True)

LRESULT = ctypes.c_ssize_t
WNDPROC = ctypes.WINFUNCTYPE(LRESULT, w.HWND, w.UINT, w.WPARAM, w.LPARAM)
WM_INPUT, WM_TIMER, WM_DESTROY = 0x00FF, 0x0113, 0x0002
WM_POINTERUPDATE, WM_POINTERDOWN, WM_POINTERUP = 0x0245, 0x0246, 0x0247
POINTER_FLAG_INCONTACT = 0x4


class WNDCLASSW(ctypes.Structure):
    _fields_ = [
        ("style", w.UINT),
        ("lpfnWndProc", WNDPROC),
        ("cbClsExtra", ctypes.c_int),
        ("cbWndExtra", ctypes.c_int),
        ("hInstance", w.HINSTANCE),
        ("hIcon", w.HANDLE),
        ("hCursor", w.HANDLE),
        ("hbrBackground", w.HANDLE),
        ("lpszMenuName", w.LPCWSTR),
        ("lpszClassName", w.LPCWSTR),
    ]


class RAWINPUTDEVICE(ctypes.Structure):
    _fields_ = [("usUsagePage", w.USHORT), ("usUsage", w.USHORT), ("dwFlags", w.DWORD), ("hwndTarget", w.HWND)]


class RAWINPUTHEADER(ctypes.Structure):
    _fields_ = [("dwType", w.DWORD), ("dwSize", w.DWORD), ("hDevice", w.HANDLE), ("wParam", w.WPARAM)]


class POINTER_INFO(ctypes.Structure):
    _fields_ = [
        ("pointerType", w.DWORD),
        ("pointerId", ctypes.c_uint32),
        ("frameId", ctypes.c_uint32),
        ("pointerFlags", ctypes.c_uint32),
        ("sourceDevice", w.HANDLE),
        ("hwndTarget", w.HWND),
        ("ptPixelLocation", w.POINT),
        ("ptHimetricLocation", w.POINT),
        ("ptPixelLocationRaw", w.POINT),
        ("ptHimetricLocationRaw", w.POINT),
        ("dwTime", w.DWORD),
        ("historyCount", ctypes.c_uint32),
        ("InputData", ctypes.c_int32),
        ("dwKeyStates", w.DWORD),
        ("PerformanceCount", ctypes.c_uint64),
        ("ButtonChangeType", ctypes.c_int),
    ]


class HIDP_VALUE_CAPS(ctypes.Structure):
    _fields_ = [
        ("UsagePage", w.USHORT),
        ("ReportID", ctypes.c_ubyte),
        ("IsAlias", ctypes.c_ubyte),
        ("BitField", w.USHORT),
        ("LinkCollection", w.USHORT),
        ("LinkUsage", w.USHORT),
        ("LinkUsagePage", w.USHORT),
        ("IsRange", ctypes.c_ubyte),
        ("IsStringRange", ctypes.c_ubyte),
        ("IsDesignatorRange", ctypes.c_ubyte),
        ("IsAbsolute", ctypes.c_ubyte),
        ("HasNull", ctypes.c_ubyte),
        ("Reserved", ctypes.c_ubyte),
        ("BitSize", w.USHORT),
        ("ReportCount", w.USHORT),
        ("Reserved2", w.USHORT * 5),
        ("UnitsExp", w.ULONG),
        ("Units", w.ULONG),
        ("LogicalMin", w.LONG),
        ("LogicalMax", w.LONG),
        ("PhysicalMin", w.LONG),
        ("PhysicalMax", w.LONG),
        ("UsageMin", w.USHORT),
        ("UsageMax", w.USHORT),
        ("StringMin", w.USHORT),
        ("StringMax", w.USHORT),
        ("DesignatorMin", w.USHORT),
        ("DesignatorMax", w.USHORT),
        ("DataIndexMin", w.USHORT),
        ("DataIndexMax", w.USHORT),
    ]


u32.DefWindowProcW.restype = LRESULT
u32.DefWindowProcW.argtypes = [w.HWND, w.UINT, w.WPARAM, w.LPARAM]
u32.RegisterClassW.argtypes = [ctypes.POINTER(WNDCLASSW)]
u32.RegisterClassW.restype = w.ATOM
u32.CreateWindowExW.restype = w.HWND
u32.CreateWindowExW.argtypes = [w.DWORD, w.LPCWSTR, w.LPCWSTR, w.DWORD, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int, w.HWND, w.HMENU, w.HINSTANCE, ctypes.c_void_p]
u32.RegisterRawInputDevices.argtypes = [ctypes.POINTER(RAWINPUTDEVICE), w.UINT, w.UINT]
u32.GetRawInputData.argtypes = [w.HANDLE, w.UINT, ctypes.c_void_p, ctypes.POINTER(w.UINT), w.UINT]
u32.GetRawInputData.restype = w.UINT
u32.GetRawInputDeviceInfoW.argtypes = [w.HANDLE, w.UINT, ctypes.c_void_p, ctypes.POINTER(w.UINT)]
u32.GetRawInputDeviceInfoW.restype = w.UINT
u32.SetTimer.argtypes = [w.HWND, ctypes.c_size_t, w.UINT, ctypes.c_void_p]
u32.SetTimer.restype = ctypes.c_size_t
u32.GetMessageW.argtypes = [ctypes.POINTER(w.MSG), w.HWND, w.UINT, w.UINT]
u32.TranslateMessage.argtypes = [ctypes.POINTER(w.MSG)]
u32.DispatchMessageW.argtypes = [ctypes.POINTER(w.MSG)]
u32.DispatchMessageW.restype = LRESULT
u32.GetPointerInfoHistory.argtypes = [ctypes.c_uint32, ctypes.POINTER(ctypes.c_uint32), ctypes.POINTER(POINTER_INFO)]
u32.SkipPointerFrameMessages.argtypes = [ctypes.c_uint32]
u32.GetDC.argtypes = [w.HWND]
u32.GetDC.restype = w.HDC
u32.ScreenToClient.argtypes = [w.HWND, ctypes.POINTER(w.POINT)]
u32.GetCursorPos.argtypes = [ctypes.POINTER(w.POINT)]
u32.ShowWindow.argtypes = [w.HWND, ctypes.c_int]
u32.GetSystemMetrics.argtypes = [ctypes.c_int]
u32.SetWindowTextW.argtypes = [w.HWND, w.LPCWSTR]
u32.SetProcessDpiAwarenessContext.argtypes = [ctypes.c_void_p]
k32.GetModuleHandleW.restype = w.HMODULE
k32.GetModuleHandleW.argtypes = [w.LPCWSTR]
gdi.CreatePen.argtypes = [ctypes.c_int, ctypes.c_int, w.COLORREF]
gdi.CreatePen.restype = w.HANDLE
gdi.SelectObject.argtypes = [w.HDC, w.HANDLE]
gdi.SelectObject.restype = w.HANDLE
gdi.MoveToEx.argtypes = [w.HDC, ctypes.c_int, ctypes.c_int, ctypes.c_void_p]
gdi.LineTo.argtypes = [w.HDC, ctypes.c_int, ctypes.c_int]
hid.HidP_GetSpecificValueCaps.argtypes = [ctypes.c_int, w.USHORT, w.USHORT, w.USHORT, ctypes.POINTER(HIDP_VALUE_CAPS), ctypes.POINTER(w.USHORT), ctypes.c_void_p]
hid.HidP_GetSpecificValueCaps.restype = w.LONG

_freq = ctypes.c_int64()
k32.QueryPerformanceFrequency(ctypes.byref(_freq))
FREQ = _freq.value


def jetzt_ms():
    c = ctypes.c_int64()
    k32.QueryPerformanceCounter(ctypes.byref(c))
    return c.value * 1000.0 / FREQ


def achsen_max(device):
    """Logical maxima of X and Y from the device descriptor, otherwise None."""
    size = w.UINT(0)
    u32.GetRawInputDeviceInfoW(device, 0x20000005, None, ctypes.byref(size))  # RIDI_PREPARSEDDATA
    buf = ctypes.create_string_buffer(size.value)
    if u32.GetRawInputDeviceInfoW(device, 0x20000005, buf, ctypes.byref(size)) == 0xFFFFFFFF:
        return None
    out = []
    for usage in (0x30, 0x31):
        caps = (HIDP_VALUE_CAPS * 4)()
        n = w.USHORT(4)
        if hid.HidP_GetSpecificValueCaps(0, 0x01, 0, usage, caps, ctypes.byref(n), buf) != 0x00110000:
            return None
        out.append(max(caps[i].LogicalMax for i in range(n.value)))
    return tuple(out)


def lauf(dauer, log):
    kopf = ctypes.sizeof(RAWINPUTHEADER)
    u32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))  # PER_MONITOR_AWARE_V2
    schirm = (u32.GetSystemMetrics(0), u32.GetSystemMetrics(1))
    log(f"# Bildschirm {schirm[0]} {schirm[1]}")
    zustand = {"max": None, "rot": None, "blau": None, "start": jetzt_ms()}
    stifte = {}

    def strich(farbe, schluessel, sx, sy, kontakt):
        p = w.POINT(sx, sy)
        u32.ScreenToClient(hwnd[0], ctypes.byref(p))
        vorher = zustand[schluessel]
        if kontakt and vorher:
            gdi.SelectObject(dc[0], stifte[farbe])
            gdi.MoveToEx(dc[0], vorher[0], vorher[1], None)
            gdi.LineTo(dc[0], p.x, p.y)
            gdi.GdiFlush()
        zustand[schluessel] = (p.x, p.y) if kontakt else None

    def wndproc(h, msg, wp, lp):
        if msg == WM_INPUT:
            t = jetzt_ms()
            size = w.UINT(0)
            u32.GetRawInputData(lp, 0x10000003, None, ctypes.byref(size), kopf)
            buf = ctypes.create_string_buffer(size.value)
            if u32.GetRawInputData(lp, 0x10000003, buf, ctypes.byref(size), kopf) == size.value:
                hdr = RAWINPUTHEADER.from_buffer_copy(buf)
                if hdr.dwType == 2:
                    each = w.DWORD.from_buffer_copy(buf, kopf).value
                    count = w.DWORD.from_buffer_copy(buf, kopf + 4).value
                    if zustand["max"] is None:
                        zustand["max"] = achsen_max(hdr.hDevice)
                        log(f"# Achsen {zustand['max']}")
                    for n in range(count):
                        r = buf.raw[kopf + 8 + n * each : kopf + 8 + (n + 1) * each]
                        if len(r) >= 22 and r[0] == 20:
                            x, y, pr = r[2] | r[3] << 8, r[4] | r[5] << 8, r[6] | r[7] << 8
                            scan = r[20] | r[21] << 8
                            log(f"R {t:.3f} {x} {y} {pr} {scan}")
                            if zustand["max"]:
                                strich(0, "blau", int(x * schirm[0] / zustand["max"][0]), int(y * schirm[1] / zustand["max"][1]), pr > 0)
            return u32.DefWindowProcW(h, msg, wp, lp)
        if msg in (WM_POINTERUPDATE, WM_POINTERDOWN, WM_POINTERUP):
            t = jetzt_ms()
            pid = wp & 0xFFFF
            n = ctypes.c_uint32(64)
            infos = (POINTER_INFO * 64)()
            if u32.GetPointerInfoHistory(pid, ctypes.byref(n), infos):
                # Newest entry first, as in winit.
                for i in range(min(n.value, 64) - 1, -1, -1):
                    q = infos[i]
                    kontakt = bool(q.pointerFlags & POINTER_FLAG_INCONTACT)
                    log(
                        f"P {t:.3f} {q.PerformanceCount * 1000.0 / FREQ:.3f} {q.ptHimetricLocation.x} {q.ptHimetricLocation.y} "
                        f"{q.ptPixelLocation.x} {q.ptPixelLocation.y} {int(kontakt)} {q.pointerType} {n.value - 1 - i}"
                    )
                    strich(1, "rot", q.ptPixelLocation.x, q.ptPixelLocation.y, kontakt)
            u32.SkipPointerFrameMessages(pid)
            return 0
        if msg == WM_TIMER:
            rest = dauer - (jetzt_ms() - zustand["start"]) / 1000
            if rest <= 0:
                u32.PostQuitMessage(0)
            else:
                u32.SetWindowTextW(h, f"Stift-Messung: hier zeichnen. Rot = WM_POINTER, Blau = Raw Input. Noch {rest:.0f} s")
            return 0
        if msg == WM_DESTROY:
            u32.PostQuitMessage(0)
            return 0
        return u32.DefWindowProcW(h, msg, wp, lp)

    proc = WNDPROC(wndproc)
    inst = k32.GetModuleHandleW(None)
    wc = WNDCLASSW()
    wc.lpfnWndProc = proc
    wc.hInstance = inst
    wc.hbrBackground = 6  # COLOR_WINDOW + 1
    wc.lpszClassName = "KritzelStiftVergleich"
    if not u32.RegisterClassW(ctypes.byref(wc)):
        sys.exit(f"RegisterClass: {ctypes.get_last_error()}")
    hwnd = [u32.CreateWindowExW(0, wc.lpszClassName, "Stift-Messung", 0x10CF0000, 0, 0, schirm[0], schirm[1], None, None, inst, None)]
    if not hwnd[0]:
        sys.exit(f"CreateWindow: {ctypes.get_last_error()}")
    u32.ShowWindow(hwnd[0], 3)  # maximiert
    dc = [u32.GetDC(hwnd[0])]
    stifte[0] = gdi.CreatePen(0, 2, 0xC00000)  # blue (BGR)
    stifte[1] = gdi.CreatePen(0, 2, 0x0000D0)  # red
    geraet = RAWINPUTDEVICE(0x0D, 0x02, 0x00000100, hwnd[0])  # digitizer, pen, RIDEV_INPUTSINK
    if not u32.RegisterRawInputDevices(ctypes.byref(geraet), 1, ctypes.sizeof(RAWINPUTDEVICE)):
        sys.exit(f"RegisterRawInputDevices: {ctypes.get_last_error()}")
    ende = [False]

    def zeiger():
        p = w.POINT()
        vorher = None
        while not ende[0]:
            if u32.GetCursorPos(ctypes.byref(p)) and (p.x, p.y) != vorher:
                vorher = (p.x, p.y)
                log(f"C {jetzt_ms():.3f} {p.x} {p.y}")
            time.sleep(0.001)

    threading.Thread(target=zeiger, daemon=True).start()
    u32.SetTimer(hwnd[0], 1, 500, None)
    msg = w.MSG()
    while u32.GetMessageW(ctypes.byref(msg), None, 0, 0) > 0:
        u32.TranslateMessage(ctypes.byref(msg))
        u32.DispatchMessageW(ctypes.byref(msg))
    ende[0] = True


def auswerten(name):
    import numpy as np

    R, P, C = [], [], []
    for z in open(name, encoding="utf-8"):
        f = z.split()
        if not f:
            continue
        if f[0] == "R":
            R.append((float(f[1]), int(f[2]), int(f[3]), int(f[4]), int(f[5])))
        elif f[0] == "P":
            P.append((float(f[1]), float(f[2]), int(f[3]), int(f[4]), int(f[5]), int(f[6]), int(f[7]), int(f[8])))
        elif f[0] == "C":
            C.append((float(f[1]), int(f[2]), int(f[3])))
    R, P = np.array(R), np.array(P)
    print(f"\nRaw-Meldungen {len(R)}, Zeiger-Einträge {len(P)}, Systemzeiger-Änderungen {len(C)}")
    if len(R) < 100 or len(P) < 100:
        print("Zu wenig Daten.")
        return
    print(f"Zeigertypen: {sorted(set(P[:, 6].astype(int)))} (3 = Stift), Einträge je Nachricht: max {int(P[:, 7].max()) + 1}")
    # Mapping raw -> himetric from the data: the position of a report is the same on both paths.
    k = P[:, 5] > 0
    Q = P[k]
    fx = np.polyfit(np.interp(Q[:, 0], R[:, 0], R[:, 1]), Q[:, 2], 1)
    fy = np.polyfit(np.interp(Q[:, 0], R[:, 0], R[:, 2]), Q[:, 3], 1)
    rx, ry = np.polyval(fx, R[:, 1]), np.polyval(fy, R[:, 2])
    # For each pointer entry, find the raw report with the same position, each within a window around the arrival.
    v_msg, v_perf, fehl = [], [], []
    for t, perf, hx, hy, *_ in Q:
        i0, i1 = np.searchsorted(R[:, 0], [t - 200, t + 50])
        if i1 <= i0:
            continue
        d = np.hypot(rx[i0:i1] - hx, ry[i0:i1] - hy)
        j = i0 + int(np.argmin(d))
        fehl.append(d[j - i0])
        v_msg.append(t - R[j, 0])
        v_perf.append(perf - R[j, 0])
    v_msg, v_perf, fehl = np.array(v_msg), np.array(v_perf), np.array(fehl)
    ok = fehl < np.percentile(fehl, 90)
    print(f"Passgenauigkeit der Zuordnung (Himetric): Median {np.median(fehl):.1f}")
    print(f"WM_POINTER kommt nach der Raw-Meldung: Median {np.median(v_msg[ok]):.2f} ms, p95 {np.percentile(v_msg[ok], 95):.2f} ms, max {v_msg[ok].max():.1f} ms")
    print(f"Windows-Zeitstempel des Zeigers minus Raw: Median {np.median(v_perf[ok]):.2f} ms, p95 {np.percentile(v_perf[ok], 95):.2f} ms")
    if len(C) > 30:
        C = np.array(C)
        print(f"Systemzeiger bewegt sich bei {len(C)} Änderungen (Stift über dem Fenster oder aufgesetzt).")


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--dauer", type=float, default=30)
    ap.add_argument("--label", default="vergleich")
    ap.add_argument("--auswerten", help="nur eine vorhandene Logdatei auswerten")
    a = ap.parse_args()
    if a.auswerten:
        auswerten(a.auswerten)
        return
    name = f"stift-{a.label}-{time.strftime('%Y%m%d-%H%M%S')}.log"
    lock = threading.Lock()
    out = open(name, "w", encoding="utf-8", buffering=1)

    def log(z):
        with lock:
            out.write(z + "\n")

    lauf(a.dauer, log)
    out.close()
    print(f"Log: {name}")
    auswerten(name)


if __name__ == "__main__":
    main()
