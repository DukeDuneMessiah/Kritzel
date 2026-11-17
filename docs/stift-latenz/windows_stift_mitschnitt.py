#!/usr/bin/env python3
"""Records on Windows what the Wacom pen (056A:4A00) reports to Windows.

Python standard library only, no installation needed. The tool writes nothing to the device.

Examples (PowerShell, from this folder):
    python windows_stift_mitschnitt.py --nur-geraete
    python windows_stift_mitschnitt.py --dauer 20 --label desktop
    python windows_stift_mitschnitt.py --dauer 20 --label onenote
    python windows_stift_mitschnitt.py --features --nur-geraete

Move the pen quickly during the run (zigzag, circles); for "onenote", draw in
OneNote at the same time. Result: stift-<label>-<time>.log and a summary at the end.

Lines in the log:
    HID <ms> <device> <report-id> <length> <hex>   raw input report (Raw Input)
    CUR <ms> <x> <y>                               mouse pointer according to Windows (about every millisecond)
    DEV ... / FEAT ...                             collections of the device, feature reports read

With --features, feature reports are read via HidD_GetFeature. This is a read access,
but with undocumented vendor fields a side effect cannot be ruled out entirely.
"""
import argparse
import collections
import ctypes
import sys
import threading
import time
from ctypes import wintypes as w

if sys.platform != "win32":
    sys.exit("Dieses Tool läuft nur unter Windows.")

VID, PID = 0x056A, 0x4A00
FEATURE_IDS = [2, 3, 4, 5, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 27]

k32 = ctypes.WinDLL("kernel32", use_last_error=True)
u32 = ctypes.WinDLL("user32", use_last_error=True)
hid = ctypes.WinDLL("hid", use_last_error=True)
sa = ctypes.WinDLL("setupapi", use_last_error=True)

INVALID = ctypes.c_void_p(-1).value
LRESULT = ctypes.c_ssize_t
WNDPROC = ctypes.WINFUNCTYPE(LRESULT, w.HWND, w.UINT, w.WPARAM, w.LPARAM)


class GUID(ctypes.Structure):
    _fields_ = [("a", w.DWORD), ("b", w.WORD), ("c", w.WORD), ("d", ctypes.c_ubyte * 8)]


class SP_DEVICE_INTERFACE_DATA(ctypes.Structure):
    _fields_ = [("cbSize", w.DWORD), ("guid", GUID), ("flags", w.DWORD), ("reserved", ctypes.c_size_t)]


class HIDD_ATTRIBUTES(ctypes.Structure):
    _fields_ = [("Size", w.ULONG), ("VendorID", w.USHORT), ("ProductID", w.USHORT), ("Version", w.USHORT)]


class HIDP_CAPS(ctypes.Structure):
    _fields_ = [
        ("Usage", w.USHORT),
        ("UsagePage", w.USHORT),
        ("InputLen", w.USHORT),
        ("OutputLen", w.USHORT),
        ("FeatureLen", w.USHORT),
        ("Reserved", w.USHORT * 17),
        ("Rest", w.USHORT * 10),
    ]


class RAWINPUTDEVICE(ctypes.Structure):
    _fields_ = [("usUsagePage", w.USHORT), ("usUsage", w.USHORT), ("dwFlags", w.DWORD), ("hwndTarget", w.HWND)]


class RAWINPUTHEADER(ctypes.Structure):
    _fields_ = [("dwType", w.DWORD), ("dwSize", w.DWORD), ("hDevice", w.HANDLE), ("wParam", w.WPARAM)]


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


