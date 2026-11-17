# Windows findings and Delegated Ink (2026-11-04, draft)

## Measurement on Windows (same laptop, Wacom 056A:4A00)

`windows_stift_mitschnitt.py`, 20 s each, one run per case (logs `stift-desktop-*.log`, `stift-onenote-*.log`, local-only,
not published):

| | Desktop | OneNote | Linux (README) |
|---|---|---|---|
| Reports while drawing | 20 (and 28, probably touch) | 20 | only 20 |
| Scan interval | 7.5 ms | 7.5 ms | 7.5 ms |
| Wait from scan to arrival, median / p95 | 2.7 / 8.4 ms | 2.9 / 18.3 ms | 2.7 / 8 ms |
| Clustering of arrival intervals | 5, 10, 15 ms | 5, 10, 15 ms | 5, 10, 15 ms |

The scan time is in the last two bytes of report 20 (unit 0.1 ms, 16 bits, wraps after 6.5 s). This was decoded from the data;
it is not documented.

Conclusion: the raw pen data is not fresher on Windows. Report 11 (`0xFF11`) does not arrive. A different chip mode is thus less
likely, but not ruled out via feature reports (not read). OneNote's lead arises after the driver.

## Tester's observation

OneNote predicts, with artifacts. The predicted tip is lighter and not fully opaque. The model handles slowing down and changes
of direction better than the earlier attempts (straight extension by 30–50 ms and 5 ms).

## Assessment of Delegated Ink

Two things need to be considered separately:

1. **Prediction model** (app side): Delegated Ink does not predict by itself. The app supplies real and predicted points
   (`AddTrailPointsWithPrediction`). According to the documentation, Microsoft's ink model has 15 ms of prediction by default
   (`InkModelerAttributes`). The quality seen in OneNote comes from the model, not from the system compositor. This can be
   built in Rust in the core and also runs on Linux.
2. **Wet tip drawn by the system compositor:** Windows draws the trail with its own latency, independently of the app's rendered
   frame. This saves about one to two frames of app latency, on Windows only. Interface:
   `IDCompositionInkTrailDevice::CreateDelegatedInkTrail` or `...ForSwapChain` (dcomp.h); Chromium uses it this way with a
   swapchain child visual and at most 128 points.

Open and **not checked**: whether the swapchain or a DirectComposition visual for the trail can be reached with eframe/wgpu
(DX12). The search found nothing on this. `main.rs` currently sets `desired_maximum_frame_latency: Some(1)`.

## Proposal

The model (1) first, without a camera and without manual tests: compute predictions for 15 ms (2 samples) offline from the
recorded report 20 data (133/s), measure the error against the actual points, and compare several models. Then build it into
the core and draw the predicted piece with reduced opacity. Look at Delegated Ink (2) only after that.

Sources: see README, section Sources.

## Offline comparison of the prediction models

`vorhersage_vergleich.py` on the two Windows recordings (20 strokes with pressure, 3550 points, median speed about 42 cm/s).
Error = distance to the position actually measured later, in mm. The conversion (97 units per mm) is a rough estimate; the
ranking of the models does not depend on it.

Horizon 15 ms (two samples), median / p95:

| Model | Median | p95 |
|---|---|---|
| no prediction (last point) | 6.3 mm | 14.4 mm |
| line through last 2 points | 1.3 mm | 3.0 mm |
| line through last 3 points | 1.8 mm | 3.9 mm |
| parabola through last 5 points | 0.55 mm | 2.2 mm |
| Kalman, constant acceleration (q=0.2, r=0.05) | 0.46 mm | 1.7 mm |
| Kalman, best tested (q=5, r=0.3) | 0.45 mm | 1.5 mm |

- Acceleration in the model is the main gain: straight extensions are 2 to 4 times worse than parabola/Kalman. This fits the poor
  earlier attempts with straight extension.
- Damping (only 50–70 % of the predicted distance) improves changes of direction but clearly worsens the rest. Against
  artifacts, drawing the predicted tip lighter (like OneNote) is better than damping.
- Important: the errors apply to the pen path, not the display. Whether it feels "faster" only shows once it is built in.
- Limits: only two short runs, free movement (zigzag, circles), no real writing. Parameters were chosen on the same data that
  was evaluated (no separate test set).

## Test bench and learning predictor (2026-11-04, evening)

`kritzel-core/examples/predict_lab.rs` replays recordings causally: the method only sees the past, predicts 40 ms ahead and is
compared with the actual position 40 ms later (positions rounded to the screen pixel grid of 0.157 mm, as in the app). Training
and tuning used only `stift-aufnahme90`, `stift-desktop` and `stift-onenote`; `stift-aufnahme100b` was a pure test set.
`stift-aufnahme100c` was recorded afterwards and is still unused (fresh test set).

Test set at 40 ms:

| | Mean error | Overshoot p95 | Jerk slow | Piece slow p99 |
|---|---|---|---|---|
| no prediction | 10.0 mm | 0 | 0 | 0 |
| straight extension | 5.0 mm | 5.7 mm | 0.48 | 2.1 mm |
| physics (Kalman, tuned) | 5.2–5.6 mm | 1.3–1.5 mm | 0.46 | 3.6 mm |
| learning linear model (`predict.rs`) | 3.5 mm | 0.6 mm | 0.07 | 0.5 mm |

The jerk measure is the second difference of the visible predicted piece. A perfect predictor would reach 0.34 mm of jerk when
drawing fast, the model 0.9 mm. The shipped weights (`predict_prior.rs`) were trained on all recordings up to `100b`; the table
comes from the separate run.

## App frame rate (finding from `trace-app-1.csv`)

`KRITZEL_TRACE=file.csv` writes one line per frame. While drawing in Kritzel on Windows:

- Frame interval median 42 ms (p95 58 ms, max 144 ms), i.e. about 24 frames/s, although the CPU time per frame is only a median
  of 7.7 ms.
- On average 4.9 pen points per frame (max 19): the stroke grows in steps.
- So on average the stroke can already be one frame interval (42 ms) behind the pen before prediction, display and panel are
  added. A prediction of 40 ms just covers this.

Open: why each frame waits about 35 ms (display output, GPU selection, frame buffer?). Not investigated.

## Black frames in fullscreen (2026-11-09)

On a Windows laptop, everything occasionally went black for a moment in fullscreen, never in a window. With `--vsync` (FIFO
instead of Immediate with `DXGI_PRESENT_ALLOW_TEARING`) it no longer occurred; the other switches (`KRITZEL_SYNC_PRESENT`,
`KRITZEL_FULL_FRAMES`, `WGPU_POWER_PREF`) were not checked individually. Hypothesis, not proven: in fullscreen Windows hands the
swapchain directly to the display (independent flip / overlay plane), and switching between this mode and composition briefly
shows an empty frame with tearing presents.

As a result, from 2026-11-09 the Windows app started with frame synchronization by default. **Reverted on 2026-11-10:** with FIFO,
finished frames sat in the queue and the stroke lagged clearly behind. The default is again without frame synchronization.
Against the black frames there is the setting "Bildwechsel" (frame flip) → "Ohne Reissen" (without tearing; `Mailbox`, under
DX12 `Present(0)` without `ALLOW_TEARING`: no tearing, no queue) or `--mailbox`. Whether that also prevents the black frames
remains to be checked on the device. See [performance rules](PERFORMANCE_RULES.md).
