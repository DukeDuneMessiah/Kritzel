# Research, predecessors and reusable ideas

**Latest latency pass:** [prediction and pen path, 2026-11-07](stift-latenz/PREDICTION_AND_PIPELINE_2026-11-07.md).
Before that: OneNote/Windows/Linux pipeline, 2026-11-05 (latency reports of 2026-11-05/06, kept locally and not published).
More than ten minutes of primary source/code research before implementing; native Windows timestamps, a separate Wayland reader,
asynchronous trace and incremental wet ink geometry/GPU layer. No independent compositor path yet and no new device acceptance.
The older sections below are kept as research history; where they contradict, the new pass applies.

As of 2026-11-05. The supplied texts are reference data; current decisions
are in [FEATURE_WISHES.md](FEATURE_WISHES.md) and [ARCHITECTURE.md](../ARCHITECTURE.md). The earlier Obsidian/Excalidraw
adaptation project was abandoned.

Current implementation and measurements: [context prediction](stift-latenz/ADAPTIVE_PREDICTION.md). One production path in Rust;
the training workflow and later symbol classes under [trainingsdaten/](../trainingsdaten/README.md) (recordings local-only).
Wet/dry ink concepts are documented; a compositor path independent of the UI frame is not implemented yet. Incremental
geometry/GPU caches exist by now; this distinction remains essential for assessing latency.

## Sources and their significance

| Source | Location | Use |
|---|---|---|
| Merged 18 feature areas, feedback and acceptance cases | original feature package (local-only) | Complete wish catalog; the current order in Kritzel takes precedence |
| Old Obsidian project brief | local-only | Historical motivation; no new plugin/vault requirement |
| 15 research/development documents from 2026-10-27 to 2026-10-29 | local-only text archive | Contains source index S01–S54, ADRs, probes and version addenda up to 0.5.1; test results from back then do not carry over to Kritzel |
| Research on low pen latency, 39 sections | local-only | Research directions and links kept; OneNote internals are not proven |
| Eleven images and two videos | local-only | Interaction reference, criticized UI states, later design; no finished product assets |
| Own measurements/experiments | [pen latency](stift-latenz/README.md), [last state](stift-latenz/NEXT_STEPS.md) | The newest dated section takes precedence over outdated conclusions |

## Source code locations consulted

Working copies that were read, no changes to the other projects. The researched facts/requirements are recorded here as well.

| Project / HEAD read | Concrete locations and use |
|---|---|
| Excalidraw core `404912c08166f553ed22c97f246d274fbcd74e11` | `packages/element/src/convertToShape.ts` (`recognizeShape`, `convertToShape`), `freedrawPath.ts`; `packages/excalidraw/viewport.ts` and `components/App.viewport.ts`; tests `navigationBounds.test.ts`. Pure fitting, pressure outline, central camera limits |
| Obsidian Excalidraw host `5e4c83f6370f93d3f794ef7afb9545a6b6208c11` | Historical source index: `PenSettingsModal.ts`, `ObsidianMenu.tsx`, `ExcalidrawAutomate.ts`, `EmbeddedFileLoader.ts`. Host/plugin contracts are not rebuilt in Kritzel |
| Ink Companion (earlier, unpublished prototype) | `src/pens/model.ts`, `codec.ts`, `store.ts`; `integration/native-style.ts`, `pen-cursor.ts`, `palette-layout.ts`; `selection/*`; `alignment/geometry.ts`; `navigation/model.ts`, `controller.ts`, `elastic.ts` |
| Excalidraw `3eeb6026bc7f25884491fbadc1941aaffe0ed104`, rough.js `56a2762171b1294d643501e8d14f120db6b27bd7` (2026-12-13) | Excalidraw `packages/element/src/shape.ts` (`generateRoughOptions`, `adjustRoughness`: roughness 0/1/2, kept vertices below 2, one stroke for dashes, less wobble for small shapes); rough.js `src/renderer.ts` (`_line`, `_doubleLine`, `ellipseWithParams`, `_computeEllipsePoints`, `_curve`) and `src/math.ts` (seeded generator). Ported to `kritzel-core/src/sketch.rs` with rough.js's MIT notice; smooth runs use our own low-frequency wobble instead of rough.js's point jitter. Fills: `fillers/hachure-filler.ts`, `hatch-filler.ts`, `scan-line-hachure.ts` (hachure angle -41°, gap 4 × stroke width, fill weight half the stroke). Side-by-side check: `cargo test -p kritzel-core --lib sketch_comparison -- --ignored` writes the clean geometry and Kritzel's drawing to `target/sketch-compare/`; the same shapes were drawn with a local copy of rough.js under Node and compared as PNG (2026-12-13) |
| Android reference (legacy app) | `Kritzel/app/src/main/java/ch/kritzel/app/` (legacy Android app): `ink/InkPageView.kt`, `ShapeRecognizer.kt`, `ShapeAssist.kt`; `ui/EditorToolbar.kt`, `data/AppSettings.kt`. Take over existing rules into Rust first |

