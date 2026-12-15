# Next steps for pen latency

## Current state (2026-11-05; takes precedence over older sections)

[Context prediction](ADAPTIVE_PREDICTION.md) replaces the earlier two-candidate wrapper, which was rejected because of lag.
One production path in Rust, pressure and 24-point context, contact sequences, geometric writing/line/wave/drawing weights,
causal learning. No temporal EMA live. Speed profile about 40/70/40 ms, upper limit 80 ms.
[All training data](../../trainingsdaten/README.md) now forms one shared corpus (local-only, not published):
ten recordings, including those of the previous day and the complete ten-minute OneNote recording. As explicitly requested,
all usable data goes into the shipped model; do not present tests afterwards as independent holdouts.
Old methods now exist only under [legacy/](legacy/README.md) for research replays. The historical paths/trainers below are
outdated and must not accidentally produce production weights again.

Full replay: lower position error, overshoot and mean lag; the twitch indicator is still worse.
Windows release rebuilt; next, open features. Linux device acceptance,
Windows device time and an independent incremental GPU path remain open. Do not claim perfection.

## Current state (2026-11-04, late; takes precedence over everything further down)

**Main finding:** the frame cost grew with the notebook. The page sidebar rebuilt all strokes of all pages in every frame, and
all strokes went through the GPU in every frame. That is why the lag got bigger with every test and was only small on almost
empty test notebooks. Finished strokes and thumbnails now live in textures (`render::ShapeLayer`).

| Real notebook (5 pages, 438 strokes), with pen | before (`trace-app-8.csv`) | now (`trace-app-9-textur.csv`) |
|---|---|---|
| Frame interval while drawing, median | 13.3 ms | 3.8 ms |
| Editor time per frame, median | 6.9 ms | 0.4 ms |
| Pen points per frame | 1.9 | 1.1 |

(The trace files are local-only, not published.) The earlier statement "the frame rate is no longer the bottleneck" in the
addendum further down was wrong.

**New prediction** (`kritzel-core/src/predict.rs`, training `vorhersage_training.py`): four speed ranges, 24 points of history,
learns while drawing, no temporal smoothing and no damping any more. The smoothing and the assumption of pixel-rasterized
positions had roughly doubled the error; winit delivers himetric, i.e. more precise than a pixel. The "prediction model" table
further down is outdated.

Test recordings 100d and 100e, not in training, without online learning. Error / overshoot / jerk in mm per speed range:

| Horizon | slow (< 60 mm/s) | medium (60–250) | fast (> 250) |
|---|---|---|---|
| 40 ms | 1.17 / 0.23 / 0.41 | 1.57 / 0.42 / 0.73 | 4.22 / 0.60 / 1.34 |
| 60 ms | 2.43 / 0.43 / 0.72 | 3.36 / 0.66 / 1.26 | not recorded |

**Tester's assessment on the device:** better than before. For the stroke to sit under the pen, at least 60 ms are needed,
ideally 70 ms (set with F8). The tip still jerks and flickers a lot and is clearly worse than in OneNote. Why 60–70 ms are
needed has not been measured.

### Next

1. **Set the default to 70 ms.** The code still says 40 ms (`PREDICT_MS` in `editor.rs`), because nothing was to be built after
   the last test.
2. **Reduce flicker at 60–80 ms; this is now the main task.** So far the jerk penalty is the same for all horizons and tuned to
   40 ms. Ideas, all unchecked: a separate penalty per horizon, target 70 ms in `vorhersage_training.py` and on the test bench,
   additional features (pressure, curvature), drawing the near piece strongly and the far piece faintly. Benchmark: according
   to the tester, the tip in OneNote only twitches about 0.5 mm.
   **Idea from the tester: much more context as features.** Recognize what is happening right now: is the user writing or
   drawing a line? When writing, predict less far and less aggressively; when drawing a line, depending on speed. Possible
   features: how long the pen has been drawing without interruption, length and speed of the stroke, time since the last
   stroke, length and speed of the last strokes. Adapt prediction time and model to these, not just to speed.
   **Online learning stays and should become stronger.** `predict.rs` already learns while drawing (memory about 5 s); the table
   above only measures the state without this learning. Observation in OneNote: with many small, fast strokes, the first stroke
   overshoots, the second one no longer does. Kritzel should be able to do exactly that too, i.e. learn from the last strokes
   which kind of stroke is likely to come next. Principle: collect as much data and as many features as possible.
