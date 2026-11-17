# Shared context prediction and wet/dry ink

**Later device acceptance failed:** the tester still reported strong flickering, extreme overshoot and no convincingly
variable/intelligent adaptation (feedback and a new recording kept locally, not published). The replay values below are no
proof of a usable prediction on the pen.

State: 2026-11-05. An earlier two-candidate wrapper ([legacy](legacy/README.md)) was rejected because of lag. Less overshoot through blanket shortening is not enough. New
**single production path**: `kritzel_core::predict::PenPredictor`, implemented in `kritzel-core/src/ink_predictor.rs`, weights
`ink_model.bin`. Old methods exist only in the research archive [legacy/](legacy/README.md), not in the client.
[Rejected state of that time and its sources](legacy/ADAPTIVE_WRAPPER_20261105.md).

## Model, context and learning

One network (60 → 96 → 48 → 12, tanh, 44,904 bytes including normalization) computes the trajectory for
10/20/30/40/60/80 ms. Rotation and scale are normalized. A velocity baseline plus a learned correction form the same
inference; no candidate selection and no Python runtime in the client.

Inputs: 24 previous positions, speed, contact age and path length, chord/path ratio, duration/length of earlier contacts,
pressure/pressure change and four soft geometric context weights: writing, straight line, wave, free drawing. Curvature,
changes of direction and contact sequences provide these weights. No OCR or reliable semantic recognition. The weights feed
into the model; class changes do not switch on a second algorithm.

- Speed profile as requested: up to about 20 mm/s about 40 ms; about 120–700 mm/s about 70 ms; from about 1,400 mm/s again
  about 40 ms. Smooth transitions in between.
- Desktop upper limit **80 ms**; F7/F8 and `KRITZEL_PREDICT_MS` cap it. Receive age can be added without exceeding the model
  range/upper limit. `0` disables prediction.
- Points that actually arrive later adapt the last network layer within bounds. Current weights provide the gradient, the
  predictions made back then the error evaluation. No access to the future.
- A signed timing error per context learns over- and under-prediction, capped at ±6 ms and blended softly. Finished short
  contacts influence similar subsequent contacts.
- Up removes the tip and completes pending learning targets at the real end point; Cancel discards them.
  Standstill and missing samples from 45 ms on remove the tail. Large time gaps restart the history.

## Smoothing and actual platform integration

The desktop uses **no temporal EMA position smoothing** live (`LiveSmoother::new(0)`). Model and tip get real points with
pressure. The spatial curve rendering ends at the stroke end; optional post-smoothing only acts after Up, keeps end
points/pressure and adds no ongoing filter delay. Prediction is never saved.

| Path | State |
|---|---|
| Windows/Linux desktop | Same Rust inference and same weights, used directly |
| Linux tablet | octotablet frame time preserved; device test still pending |
| Windows | winit history available; the public egui touch events lose the device time; still an explicit 7.5 ms assumption |
| WASM | `InkPredictor`, also `pushSample(dt,x,y,pressure)`, regenerated; legacy browser editor not yet connected |
| UniFFI | Same object, Kotlin/Swift bindings regenerated; legacy Android app's editor still on AndroidX, no iOS app |

Zoom scale: `mm_per_screen_point × zoom`. `horizon_limit_at` picks the range once on the desktop; `displacement` then samples
exactly that time and does not apply the speed profile again. Receive age is neither device age nor input-to-photon. Finger
and pen cannot yet be fully told apart in the Windows touch path. Mouse movements do not train.

## All training data and honest comparisons

Project decision: **train every shipped model on all usable recordings**.
Procedure and class folders: [trainingsdaten/README.md](../../trainingsdaten/README.md); the recordings under
`trainingsdaten/predict/` and the corpus manifest `trainingsdaten/corpus.json` are local-only and not published.
Ten complete recordings, 94,612 contact points, 89,196 of them with at least three previous samples.
Empty logs are recorded; duplicates and derived splits are not trained twice.