The Excalidraw core and the companion each carry an MIT license; their LICENSE files were read. If code is actually taken over,
carry the origin and notices along. The historical host license conflict (root AGPL, package.json MIT), GPL for
FineNotes/Xournal++ and ND findings for Ink/Handwriting remain limits of the old research, not a blanket clearance for a port
today. **Reference files, not third-party implementation modules,** were taken over.

## What remains from the abandoned attempt

- Stable profile IDs, separate object/profile editing, serialized storage and complete style snapshots avoid lost values and
  unwanted changes to old elements.
- The later correction applies: profiles also affect upcoming shapes/texts; the pen group stays on the left, compactly joined
  and without necessary horizontal scrolling. Menus and context bars must not overlap.
- The selection uses a shared scene/history; actions depend on the capabilities of the whole selection.
- `alignment/geometry.ts` conservatively estimates a single baseline from the lower stroke rects; ambiguous cases start at
  zero. That is an idea for rigid rotation with preview, not handwriting beautification.
- `navigation/elastic.ts` separates native camera limits from visual feedback. 72 px, 190 ms return and 110 ms wheel end were
  prototype values back then, not a measured OneNote spring curve. Reduced motion and cancellation are provided for.
- Existing negative content is not moved automatically. Navigation, rendering and document geometry stay separate. DOM/CSS
  tricks are not carried over to the Rust app; the domain rules belong in Rust.
- The old synthetic recognition probe classified a triangle in Excalidraw as a rhombus. The FineNotes comparison was better, but
  GPL and a small synthetic corpus make it neither a cleared library nor proof of quality.
- Normal draw and hold stayed open back then. **The Kritzel Android app, by contrast, already has a hold flow**: 380 ms with
  movement outside `dp(8f)`, at least six live points, shape preview before lift; if no shape is found, another polyline attempt
  after 560 ms. `endDraw` removes timers. Read in `ink/InkPageView.kt`; exact cancel/history/recognition parity still needs
  testing.

## Low-latency research: verified sources and conclusions

Specifically re-read on 2026-11-05. Not every source from the original prompt was re-verified. "To build in" means an experiment
with acceptance here, not an already integrated feature.

