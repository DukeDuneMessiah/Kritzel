# Performance rules (binding for all sessions and developers)

State: 2026-11-10. **Read before any change to the editor, canvas, saving, header bar or window options.**
Kritzel is a pen app: the stroke must appear under the pen as fast as possible, on Windows and Linux (Wayland). Every new
feature has to respect this. A feature that makes the stroke slower is a bug, even if it otherwise works correctly.

Background: on 2026-11-09/10, well-intended changes to other features let the stroke fall up to 2 cm behind the pen (section
"What broke on 2026-11-09/10"). The rules below prevent that from happening again.

## 1. The UI thread never blocks

The present thread draws new pen points late into the frame that the UI thread delivers. **If the UI thread stalls, the stroke
stalls on screen** (the present thread only produces frames of its own with `KRITZEL_INK_REPLAY=1`). Therefore nothing that can
take longer than about 1 ms belongs in the UI thread:

- **No saving, reading or `fsync` of notebooks, PDFs or images in the frame.** Intermediate states are saved by
  `Editor::save_in_background` (copy of the notebook, thread, result via a channel). The synchronous `Editor::save` only on
  closing, quitting, switching notebooks and before file operations. It first waits for any running background save.
- No network (OneDrive runs in its own threads), no PDF rendering (`host::spawn_job`), no library scan.
- No large new texture while writing: every uploaded texture redraws the whole window. Anything finished in the background
  (sharp PDF clip, previews) waits for a quiet period without the pen nearby (`Editor::note_input`).
- No work that grows with the size of the notebook on touch-down, in every frame or on lift-off. Filter by bounds first, then
  copy (example `try_math`). Render the page into a texture once, then only append new strokes (`render::ShapeLayer`,
  `finished_page`, page sidebar with `append_from`).
- Opening a notebook and switching tabs (2026-11-16): a thread reads the file (`App::open`, `poll_opening`), the tab is active
  immediately, a progress bar runs over the page; the notebook being left keeps saving in the background (`retiring`).
  `render::ImageLoader` decodes images in the background (visible ones first, at most two new textures per frame, none during
  input). Before: notebook with 63 PDF pages 0.3 s reading plus 3 s in the first frame; now first frame 31–48 ms, all images
  after 0.7 s. Benchmark `tab_switch_bench` (`folder_import.rs`).
- Saving, checking or cleaning up "after a pause" means: a pause **since the last input** and **pen not nearby**
  (`PenFrame::near`), not "5 s since the first change". There is no pause between two strokes.

## 2. Frame flip: default without frame synchronization

- The default is `AutoNoVsync` on Windows and Linux. **Never make Vsync/FIFO the default.** With FIFO, finished frames wait in
  the queue, an older frame appears on the display and the stroke visibly lags.
- User choice: Settings → Schreiben und Radieren (writing and erasing) → Anzeige (display) → "Bildwechsel (gilt nach Neustart)"
  (frame flip, applies after restart): Schnellste (fastest, default), Ohne Reissen (without tearing; `Mailbox`: no tearing, the
  newest frame wins; against brief black frames in fullscreen), Bildsynchronisierung (frame synchronization).
  For measurements `--vsync`, `--mailbox`, `--no-vsync` or `KRITZEL_PRESENT=vsync|mailbox|immediate`.
- A mode the surface does not support falls back to `AutoNoVsync` in `vendor/egui-wgpu`.

## 3. No continuous loops

- No unconditional `request_repaint()`. Animations only while they run; timers via `request_repaint_after`.
- While the pen is near, `PenInput::quiet_pass` decides whether a pass needs a frame. Nothing there may generate an event every
  frame (previously: `PointerMoved` while hovering, 5000 passes/s).
- Anything meant only for the new Android app goes behind `cfg!(target_os = "android")`. The automatic saving of 2026-11-10 was
  meant for Android and also ran on the desktop.

## 4. The pen path is off limits without measurement

2026-12-15: iPad bring-up corrects the UIKit drawable size and view-local touch
coordinates. The iOS-only input adapter registers explicit Pencil identities
before shared pen processing. Headless tests cover pen identity and layout/hit
positions; device latency measurements remain pending. Existing desktop input
paths receive no runtime work from this iOS-only adapter.

Pencil widget promotion also runs in the iOS-only host input hook. It reuses
two event buffers and forwards the original touch samples to shared stroke
processing. Headless tests cover palm-held widget pointer takeover and short
taps; on-device latency and toolbar selection still need verification.

