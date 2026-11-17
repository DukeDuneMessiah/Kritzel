# Linux pen path on 2026-11-07

Task: on Linux everything, including the prediction, trails much further behind than on Windows. Why? Was the right state built,
and does the same pen data arrive? Nothing was changed in the model.

Three recordings were made on the device (see [vergleich/README.md](../../trainingsdaten/vergleich/README.md); the files are
local-only). Tester feedback after recording 2: with the raw path the overshoot is gone, "quite good" overall. Recording 3 ran
with the latest fixes (deadline, faster activation of the raw path, five swapchain images).

**State at the end: the tester still perceives Linux as worse than Windows.** The rest of the gap is not explained; a Windows
measurement for a direct comparison is missing. GPU load on Linux is also about 25–26 %. Both are on hold for now while other
topics take priority.

## The build was correct

Release built from the then current state, model matches the manifest. libinput
smoothing is switched off via `/etc/libinput/local-overrides.quirks`.

## Does the same data arrive?

Yes. `KRITZEL_PEN_LOG` records raw reports and compositor events on the same clock (recording 1: 260 s, 21,812 raw reports,
164 strokes, `tools/ink/pen_log_compare.py`). The pressure-0 packet before lift-off shows up in both sources.

| | Windows recording, raw | Linux, raw | Linux, via KWin |
|---|---|---|---|
| Sampling interval | 7.5 ms for 99.8 % | 7.5 ms for 99.9 % | the same reports |
| Timestamp | sampling time from the device | sampling time from the device | arrival in whole ms: 5, 10, 15, 9, 1 ms |
| Position | | | as raw, apart from the window offset |
| Pressure, median | 0.73 | 0.72 | 0.71 |
| Delay relative to raw | | | median 0.11 ms, P90 0.69 ms |

So KWin passes reports through with almost no time loss. The 4.5 ms assumed here earlier came from "kernel to cursor plane" and
do not apply to the path to the app. The raw path therefore saves hardly any time. It provides clean sampling times, the
prediction in the input thread and the drawing in the present thread. In X the mapping deviates by 0.17 % from the KWin position
(±1.1 pixels across the screen), probably a different axis range in libinput. That stays as is; it is about 0.2 mm.

Replaying the recording through the model shows no disadvantage (`ink_frames`, 26 ms, the model does not know the Linux
recording): overshoot P95 0.09 mm vs. 0.14 mm on the Windows recording r3, lag median 0.54 vs. 0.58 mm. Even with arrival times
instead of sampling times the overshoot stays small (0.04 mm); the cadence filter absorbs it. The movements in the two
recordings differ.

## Why Linux lagged behind

1. **Frame callback.** `egui-wgpu` calls `pre_present_notify` before every present. Under Wayland, winit then holds back
   `RedrawRequested` until the compositor sends its frame signal. On Windows the call has no effect. So there was at most one
   frame per panel frame, right after the deadline. This also explains the old observations "fullscreen with `Immediate` stayed
   at 60 frames" and 55–60 frames while drawing.
2. **Assumed latency.** A fixed 26 ms instead of the measurement, no frame phase.
3. **The raw path could not activate.** `hidraw2` belongs to root, and it only applied in fullscreen. Its matching compared
   against the Wayland position of the previous pass.
4. **Priority.** The Wayland reader ran with nice −10 although `SCHED_FIFO` is allowed. No thread avoided the E-cores.

## The overshoot: wrong frame flip, not the model

`photon_in_ms` chooses the first frame flip a frame can still reach. The limit was the lower decile of the last 31 visible
frames. So by definition about ten percent of the visible frames have a shorter path than the limit: they actually reach the
frame flip, but the tip aims at the next one, i.e. a whole panel frame too far. Recording 2 with times per frame
(`tools/ink/present_compare.py`, 9,562 visible frames):

| Rule | Too far | Correct | Too short |
|---|---:|---:|---:|
| Lower decile (previous) | 12.4 % | 86.2 % | 1.5 % |
| Second smallest of 31 | 6.5 % | 90.5 % | 3.0 % |
| **Smallest of 31 (new, Linux only)** | **3.6 %** | **91.0 %** | **5.4 %** |
| Smallest of 61 | 2.2 % | 90.0 % | 7.8 % |

