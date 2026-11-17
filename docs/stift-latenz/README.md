# Pen latency: Linux versus Windows

State: 2026-11-05, written as a handover between work sessions. The problem is **not solved**.

**Read first: [performance rules](PERFORMANCE_RULES.md)** (binding, with the regressions of 2026-11-09/10 and the measurement
states).

**Latest state:** [Linux pen path of 2026-11-07](LINUX_PATH_2026-11-07.md) and
[prediction and pen pipeline of 2026-11-07](PREDICTION_AND_PIPELINE_2026-11-07.md).
Before that came the reports on the drawing path and notebook access after the direct-ink work (kept locally, not
published). The tester reported a clearly better pen feel and about 15 percent CPU while drawing. The early statements
below that the "tool has never run" are historical; Windows recordings have been made since (local-only, not published).
The most recent section of [NEXT_STEPS.md](NEXT_STEPS.md) takes precedence.

## Initial Windows investigation (historical)

1. Read this document, especially "Open questions".
2. Run the tool `windows_stift_mitschnitt.py` (Python, no installation needed):

   ```powershell
   python windows_stift_mitschnitt.py --nur-geraete
   python windows_stift_mitschnitt.py --dauer 20 --label desktop
   python windows_stift_mitschnitt.py --dauer 20 --label onenote
   ```

   Move the pen quickly during the run; with `onenote`, draw in OneNote at the same time.
3. Evaluate the logs (`stift-*.log`) and compare them with this document.

**At the time, the tool had never run.** It was written on Linux and only syntax-checked. Errors on the first start were to be
expected.

### What the tool is meant to answer

- Which HID collections does Windows see, and which reports arrive? On Linux **only report 20** arrives while drawing. Report 11
  has the same layout but lies in a vendor range (`0xFF11`). If report 11 arrives on Windows, Windows uses the chip differently.
- How often does the pen report on Windows? On Linux: a scan exactly every 7.5 ms.
- Are the intervals on arrival regular on Windows? On Linux they cluster at 5, 10 and 15 ms.
- How far does the Windows mouse pointer (`CUR` lines) trail the raw reports?
- With `--features --nur-geraete` the tool reads the feature reports. `linux_feature_lesen.py` provides the same on Linux. A
  difference would hint at a different mode set by the Windows driver.

### If the tool sees no reports

Windows might hold the pen collection exclusively. Event tracing would then be an option. Untested; check the provider names
first:

```powershell
logman query providers | findstr /i "hid spb"
logman start stift -p Microsoft-Windows-Input-HIDCLASS -o stift.etl -ets
logman stop stift -ets
tracerpt stift.etl -o stift.xml
```

A recording made while the device starts reveals the most about the mode, because the driver probably sets feature reports
then. Only restart the device after asking.

**Do not write to vendor feature reports.** The fields are undocumented; writing could damage the digitizer.

## The problem

From the user's point of view: on Linux, both while drawing and as a normal mouse pointer on the desktop, the pen trails 1 to
2 cm behind the tip, everywhere, unusable for handwriting. On Windows, according to the tester, the mouse pointer does not
trail, and OneNote feels very direct. Excel Draw and Obsidian trail on Windows as well.

## Hardware and system

| | |
|---|---|
| Laptop | Acer TravelMate P414RN-53G-TCO, BIOS V1.60 |
| Pen and touch | Wacom `WCOM4A00` (056A:4A00) on I2C, IRQ via GPIO, drivers `i2c_hid_acpi` and `wacom` (GPL) |
| Display | eDP-1, 1920x1200, 60 Hz only, 302x188 mm, on the Intel GPU, VRR off, no PSR |
| GPUs | Intel Iris Xe (display, KWin), NVIDIA RTX 2050 |
| System | CachyOS, kernel 7.3.1, KDE/KWin 6.8.2 Wayland, libinput 1.32 |

## Results

### Fixed

**`libinput` smoothing, system-wide.** The pen is not listed in `libwacom`, so smoothing was active. Fix in
`/etc/libinput/local-overrides.quirks`, then log in again:

```ini
[Wacom 4A00 ohne Glaettung]
MatchBus=i2c
MatchVendor=0x056A
MatchProduct=0x4A00
AttrTabletSmoothing=0
```

Measured: offset between the raw kernel point and the app position went from 11 ms to about 0 ms. Noticeably better, but not
good enough. The timestamps stay fresh with smoothing, so this only shows when comparing with the raw data.

**Fixed at the time:** crash at startup under newer Wayland compositors (`octotablet` binds the tablet protocol at
most in version 1), folder dialog in its own thread, `_data` is created.

### Measurements

| Segment | Value | How |
|---|---|---|
| Pen scan | exactly 7.5 ms (133/s) | scan time in report 20 |
| Wait after the scan until arrival | median 2.7 ms, p95 8 ms, outliers 48 ms | scan time vs. arrival |
| Kernel to cursor plane (libinput, KWin) | **about 4.5 ms** | `i915:intel_plane_update_arm` vs. evdev |
| Cursor plane cadence | almost every frame (702 of 714), scanline about 1129 | same |
| Kernel to app | about 9 ms on average, mostly waiting for the next frame | pen timestamp vs. clock |

Speed in the trace: median 2.11 pixels/ms (about 33 cm/s), p90 6.88 pixels/ms (about 1 m/s). So 1 cm corresponds to about
30 ms or 9 ms respectively.

**Video** (iPhone 13 Pro, distance from stroke end to pen tip). Assumed 60 frames/s, derived from the movement of the stroke
tip, not from the metadata (which says 30):

| | Delay | Note |
|---|---|---|
| OneNote, Windows | 11–15 ms | only 6 values |

Not filmed: Kritzel and the crosshair. The videos are not in the repo.