These files belong to the measured pen path. Change them only with before/after measurements on the device (F12,
`KRITZEL_TRACE`, `KRITZEL_PEN_LOG`, `tools/ink/`) and an entry here:

`native_latency.rs`, `native_present_linux.rs`, `cursor_tip_linux.rs`, `native_wet.rs`, `pen.rs` (routing, `quiet_pass`),
`pen_direct*.rs`, `pen_tablet.rs`, `pen_windows.rs`, `ink_trail.rs`, `ink.rs` (wet ink meshes), `render.rs` (`ShapeLayer`,
`WetLayer`, `MarkerLayer`), `vendor/egui-wgpu` (present thread, `retained`), window options in `lib.rs::run_native`.

2026-11-14: under Wayland with VRR (`refresh = 0`), the present thread holds frames back until shortly before the earliest frame
flip (`native_latency::vrr`, hook `present_delay`). Measured in a window: point age p50 14.5 → 7–9 ms, UI thread unchanged.
Without VRR none of this applies. See [LINUX_VRR_2026-11-14.md](LINUX_VRR_2026-11-14.md). Anyone changing this measures with
`tools/ink/window_lab.py … standard unpaced-vrr` with VRR switched on.

2026-11-23: own title bar (`title_bar.rs`, window option `with_decorations(false)` unless "Systemrahmen verwenden"), with
the OneNote tabs and the new classic tabs (`classic_tabs.rs`) in it. `app_write_bench` before/after (clean worktrees, UI
thread per frame while writing, p50): OneNote view 0.169 → 0.165 ms, classic view 0.186 → 0.189 ms, no full redraws while
writing in either. Still open: F12 on the device in a window, maximized and in fullscreen (the frameless window changes how
DWM composes it); if the stroke lags there, "Systemrahmen verwenden" is the comparison.

The predictor (`kritzel-core/src/predict*`, `ink_model.bin`) only changes through the training procedure in
`trainingsdaten/README.md`.

2026-11-23: the Raw Input reader (`pen_direct_windows.rs`) registers with `RIDEV_INPUTSINK`, so that the side buttons can
start a screen clip while another program is in front. Background reports (`wParam` = `RIM_INPUTSINK`) go to
`receive_background` (Wacom report 20, buttons only); foreground reports go to `receive` unchanged, with one comparison of
`wParam` added per report. The screen clip's per-frame poll is a few atomic loads while idle (`screen_clip.rs`).

2026-11-24: resizing on Windows (maximize, restore, minimize, dragging an edge) left the window stretched for about
1.5 s. Cause: the present thread acquires the next image ahead; on a resize `pause` dropped it unpresented, and on DX12
only a present gives the frame latency wait back, so the first acquire after the reconfigure waited for the full 1 s
timeout (`KRITZEL_TRACE`: `last_acquire_ms` 1004–1011 after every maximize/restore/minimize, and once at startup). Now
`pause` hands the parked image to the UI, which presents the last drawn picture (`retained`) into it before configuring
(`present_parked` in `vendor/egui-wgpu/src/winit.rs`). Measured after: acquire 1–3 ms, the new picture about 10 ms
after the resize. Writing is unaffected: this only runs when the surface is reconfigured. The frameless window's
resize edges are now a native hit test (`WM_NCHITTEST` in `vendor/winit/.../event_loop.rs`, a few comparisons per
mouse move, pen and touch excluded).

2026-12-10: the Linux resize path skips presenting the old swapchain image and draws a new frame immediately
after reconfiguration. The windowless writing benchmarks on Intel Iris Xe (Vulkan, synthetic strokes, 12 pages of
600 strokes, median of three runs per revision) measured app writing p50 0.297 → 0.309 ms and lift-off p99
0.625 → 0.860 ms. Editor writing p50 was 0.541 → 0.519 ms on paper and 0.598 → 0.523 ms on PDF.
The app logged zero full redraws while writing in every run. Live resize and pen-to-display latency still need
device verification with the Wayland compositor.

