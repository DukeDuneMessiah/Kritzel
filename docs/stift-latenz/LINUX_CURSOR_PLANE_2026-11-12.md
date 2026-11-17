# Linux faster than Windows: tip on the cursor plane

Task of 2026-11-12: on Linux the stroke is clearly slower than on Windows; the goal is at least equal speed. 5 ms from a KWin
setting are not enough; "maybe we need to improve our own hardware plane".

No window control. Code, KWin sources and hardware were checked without a window; the effect on the panel was **not**. Only
the next recording shows that.

## Where the gap arises

Recordings `linux/20261112-130445` and `windows/20261112-122639` (`trainingsdaten/vergleich/`, local-only):

| Segment | Linux | Windows |
|---|---:|---:|
| Sampling to arrival, median / P90 | 2.8 / 8.1 ms | 2.9 / 8.0 ms |
| Tip lead, median | 25.1 ms | 14.9 ms |
| Frame to frame flip | measured, deadline 6.5 ms through the compositor, 11.4 ms on its own plane | not measurable, see below |

The input is the same. The difference lies entirely in the output, from the finished frame to the panel.

The Windows times in the recording were matched wrongly: `SyncQPCTime` belongs to the most recently sampled frame flip, not to
the one in which the frame appeared. Up to eight frames shared one time. Since this state, the Windows recorder calculates
back with `PresentRefreshCount` and writes the raw values into separate `PR` lines. Windows behavior does not change through
this, only the recording. A real comparison needs a new Windows recording.

## What KWin 6.8.2 does

Read in `compositor.cpp`, `drm_pipeline.cpp`, `drm_output.cpp`, `drm_commit_thread.cpp`, `drm_plane.cpp`, `surface.cpp`,
`transaction.cpp`:

- **A window frame** is taken by KWin during compositing, which starts `render time + safety margin + 1 ms` before the frame
  flip. If the frame is on its own plane and has not finished rendering at commit time, it slips back by a whole panel frame.
- **The cursor plane** is updated by KWin with its own small commits, without recompositing. An earlier measurement in the repo
  (README, "kernel to cursor plane") saw the cursor plane updated on average 4.5 ms after the report and about 1 ms before the
  frame flip.
- **Tearing** (frame flip without waiting) only exists in fullscreen and only if no other plane is active. The image format must
  be listed in `IN_FORMATS_ASYNC` of the primary plane, otherwise KWin falls back to waiting.

## What the hardware can do

Read out without a window (`modetest`, `DRM_IOCTL_GET_CAP`, `GETFB2`):

- Cursor plane up to 256 × 256 (sizes 64, 128, 256); frame flip without waiting is supported.
- The primary plane can only flip without waiting with **XR24/AR24 (BGRA)** in linear, X or Y tiling, **not** with render
  compression (RC-CCS).
- Kritzel delivered **AB24 (RGBA)**. Mesa chooses RC-CCS; KWin's own frames use it too. That is why F11 never tore.

## Result on the device: cursor tip rejected

Recording `linux/20261112-143042-cursor-spitze`. Tester: still slower than Windows, plus an offset piece of the last ~4 cm
flickers. Cause: KWin sets the cursor position itself immediately on every pen report; our image for that position arrives
shortly afterwards. If the frame flip falls in between, the old image sits at the new position. The 96 points drawn along made
the offset visible over about 4 cm. KWin reports no display times for the cursor surface, so the cursor plane's deadline is
not measurable. **Since then the tip is off and only available with `KRITZEL_CURSOR_TIP=1`.**

## Windows outputs with almost no lead

From the Windows recording of 2026-11-12, the deadline can be narrowed down despite the wrong matching: the statistics after
each present name the most recently shown frame and the last frame flip.

| | Shown frame arrived before the frame flip, median (P10) | Next frame was already there but did not make it, median |
|---|---:|---:|
| Windows | **1.1 ms** (0.2 ms) | 12.9 ms, only 28 cases |
| Linux | 13.2 ms (7.6 ms) | 5.1 ms |