sa.SetupDiGetClassDevsW.restype = w.HANDLE
sa.SetupDiGetClassDevsW.argtypes = [ctypes.POINTER(GUID), w.LPCWSTR, w.HWND, w.DWORD]
sa.SetupDiEnumDeviceInterfaces.argtypes = [w.HANDLE, ctypes.c_void_p, ctypes.POINTER(GUID), w.DWORD, ctypes.POINTER(SP_DEVICE_INTERFACE_DATA)]
sa.SetupDiGetDeviceInterfaceDetailW.argtypes = [w.HANDLE, ctypes.POINTER(SP_DEVICE_INTERFACE_DATA), ctypes.c_void_p, w.DWORD, ctypes.POINTER(w.DWORD), ctypes.c_void_p]
sa.SetupDiDestroyDeviceInfoList.argtypes = [w.HANDLE]
k32.CreateFileW.restype = w.HANDLE
k32.CreateFileW.argtypes = [w.LPCWSTR, w.DWORD, w.DWORD, ctypes.c_void_p, w.DWORD, w.DWORD, w.HANDLE]
k32.CloseHandle.argtypes = [w.HANDLE]
k32.GetModuleHandleW.restype = w.HMODULE
k32.GetModuleHandleW.argtypes = [w.LPCWSTR]
hid.HidD_GetHidGuid.argtypes = [ctypes.POINTER(GUID)]
hid.HidD_GetAttributes.argtypes = [w.HANDLE, ctypes.POINTER(HIDD_ATTRIBUTES)]
hid.HidD_GetPreparsedData.argtypes = [w.HANDLE, ctypes.POINTER(ctypes.c_void_p)]
hid.HidD_FreePreparsedData.argtypes = [ctypes.c_void_p]
hid.HidP_GetCaps.argtypes = [ctypes.c_void_p, ctypes.POINTER(HIDP_CAPS)]
hid.HidP_GetCaps.restype = w.LONG
hid.HidD_GetFeature.argtypes = [w.HANDLE, ctypes.c_void_p, w.ULONG]
u32.DefWindowProcW.restype = LRESULT
u32.DefWindowProcW.argtypes = [w.HWND, w.UINT, w.WPARAM, w.LPARAM]
u32.RegisterClassW.argtypes = [ctypes.POINTER(WNDCLASSW)]
u32.RegisterClassW.restype = w.ATOM
u32.CreateWindowExW.restype = w.HWND
u32.CreateWindowExW.argtypes = [w.DWORD, w.LPCWSTR, w.LPCWSTR, w.DWORD, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int, w.HWND, w.HMENU, w.HINSTANCE, ctypes.c_void_p]
u32.RegisterRawInputDevices.argtypes = [ctypes.POINTER(RAWINPUTDEVICE), w.UINT, w.UINT]
u32.GetRawInputData.argtypes = [w.HANDLE, w.UINT, ctypes.c_void_p, ctypes.POINTER(w.UINT), w.UINT]
u32.GetRawInputData.restype = w.UINT
u32.SetTimer.argtypes = [w.HWND, ctypes.c_size_t, w.UINT, ctypes.c_void_p]
u32.SetTimer.restype = ctypes.c_size_t
u32.GetMessageW.argtypes = [ctypes.POINTER(w.MSG), w.HWND, w.UINT, w.UINT]
u32.TranslateMessage.argtypes = [ctypes.POINTER(w.MSG)]
u32.DispatchMessageW.argtypes = [ctypes.POINTER(w.MSG)]
u32.DispatchMessageW.restype = LRESULT
u32.GetCursorPos.argtypes = [ctypes.POINTER(w.POINT)]


def jetzt_ms():
    return time.perf_counter() * 1000.0


