# Prediction and pen path on 2026-11-07

Task: faster tip, less overshoot, no flicker, horizon based on perception instead of fixed, on Windows and Linux. In addition,
the second pen button could not be learned.

No window control and no window capture. This state is compiled and tested without a window.
**Acceptance on the device is pending.** On Linux it was only compiled, not started.

## Second pass on the same day

It was rightly objected that the first pass had traded lag for overshoot. The goal now: reduce all three, test more context and
search the rest of the pen path for bugs. The values below apply to the new state.

### What more context brought

Each feature group was tested on a recording the model did not know (15-minute recording, error in mm):

| Features in the network | 10 ms | 20 ms | 40 ms |
|---|---:|---:|---:|
| Previous features plus hovering | 0.210 | 0.529 | 1.500 |
| All new ones (coarse history, pressure history, stroke statistics, previous strokes) | 0.248 | 0.608 | 1.642 |
| Without previous strokes | 0.221 | 0.545 | 1.480 |
| Only speed and curvature on several time scales added | **0.205** | **0.514** | **1.483** |

More context does not make the trajectory better by itself. Distance, rhythm and transition to the previous strokes even make
it worse, probably because the network overfits on them with this amount of data. They hardly help the error estimate either
(correlation 0.742 → 0.757). Therefore shipped: the hover movement, speed and curvature on several time scales, stroke length,
duration, straightness, pressure, coarse movement type and the key values of the last strokes.
With considerably more recordings a new attempt is worthwhile. The test procedure for it is in `tools/ink/crossval.py`.

The **hover movement** is new and helps where nothing worked before: the first 60 ms of a stroke previously got no prediction
at all (lead 0 to 1 ms), now 21 ms. Lag P95 in this phase 11.1 → 9.1 mm, without more overshoot.

### What really improves things

- **No smoothing penalty in training any more.** It cost accuracy: error at 20 ms 0.503 → 0.457 mm.
- **Four averaged networks instead of one.** Their random errors cancel out. Error at 20 ms 0.457 → 0.415 mm, at 10 ms
  0.178 → 0.155 mm, and the output jitter drops again. Cost about 20 µs per report. How far the networks disagree also feeds
  into the error estimate.
- **Adaptive instead of fixed shortening.** Previously the whole output was trained asymmetrically and thus always too short.
  Now the tip only subtracts the spread the model expects. The worst fifth of cases has about five times as much error as the
  next: that is where shortening happens; in the other 80 % the full length remains. The fixed range rule is gone.
- **Two-part tip.** Opaque up to the cautious trajectory, then faint (down to 20 %) up to the likely position of the pen.
  If the prediction is right, the tip reaches under the pen. If it is off, this is barely noticeable at this opacity.
  Can only be checked visually on the device. `KRITZEL_TAIL_GHOST=0` switches the faint part off.

### Bugs in the pen path

- **Windows woke the UI on every report despite the raw path.** The WM_POINTER handler called it itself, and winit additionally
  created an event with its own UI pass for every movement. The throttling to 80 frames/s therefore had no effect, and every UI
  pass occupies the frame the present thread needs. In the raw path, movements during contact no longer go to winit. Hovering
  is limited to about 120 frames/s.
- **Lost wake-up signals.** The present thread was woken with `try_lock`. If the lock was held, the report was lost and the tip
  stood still for one report.
- **The target time followed the mean instead of the frame phase.** With a fixed mean, the target time wanders depending on
  where the report falls within the frame. Now the exact next frame flip from the DXGI statistics applies. On the test bench
  with frames produced on every report: flicker 7.26 → 6.48 mm, lag P95 7.65 → 7.26 mm.
- **Scanout.** The top of the panel lights up almost a whole frame earlier than the bottom. The digitizer's y axis is fixed to
  the panel, so every tip knows its line and its exact light time.
- **Model scale and session clock.** The raw path started strokes without a time. To the prediction, every pause looked like
  no pause.

### Fullscreen as the biggest lever

**F11 now toggles fullscreen.** There the flip model can bypass the compositor: the frame flips immediately instead of waiting
for compositing in the next frame. F12 shows "gemessen, direkt" (measured, direct), and the prediction then computes with the
travel of the scanout beam instead of a frame flip. This could save about one frame. To be checked on the device whether Windows
really shows the window directly.

### Linux

Superseded by the [Linux pen path](LINUX_PATH_2026-11-07.md).