3. **Retrain.** `stift-aufnahme100f` (a lot of medium speed) is not yet in `predict_prior.bin`. With
   `vorhersage_training.py --pruefen --schreiben`; hold back one recording as a test set.
4. **Measure the remaining lag.** `windows_stift_vergleich.py` compares the raw pen report and `WM_POINTER` and draws both via
   GDI. It has **never run yet**. If the raw report is ahead, it belongs directly in Kritzel.
5. **Delegated Ink**, see below: would be the real path to less prediction.

## Earlier state

## What was established

- **The frame rate was the main fault.** While drawing on Windows, a frame only came every 33–43 ms (`trace-app-1..3.csv`).
  With `WGPU_POWER_PREF=low` (Intel Iris Xe, the GPU the display is attached to) the frame interval while drawing was a median
  10 ms (`trace-app-4-intel.csv`). LowPower is now the default; `WGPU_POWER_PREF=high` switches back.
  Hypothesis, not proven: with the NVIDIA GPU as default, every frame has to be copied to the display via the Intel GPU.
- The app's pen point and egui's hover point are identical in every frame (distance 0). The pointer that "runs away" from the
  stroke is the Windows system pointer, which is drawn outside the app.
- Earlier entries on the "frame rate" in `WINDOWS_FINDINGS.md` should be reread in the light of this finding.
- The learning predictor (`kritzel-core/src/predict.rs`) is clearly better than the physics variant on the test set of the test
  bench (`examples/predict_lab.rs`). In the app it has not yet been confirmed on the pen.

## Open, by priority

1. **Measure again with the Intel GPU.** Stroke vs. system pointer, frame interval, flicker. Only then adjust the prediction
   parameters (the prediction horizon must match the actual frame interval plus display).
2. **Draw the tip late (Windows: Delegated Ink).** `IDCompositionInkTrailDevice` / `CreateDelegatedInkTrailForSwapChain`
   (dcomp.h). Windows draws the wet tip itself, shortly before display, from points the app supplies.
   Probably this is how OneNote makes the difference. Open: whether the swapchain object can be reached for this with
   eframe/wgpu (DX12). There is nothing equivalent on Linux (KWin).
3. **Prediction on the GPU?** The calculation itself (16×8 multiplications per point) costs microseconds and gains nothing on
   the GPU. What does help on the GPU is *late latching*: drawing the tip at the last moment before output with the newest pen
   position (a shader/callback fetches the position itself). That is the same goal as item 2 and only possible across platforms
   with an own drawing path.
4. **Input at full resolution instead of the pixel grid.** The recording path (raw input/HID, report 20) delivers positions with
   about 0.01 mm and exact scan time (7.5 ms). The app gets pixel positions and irregular arrival times (clustering at
   5/10/15 ms). On the test bench, flicker drops clearly without rasterization (`LAB_NOQUANT=1`).
5. **More training data and a separate test set.** Recordings with `windows_stift_mitschnitt.py --dauer 100 --label ...`, with
   as many different hands, speeds and handwriting as possible. Regenerate the shipped weights (`predict_prior.rs`) with every
   new recording using `predict_lab -- ... --export kritzel-core/src/predict_prior.rs` and note the test numbers from the
   separate run.
6. **Cost per stroke.** Frame time grows with the number of strokes (100 strokes 3.8 ms, 400 strokes 17 ms, before point
   reduction; afterwards 1.6 and 6.1 ms). Further steps: draw only visible strokes, put the static page into a texture.
7. **Storage format.** `.kritzel` is a ZIP with JSON per page. A compact binary format for stroke points is not implemented.

## Measurement tools

- `KRITZEL_TRACE=file.csv`: one line per frame (time, frame time, points, pen/hover position, editor time, frame interval,
  and the scroll state: view offset, notebook position `doc_y`, wheel events, touchpad/notch movement, `motion`, momentum
  speed, time step). On Windows also `file.wheel.csv`: one line per `WM_MOUSEWHEEL` message on the same clock (arrival,
  time in the queue, raw delta), to tell uneven input, slow frames and momentum tuning apart when scrolling hitches.