def geraete():
    """All HID collections of the pen chip: (path, page, usage, input, output, feature)."""
    guid = GUID()
    hid.HidD_GetHidGuid(ctypes.byref(guid))
    info = sa.SetupDiGetClassDevsW(ctypes.byref(guid), None, None, 0x02 | 0x10)  # PRESENT | DEVICEINTERFACE
    gefunden = []
    i = 0
    while True:
        data = SP_DEVICE_INTERFACE_DATA()
        data.cbSize = ctypes.sizeof(data)
        if not sa.SetupDiEnumDeviceInterfaces(info, None, ctypes.byref(guid), i, ctypes.byref(data)):
            break
        i += 1
        need = w.DWORD()
        sa.SetupDiGetDeviceInterfaceDetailW(info, ctypes.byref(data), None, 0, ctypes.byref(need), None)
        buf = ctypes.create_string_buffer(need.value)
        # cbSize of the detail header: 8 on 64-bit
        ctypes.cast(buf, ctypes.POINTER(w.DWORD))[0] = 8 if ctypes.sizeof(ctypes.c_void_p) == 8 else 6
        if not sa.SetupDiGetDeviceInterfaceDetailW(info, ctypes.byref(data), buf, need, None, None):
            continue
        pfad = ctypes.wstring_at(ctypes.addressof(buf) + 4)
        h = k32.CreateFileW(pfad, 0, 3, None, 3, 0, None)  # query only, no read/write access
        if h == INVALID:
            continue
        attr = HIDD_ATTRIBUTES()
        attr.Size = ctypes.sizeof(attr)
        if hid.HidD_GetAttributes(h, ctypes.byref(attr)) and attr.VendorID == VID and attr.ProductID == PID:
            prep = ctypes.c_void_p()
            if hid.HidD_GetPreparsedData(h, ctypes.byref(prep)):
                caps = HIDP_CAPS()
                hid.HidP_GetCaps(prep, ctypes.byref(caps))
                hid.HidD_FreePreparsedData(prep)
                gefunden.append((pfad, caps.UsagePage, caps.Usage, caps.InputLen, caps.OutputLen, caps.FeatureLen))
        k32.CloseHandle(h)
    sa.SetupDiDestroyDeviceInfoList(info)
    return gefunden


def features_lesen(liste, log):
    """Reads all known feature reports (HidD_GetFeature only, no writing)."""
    for pfad, seite, usage, _, _, flen in liste:
        if not flen:
            continue
        h = k32.CreateFileW(pfad, 0x80000000, 3, None, 3, 0, None)  # GENERIC_READ
        if h == INVALID:
            h = k32.CreateFileW(pfad, 0, 3, None, 3, 0, None)
        if h == INVALID:
            log(f"FEAT {seite:04x}:{usage:04x} nicht zu öffnen ({ctypes.get_last_error()})")
            continue
        for rid in FEATURE_IDS:
            b = ctypes.create_string_buffer(flen)
            b[0] = bytes([rid])
            if hid.HidD_GetFeature(h, b, flen):
                log(f"FEAT {seite:04x}:{usage:04x} id={rid} {b.raw.hex()}")
            else:
                log(f"FEAT {seite:04x}:{usage:04x} id={rid} fehler={ctypes.get_last_error()}")
        k32.CloseHandle(h)