On the test bench with the same shares, real deadline 8 ms (`--believed-guard`, approximation with a fixed deadline):

| Share too far | Overshoot P95 | Overshoot P99 | Flicker P95 |
|---|---:|---:|---:|
| 0 % | 0.03 mm | 0.51 mm | 2.35 mm |
| 12 % (previous) | 2.39 mm | 4.95 mm | 7.10 mm |
| 3.6 % (new) | 0.44 mm | 3.27 mm | 4.68 mm |

Too short is the better error direction: as long as the pen is writing, the next frame usually replaces a late one before anyone
sees it.

On recording 3, which already ran with the new rule, the same evaluation computes 3.3 % too far, 92.5 % correct and 4.1 % too
short.

Windows keeps using the decile so that nothing changes there without a measurement. The effect should occur there in the same
way. This has to be checked with a Windows recording before both systems get the same rule.

## Deadline on the device

Path from present to frame flip for visible frames: P1 4.8 ms, P10 9.5 ms, median 15.3 ms, P90 22 ms. The deadline itself,
narrowly bounded by a shown and the next missed frame: P10 7.2 ms, median 10.5 ms, P90 15.8 ms. So it varies strongly from frame
to frame. This is not a measurement error of the app; the cause in the compositor is not established.

- 97 % of frames in the maximized window run **without a compositor copy** (`zero_copy`). KWin puts the window on its own
  hardware plane.
- A frame flip without waiting for the panel frame (tearing) did not occur, not even in fullscreen (recording 3, all frames with
  `vsync`). Why has not been checked.
- Fullscreen vs. window in recording 3, medians per section: deadline 6–7 instead of 9–11 ms, light 24 instead of 25–29 ms.
- It is not the GPU: at the real writing cadence (`gpu_time_at_the_writing_cadence`, 300 MHz) the whole window copy costs
  1.03 ms, a small one 0.72 ms. Copying only changed regions was therefore rejected.
- With a median of 26 ms to light in recording 3 (previously 30 ms), Linux is above what the tester reads on Windows (15–24 ms,
  roughly read off F12, not the same measurement). The Windows recording is missing.

## What changed

Without system changes:

- **No waiting for the frame callback** while a pen is near, a finger is down or the mouse button is pressed. Fallback:
  `KRITZEL_COMPOSITOR_PACING=1`.
- **`wp_presentation`** instead of the assumption, with `PresentTracker`, frame phase and scanline as on Windows. The replies run
  through the tablet thread, no further reading thread on the same connection. `KRITZEL_INK_LATENCY_MS` fixes the value.
- **Deadline from the smallest visible value.**
- **Kernel time as age** on the compositor path.
- **Five images in the swapchain.** With four, acquiring blocked 1.6–1.8 ms in every tenth frame, 3–4 ms at P99, at most
  13.8 ms. Measured with five: P90 0.02 ms, P99 0.58 ms, at most 4.9 ms.
- **No egui events for intermediate points while writing** (Windows and Linux). Each event caused two passes, i.e. 400 instead
  of 133 passes/s. Frames still only came from the first. Previously up to 400 passes/s, in recording 3 about 70–160, plus
  50–110 frames/s.
- **`SCHED_FIFO` for the Wayland reader**, input and present on the P-cores, the UI there only while the pen is near.
- **F12** shows frames/s, mean light, deadline and "Rohpfad" (raw path). The recording contains `expected_ms` and
  `deadline_ms`.
- The pressure-0 packet before lift-off is no longer a stroke point. The raw path does not know it in this form anyway.

With the [udev rule](../../kritzel-desktop/tools/70-kritzel-stift.rules), additionally the **raw path in a window**:

- `WindowOrigin` determines the window position from slow reports of both sources: median of five, rounded to whole pixels.
- After that, every Wayland position must match one of the newest raw points, by location, not time. This holds even at high
  speed. The mapping is confirmed after 48 points of travel with a distance of up to 4 points. After three deviations of more
  than 8 points in a row, the path falls back to the compositor.