- `KRITZEL_PREDICT_MS=0`: prediction off. `KRITZEL_BUSY=1`: redraw continuously (only useful with a visible window).
- `WGPU_POWER_PREF=low|high`, `--vsync` / `--mailbox` / `--no-vsync`, `KRITZEL_PRESENT`. The default everywhere is without frame
  synchronization; the Windows default "Vsync" of 2026-11-09 was reverted on 2026-11-10 (the stroke lagged), see
  [performance rules](PERFORMANCE_RULES.md). Against black frames in fullscreen: setting "Bildwechsel" (frame flip) →
  "Ohne Reissen" (without tearing).

## Addendum (2026-11-04, 20:45)

- `trace-app-5.csv` (current state, Intel GPU): while drawing, frame interval median 12 ms (p95 18 ms), on average 1.8 pen points
  per frame (previously 33–43 ms and 4.9 points). So the frame rate is no longer the bottleneck. The tester still perceives
  about 3 cm distance to the pen; this is **not measured**. According to the app data, the rest lies outside the app frame
  (Windows input path, display).
- Fresh test set (`stift-aufnahme100c`, `stift-aufnahme100d`, neither in the training of the shipped weights), horizon 40 ms: no
  prediction 14.5 mm mean error, straight extension 7.5 mm, learning model 4.4 mm (overshoot p95 1.8 mm, flicker 1.06 mm).
  The recordings are faster and wilder than the earlier ones (14.5 instead of 10 mm without prediction).
- `stift-aufnahme100d` has only 2 `CUR` lines: while drawing, the pen does not move the Windows mouse pointer. The attempt to
  measure the pen → Windows pointer delay from the recording fails because of this. That would need the pointer path
  (WM_POINTER) or a camera.
- Next: check Delegated Ink (item 2 above), measurement against OneNote in the same setup.

## Delegated Ink: feasibility (source review, nothing tried)

- `wgpu-hal` 30.0.1 (DX12) exposes `Surface::swap_chain() -> Option<IDXGISwapChain3>` and `Surface::waitable_handle()`
  publicly, plus DirectComposition (`dx12/dcomp.rs`, `create_surface_from_visual`). So the swapchain object that
  `IDCompositionInkTrailDevice::CreateDelegatedInkTrailForSwapChain` needs is reachable, **if one can get at the wgpu surface**.
- Obstacle: eframe 0.37 creates the surface internally (egui-wgpu `Painter`) and does not hand it to the app; the app only sees
  `frame.wgpu_render_state()` (device, queue). Options: patch eframe/egui-wgpu, or build an own winit loop with egui-wgpu.
- Also needed: the windows crate with `Win32_Graphics_DirectComposition`; pass the tip points (real plus predicted) to the trail
  on every input (`AddTrailPointsWithPrediction`, at most 128 points); matching stroke color/width; clear the trail at stroke end.
- Unclear: whether Windows draws the tip early enough even without a Delegated-Ink-capable driver/compositor (Windows 10 1903+,
  Windows 11 ok).
- There is nothing equivalent on Linux; there the prediction stays in the stroke itself.

## Prediction model (evening state)

Always on (no speed gate), soft threshold 0.6 mm, smoothing by speed (slow/medium 0.65, very fast 0.3). Fresh test set
(100c + 100d), means at 40 ms:

| Speed | without prediction | `predict.rs` | Overshoot | Jerk |
|---|---|---|---|---|
| slow (< 60 mm/s) | 2.5 mm | 1.7 mm | 0.01 mm | 0.27 mm |
| medium (60–250) | 7.1 mm | 3.3 mm | 0.05 mm | 0.45 mm |
| fast (> 250) | 22.7 mm | 6.1 mm | 0.36 mm | 1.6 mm |

Tried in this simple form, without gain (test bench, test set; not settled as an idea): self-assessment (shortens the prediction
too much, error almost as without prediction), direction stability as damping (no gain), hard speed gate (only calmer with a slow
pen, contradicts "always on").
Wanted: more recordings at medium speed for training.