### Ruled out

- **KWin slowing down the cursor:** the hardware cursor is used (plane `cursor A`, 64x64) and, according to `compositor.cpp`,
  moved asynchronously. Measured 4.5 ms. A KWin fork would not help the cursor as things stand.
- **PSR:** `i915_edp_psr_status` reports `No such device`; according to the kernel source, no PSR-capable connector.
- **`wacom` and `i2c-hid`:** no smoothing in the Linux mainline. Reading happens immediately on the interrupt, at most 64 bytes,
  about 1.4 ms at 400 kHz (bus clock not checked). CachyOS patches were not checked.
- **Sampling rate via a setting:** no driver parameter, no documented field. There are vendor feature reports (2, 3, 4, 5, 7,
  8, 9, 11, 13, 15, 16, 17, 18); their meaning is unknown.
- **Tearing:** fullscreen with `Immediate` stayed at 60 frames. That says little about tearing itself, because KWin turns off
  the hardware cursor for it and probably throttles the frame signal.

### Graphics settings in Kritzel

- `desired_maximum_frame_latency: 1` sometimes led to 20–38 frames; with `Mailbox` and latency 2, Intel ran stably at 55–60
  while drawing. NVIDIA ran at 30 in two runs and at 60 in one; the cause is unclear.
- `WGPU_ADAPTER_NAME` is ignored by `egui-wgpu`. GPU selection via `WGPU_POWER_PREF=low|high`.

### Local experiments

An earlier experimental patch (not tested on Windows, not part of the code) tried:

- Frame output `Mailbox`, latency 2, Intel as default. `Mailbox` could fail on Windows if the mode is missing.
- Pick up the pen only 8 ms after frame start (`KRITZEL_LATCH_MS`).
- Hide the crosshair over the Kritzel window (`set_cursor` with an empty surface).
- Print the selected GPU, file dialogs in a thread.

According to the tester, none of this is enough.

## Assessment

On Linux the crosshair is already the shortest path, and according to the tester Kritzel draws exactly there. Without
prediction, Kritzel can hardly be faster. The remaining chain (pen, waiting until the kernel, 60 Hz, panel) is roughly 20 to
40 ms; that is an estimate, not measured.

Why Windows is better is **not established**. Candidates:

1. **Delegated Ink and Windows Ink:** the system compositor draws the wet tip itself. According to Microsoft, the ink model has
   15 ms of prediction by default, and predicted points are replaced by real ones. Whether OneNote uses this is unknown. Nothing
   comparable was found under KWin, but nobody searched specifically either.
2. **A different chip mode:** the Windows driver could set a different mode via feature reports. Pure speculation, hence the
   tool.

**The tester disagrees with candidate 1:** OneNote shows no prediction artifacts, our attempts did. Those attempts were a
simple straight extension by 30–50 ms and an attempt with 5 ms, not a model. That does not rule out a well-modeled prediction,
but does not prove it either.

**The mouse pointer on Windows is also open:** according to the tester it does not trail. This has not been measured. If it
holds despite identical hardware, it is the strongest hint at candidate 2 or a prediction in the Windows path.

## Open questions

1. Which reports and which mode run on Windows? (tool)
2. How far does the Windows mouse pointer trail the raw reports? (tool)
3. What happens before the kernel? The fixed time inside the pen is unmeasured on both systems.
4. Where do the clusters at 5, 10 and 15 ms come from?

## Scripts

| File | Purpose |
|---|---|
| `windows_stift_mitschnitt.py` | **Recording on Windows** |
| `linux_latenz_messen.py`, `linux_latenz_auswerten.py` | Kernel to cursor plane, without a camera |
| `linux_hidraw_scanzeit.py` | Scan time vs. arrival |
| `linux_feature_lesen.py` | Feature reports on Linux |
| `video/track.py`, `video/track_one.py`, `video/ratio.py` | Distance in the video; regions and thresholds chosen by hand per video |

The originals of the Linux scripts were lost, so they were rewritten. `linux_latenz_messen.py` matches the original that ran.
`linux_latenz_auswerten.py` and `linux_hidraw_scanzeit.py` combine earlier scripts and have not run in this form.
`linux_feature_lesen.py` is new and untested.

## Mistakes that cost us time

- `WGPU_ADAPTER_NAME` had no effect; earlier "Intel" runs actually ran on NVIDIA.
- The test matrix with many windows was therefore mislabeled and scattered widely.
- `/tmp` is a tmpfs here: a reboot wipes it. A clone with all changes was lost that way.
- More videos and manual tests should be avoided where possible. Several guesses (PSR, I2C read size, display as the limit)
  were presented as conclusions too early.

## Sources

- [Microsoft: InkModelerAttributes](https://learn.microsoft.com/en-us/uwp/api/windows.ui.input.inking.inkmodelerattributes)
- [Microsoft: IDCompositionInkTrailDevice](https://learn.microsoft.com/en-us/windows/win32/api/dcomp/nn-dcomp-idcompositioninktraildevice)
- [Microsoft: AddTrailPointsWithPrediction](https://learn.microsoft.com/en-us/uwp/api/windows.ui.composition.delegatedinktrailvisual.addtrailpointswithprediction)
- [MDN: DelegatedInkTrailPresenter](https://developer.mozilla.org/en-US/docs/Web/API/DelegatedInkTrailPresenter)
- [WICG: Ink Enhancement](https://github.com/dontcallmedom/ink-enhancement)
- Source code: KDE/kwin `v6.8.2` (`compositor.cpp`, `tablet_input.cpp`, `drm_commit_thread.cpp`), torvalds/linux
  (`drivers/hid/wacom_*`, `i2c-hid-core.c`, `intel_psr.c`, `intel_display_trace.h`)