def mitschnitt(liste, dauer, log):
    zaehler = collections.Counter()
    abstaende = collections.defaultdict(list)
    letzte = {}
    ende = [False]
    kopf = ctypes.sizeof(RAWINPUTHEADER)

    def wndproc(hwnd, msg, wp, lp):
        if msg == 0x00FF:  # WM_INPUT
            t = jetzt_ms()
            size = w.UINT(0)
            u32.GetRawInputData(lp, 0x10000003, None, ctypes.byref(size), kopf)
            buf = ctypes.create_string_buffer(size.value)
            if u32.GetRawInputData(lp, 0x10000003, buf, ctypes.byref(size), kopf) == size.value:
                h = RAWINPUTHEADER.from_buffer_copy(buf)
                if h.dwType == 2:  # RIM_TYPEHID
                    each, count = w.DWORD.from_buffer_copy(buf, kopf).value, w.DWORD.from_buffer_copy(buf, kopf + 4).value
                    for n in range(count):
                        r = buf.raw[kopf + 8 + n * each : kopf + 8 + (n + 1) * each]
                        rid = r[0] if r else -1
                        zaehler[rid] += 1
                        if rid in letzte:
                            abstaende[rid].append(t - letzte[rid])
                        letzte[rid] = t
                        log(f"HID {t:.3f} {h.hDevice} {rid} {len(r)} {r.hex()}")
        elif msg == 0x0113:  # WM_TIMER
            ende[0] = True
            u32.PostQuitMessage(0)
            return 0
        return u32.DefWindowProcW(hwnd, msg, wp, lp)

    proc = WNDPROC(wndproc)
    inst = k32.GetModuleHandleW(None)
    wc = WNDCLASSW()
    wc.lpfnWndProc = proc
    wc.hInstance = inst
    wc.lpszClassName = "KritzelStiftMitschnitt"
    if not u32.RegisterClassW(ctypes.byref(wc)):
        sys.exit(f"RegisterClass: {ctypes.get_last_error()}")
    hwnd = u32.CreateWindowExW(0, wc.lpszClassName, "stift", 0, 0, 0, 0, 0, None, None, inst, None)
    if not hwnd:
        sys.exit(f"CreateWindow: {ctypes.get_last_error()}")

    # Mouse and keyboard (page 1, usage 2/6) do not go through this path: only register the chip's collections.
    ziele = sorted({(s, u) for _, s, u, *_ in liste if not (s == 1 and u in (2, 6))})
    for s, u in ziele:
        rid = RAWINPUTDEVICE(s, u, 0x00000100, hwnd)  # RIDEV_INPUTSINK
        ok = u32.RegisterRawInputDevices(ctypes.byref(rid), 1, ctypes.sizeof(RAWINPUTDEVICE))
        log(f"# Raw Input {s:04x}:{u:04x}: {'angemeldet' if ok else f'fehler {ctypes.get_last_error()}'}")

    def cursor_thread():
        p = w.POINT()
        vorher = None
        while not ende[0]:
            if u32.GetCursorPos(ctypes.byref(p)) and (p.x, p.y) != vorher:
                vorher = (p.x, p.y)
                log(f"CUR {jetzt_ms():.3f} {p.x} {p.y}")
            time.sleep(0.001)

    threading.Thread(target=cursor_thread, daemon=True).start()
    u32.SetTimer(hwnd, 1, int(dauer * 1000), None)
    print(f"JETZT den Stift {dauer:g} Sekunden schnell bewegen (Zickzack, Kreise).", flush=True)
    msg = w.MSG()
    while u32.GetMessageW(ctypes.byref(msg), None, 0, 0) > 0:
        u32.TranslateMessage(ctypes.byref(msg))
        u32.DispatchMessageW(ctypes.byref(msg))
    ende[0] = True
    return zaehler, abstaende


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--dauer", type=float, default=20)
    ap.add_argument("--label", default="test")
    ap.add_argument("--output", help="Vollständiger Logpfad; sonst stift-<label>-<zeit>.log im Arbeitsordner")
    ap.add_argument("--nur-geraete", action="store_true", help="nur Sammlungen (und mit --features Feature-Reports) ausgeben")
    ap.add_argument("--features", action="store_true", help="Feature-Reports lesen (HidD_GetFeature)")
    a = ap.parse_args()

    name = a.output or f"stift-{a.label}-{time.strftime('%Y%m%d-%H%M%S')}.log"
    lock = threading.Lock()
    out = open(name, "w", encoding="utf-8", buffering=1)

    def log(z):
        with lock:
            out.write(z + "\n")

    liste = geraete()
    if not liste:
        sys.exit("Kein Gerät 056A:4A00 gefunden. Liefert dieses Gerät andere IDs, oben VID/PID anpassen.")
    for pfad, s, u, il, ol, fl in liste:
        z = f"DEV seite={s:04x} usage={u:04x} input={il} output={ol} feature={fl} {pfad}"
        log(z)
        print(z)
    if a.features:
        features_lesen(liste, log)
    if not a.nur_geraete:
        zaehler, abst = mitschnitt(liste, a.dauer, log)
        print("\nReport-ID  Anzahl  Abstand Median/p95 (ms)")
        for rid, n in sorted(zaehler.items()):
            d = sorted(abst[rid]) or [0.0]
            print(f"{rid:>9}  {n:>6}  {d[len(d) // 2]:.2f} / {d[int(len(d) * 0.95)]:.2f}")
        if not zaehler:
            print("Keine Meldungen. Windows könnte die Stift-Sammlung exklusiv halten; siehe Dokument, Abschnitt ETW.")
    out.close()
    print(f"\nLog: {name}")


if __name__ == "__main__":
    main()