2026-12-11: zoomed out (below 100 %), strokes, shape outlines and paper lines no longer grow to the minimum width
plus a fixed soft edge (handwriting ran together into dark areas, previews looked overcrowded). `ink_geometry::
zoomed_out` keeps each point's ink at its share of the 100 % picture: the edge gets narrower (`zoomed_out_feather`,
down to half), then the point gets lighter. `styled_point` applies it, so the live and the finished stroke stay
identical; at 100 % and above the result is bit for bit the same as before (snapshot `zoomed_out_snapshot`, 0
differing canvas pixels). Per point this is one extra comparison and multiply. Dot papers no longer thin dense dots
to one per 6-point cell (that formed clusters); they fade with the square of the zoom and are left out once
fainter than 10 %, so far zoomed out there are fewer vertices. `write_bench` (Intel Arc, Vulkan, 100 % zoom)
before → after, writing p50: lined paper 0.121 → 0.128, PDF 0.130 → 0.132, app 0.150 → 0.142 ms; dot paper 0.141 →
0.116, PDF 0.158 → 0.122, app 0.167 → 0.139 ms; no full redraws while writing.

## 5. Running stroke: cheap per frame

- Pens: `WetMesh` and `WetLayer` transfer finished segments once, per frame only the stroke end.
- Highlighter: `MarkerLayer` draws the running stroke opaquely into its own layer and lays it over the page with the
  highlighter's opacity. That looks like the merged area (`tessellate_flat`), but costs 0.07 instead of 5.2 ms per frame at
  800 points. The merge now runs only once for the finished stroke.
- Lift-off: the finished stroke goes into the page layer (`ShapeLayer::append_ink`). Because this layer lies pixel for pixel on
  the window, only its area is recomposited, not the whole window (`retained::invalidate(Some(..))`); the page sidebar reports
  the area of its preview. An `invalidate(None)` redraws the whole window and belongs only to real global changes (zoom, page
  change, new textures).
- Since 2026-11-16, highlighters live in a second page layer below PDF text and ink (`Editor::under_layer`). A new highlighter
  stroke is appended there (only its area is redrawn); in return, lifting a highlighter runs the full pass over the page's
  elements once (`paint_finished`), not the short path of the pens. Measure with `KRITZEL_BENCH_PEN=HIGHLIGHTER`.
- Measure new stroke renderings (stroke style, shapes, effects) with `marker_bench`/`write_bench` first.
- Page background (2026-11-12): the core computes paper template patterns once per format (`render::paper_marks`); dot papers
  are cached as a finished mesh (`render::cached_dots`, key including zoom, position and visible area). While writing the view
  is still and every frame takes the finished mesh: "Gepunktet" (dotted) 2.50 → 0.65 ms, "Punktraster" (dot grid) 3.2 ms
  without the cache, 0.84 ms with it (`write_bench`, paper, median writing). Template for measurements:
  `KRITZEL_BENCH_TPL=DOTTED`; background only: `paper_frame_bench` (`paper_picker.rs`).

## 5a. Real pen data for testing

`app_write_bench` replays a real recording with `KRITZEL_BENCH_LOG=trainingsdaten/predict/<recording>.log` (report 20,
133 Hz, real stroke lengths, pauses and hovering), and the highlighter with `KRITZEL_BENCH_PEN=HIGHLIGHTER`.
`KRITZEL_BENCH_CLASSIC=1` measures the classic view instead of the OneNote view (there the bars float over the canvas; the
page sidebar therefore only takes over a new stroke in the frame after lift-off, `Editor::strip`). The recordings are
local-only (see `trainingsdaten/README.md`); use one of your own. Example:

```bash
KRITZEL_BENCH_LOG=trainingsdaten/predict/stift-onenote-alltag-10min-20261105-102309.log KRITZEL_BENCH_FRAMES=8000 \
  cargo test -p kritzel-desktop --release --lib app_write_bench -- --ignored --nocapture
```

## 6. Measure before checking in

2026-12-17: iPad workspace integration onto dev `bee733e`. Windows, Intel Arc 140V
(Vulkan), windowless `app_write_bench`, release without LTO, 16 codegen units,
synthetic input, 12 pages of 600 strokes and an 8 MB attachment; one run per view.
Writing p50: unchanged dev 0.235 ms, integrated Ribbon 0.213 ms, integrated
Workspace 0.173 ms. Lift-off p99: 1.042 / 0.737 / 0.929 ms; no full redraws while
writing. Largest quiet frame: 5.412 / 5.739 / 5.312 ms. The new view reuses shared
commands and respects the selected theme. Device Pencil latency remains unmeasured.