- A readable WCOM4A00 hidraw node is now also used for drawing, without an environment variable and without forced fullscreen.
  In a window it still only counts the buttons. In fullscreen (F11) it draws **as soon as the raw points have been confirmed
  against the Wayland position while hovering**. If the mapping does not match, e.g. with a rotated screen, the compositor path
  stays.
- Wayland hover points feed the prediction. The cadence filter and fixed target time also apply there.
- On Linux everything is compiled but not started. The latency remains assumed.

### Results on unseen recordings

Two runs, each with one recording outside the training. Assumed 26 ms to light. Values in mm.
"Early" is today's first pass. Its model knew both recordings, so it is shown too favorably.

| 15-minute recording | State 2026-11-06 | Early | New |
|---|---:|---:|---:|
| Lag median | 0.28 | 0.69 | **0.59** |
| Lag P95 | 7.96 | 8.31 | **6.65** |
| Overshoot P95 | 2.38 | 0.07 | **0.18** |
| Overshoot P99 | 7.94 | 1.36 | **1.91** |
| Flicker P95 | 14.13 | 7.04 | **6.59** |
| Lateral error P95 | 2.34 | 1.21 | **1.28** |

| Ten-minute recording r2 | State 2026-11-06 | Early | New |
|---|---:|---:|---:|
| Lag median | 0.85 | 1.00 | **0.81** |
| Lag P95 | 5.61 | 6.72 | **4.31** |
| Overshoot P95 | 3.10 | 0.07 | **0.15** |
| Overshoot P99 | 7.09 | 0.72 | **1.10** |
| Flicker P95 | 8.96 | 4.83 | **4.52** |
| Lateral error P95 | 2.16 | 1.11 | **1.16** |

The median lag on the 15-minute recording is higher than on 2026-11-06. The old model bought it with many times the overshoot.
Without lower latency there is a limit here: at 26 ms the movement is only predictable to a limited extent.

**With 12 ms to light**, i.e. Delegated Ink or a direct frame flip: lag median 0.37 mm, overshoot P95 about 0.01 mm, flicker
4.27 mm. That is why F11 and `KRITZEL_INK_TRAIL=1` are the most important next device tests.

## Findings from the first pass

**1. Flicker came mainly from the timestamps.** The digitizer samples exactly every 7.5 ms. But the reports arrive on a 5 ms
grid: 5, 10, 15 ms, sometimes two almost simultaneously. The predictor took these intervals as real time and read speed changes
from them that did not exist. With arrival times as the clock, flicker rose threefold. This affects every path without hardware
time, e.g. evdev. The new cadence filter pulls the intervals to the learned sampling period and still detects real gaps.

**2. The tip had no fixed target time.** Every frame computed the same horizon from the last point, no matter how old it was. At
200 mm/s, a 10 ms age difference already gives a 2 mm jump. Now every frame aims at its own light time: lead = age of the point +
time until light output.

**3. In the raw path the tip blinked.** The present thread drew no prediction for new raw points. One frame contained the tip,
the next did not. The most recent device trace shows this in about 10 % of the input frames. Now the input thread computes the
trajectory, and every frame draws real points and tip together.

**4. The range rule itself created jitter.** It pulled the horizon back immediately on every small change of direction and then
let it grow slowly again. That gives a sawtooth curve; the length of the tip twitches.

**5. The width did not match.** The tip had the full pen width, the stroke the pressure-dependent one. With little pressure the
width jumped at the tip. The light 50 % opacity also pulsed as soon as real ink followed.

**6. The second button reports differently than assumed.** In 182,000 recorded reports, the expected bit `0x10` never occurs.
The button appears as a tool change: the pen briefly leaves proximity (`0x20 → 0x00`) and comes back as an eraser (`0x28`, in
contact `0x24`, each without the tip bit). The code ignored this as the end of the eraser. The raw path therefore did not even
recognize contacts with the button held as contacts.

**7. The biggest lever is the pipeline, not the model.** A considerably larger network brought no gain on unseen data. But the
error grows strongly with the horizon: about 0.5 mm at 20 ms, 1.5 mm at 40 ms. Every millisecond saved in the pipeline helps
more than any further model.

## What Windows and OneNote do

OneNote's internal pipeline is not public. Only the framework is documented:

- [DirectInk uses a high-priority background thread and input prediction](https://learn.microsoft.com/en-us/archive/msdn-magazine/2015/windows-10-special-issue/digital-ink-ink-interaction-in-windows-10).
- [`PredictionTime`](https://learn.microsoft.com/en-us/uwp/api/windows.ui.input.inking.inkmodelerattributes.predictiontime?view=winrt-26100) is 15 ms by default, at most 20 ms, and drops at high acceleration.
- [Delegated Ink](https://learn.microsoft.com/en-us/windows/win32/api/dcomp/nn-dcomp-idcompositiondelegatedinktrail): the system draws the trail while compositing the frame; the app only supplies points.

This gives a plausible explanation, not proof: drawing in the compositor saves up to one frame of waiting at 60 Hz and gets by
with 15 ms of prediction. Delivering the frame yourself means bridging 30 to 40 ms, i.e. where the error is three to four times as
large. That fits the observation that OneNote hardly overshoots.

[Chromium's implementation](https://chromium.googlesource.com/chromium/src/+/refs/tags/142.0.7444.60/ui/gl/delegated_ink_point_renderer_gpu.cc)
binds the trail to the swapchain, requires Windows 11 24H2 because of earlier flicker bugs and explicitly reports an improvement
without prediction. [Ng et al. (CHI 2014)](https://webdocs.cs.ualberta.ca/~wfb/publications/C-2014-SIGCHI-Latency.pdf)
give a perception threshold around 50 ms for writing, depending on the visible reference such as hand or pen.
For the assumption that the eye cannot follow very fast zigzag there is no primary source; it is a working assumption from
testing.

## What changed

### Prediction in the shared core

- **Cadence filter** in `PenPredictor`: intervals pulled to the learned period, threshold from the measured spread.
- **Fixed target time**: `Trajectory::lead_ms(age, latency)`. `Trajectory` is a Copy snapshot every thread can query.
- **Perception profile** in `ink_horizon.rs`:
  - Slow: the real pen tip covers about 0.35 mm. This remainder is not predicted.
  - Medium: full compensation, as far as the model is confident.
  - Very fast: from 600 mm/s the tip may increasingly lag, from 1200 mm/s by up to 45 ms.
  - The speed holds its peak (280 ms) so that zigzag does not switch at every turning point.
- **Own error estimate**: the model predicts its expected error per horizon. In the worst fifth, the actual error is about ten
  times as large as in the best.
- **Causal continued learning removed**: it brought no gain on unseen data.
- Model: `ink_model.bin` in format INK3, trained on all twelve recordings (the training manifest is kept locally, not
  published).

### Desktop, Windows and Linux

- The input thread computes the prediction. Every reading carries its `Trajectory`.
- The present thread draws real points and tip into the same frame, for its own light time.
- As long as it can do that, the UI runs at about 80 frames/s during contact instead of on every report. Lift-off wakes it
  immediately. This saves CPU and removes its competition for the frame.
- Sampling time instead of arrival time: `ClockSync` maps the device time onto the host clock via the shortest transport path.
- Tip: width of the last real point, grows minimally (0.3 px or 16 %), opacity 100 → 72 %.
  The thicker tip goes back to an observation of OneNote and is meant to absorb small lateral corrections.

### Windows only

- **Raw path on by default.** Previously `KRITZEL_RAW_PEN=1` had to be set. It stays safeguarded: raw points only count once
  they have been confirmed against WM_POINTER while hovering. `KRITZEL_RAW_PEN=0` switches it off.
- **DX12 on the GPU attached to the panel.** Under `LowPower`, Vulkan on the Iris Xe was probably chosen. The flip model can
  manage without a compositor copy and delivers display times. `WGPU_BACKEND` still chooses freely.
- **Measured latency.** `GetFrameStatistics` tells when a frame really became visible. The lead adapts, e.g. in fullscreen. F12
  shows the value and whether it is measured or assumed. `KRITZEL_INK_LATENCY_MS` fixes it.
- **Priorities.** The i7-1355U has 2 P-cores and 8 E-cores. Input, present and UI opt out of power saving. Input and present
  additionally run under MMCSS, the input at `TIME_CRITICAL`, the process at `ABOVE_NORMAL`.
- **Delegated Ink, optional:** `KRITZEL_INK_TRAIL=1`. The windowless test confirms that this system offers the interface and
  accepts the calls. **It has not been checked visually**, so it stays switched off for now.

### Linux only

- Input thread with `SCHED_FIFO` if `RLIMIT_RTPRIO` allows it, otherwise nice −15. Present nice −10, UI nice −4.
- `KRITZEL_HIDRAW_PEN` no longer needs `KRITZEL_HID_AXES` for WCOM4A00.
- Cadence filter and fixed target time also apply on the Wayland path. The cadence error was expected to be strongest there.
- The latency remains assumed (26 ms). `KRITZEL_INK_LATENCY_MS` overrides it.

### Second pen button

Bit 2, bit 3 and bit 4 now report `BTN:SECONDARY`, in the raw path, under WM_POINTER and on the Wayland path.
The eraser bit also counts as contact. Without an assignment the button remains the eraser as before. With an assignment the
action takes precedence. A real eraser end on the pen triggers the same signal.

## Measurement

New test bench [`examples/ink_frames.rs`](../../kritzel-core/examples/ink_frames.rs): replays the recordings with their real
arrival times, simulates a 60 Hz panel and evaluates the visible tip **per frame** against the true pen position at light time.
The previous replays evaluated per sample and could not see items 1 to 3.

Flicker here is the second difference of the error from frame to frame. Even without prediction it is 3.9 mm, because
acceleration and the arrival grid themselves create jumps. So the target is this floor, not zero.

The following values come from the first pass and are outdated. They show what the cadence filter and target time alone bring.

**Unseen data:** model and error head trained only on the nine older recordings, measured on the two ten-minute OneNote
recordings, 25,925 frames. Assumed 26 ms to light. Values in mm.

| Metric | Without prediction | State 2026-11-06 | New |
|---|---:|---:|---:|
| Overshoot P95 | 0.00 | 2.60 | **0.19** |
| Overshoot P99 | 1.10 | 5.59 | **1.16** |
| Flicker P95 | 3.89 | 8.16 | **4.85** |
| Lateral flicker P95 | 1.76 | 3.06 | **2.13** |
| Lateral error P95 | 2.40 | 1.98 | **1.23** |
| Lag median | 2.01 | 0.60 | 0.87 |
| Lag P95 | 12.15 | 4.81 | 5.57 |

The price is somewhat more lag: 0.27 mm in the median, intended mainly at high speed. The middle ranges:

| Speed | Lead | Lag median | Overshoot P95 | Previous overshoot P95 |
|---|---:|---:|---:|---:|
| 25–80 mm/s | 18.8 ms | 0.68 | 0.10 | 0.81 |
| 80–200 mm/s | 23.1 ms | 1.39 | 0.39 | 2.73 |
| 200–450 mm/s | 26.3 ms | 2.48 | 0.00 | 4.38 |
| above 800 mm/s | 9.7 ms | 20.11 | 0.00 | 17.98 |

**Jittery timestamps** (same data, arrival instead of hardware time): flicker 17.65 → 4.86 mm, overshoot 2.78 → 0.10 mm.

**If the pipeline gets down to 12 ms** (e.g. with Delegated Ink or a direct frame flip): overshoot P95 0.04 mm, lag median
0.51 mm, flicker 2.62 mm. That is the margin that can be gained through latency.

**New 15-minute recording** of 2026-11-07, before training it in, against the same partial model: overshoot 2.38 → 0.28 mm,
flicker 14.13 → 7.45 mm, lag P95 7.96 → 9.29 mm.

The shipped model knows all of this data. The full corpus is therefore only a retest, not a holdout: overshoot
3.40 → 0.08 mm, flicker 13.31 → 7.35 mm. The raw values are kept locally, not published.

### Limits

- The 26 ms are an assumption for the comparison. On the device, F12 shows the measured value.
- The panel is simulated. The measurement says nothing about visible pixels, only about the computed tip.
- All recordings come from the same person with the same pen.
- Very fast movement is rare in the corpus. The numbers above 800 mm/s rest on few frames.
- No statement about whether this state reaches OneNote. Only the device comparison decides that.

## Check on the device

```powershell
.\target\ink-release\release\kritzel-desktop.exe
```

1. Turn on F12: does it show "Licht in … ms (gemessen, Compositor)" (light in … ms, measured, compositor)? Then F11: does it
   switch to "gemessen, direkt" (measured, direct)? Does writing feel faster in fullscreen?
2. Writing: does the tip still flicker? Is it too thick or too short?
3. Pen button: Settings → Stift und Tasten (pen and buttons) → "Taste / Geste anlernen" (learn button / gesture), press the
   upper button.
4. Delegated Ink for comparison. It has not been checked visually yet; watch for double tips and leftovers:

```powershell
$env:KRITZEL_INK_TRAIL = '1'; .\target\ink-release\release\kritzel-desktop.exe
```

If there are problems: `KRITZEL_RAW_PEN=0` (back to WM_POINTER), `WGPU_BACKEND=vulkan` (back to Vulkan),
`KRITZEL_TAIL_GHOST=0` (without the faint lead).

For a detailed evaluation, make a recording and then run `py -3.12 tools/ink/trace_stats.py target/stift-traces/x.csv`:

```powershell
$env:KRITZEL_TRACE = "$PWD/target/stift-traces/x.csv"; .\target\ink-release\release\kritzel-desktop.exe
```

## Performance: idle while the pen is near

On the device, the UI ran about 5000 times per second while the pen was near, with 200–280 presents/s on a 60 Hz panel and
80–85 % GPU. Cause: `tablet_widgets` sent egui a `PointerMoved` in every pass, and egui immediately requests the next pass on
every event. The test `resting_pen_lets_egui_go_idle` pins this down.

- `PointerMoved` while hovering only on real movement (from 0.2 points).
- `PenInput::quiet_pass`: passes without an event draw no frame while the pen is near. In contact a frame is still produced after
  one frame interval minus 4 ms (about 12.7 ms at 60 Hz), while hovering after 33 ms. This keeps the tip current when there are
  gaps in the reports, and a skipped frame never sticks. If a pass got no frame, the next one draws in any case (`unshown` in the
  painter).
- The present thread's own frames only with `KRITZEL_INK_REPLAY=1`. They almost never ran on the device (3 of 64,067 frames),
  but would have kicked in without the loop, and they cost one full-frame copy per UI frame.
- Tooltips wait with a timer instead of in a loop.
- Crash on closing (`SurfaceId` not present): the worker now releases its pending image before the surface.

Feedback on the device: GPU drops from over 80 % to about 50 %, with the same feel. A recording is still missing.

### Drawing only what changed

A frame layers about four window-sized areas: background, page, page layer, stroke layer. Measured with
`render/frame_cost.rs` on Iris Xe, DX12, 1920 x 1200, on the test notebook:

| What | GPU per frame |
|---|---|
| Full frame | 2.69 ms |
| Without the large areas | 0.31 ms |
| Full-frame copy | 0.46 ms |
| Only changed parts plus copy | 0.70 ms |

At 133 frames/s that is, by calculation, 36 % versus 9 %, without the compositor and without changing the timing.

Feedback on the device: about 25 % GPU instead of about 50 % before, quieter, response still good. No recording; not run on
Linux.

Remaining lever: 133 frames/s on a 60 Hz panel. One frame per frame flip would roughly halve the own drawing, but interferes with
the timing: a missed frame flip would be visible, and the lead estimate from `PresentTracker::shortest_ms` would shift itself in
the process. Also open is the compositor's work, which recomposites the whole window without dirty rects.

`egui_wgpu::retained` keeps the finished window as its own texture, compares the primitives with the last frame and only redraws
the region where they differ. Identical triangles at the start and end of a mesh do not count, even if an insertion shifted their
indices. The result is then copied into the surface image, and the late drawing runs on top of it as before. While writing, the
changed share is a median of under 0.1 % of the window.

- `frame_cost_on_the_gpu` continuously compares both paths pixel by pixel, without a window:
  `cargo test -p kritzel-desktop --lib frame_cost -- --ignored --nocapture`.
- Pixels that change without new primitives are reported with `retained::invalidate`: redrawn layers in `render.rs`, new
  textures and reconfiguration trigger it.
- If nothing changed, the present is skipped, because the compositor keeps the last frame. Outside Windows exactly one follows
  after a 250 ms pause, because an exposed window without a compositor can depend on it.
- Linux uses the same path. The GPU comparison also runs on Vulkan (`KRITZEL_COST_VULKAN=1`), though under Windows. Hovering via
  the compositor wakes the UI once per panel frame; touch-down, lift-off and points in contact immediately. One frame per panel
  frame while writing exists on no system; on Linux the measured frame phase is also missing for that.
- Fallback to the full frame: capture, MSAA, depth buffer, surface without copy permission, deviating surface image.
  `KRITZEL_FULL_FRAMES=1` switches the path off entirely.
- The present thread's own frames require both copy directions (`retained::replay_possible`). The fact that the finished frame
  sets `COPY_DST` initially enabled them wrongly and caused a crash while writing. The test
  `late_ink_never_reads_from_a_surface_image_without_copy_source` pins this down.

## Reproducing

With your own local corpus (see [trainingsdaten/README.md](../../trainingsdaten/README.md)):

```powershell
$logs = @((Get-Content trainingsdaten/corpus.json -Raw | ConvertFrom-Json).recordings |
  Where-Object status -eq included | ForEach-Object file)
cargo run --release -p kritzel-core --example ink_frames -- --latency 26 --json ergebnis.json @logs
```

Training: see [trainingsdaten/README.md](../../trainingsdaten/README.md). Sensible next steps are in
[NEXT_STEPS.md](NEXT_STEPS.md).