So Windows takes frames up to about 1 ms before the frame flip, presumably via its own hardware plane without compositing. KWin
schedules its compositing with at least 2 ms render time, safety margin and 1 ms reserve before the frame flip and, as measured,
needs the frame 7–13 ms earlier. In a window that is a KWin limit. Linux can only become faster than Windows through frame flips
without waiting in fullscreen (tearing) or through a different KWin setting.

## What changed

1. **Tip on the cursor plane** (`cursor_tip_linux.rs`). On every report, the raw path's input thread draws the last points of
   the stroke and the prediction into a dedicated cursor surface (256 × 256, hotspot in the center, shared memory, three
   buffers) and sends it to KWin immediately. The prediction targets the frame flip the cursor plane reaches
   (`cursor_photon_in_ms`), not the window's. While hovering, the pen pointer is there, and the UI then draws none of its own.
   After lift-off the stroke end stays for 60 ms until the window shows it.
   - Drawing is relative to the newest pen position. KWin puts the hotspot at the same position. The window position is not
     needed for this.
   - Only with the raw path (udev rule), opaque pens, scale 1, inside the canvas. Eraser, highlighter, ruler and text stay with
     the window.
   - Only the first pen tool gets the surface; further ones stay without a cursor. One surface for two tools would be a
     protocol error.
   - KWin reports via `wp_presentation` when the cursor images became visible (if it does this for cursors). The cursor plane's
     deadline follows from that, otherwise 2 ms is assumed. F12 shows "Spitze auf Cursor-Ebene, Stichtag …" (tip on cursor
     plane, deadline …). The recording writes `CC`/`CS`; `present_compare.py` evaluates them.
   - Cost in the input thread per report: median 0.24 ms, P99 0.45 ms (`cursor_tip_render_cost`). The UI thread is unchanged.
   - Switch off: `KRITZEL_CURSOR_TIP=0`.
2. **BGRA instead of RGBA on Linux** (`vendor/egui-wgpu`, `preferred_framebuffer_format`). The format Intel can flip without
   waiting.
3. **`KRITZEL_LINUX_TEARING=1`** sets `INTEL_DEBUG=noccs` for this process, i.e. frames without render compression. Together
   with BGRA and F11, KWin should output without waiting; F12 then shows "gemessen, direkt" (measured, direct). Not the
   default, because the effect on GPU load and image is unchecked. With the cursor tip, KWin turns tearing off again because
   another plane is active then. For a fullscreen attempt, set both variables: `KRITZEL_LINUX_TEARING=1 KRITZEL_CURSOR_TIP=0`.

## Expectation, not measured

On Linux the window frame must be ready a median 6.5–11.4 ms before the frame flip, the cursor plane about 1–2 ms according to
the older measurement. For the newest millimeters under the pen that is about 5–9 ms less on average, plus a shorter and thus
more accurate prediction. The rest of the stroke arrives one frame later through the window as before. Whether KWin really puts
the cursor surface on the hardware plane only shows in the recording.

## Check on the device

```bash
bash tools/ink/aufnahme_linux.sh cursor-spitze
```

1. F12: does it show "Spitze auf Cursor-Ebene" while writing? Without "(angenommen)" (assumed), KWin delivered the display
   times.
2. Does the stroke feel closer to the pen? Does the tip look clean, without double edges, jumping or leftovers after lift-off?
3. Then `python3 tools/ink/present_compare.py trainingsdaten/vergleich/linux/<name>.log` for the cursor plane's deadline.
4. On Windows, a new recording with `tools/ink/aufnahme_windows.ps1`; only then are both systems measured the same way.

Fullscreen without waiting for comparison:

```bash
KRITZEL_LINUX_TEARING=1 KRITZEL_CURSOR_TIP=0 bash tools/ink/aufnahme_linux.sh vollbild-tearing
```

### Re-measurement on Intel Iris Xe with Mesa 26.2.6

- `app_write_bench` with 8,120 recorded reports: writing p50 0.496 ms, lift-off p99 2.347 ms. In the older Linux device
  recording the UI per contact frame was at p50 0.12 ms, the present call at p50 0.034 ms. The call measures the work until
  hand-over and says nothing about the frame flip.