2026-12-17, later: Workspace folded back into the classic view (third layout tile "Werkzeugzeile oben"). Same machine
and build flags, on mains power; the top tool row measured with `KRITZEL_BENCH_TOP_ROW=1`, before and after run
alternately. Writing p50 before 0.216 / 0.223 ms, after 0.219 / 0.224 ms; lift-off p50 0.271 / 0.284 against
0.278 / 0.288 ms; no full redraws while writing. Unchanged: the top tool row runs the same code as before, only
Workspace branches were removed. (On battery the same machine measured about three times slower in every view, so
compare only runs taken under the same power state.)

Windowless benchmarks (CPU of the UI thread; with a software GPU in WSL, GPU times are not meaningful):

```bash
# without LTO, faster to build, results comparable
export CARGO_PROFILE_RELEASE_LTO=false CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16
cargo test -p kritzel-desktop --release --lib write_bench -- --ignored --nocapture --test-threads=1   # editor frame, saving
cargo test -p kritzel-desktop --release --lib app_write_bench -- --ignored --nocapture                # whole app frame
cargo test -p kritzel-desktop --release --lib marker_bench -- --ignored --nocapture                   # running highlighter
cargo test -p kritzel-desktop --release --lib marker_layer_matches -- --ignored --nocapture           # highlighter layer = area
cargo test -p kritzel-desktop --release --lib frame_cost -- --ignored --nocapture                     # GPU per frame (real GPU)
```

Reference values on 2026-11-10 (WSL, i7, software GPU), notebook with 12 pages of 600 strokes and a PDF:

| Measurement | Limit |
|---|---|
| App frame while writing, p50 | below 0.6 ms |
| App frame on lift-off, p99 | below 3 ms (without software GPU) |
| Largest frame in the quiet period after writing | below 10 ms |
| Running highlighter, 800 points | below 0.5 ms |
| Changed share of the window per frame while writing | below 1 % |

Every commit message with changes to the UI or the core contains a line "Tempo: …" (speed): measured (with value),
"unchanged, because …" or "uncritical, because …". Anyone exceeding a limit justifies it there or reworks it. A benchmark
covering a new kind of work goes into `kritzel-desktop/src/render/write_bench.rs`.

## What broke on 2026-11-09/10

| When | Change | Effect | Fixed on 2026-11-10 |
|---|---|---|---|
| 2026-11-09 13:29 | Highlighter crosses itself at equal strength (`tessellate_flat` per frame) | 2–5 ms per frame for long strokes, grows superlinearly; the highlighter only drew in the UI | `MarkerLayer` |
| 2026-11-09 18:06 | Windows starts with Vsync | FIFO queue, older frame on the display, up to one frame more lag | Default again without; setting "Bildwechsel" (frame flip) |
| 2026-11-10 08:57 | Automatic saving every 5 s, synchronous, also on the desktop | 185–560 ms UI thread stall (notebook with PDF), exactly at the next touch-down; stroke stands still, then jumps after | Saving in the background, only after 5 s without input and without the pen nearby, at the latest after 60 s |
| 2026-11-09 22:20 | Page turning saves synchronously | Hang on every page turn with a large notebook | Saving in the background |
| 2026-11-09 15:38 | Sharp PDF text: clip after 160 ms of *view* idleness (real time), rendered even while writing and uploaded as a screen-sized texture, plus all strokes re-prepared | A frame of 11–20 ms in the middle of writing, whole window redrawn (`app_write_bench`: 2 complete redraws); only showed on a fast machine | 2026-11-12: render and insert only 400 ms after the last input without the pen nearby (`Editor::note_input`, `pdf_detail`); the stroke layer stays (it is transparent) |

Measured with `app_write_bench` (UI thread, app frame):

| | 2026-11-08 | before the fix | after |
|---|---:|---:|---:|
| Writing, p50 | 0.34 ms | 0.41 ms | 0.3–0.5 ms (WSL varies) |
| Largest frame in the quiet period after | 1.6 ms | 185 ms | 4.4 ms |
| Saving a notebook with a 20 MB PDF (now in the background) | – | 560 ms in the UI thread | 0 ms in the UI thread |

Not changed: present thread, Wayland reader, raw path and predictor; unchanged since 2026-11-08. Still to be checked on the
device: F12 while writing in a window, tiled and in fullscreen, on Windows and Linux; Mailbox against the black frames in
Windows fullscreen.
