# Kritzel – architecture guideline

This file is the binding standard for everyone working on Kritzel (humans and AI agents). It defines where each piece of logic
belongs. Anyone who builds or changes a feature reads it first.

Kritzel is written entirely in Rust: one shared core (`kritzel-core`) and one shared UI (`kritzel-desktop`, egui + wgpu) that
runs natively on Windows and Linux, in the browser (WebAssembly) and as the Android app (`kritzel-android`). Earlier Kotlin and
TypeScript apps are retired and not part of this repository; paths such as `Kritzel/app/…` or `kritzel-web/src/…` in comments
are historical references only.

**Current focus:** drawing speed and prediction first, then features, appearance last. New wishes and sources are collected in
[docs/FEATURE_WISHES.md](docs/FEATURE_WISHES.md) and [docs/RESEARCH.md](docs/RESEARCH.md).

## 0. One codebase for all

**One change, effective everywhere.** There is one Kritzel app: core (`kritzel-core`), UI (`kritzel-desktop`, library name
`kritzel_ui`) and thin hosts per platform (native window, browser, Android and experimental iPad). Platform adapters only cover
device events, file/folder access, runtime and window/canvas. Everything else exists exactly once.

## 1. Goals

- **Windows and Linux are never a web app.** No WebView (Tauri, Electron), no browser window. The pen must feel like paper:
  the stroke appears in the same screen frame in which the pen moves.
- **Platforms:** Windows, Linux, Android and experimental iPad, all native, **plus a browser version** for devices without the
  app. The browser version is never the basis of the desktop apps.
- **One core, one UI.** File format, sync, conflicts, geometry and image processing exist exactly **once**, in Rust. In the
  browser the same code runs as WebAssembly.
- **Sync via a normal folder** (Nextcloud client, OneDrive client …). No own server, no web server in the app.
  In addition, direct providers in the shared UI: OneDrive (Graph) and Nextcloud (WebDAV, [docs/NEXTCLOUD.md](docs/NEXTCLOUD.md)),
  both with the same sync rules (`onedrive_host::sync_all`, basic commands per provider).
- Native libraries can link several physical storage locations. `notebook_locations.rs` validates the chosen subfolder name and
  keeps the storage location ID and display name separate from the notebook. The native host resolves paths; the notebook
  format stays v1.
