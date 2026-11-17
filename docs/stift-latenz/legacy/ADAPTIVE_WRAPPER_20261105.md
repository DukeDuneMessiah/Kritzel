> Historical state, rejected because of lag. Not the current production path.

# Adaptive prediction and wet/dry ink

State: 2026-11-05.
The goal is a direct, calm stroke tip on Windows **and Linux**. The problem is not fully solved yet.

## What changed

`kritzel-core/src/predict_adaptive.rs` extends the existing trained model instead of introducing a second platform solution.
`predict.rs` and the shipped weights are kept for comparison.

- Two candidates: trained continuation and local curved motion. Points that actually arrive later evaluate both per horizon
  and speed range. The weighting learns during the session, causally, without access to the future.
- The time is an **upper limit**, not a rigid look-ahead. Start phase, observed braking/turning, curvature, previous errors
  and short preceding contacts determine the actual reach.
- Horizon/speed transitions are interpolated. A pen that has become very slow cannot suddenly produce a centimeter-long tip
  from the old history. A real turn or stop pulls it back immediately.
- Short finished strokes influence the next contact even if the old online learning did not yet have an 80 ms future. A
  pending future is discarded on lift/cancel, not attributed to the next stroke.
- Irregular time intervals are resampled causally onto the 7.5 ms grid of the trained model. Large gaps restart the history.
  Without new samples, the speculative part is withdrawn after a short time.
- Prediction is computed from the last **real** point. Previously its displacement was attached to the smoothed live end,
  so smoothing could add further lag.
- Zoom scale fixed: page coordinate → screen multiplies by zoom, so `mm_per_unit = mm_per_screen_point × zoom` must hold as
  well. The previous division distorted speed and model range.

Default upper limit on the desktop: 70 ms; F7/F8 change it between 0 and 80 ms; the core may shorten it down to zero.
`KRITZEL_PREDICT_MS=0` disables the temporary look-ahead. This is an experimental state, not a finished device calibration.

## Platforms and actual use

| Path | Interface | Actual use |
|---|---|---|
| Rust core | `AdaptivePredictor`, `Prediction { dx, dy, horizon_ms }` | CPU/replay tests without Windows API; the same code for Linux/Windows/WASM |
| Desktop Linux | `pen::Sample.time_ms`, octotablet `ToolEvent::Frame` | Tablet frame times are now preserved and used as the sample interval; device measurement on Linux still pending |
| Desktop Windows | the same `AdaptivePredictor` | winit/egui still delivers no device time. There 7.5 ms remains an explicit assumption; poll/frame time is no substitute |
| WebAssembly | `InkPredictor`: begin/push/end/cancel/prediction, numbers only in the sample path | Export ready; legacy browser canvas not yet switched over |
| Android/iOS UniFFI | `InkPredictor`, `InkPrediction` | Bindings prepared; the Kotlin editor stays with the existing AndroidX predictor. No iOS app |

`horizon_limit_at` uses the time since sample receipt for the standstill timeout. It is **not** a measure of device age, GPU
present or the physical input-to-photon latency. Windows history already exists in winit; the new timing information must be
preserved there in future, before the lossy public touch event.

## Reproducible comparisons

```powershell
cargo build --release -p kritzel-core --example adaptive_replay --example predict_lab
./target/release/examples/adaptive_replay.exe 70 docs/stift-latenz/stift-aufnahme100d-20261104-203717.log docs/stift-latenz/stift-aufnahme100e-mittel-20261104-212632.log
py -3.12 docs/stift-latenz/prediction_audit.py
```

(The recordings are local-only and not published; use your own, see `trainingsdaten/README.md`.)

The evaluation outputs of the time are kept locally, not published: the unchanged baseline comparison at 40/60/70/80 ms with
frozen prior; a 70 ms training evaluation with 392 contact/gap segments from 100b/100c, 288 of them with at most 30 samples;
and a 70 ms comparison with 311 segments from 100d/100e, 194 of them short. No short contact is removed wholesale as in the
old training script. The HID interval rule also splits transmission gaps; not every counted segment is necessarily a new
physical stroke.

Comparison at an upper limit of 70 ms, 100d/100e; **all values in mm**, except horizon/run time:

| Metric | Previous | Adaptive |
|---|---:|---:|
| Overshoot mean / p95 | 3.43 / 19.52 | 2.41 / 15.79 |
| Overshoot p99 | 54.46 | 39.01 |
| Overshoot of short contacts, mean | 11.47 | 6.21 |
| Second difference of the prediction, mean / p99 | 3.25 / 50.03 | 2.28 / 25.69 |
| Position error against the 70 ms target position, mean | 9.30 | **11.41** |
| Actual adaptive horizon, mean | rigidly requested 70 | 51.65 ms |
| CPU `push`, mean / p99 | 19.1 / 343.6 µs | 20.8 / 346.9 µs |

**The trade-off is visible:** less overshoot and fewer strong outliers, but more lag relative to the fixed 70 ms target
position. Do not present this drawback as higher overall accuracy or "perfect". The device test has to show how well the
adaptive upper limit matches the display delay that actually remains. The run time comes from a local release replay during
other build work, not a controlled benchmark.

At the end of a contact, the new stress comparison clamps the future to its last measured point. This is a deliberately strict
end stress case, **not a measured physical trajectory after lift-off**. The real client removes the prediction on Up/Cancel.
Overshoot is measured along the later displacement, at standstill as the length of the remaining tip; it is not a complete
distance to the future curve. The second difference is a twitch indicator at the sample rate, not a measurement of visible
flicker on the panel.