- Windowless on Intel/Vulkan: re-rendering the full frame p50 2.24 ms, rendering the changed area and copying the window
  0.42 ms. With one copy per 7.5 ms, the full buffer took p50 0.86 ms and p90 1.75 ms with normal Mesa settings, 1.16 ms and
  2.50 ms with `INTEL_DEBUG=noccs`. So treat `noccs` as a fullscreen experiment. A possible gain only appears with genuinely
  asynchronous output.
- KWin reports `wp_presentation` and `wp_tearing_control_manager_v1` on the device. In the two pen recordings so far from
  2026-11-12, all visible frames report VSync. `present_compare.py` now prints the share of frames reported without VSync and
  computes no deadline from the fixed VBlank cadence for those frames.
- Windowless replay with 9,364 raw points from `linux/20261112-130445` at 60 Hz. With a simulated deadline of 11.4 / 6.5 /
  1.1 ms the median lead is 26.6 / 21.8 / 16.6 ms. An app stage 1 ms faster with the deadline unchanged at 6.5 ms gives
  20.9 ms. The calculation compares the influence of the stages. It measures neither asynchronous output nor the actual
  Windows latency.
- For a portable window path, a small asynchronous Wayland subsurface (`wl_subsurface.set_desync`) for the last stroke points
  is an option. It would be anchored relative to the canvas and could be updated without a new main frame. Touch-down,
  lift-off, scrolling and zoom need a coordinated hand-over to the main frame so that neither a double tip nor a gap appears.
  The compositor may still sample the subsurface at the existing deadline. A prototype would therefore have to be checked with
  real presentation feedback against the existing full frame, and under Mutter (GNOME).
- KWin 6.8.2 already merges pending DRM commits for the same hardware plane. For a KWin patch one would first need to measure
  when the new Wayland buffer is selected and when its GPU fence actually signals. Only that separates early selection during
  compositing from waiting on a buffer that is not yet ready.

## Normal window mode for comparison

The Windows recording was made in a normal window. For acceptance on Linux, also use a normal window, at as similar a window
size and screen position as possible. The Linux attempt with `noccs` reported 4,547 visible frames, all synchronized, 4,527 of
them without a copy. The recording contains no timestamp for the window mode change and therefore does not serve as a pure
window baseline.

The Linux experiment `KRITZEL_INK_REPLAY=1` now uses the existing UI frame as its base when available. For UI frames with
active replay this removes an extra full-window copy, and for a base frame without additional stroke points also the empty GPU
submission. The present thread can output a frame on the next pen report without a new UI pass. Every output still needs a
copy into the next surface buffer. Compare Linux with replay off/on, each without `noccs` and without the cursor experiment.
Check frame times, age of the pen points, lift-off and dropouts. Windowless GPU tests can check image equality; Windows level
requires measuring at the panel.

The two window recordings (see [vergleich/README.md](../../trainingsdaten/vergleich/README.md)) give for replay on/off an
estimated point age at the frame flip of 16.40/17.76 ms median and 21.82/23.80 ms at p90. The method matches `PT` to the
immediately following `PC` and takes its frame flip as reported by Wayland. It measures the point age at the frame flip
without scanout and is limited to frames that can be matched. According to the tester, both runs still felt much slower than
Windows. Replay remains an experiment.

The windowless Intel test compared the frame after lift-off with the unmodified UI frame. `app_write_bench` with the same
recording then gave p50 0.207 ms while writing and p99 1.051 ms on lift-off. The UI benchmark does not measure a replay gain
at the panel. The Intel benchmark ran in the background while the comparison window was being closed and may therefore have
raised the GPU reading. After the benchmarks, neither a Kritzel client nor its test process was active.

### Repeatable window test and fast mode