- **Open a PDF next to the notebook.** **Open alongside** shows two tabs on the right: the Kritzel notebooks of the storage
  location and the files of the subject folder (e.g. `Mathe/`) like in a file explorer. Which entries appear, their order, the
  extra line and the breadcrumbs are governed by `kritzel_core::file_browser`. A PDF opens **directly**, without a copy
  (`pdf_overlay::open`). Closed without writing on it, it stays byte-for-byte unchanged. When written on, `pdf_overlay::save`
  appends an incremental update to the same file: per page a stamp annotation with a vector appearance (strokes, markers,
  shapes, typed text in the app's fonts, JPEG/PNG images) that every PDF viewer shows, plus the full
  notebook archive under `/KritzelDoc` in the catalog. On the next open everything comes back editable. Saving again replaces Kritzel's own update as long as it is
  the last one in the file; an emptied notebook restores the original file. Changes made by other programs after Kritzel are
  preserved. Encrypted PDFs are not written. **Take over as notebook** imports the PDF as a standalone notebook into the
  Kritzel subfolder, and the menu of a directly opened PDF saves it together with the notes as a notebook. In the browser,
  which has no file paths, import is the way. **Importing** a PDF as a notebook (`assets::pdf_notebook`) turns handwriting
  stored as `/Ink` annotations (editable Goodnotes export, Acrobat, PDFium, Firefox, Edge) into editable strokes and drops
  exactly those annotations from the background PDF in an appended update (`pdf_ink`), so nothing is drawn twice;
  highlighters are recognized by transparency, by `/IT /InkHighlight` or by multiply blending. Sticky notes and
  highlights with a note become comments and free text boxes (`/FreeText`) editable text boxes the same way
  (`pdf_notes`), which also writes comments back out as PDF notes on export and when saving into an opened PDF. A single page far
  larger than A3 without a paper format (Goodnotes "Infinite Space") becomes an endless notebook instead. Opening a PDF directly
  leaves its annotations untouched.
- **Other apps' formats** (`kritzel_core::interchange`, [docs/FORMATS.md](docs/FORMATS.md)): every foreign format is
  its own module with an `Importer` and/or `Exporter`, registered with one line behind its own Cargo feature. Importers
  write only through `NotebookBuilder`, exporters read the `FlatNotebook` from `flatten`, which converts or leaves out
  what the format cannot hold, as the user chose in "Exportieren als …" (`export_as_dialog.rs`). The import menus,
  the file picker's detection (`interchange::detect`) and the export dialog list the registry, so a new format needs
  no change in the archive, the model or the UI. Import and export run in background jobs.
- **File names.** In linked subject storage locations, notebooks are named after their title (`library::notebook_file_name`,
  e.g. `Serie 3.kritzel`, ` (2)` on a clash), also after renaming. The `_data` folder keeps `<id>.kritzel` names for sync
  compatibility. Can be turned off under Settings › Storage. New subjects get the configurable subfolder `notebookSubfolder`
  (default `00_Kritzel`).
- Reusable snippets live in the same Kritzel subfolder under `_blocks/` (JSON format shared by all hosts). Inserting uses the
  editor's core clipboard.

## 2. Layers and where logic goes

```
┌───────────────────────────────────────────────────────────────┐
│ Hosts (thin)     kritzel-desktop/src/main.rs  Windows/Linux   │
│                  kritzel-desktop/src/web.rs   browser (WASM)  │
│                  kritzel-android/             Android         │
├───────────────────────────────────────────────────────────────┤
│ kritzel-desktop  shared UI kritzel_ui (egui + wgpu): library, │
│                  editor, ribbon, dialogs, settings, pen input,│
│                  wet ink and rendering                        │
├───────────────────────────────────────────────────────────────┤
│ kritzel-core     data model, read/write .kritzel, geometry,   │
│                  selection, shapes, text, PDF, sync rules,    │
│                  3-way merge/conflicts, prediction            │
├───────────────────────────────────────────────────────────────┤
│ kritzel-ffi      UniFFI bindings to Kotlin/Swift helpers       │
│                  (the iPad host uses the shared UI directly)  │
└───────────────────────────────────────────────────────────────┘
```

Rules:

1. **`kritzel-core` knows no UI**: no windows, no pen driver, no platform API. Pure Rust logic only, input/output via bytes and
   structs. That is why it runs everywhere (desktop, browser, Android, tests, command line).
2. **Computation goes into the core.** Format, sync, conflicts, geometry, image processing, recognition and any other rule
   with clear input/output is a function in `kritzel-core` with a test. It is never rebuilt in the UI or in a host.
3. **The UI decides presentation and interaction** (`kritzel-desktop`): it passes events to the core and draws what it
   returns. UI code is written once for all hosts.
4. **Hosts only adapt the platform** (device events, files, runtime, window). Behavior that must differ on a tablet uses
   the relevant `target_os = "android"` or `target_os = "ios"` condition with a comment and is listed in
   [docs/PLATFORM_DIFFERENCES.md](docs/PLATFORM_DIFFERENCES.md). iPad startup, safe areas and Pencil event adaptation
   stay in the host; eraser geometry and setup profiles stay in the shared core. The iPad uses the same views, editor and
   library as every other host. There is no second iPad editor and no iPad-only view.
5. **Hot path** (pen moves → pixels): no file I/O, no JSON, no allocation per point, no waiting for sync. Saving runs in the
   background.

Workflow for a new feature:

1. **Separate logic from UI.** What is computation (format, geometry, rules), what is interaction (buttons, menus)?
2. **Computational part into `kritzel-core`** as a function with clear input/output, no dependency on UI types.
3. **Test in the core** (golden files under `kritzel-core/tests/golden/` and example notebooks under `claude/beispiele/`).
4. **Wire up the UI** in `kritzel-desktop`, in both views (see section 5).
5. Visible features get an example notebook under `claude/beispiele/`.

## 3. File format

- **v1 (today):** `.kritzel` = ZIP with `doc.json`, `pages/<id>.json`, `images/*`, `study.json`, `endless.json`.
  - Unknown fields (in elements, pages, `doc.json`) and unknown files in the ZIP are preserved on save.
  - Page entries can have an optional `title` and `navigationDepth` for the page list. OneNote sections can contain
    multiple endless pages, with canvas settings keyed by page ID in `endless.json`.
  - If `doc.json` / `pages/<id>.json` is missing or broken, the `.bak` file is read.
  - A comment page is an ordinary entry of `doc.json` `pages` with `"attachedTo": "<page id>"` (`page_attach`): it
    belongs to that page by id, not by position, is shown beside it and does not count as a page of its own. Saving,
    sync, merge and copy treat it as a page; older versions show it as an ordinary page.
  - An angle (2026-12-13) is a shape with `"k": "ANGLE"` and three points: the end of the first leg, the vertex and
    the end of the second leg. Its value is the turn from the first leg to the second (`angle_shape`), so reflex and
    straight angles need no extra field; mirroring swaps the legs. Optional `"angleMark": "arc" | "none"` (absent:
    a square at 90°, else an arc), `"angleLabel": false` and `"angleDashed": true` (dashes in the arc). A newly drawn angle
    stores both legs with the mark and value hidden. The shared UI previews the annotation while holding and offers to store
    it for two seconds after lift-off. Older versions draw it as an open polyline: both legs, without mark and value.
  - Hand-drawn shapes (2026-12-13): a shape with `"sketch": {"seed": n, "rough": r}` is drawn as if by hand (`sketch`,
    rough.js method, `r` 1 hand-drawn, 2 sketchy; optional `"fill": "cross" | "solid"`, absent = hatched); its points
    stay clean for editing. Older versions draw it clean.
  - Page template `BLUEPRINT` (2026-12-13): a white grid on the page's paper color (blue when chosen on white).
    Older versions show blank paper in that color.
  - Signals in coordinate systems (2026-12-14, `docs/COORDINATE_SYSTEMS.md`): a shape with `"k": "SIGNAL"` whose `p`
    is the drawn polyline (page points) and whose `"sig": {"f", "t0", "w", "a", "y0", "T", "from", "to"}` holds the
    signal in axis units (`f`: rect, dirac, step, tri, sine, saw, ramp, line, exp; `T` absent = once; `from`/`to`
    absent = whole axis). It belongs to the chart (`g`) it lies in, by position. Older versions draw the polyline
    (impulses as lines without heads). A chart's `s` may hold `"sk": {"seed", "rough"}` (hand-drawn axes) and `"xn"`,
    `"yn"` (axis names); older versions ignore them.
    A plotted equation uses `sig.f = "eq"` with the source in the shape's `expr` string. Optional `breaks` lists
    point indices where a new visible run starts after clipping. `phaseAnchor` stores a pinned time in axis units.
    Older readers can display the sampled polyline but may join separate runs. The shape's normal color, width
    and dash fields apply to signals too. The settings `chartSuggestions` and `angleSuggestions` default to true.
    Signals in a Bode chart (2026-12-17, logarithmic x axis) store x in decades (the exponent, like the chart's own
    `min`/`max`); Bode plots made by "Umwandeln" are two charts with one `sampled` curve each. Older versions draw
    the polyline. A chart's `s` may hold `"tf"`, a typed transfer function such as `1/(s+1)` (2026-12-17); its
    poles and zeros are also in `poles`/`zeros`, so older versions show the pole-zero plot without the formula.
    `"fp"`, `"fpa"`, `"fph"` describe the chart's formula box (shown, position, rows kept visible). A filled area
    between curves is a bucket fill `POLY` with `"area": {"chart", "a", "b", "up", "lo", "A"}`
    (`docs/COORDINATE_SYSTEMS.md` 3.8); older versions draw the filled polygon.
    Computed `sampled` curves (2026-12-18) may run in any direction (phasors, Nyquist curves) and carry `"arrow"`
    (`true` = head at the end, `"mid"` = halfway) and `"rows"` (`[[word, formula], …]`, further formula box rows; the
    word is German UI text the app translates). Older versions draw the curve without head and rows.
    A time or function chart may have a π axis (`xp`) when its x name is `ωt`, `x`, `φ` or `θ` (2026-12-18, a drawn
    wave over ωt or y = sin(x)); older versions read such a chart as a normalized spectrum but draw it the same.
    Linked sampling and Fourier results (2026-12-20) optionally store a shared result id in `s.ln.group` and a
    numeric `s.ln.param` (sampling interval in axis units or partial sum order). Without these keys each chart
    uses its original automatic settings. Old readers show the stored curves until they recompute the result.
    New Bode pairs share a group for measured points. The optional `s.study` holds measurements, a time
    bracket and the star/delta connection. XYZ diagrams may carry `s.integral3d` with the model, shape,
    bounds, camera, guides and orientation. Older readers show plain XYZ axes. The shared diagram builder
    projects the model into cached strokes. Optional `s.region3d` stores a height expression and contours
    in axis coordinates alongside `integral3d`. A spherical view retains the planar region without applying
    it. Older readers fall back to the stored sector model. Linked `sum`, `slide`, `linear` and `hold` results store their curves
    like other transforms. A slide uses `s.ln.param` for the signed shift.
    Time axes may be named `t/ms` or `t/s`.
  - Native hosts read the ZIP index via seekable streams. Metadata and previews have targeted read paths. A new ZIP is
    written completely next to the target and then swapped in atomically.
- **v2 (planned):** strokes in binary (instead of JSON number lists), changes as an appended log instead of rewriting the whole
  file. Goal: fast saving, small files, merge without a conflict copy. v1 stays readable.
- The format is the interface between all hosts and devices. Every change is recorded here.

## 4. Conflicts

Conflicts are resolved **per element**, not per file:

- Base = last common state, plus "mine" and "theirs" (e.g. laptop and tablet).
- Changed on one side only → take it. Changed identically on both sides → take it.
- Changed differently on both sides, or deleted on one side and changed on the other → **conflict**.
- The core returns a merged notebook **and** a conflict list (page, element ID, kind, both versions).
  The UI marks these elements directly on the page and lets the user choose: mine / theirs / keep both.
- A conflict copy of the whole file is only the emergency fallback (e.g. `doc.json` unreadable).

## 5. User interface

- **Two views; a new installation starts in the Ribbon view** (existing settings keep their view). The OneNote view: header bar with pill tabs for notebooks and user-defined tab groups of the
  active storage location, the fixed subject folder switcher on the left, at the same height as the window buttons. Below it
  a ribbon with the sections Draw, Insert, Page, Learn (`notebook_tabs.rs`, `editor_ribbon.rs`, prototype in
  `docs/referenzen/Wunschlayout_Mocku_zum_testen/`). Every action has one unique place there; the available actions depend on
  the notebook mode. The **classic view** keeps the compact floating bars (tablet-style layout). Wire every feature into
  **both** views and show what is still missing greyed out. The Ribbon view can replace horizontal notebook tabs with a section tree
  and page list. Both use the same library folders and notebook files. The browser draws the header inside the app.
- **Top tool row** ("Werkzeugzeile oben", stored as `goodnotesStyle`) is a variant of the classic view, not a third view:
  the tool row sits under the header bar and pen, marker and eraser get a second row with presets and colors
  (`editor_tool_row.rs`). It is the third tile under Settings › Darstellung › Anordnung and the second quick setup
  profile. It uses the same header bar, library and settings as the classic view. No further views or parallel UIs
  (see `AGENTS.md`, "One app, not one per developer").
- **Own title bar (Windows, Linux):** the window has no system frame; `title_bar.rs` draws the Kritzel logo (back to the
  library), the tabs and minimize/maximize/close in one row, empty space moves the window, the edges resize it. The OneNote
  view shows all notebooks of the folder as tabs, the classic view only the opened ones with × and `+` (`classic_tabs.rs`,
  like Goodnotes; kept in `openTabs`). "Systemrahmen verwenden" (Settings › Darstellung) brings the system frame back, the
  classic tabs then get their own row. Android and the browser have no window frame and no classic tabs yet.
- **One look:** menus, dialogs and controls come from shared helpers, never from egui's default widgets: app menus
  (`theme::AppMenu`, `pointer::menu_frame`, `menu_row`, `menu_choice`, `menu_toggle`), card dialogs (`material::card`,
  `card_title`, `card_buttons`) and basic controls (`widgets.rs`: chips, pill buttons, icon buttons, dropdown, switch row,
  text field). Which helper fits which need, and what counts as the old look, is in [docs/UI_STYLE.md](docs/UI_STYLE.md);
  `kritzel-desktop/tests/ui_style.rs` keeps egui default widgets from growing back.
- **Icons:** `kritzel-desktop/src/icons_gen.rs` (originally generated by `kritzel-desktop/tools/gen-icons.ts`, since extended
  by hand) and `icons_local.rs`. Font: Inter in fixed weights 400/500/600/700, Caveat and Noto Serif for handwriting/serif
  text (`kritzel-desktop/assets/`).
- **Toolkit: egui + wgpu** (pure Rust, draws via the GPU: Vulkan/DirectX 12/Metal, WebGPU/WebGL in the browser). Runs on
  Windows, Linux, macOS, Android and in the browser from the same code; iOS is possible but less proven. GTK4 is ruled out
  (no Android, no iPhone, no browser).
- **Pen input:** on Windows the winit `WM_POINTER` path including pressure (a subclass adds device type, pen button and the
  eraser end); the `octotablet` COM driver is not initialized there because of its panicking error path. On Linux `octotablet`
  (vendored, `kritzel-desktop/vendor/octotablet`) reads Wayland tablets, with winit as fallback, plus an optional direct hidraw
  path. Android uses `MotionEvent` via the vendored winit. F12 shows backend, pressure and measurements; usage and error log:
  [kritzel-desktop/README.md](kritzel-desktop/README.md).
- **The canvas is drawn by Kritzel itself** via wgpu (present thread, wet ink layer); egui only provides ribbon, sidebars and
  dialogs. That keeps the most important part (the pen) independent of the toolkit.

## 6. Building

| What | Command | Requires |
|---|---|---|
| Test the core | `cargo test -p kritzel-core` | Rust |
| Desktop app | `cargo run --release -p kritzel-desktop` | Rust |
| Browser host (shared UI as WASM) | `node kritzel-desktop/web/build.mjs`, see `kritzel-desktop/web/README.md` | Rust with `wasm32-unknown-unknown`, `wasm-bindgen-cli` in the version from `kritzel-desktop/Cargo.toml` |
| Android app (APK) | `bash kritzel-android/build-apk.sh` (fast: `FAST=1`) | Android SDK/NDK, see [docs/ANDROID.md](docs/ANDROID.md) |
| Regenerate Kotlin/Swift bindings | see `kritzel-ffi/README.md` | Rust |

## 7. Speed

For all layers: the stroke must appear under the pen as fast as possible, on Windows and Linux. The binding rules with
measurements and limits are in [docs/stift-latenz/PERFORMANCE_RULES.md](docs/stift-latenz/PERFORMANCE_RULES.md). In short: the
UI thread never blocks (files, PDFs, network in threads), core functions that run per frame or on pen up only work on what is
new or on a spatially filtered subset, no vsync by default, no busy loops. Core functions the editor calls within a frame get a
benchmark or a timing note in their comment.

## 8. Code rules

- Rust stable; `cargo fmt`, `cargo clippy -- -D warnings`, `cargo test` must pass.
- Comments and identifiers in English. User-facing texts and error messages are written in German in the code and shown in
  the language of the setting "Sprache · Language" (default: the system language). The German text is the key; every other
  language is a catalog `kritzel-desktop/i18n/<code>.tsv` plus a row in `LANGUAGES` (`kritzel-desktop/src/i18n.rs`); what a
  catalog lacks falls back to English. Every place that shows text passes it through `i18n::t`/`tr`/`tx`/`trs`, texts with
  a count through `i18n::plural` (plural forms per language); notebook content (titles, text boxes, cells) never does. New
  texts get an English line: `python3 -I tools/i18n/extract.py` lists the missing ones (`--lang fr` for another catalog).
  Numbers and dates shown to the user go through `kritzel_core::locale` (`decimal`, `date`), set per language
  (`0,5`/`03.11.2025` in German, `0.5`/`3 Nov 2025` in English); files, formulas and file names never depend on the
  language. Adding a language: `kritzel-desktop/i18n/README.md`.
- No `unwrap()` on data from files; errors as `Result` with an understandable message.
- Every core feature gets a test that pins its behavior.
- No core dependency that requires a platform (no GTK, no Android, no mandatory file system: I/O via `&[u8]`).

## Appendix A: Why a shared Rust core?

Kritzel started as two apps with two codebases (Kotlin on Android, TypeScript in the browser or in Tauri). Both had to
implement the same file format, sync rules and features exactly alike, and deviations only showed up as sync errors between
tablet and PC. On the PC the WebView was too slow for the pen (a prototype measured only about 37–44 frames/s at 20,000
strokes, with outliers above 80 ms per frame), saving ran on the drawing thread, and conflicts could only be handled per file.

| Before | With the Rust core and UI |
|---|---|
| Format logic in Kotlin **and** TypeScript | once in Rust, used by every host |
| PC app = WebView | native desktop app (pen direct, without a browser); browser version in addition, same code as WebAssembly |
| Conflict copy of the whole file | 3-way merge **per element**, conflicts are marked on the page |
| Tests separate per app | one test suite for format and rules |
| Sync only via folder/OneDrive | sync layer in the core, providers interchangeable (Nextcloud/WebDAV, OneDrive, …) |

## Appendix B: Even marker strokes (`kritzel-core/src/marker.rs`)

The native renderer used to draw full circles as end caps over the transparent stroke mesh. As a result, opacity rose from
89/255 to about 0.576 without any real overpainting. Identical stationary points could create two caps at the same place. The
separately drawn prediction additionally overlapped the live end cap.

`kritzel-core/src/marker.rs` builds one connected mesh with shared cross sections, half-round caps that only reach outward, and
closed loops without end caps. Directly consecutive identical points are merged. The app uses this for saved and live marker
strokes; the prediction tip is part of the same mesh with a fading opacity.

Real overpainting is preserved: different strokes as well as spatial crossings and backtracks of the same movement can
increase saturation. Adjacent connecting segments should not.

Checks: opacity at caps and body, short strokes, stationary points, normal curves, closed circles, prediction transition, real
crossing/backtrack, and invalid/extreme coordinates without invalid GPU points.