100d/100e were held back for the adaptive development tuning. However, the historical training split of the shipped
`predict_prior.bin` is not documented in machine-readable form; this is **not a new independent holdout** for the whole
trained predictor. Hold new recordings back unchanged first, then release them deliberately for training. Do not run
`--schreiben` on all logs and then present the same logs as an independent test.

## Wet ink / dry ink: concrete state

```mermaid
flowchart LR
  I[Real samples and time] --> C[Confirmed live stroke]
  I --> P[Adaptive temporary prediction]
  C --> W[Wet ink: confirmed mesh]
  P --> T[Replaceable tip]
  W --> F[egui / wgpu frame]
  T --> F
  C -->|Lift: real points and post-smoothing| D[Document / undo]
  D --> R[Dry ink: page and preview textures]
  R --> F
```

Finished pages/thumbnails had already been textures since the previous day. New: for normal pens, `ink::LiveMeshCache` keeps
the unchanged confirmed wet geometry as a shared mesh, so extra repaints and standstill do not tessellate the complete stroke
again. Only the temporary tip is replaced. Style/zoom/position/new samples and contact changes invalidate the cache. Markers
stay in one mesh with their tail, so no double opacity appears at the transition. The stored stroke geometry stays unchanged
and never contains the prediction.

**No separate independent GPU/compositor path yet:** with new samples, the live mesh is still rebuilt completely and presented
through eframe. The cache solves neither the O(n) cost of a growing stroke nor queue/present latency. It is therefore not
described as an incremental renderer or late latching.

## Concrete references reread

- [Microsoft InkPresenter](https://learn.microsoft.com/en-us/uwp/api/windows.ui.input.inking.inkpresenter?view=winrt-26100)
  documents wet ink on a low-latency background thread and dry ink after the end of contact on the UI thread. Custom drying,
  InkSynchronizer and InkDesktopHost allow other integrations. This documents the Windows technique, not the concrete internal
  implementation of today's OneNote version.
- [Chromium DelegatedInkPointRendererBase](https://github.com/chromium/chromium/blob/main/components/viz/service/display/delegated_ink_point_renderer_base.cc),
  read on 2026-11-05: points per pointer ID, matching against the metadata of a rendered frame, removing older points already
  shown, drawing no trail when there is no match, using later real points for evaluation. This shows that correct point/frame
  matching matters as much as a predictor.
- [Graphite Basic Brush, pinned render path](https://github.com/GraphiteEditor/Graphite/blob/c7a64fff0c9dbc12b96b7f741f5ed00a7f853106/node-graph/nodes/brush/src/basic_brush/render.rs)
  and [stroke walk](https://github.com/GraphiteEditor/Graphite/blob/c7a64fff0c9dbc12b96b7f741f5ed00a7f853106/node-graph/nodes/brush/src/basic_brush/stroke.rs)
  separate finished strokes, a continuable active state and a mutable tail. The walk processes from `consumed` and delivers
  confirmed edges and the tail separately; the renderer gets density fields, uses scratch for the preview, and scissor/bounds.
  The chunk test compares piecewise against complete processing. No code was copied.

## Next pipeline attempt after this test build

1. Shared Rust input contract: contact/device ID, real sample time and receive time kept separate. Capture the Windows history
   before egui; do not throw away Linux frame times. Bounded buffer, no file/JSON work per sample.
2. Own incremental wet mesh or GPU field with a stable processed prefix length, as in the Graphite principle. Only append new
   confirmed segments; replace a small revisable end plus the prediction per frame.
3. Limit CPU/GPU buffers and dirty regions. Check marker opacity, pressure, end caps and the transition to dry ink against the
   same reference images. First a reproducible chunk/whole comparison, then switch the rendering over.
4. Update the wgpu callback/render pass as late as possible; measure whether newer samples really appear afterwards. A late
   callback without newer input does not lower the sample age.
5. Windows: separate DirectComposition/InkDesktopHost or Delegated Ink spike, runtime availability, HWND/DPI, clipping, zoom
   and hand-over based on confirmed point/frame IDs. Clean fallback to the same Rust predictor.
6. Linux: the same Rust/wgpu path, measure Wayland presentation feedback separately; no Windows dependency in the predictor.
   No blanket equating of callback time with input-to-photon.

## New training recording

Test the new release client first, recording an app trace and the existing read-only HID tool in parallel. Needed: normal
small handwriting/formulas, short repeated strokes, slow/fast circles, corners, sudden stops/turns and long even strokes;
especially the movements perceived as disturbing. Do not collect only fast zigzag lines. Document recording version, upper
limit, zoom and feedback together. Keep fresh files as unseen comparison data at first. Do not write any new device feature
report.

First test run started on 2026-11-05, 10:04:48 local time: release EXE SHA-256
`4eb05117d09496aeef7f35a80ffbf6b790de4acd8353280ec1a518aa54793da4`.
The three-minute recording contains **no HID pen points**, and the app trace also has zero input samples. This is not a new
training dataset and not a device acceptance. A session record and a trace excerpt documenting this are kept locally, not
published. The client stays open; its running trace is stored locally under `target/trace-adaptiv-live-20261105-100448.csv`.
A new raw recording has to be aligned with the actual start of the test.