`KRITZEL_FAST_WINDOW=1` enables the independent present thread for pens with the raw path and asks Wayland via
`wp_alpha_modifier_v1` for 99.9985 % opacity for the window. KWin 6.8.2 does not use a hardware plane for surfaces with their
own opacity. This makes only Kritzel output through the faster compositing path. The protocol is only used if the compositor
offers it. This is an optional start mode for normal windows. The predictor, data formats and system settings are not changed.

```bash
cargo build --release -p kritzel-desktop --features ink-lab
python3 tools/ink/window_lab.py trainingsdaten/vergleich/linux/20261112-220339-fenster-standard.log \
  standard fast standard fast --seconds 20
```

The lab replays HID reports at their original rate through the editor. Each pen point (`LI`) and the frame with its newest
confirmed position (`LP`) get an ID. The frame is linked to the frame flip reported by the compositor (`PS`). This measures
the point age at the frame flip and touch-down. Sampling and output are modeled or measured respectively; the light output of
the display line in question remains open. A modeled deadline of 1.6 ms is used to test the headroom with identical frame
flips. It is not a new Windows measurement.

| Run in a normal window | Point age p50 / p90 | Touch-down p50 / p90 | Visible pen frames |
|---|---:|---:|---:|
| Standard 1 | 18.15 / 24.32 ms | 23.27 / 32.91 ms | 1,035 |
| Fast mode 1 | 14.10 / 20.82 ms | 20.13 / 24.43 ms | 1,034 |
| Standard 2 | 18.39 / 25.21 ms | 23.56 / 31.12 ms | 1,039 |
| Fast mode 2 | 15.99 / 23.53 ms | 24.09 / 31.70 ms | 1,031 |

A small dot on a separate SHM subsurface reached 12.09 / 17.07 ms in this excerpt. That measures the subsurface alone. A
linear DMA-BUF for the same surface gave 14.73 / 20.67 ms and was also composited in this attempt. A swapchain with only one
image slowed acquire at p95 to over 8 ms and delivered about a third fewer pen frames. Delaying the collection of pen points
until just before the estimated deadline was inconsistent across repetitions.

## Open

The local KWin build and its source tree are in the checkout under `target/kwin-lab/`. The patches are under
`docs/stift-latenz/`. `bash tools/ink/start_kwin_lab.sh` starts a nested KWin with a normal Kritzel window and stores the
notebook and measurement data under `target/kwin-lab/session.*`. The host compositor remains responsible for the physical frame
flip. The DRM patch needs its own session with direct display output for its acceptance test.

In the device test of the fast mode on 2026-11-13, the KWin deadline estimated from 25 close pairs was 7.06 ms before the frame
flip. In 357 of 634 visible frames, a newer present call had already been logged between 2 and 16.67 ms before the same frame
flip. That shows headroom at the acceptance cut-off, but not whether the newer GPU buffer was ready at that point.

The [KWin experimental patch](kwin-6.8.2-render-reserve.patch) against 6.8.2 keeps the reaction to slow frames and only
shortens the recovery afterwards. Without `KWIN_LAB_VARIANCE_DECAY_MS`, the existing time constant of 6 s stays active. The
patch was built in a separate copy. A test on the virtual screen can compare the scheduler effect, while the real DRM path of
the internal display has to be checked separately.

The second [experimental patch](kwin-6.8.2-late-frame.patch) uses `KWIN_LAB_LATE_RECOVERY=1` to try to rescue the imminent
frame flip when the queue is empty, if the typical render time still fits. `KWIN_LAB_DRM_RETRY=1` gives a DRM buffer that is not
yet readable a limited second attempt. Both options are off by default. Combined with 350 ms reserve decay, the virtual run was
at p50 11.52 ms versus 13.60 ms in the standard run. The pure reserve patch was at 11.29 ms. An additional gain is therefore not
shown in the virtual run. This backend mode cannot execute the DRM experiment.

- Device test of everything above.
- The tip for the compositor path without the raw path (the sampling time is not missing there, but the positions come from the
  compositor).
- If the cursor plane works out: also use it while hovering and for further tools. If not: check `KWIN_USE_OVERLAYS=0` and
  `KWIN_DRM_DISABLE_TRIPLE_BUFFERING=1` as a system setting.