The ten-minute OneNote recording of 2026-11-05 starting at 10:23:09 (Europe/Zurich) is finished. 54,699 HID reports,
34,456 contact points, 634 contact/gap segments. First eight minutes of training, last two minutes held back at a contact
boundary. This first test was **not a success against the old model**: error 2.45 instead of 2.05 mm, lag within the contact
1.66 instead of 1.19 mm. As requested, this part has now been trained as well. Retests on it are **no longer holdouts**.

Full training: seed 71405, 180 epochs, jerk penalty on the second difference of the prediction error, model selection on the
full corpus, no independent validation. The training manifest and the corpus evaluations before full training and after it
(with ongoing adaptation) are kept locally, not published.

All ten recordings, target position always at the same 70 ms, means in mm:

| Metric | Old model | Context before full training | Context after full training |
|---|---:|---:|---:|
| Position error including end stress case | 6.318 | 5.596 | 5.011 |
| Overshoot including end stress case | 2.136 | 1.261 | 1.089 |
| Position error within ongoing contacts | 4.815 | 4.684 | 4.112 |
| Lag along the movement within the contact | 2.877 | 2.999 | 2.683 |
| Overshoot within ongoing contacts | 0.866 | 0.693 | 0.606 |
| Second difference of the prediction displacement | 2.155 | 2.276 | **2.313** |

Both main errors improve on the full corpus; the twitch indicator stays worse. Do not claim that the client is perfect or
calmer on the pen. Individual recordings still have more lag: the two-minute retest is at about 1.54 compared with 1.19 mm for
the old model.

Check mode for pure trajectory quality with **fixed 70 ms**, without speed shortening: evaluated frozen and causally learning
(local-only results). The latter: error 4.881 mm, lag within the contact 2.225 mm, overshoot there 0.736 mm.
This is not a second client algorithm or an alternatively selectable predictor.

Short contacts are evaluated too. In the end stress case, the future after the end of contact is clamped to the last point;
there is no measured trajectory after lift. In the client the tail disappears on Up. Over-/under-prediction are error
projections onto the later displacement, not complete curve distances. The second difference is an indicator at the sample
rate, not a measurement of visible panel flicker. Release push in the corpus run takes a few microseconds on average; no
controlled input-to-photon measurement.

```powershell
py -3.12 docs/stift-latenz/organize_training.py
py -3.12 docs/stift-latenz/train_context_model.py --corpus trainingsdaten/corpus.json --epochs 180 --jerk 0.7 --out target/ink-context-all
# After comparison, copy the weights to kritzel-core/src/ink_model.bin.
py -3.12 docs/stift-latenz/make_ink_golden.py
cargo test -p kritzel-core --test predict
cargo run --release -p kritzel-core --example adaptive_replay -- 70 trainingsdaten/predict/stift-onenote-alltag-10min-20261105-102309.log
```

## Wet ink / dry ink and the next pipeline

Finished pages/thumbnails are already textures. `ink::LiveMeshCache` shares unchanged confirmed wet geometry as `Arc<Mesh>`;
extra repaints/standstill do not tessellate again. Prediction is replaced separately. Markers stay in one mesh for correct
opacity. When new points arrive, the active mesh is still rebuilt completely and presented by eframe. **No incremental
independent GPU/compositor path yet.**

The [research notes](../RESEARCH.md) and the [historical plan](legacy/ADAPTIVE_WRAPPER_20261105.md) record the sources:
Microsoft InkPresenter/Custom Drying/InkDesktopHost, Chromium Delegated Ink and pinned Graphite render sources.
This documents concepts and implementations of those projects, not concrete OneNote internals.

1. Preserve device time, receive time and contact/device ID; on Windows, hook in before the lossy egui event.
2. Process the stable prefix incrementally, replace only a bounded revisable end plus the prediction.
   Test chunk/whole equality, pressure, caps and markers before switching the rendering over.
3. Limit wgpu buffers/dirty regions; later render pass access only helps with genuinely newer samples.
4. Windows compositor spike with point/frame matching; Linux keeps the same Rust/wgpu path.
   Measure presentation feedback and real device tests separately.

Next: open features; visual polish follows later.
The prepared shape/symbol folders are still unlabeled; draw-and-hold rules come first (now in the Rust core).