- Measured in recording 3: active 0.4 s after the first contact (previously about 19 s after start), 97 % of contact frames via
  the raw path. After the two switches to and from F11, active again after 1.4 and 1.9 s. The confirmation survives focus
  changes.
- A running stroke via the compositor is finished before the raw path takes over.
- Without confirmation from the compositor that the pen is over this window, no stroke begins.

## Checked

- `cargo test -p kritzel-desktop --lib`: 162 passed. `cargo test -p kritzel-core` passed, Clippy for core and bindings without
  warnings.
- `the_real_compositor_answers_on_a_foreign_connection_without_a_window` against KWin 6.8.2, without a window.
- Windowless GPU tests on Vulkan and Iris Xe, one per process.
- `cargo check` for `x86_64-pc-windows-gnu` and `wasm32-unknown-unknown`. While writing, Windows only changes through the saved
  follow-up passes. Not run there.
- Before/after on the test bench: `tools/ink/linux_frames.sh`. The model knows these recordings; panel and compositor are
  simulated.

## Check on the device

Record, store and compare: [trainingsdaten/vergleich](../../trainingsdaten/vergleich/README.md). On Windows the same recording
writes raw reports and frame times; it compiles but has not run there yet.

## Open

**Continued in [tip on the cursor plane](LINUX_CURSOR_PLANE_2026-11-12.md) (2026-11-12).**

- **Comparison of 2026-11-12, Linux noticeably slower (confirmed by the tester).** Recordings
  `linux/20261112-130445-11-12-26linuxtest` and `windows/20261112-122639-11-12-26windowstest`, same state, same input (133 Hz,
  7.5 ms sampling). Lead on Linux 25.1 ms, Windows 14.9 ms, so about 10 ms more path from report to frame. UI passes 117 instead
  of 191/s. On Linux 6,557 of 12,428 presents are replaced, on Windows none. Plan to fix this on Linux, each step with a new
  recording (`bash tools/ink/aufnahme_linux.sh name`) and `python3 tools/ink/vergleich.py`:
  1. Test `KWIN_USE_OVERLAYS=0` (see below): frames via the compositor reached the deadline after 6.5 ms, on their own plane
     only after 11.4 ms.
  2. Why the UI pass runs less often on Linux (117/s): does the loop wait for Wayland frame callbacks or the compositor? On
     Windows it runs freely.
  3. Replaced presents: present the frame shortly before the measured deadline instead of continuously; this saves work and can
     lower the lead (see GPU load below).
  4. Then compare lead and light against the Windows recording again. Goal: lead on Linux close to 15 ms.
  On Windows the display times (`PS`) lie before the present (`PC`); `present_compare.py` matches them wrongly there. Deadline
  and light on Windows are therefore only model values; the lead is what can be compared reliably.
- GPU load, about 25–26 % on Linux. Half of the frames never become visible (recording 3: 5,644 of 11,340 replaced); one frame
  shortly before the measured deadline would save them, but interferes with the timing. Copying only changed regions would, as
  measured, only bring 0.3 ms per frame.
- Why KWin does not use tearing in fullscreen although the app requests a mode without waiting.
- After that, a common deadline rule for both systems.
- Why the deadline is sometimes twice as large: recording `20261107-2124` has a median of 15.9 instead of 8.1 ms, i.e. about
  7 ms more light, consistently and even without a compositor copy. At the time a second Kritzel window was open, which however
  uses no CPU when idle, and the device was probably on mains power. Check both separately. The lead rises to 30 ms with it, and
  the overshoot accordingly. This could be part of the "worse than Windows" impression.
- Hardware plane vs. compositor: in recording `20261112-130445` the deadline for frames via the compositor was 6.5 ms, for
  frames without a copy on their own plane 11.4 ms. So the own plane is slower here. Check whether `KWIN_USE_OVERLAYS=0` (a KWin
  variable, requires logging in again) consistently reaches about 6.5 ms in a window. Tester on 2026-11-12: clearly slower on
  Linux than on Windows.
- Cause of the deadline variation with the hardware plane. `KWIN_LOG_PERFORMANCE_DATA` records KWin's timings, but needs a
  session restart with this variable.