| Topic / primary source | Finding | Consequence for Kritzel |
|---|---|---|
| [Microsoft PredictionTime](https://learn.microsoft.com/en-us/uwp/api/windows.ui.input.inking.inkmodelerattributes.predictiontime?view=winrt-26100) | Default 15 ms, valid 0–20 ms; with high acceleration only part of the configured time | Proves an adaptive Windows Ink API, **not** its use in OneNote. A shorter confidence-dependent horizon is a direction for comparison |
| [GetPointerPenInfoHistory](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getpointerpeninfohistory) | Coalesced samples, newest first; the history belongs to the current message and can expire with the next | Fetch at the right time in the Windows handler, order/deduplicate; do not try later in the UI |
| [IDCompositionInkTrailDevice](https://learn.microsoft.com/en-us/windows/win32/api/dcomp/nn-dcomp-idcompositioninktraildevice), [DelegatedInkTrail](https://learn.microsoft.com/en-us/windows/win32/api/dcomp/nn-dcomp-idcompositiondelegatedinktrail) | Native trail/swap chain creation and methods for real/predicted points are documented; the pages carry preliminary notices | A separate Windows prototype with runtime check, HWND/DPI/clipping, swap chain access and a clean wet/dry handover is needed; no promise of a simple eframe integration |
| [Graphite PR 4468](https://github.com/GraphiteEditor/Graphite/pull/4468), merge `fd31f2d89b99e1a36bf51590940878ef0e532a76` | Diff read: `node-graph/libraries/brush-types/src/cache.rs`, render state per footprint, bounded views, cache not serialized as document data | Bound the cache by view/zoom/revision, invalidate finished and live geometry separately. No proof of low input-to-photon latency |
| [Graphite PR 4469](https://github.com/GraphiteEditor/Graphite/pull/4469), merge `c7a64fff0c9dbc12b96b7f741f5ed00a7f853106` | PR metadata confirms the basic brush replacement; the full WGSL path has not been examined yet | Next source code spike for an incremental live renderer; do not claim a finished port |
| Locally locked libraries | `eframe/egui/egui-wgpu 0.37.0`, `wgpu 30.0.1`, `winit 0.30.13` per Cargo.lock | Check against these sources, do not develop unchecked against `latest` |
| Local `winit 0.30.13`, Windows `event_loop.rs`, WM_POINTER branch | **Already fetches `GetPointerFrameInfoHistory`** and reverses the order; keeps himetric fractions. The public `Touch` forwarding contains no device timestamps | Do not claim that history is missing entirely or that the position is pixel-quantized. What matters is getting time/device info into our sample contract |

The OneNote announcement with "85 %" from the original text was opened but delivered no readable content. That percentage is
**not used as a newly confirmed finding** here. Likewise, the old egui issue comparison numbers and the linked projects EMR
Scribe, Whiteboard, Openote, katip-ink were not re-measured. The version-bound docs.rs pages and the Wayland protocol page were not
available when fetched; links/questions for the next work remain unchanged in the original research text (local-only).

## Further source plan from the prediction prompt

All 39 sections and URLs remain in the original research text (local-only). The following groups make the still open research
findable:

| Group | Candidates / open check |
|---|---|
| Windows wet ink | InkPresenter/InkDesktopHost, custom drying, Win32 composition samples, LowLatencyInput, PointerPredictor; assess platform dependency and Rust bindings only after a prototype |
| Compositor reference | Chromium `delegated_ink_point_renderer_base.h` plus the Windows implementation: point/frame mapping, timestamps, removal and drying |
| GPU/frame path | Graphite discussion 4195, PR 4469/WGSL, Vello, vectorcraft; measure the cost of the live stroke and actual queue/present times |
| Linux/Wayland | tablet-v2, presentation-time, tearing-control, KWin, katip-ink; diagnose input rate and presentation first. evdev stays an optional diagnostic comparison |
| Prediction | Google ink/ink-stroke-modeler, Windows comparison, context features/online learning, adaptive ink patent US10466896B2 only as a research source; do not adopt any statement on its legal status from the old prompt |
| Reference apps | EMR Scribe, Hougaard Whiteboard, DotNetCampus.InkCanvas, InkCanvasForClass, Openote, Xournal++: compare concrete input/render paths instead of blanket performance promises |
| Measurement | ETW/WPA, GPUView, PresentMon and external input-to-photon measurement; app trace and predictor replay alone do not measure physical total latency |

## Next technical step

Reproduce the active Rust predictor and its desktop use with the earlier recordings. Investigate time assumptions, short
strokes/ends, online learning and full-stroke recomputation separately. Concrete analysis and measurement results continue in the
folder `stift-latenz/`; no second Kotlin/TS implementation and no layout redesign for this step.

## Android feedback on v0.5.0

[GitHub issue #2 follow-up](https://github.com/DukeDuneMessiah/Kritzel/issues/2#issuecomment-7665724117) reports on a
Galaxy Tab S7 FE running Android 14. Its screenshots show untranslated labels in the file picker and the foreground
PDF toolbar over Settings. The PDF pane also shared a single active document between tabs and could clip a page when both
reading locks were on. Further requests for floating PDF reference panes, angle annotations, laser presets, baseline
alignment, blueprint paper and tracing practice are recorded in [FEATURE_WISHES.md](FEATURE_WISHES.md).
