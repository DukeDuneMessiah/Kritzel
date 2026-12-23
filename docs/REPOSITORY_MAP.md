# Repository map and feature preservation

Updated on 2026-12-17 while integrating the iPad workspace onto `dev` at `bee733e`.
This is a navigation and regression guide. The binding architecture and performance
rules remain in [ARCHITECTURE.md](../ARCHITECTURE.md) and
[PERFORMANCE_RULES.md](stift-latenz/PERFORMANCE_RULES.md).
Recheck branch tips and affected code before using this dated inventory.

The subsequent [quick setup guide](QUICK_SETUP.md) documents profile mappings,
first-run migration and validation for the shared onboarding UI.

## Branch baseline

| Reference | Reviewed tip | Meaning |
|---|---|---|
| `origin/main` | `fd8b26a` | Published v0.7.0 baseline |
| `origin/dev` | `bee733e` | Themes, coordinate systems, signal transforms and canvas search |
| iPad workspace | `6052bc9` before rebase | Squashed iPad host, workspace, setup and standard eraser, rebased onto dev |

These remote tips were checked with Git and the authenticated GitHub CLI.
The review covers the public history available here, starting with `e1240c1`
(initial public release, 2026-11-17). Earlier development is described by documents
and comments. It is not recoverable from this public history alone.

The integration retains dev's themes, coordinate systems, signal transforms and
canvas search. The workspace uses existing library and editor commands; eraser
geometry and profile settings stay in the core. Theme selection applies to the
workspace too, and eraser preferences use the shared settings controls.
The feature branch is retired after integration; ongoing work belongs on dev.
Later the same day the separate Workspace view was folded back into the classic view (third layout tile
"Werkzeugzeile oben"); see the follow-up in the [iPad integration review](IPAD_INTEGRATION_REVIEW.md).

## Runtime and ownership

| Layer | Entry points and important files | Responsibility |
|---|---|---|
| Shared core | `kritzel-core/src/lib.rs`, `model.rs`, `archive.rs`, `storage.rs` | Document rules, geometry, archive compatibility, native streaming storage |
| Shared app | `kritzel-desktop/src/lib.rs` | App state, active documents, configuration, jobs, autosave, host entry points |
| Editor | `editor.rs` and `editor_*.rs` | Canvas interaction, tools, page history, side panes, Ribbon and classic controls |
| Library | `library.rs`, `library_*.rs`, `locations_ui.rs` | Notebooks, subjects, folders, recent items, import and storage selection |
| Platform I/O | `host.rs`, `dialoge.rs`, `dialoge_ios.rs`, `web.rs`, `folder_mirror.rs` | System file access, dialogs and browser storage |
| Windows/Linux | `src/main.rs`, `run_native` in `src/lib.rs` | Native window host and platform input/render integration |
| Android | `kritzel-android/src/lib.rs`, Java helper, `build-apk.sh` | NativeActivity launcher, SAF, system clipboard/sharing and widgets |
| iPad | iOS `run_native`, `src/ios.rs`, `kritzel-ios/Info.plist`, `codemagic.yaml` | UIKit launch, sandbox, safe areas, Pencil/widget input, unsigned IPA |
| UniFFI | `kritzel-ffi/src`, `bindings`, `tools/generate-bindings.py` | Core interfaces for Kotlin/Swift helpers |

New document rules belong in the core and new shared interaction belongs in the
existing UI. Platform-specific event/file/runtime adaptation belongs in the host.
The iPad app uses the Rust UI directly. Adding another UI through Swift bindings
would duplicate the existing editor.

## Feature map

| Feature family | Main code | Behavior to retain |
|---|---|---|
| Archive compatibility | core `archive`, `model`, `storage`, `sidecar` | v1 ZIP, unknown fields/elements/files, attachments, backup fallback, complete replacement on save |
| Writing and prediction | UI `pen`, `ink`, `editor_input`, `render`; core `ink_geometry`, `ink_input`, `predict` | Pressure, stroke ends, cancellation, palm separation, one predictor, no saved prediction tail |
| Tools and presets | core `pen_presets`, `pen_sets`, `pen_shortcuts`, `tool_bar`; UI `editor_presets`, `editor_pen_actions`, `editor_pen_wheel` | Per-pen widths/styles/colors, hold restoration, favorites, learned bindings |
| Views and navigation | `notebook_tabs`, `classic_tabs`, `notebook_navigation`, `editor_ribbon`, `editor_tool_row` | Both Ribbon and classic access, tabs/groups, page/section navigation, remembered view |
| Page modes and history | core `endless`, `scroll_view`, `history`; UI `editor_page_history`, `editor_view`, `editor_scroll`, `editor_zoom` | Paper/scroll/endless/OneNote modes, undo across pages, per-document view state |
| Selection and geometry | core `selection`, `shapes`, `shape_hold`, `snap`, `ruler`, `scribble_erase`; UI `editor_sel_bar`, `editor_tools` | Lasso rules, shape handles, draw-and-hold, eraser filters, snapping, undo |
| PDF | core `pdf_ink`, `pdf_notes`, `pdf_overlay`, `pdf_text` (typed text in the app's fonts), `pdf_export`; UI `editor_pdf_select`, `editor_split`, `pdf_export` | Editable imported ink/text, original backgrounds, direct-PDF save, alongside state per notebook, reading locks |
| Comments and study | core `comments`, `page_attach`, `study`, `cover_tools`; UI `editor_comments`, `editor_study` | Anchored comments, attached pages, comment tools/palettes, tape and reveal state |
| Text and Markdown | core `text`, `markdown_*`; UI `editor_text_*`, `markdown`, `markdown_app`, `editor_note_card` | Rich text, standalone notes, linked cards, external-change protection, formatting and footnotes |
| Tables and diagrams | core `linked_table`, `chart`, `diagram`, `schematic`; UI `editor_table*`, `editor_chart`, `editor_diagram`, `editor_wires` | Linked XLSX/CSV, formulas, chart data, circuit symbols, wire connections |
| Coordinate systems and signals | core `signal`, `signal_domain`, `signal_transform`, `signal_recognition`, `signal_region`, `signal_hatch`, `area_mark`, `integrand`, `transfer`, `chart_grips`, `chart_link`, `chart_proposal`, `phasor`, `control`, `correspondence`, `convolution`, `fourier_series`, `sampling`, `root_locus`; UI `editor_signal`, `editor_chart_menus` | Draw-to-signal recognition, chart offer for plain ink (wave, axis cross, both together), live links from a derived chart to its source, first tap selects the chart and the second a curve, pen grips (move, resize, axis ends), picture menus, proposals in the bar, the wave's axis question, transforms beside the chart (spectrum, Bode, phasors and H(jω), Nyquist with margins, step response, closed loop), formula box with Laplace/Fourier/z pairs and −3 dB marks, units through the transforms (`t/ms` → `f/kHz`), Bode margins, root locus, convolution and correlation, Fourier series, sampling with aliasing; nothing per frame beyond the cached charts (`docs/COORDINATE_SYSTEMS.md`) |
| Interchange | core `interchange`, `onenote`; UI `folder_import`, `export_as_dialog` | Shared registry/builder/flattening, import reports, Xournal/Excalidraw/InkML/Goodnotes/PDF/OneNote paths, SVG/PNG/PDF exports |
| Sync and history | core `sync_*`, `merge`, `conflict`, `git_store`, `changes`; UI `onedrive_host`, `nextcloud_*`, `git_*`, `versions_ui` | Per-element merge, conflict copies, deletion state, provider separation, backups, Git version comparisons |
| Settings and language | core `settings`, `locale`; UI `settings_ui`, `i18n`, language TSVs | Unknown settings, existing defaults and migrations, local/account fields, translated strings, shared control style |

Some entries are intentionally platform-specific. A shared module existing in a
build does not establish that its required system integration works on that device.

## Historical regressions worth checking

| History | Existing behavior or fix | Where to check |
|---|---|---|
| `c1dd650` | Lost-stroke correction, drag/tab behavior | `editor_gestures.rs`, `editor_input.rs`, `pen.rs` |
| `feb8ea6` | Silent pen no longer blocks input indefinitely, fullscreen fixes | `pen.rs`, `editor_view.rs`, shortcut timing |
| `1149cdc` | Deleted notebooks stay deleted and source PDFs travel during sync | core sync and UI provider tests |
| `4e82a56` | OneNote section pages and navigation preserved | import, section/page sidebar and archive tests |
| `e598c3e` | Markdown files/cards and common New menu | Markdown external-change tests and menu entry points |
| v0.4.3 / v0.5.0 | Palm rejection, patterned ink stability, cross-page undo | editor pointer/presets/history and marker tests |
| `e31b18f` | PDF alongside belongs to its notebook, reading locks and Ribbon clicks | `editor_split.rs`, navigation and toolbar tests |
| v0.6.0 | Git storage, change view, merge/conflict workflows | Git core/host, `versions_ui.rs`, `editor_changes.rs` |
| `6aa1550` / `9f85283` | Full drawable coordinates, explicit Pencil identity and widget pointer takeover | iOS host, vendored winit, `src/ios.rs` tests and device checks |

The performance documents record failures caused by UI-thread saving, extra
per-frame work, changed presentation settings and altered predictors. Treat
their measured constraints as part of the existing behavior.

## Platform adaptations and unfinished work

- The workspace patches `winit`, `egui-wgpu`, `octotablet` and `hayro`.
  Dependency updates need an audit of the existing changes. Preserve Android
  input/lifecycle/IME patches, Windows caption/input integration, Wayland tablet
  serial/protocol behavior, late-ink rendering and hayro region rendering.
- iPad uses Xcode 26.2 for the legacy UIKit lifecycle. A passing compiler check
  does not establish correct UIKit behavior or measured pen latency.
- iPad file dialogs currently return cancellation. Native document picking,
  external folder permissions, sharing and clipboard integration are incomplete.
- Many touch sizes, menus, keyboard handling and lifecycle branches are still
  Android-only. Extending a tablet layout to iPad requires inspecting each branch.
  JNI, Android widgets and back-button logic remain Android-specific.
- iOS currently compiles some desktop-only integrations, including system Git
  and subprocess-based open helpers. Their system dependencies need adaptation
  before exposing those features as usable on iPad.
- App backgrounding and save completion need device acceptance on iPad.
- `APPLE_PLATFORMS.md` is a plan and `PRODUCT_PLAN.md` includes historical
  two-codebase/Tauri proposals. Several READMEs still call Android/iOS future work.
  Use current code, branch history and `PLATFORM_DIFFERENCES.md` to establish status.

## Regression evidence and checks

The source inventory contains 885 core, 850 shared-UI and 16 FFI `#[test]`
annotations at the reviewed tip. These are static counts, not executed test totals.
Examples and golden files under `claude/beispiele` and `kritzel-core/tests`
provide compatibility cases.

| Change area | Existing checks to inspect/run |
|---|---|
| File/model/settings | core `format`, `storage`, `settings`, `sidecars`, archive tests; unknown-data round trips |
| Input/gestures | `pen.rs`, `editor_input`, `editor_pointer`, `editor_object_touch`, `editor_gestures`; real device reproduction |
| Rendering/latency | retained/wet GPU tests, `write_bench`, `app_write_bench`, platform recordings |
| Shared controls | `cargo test -p kritzel-desktop --test ui_style`; both Ribbon and classic entry points |
| Browser | locked WASM build, `kritzel-desktop/web` smoke tests and folder write behavior |
| FFI | `cargo test -p kritzel-ffi`; regenerate bindings after interface/doc-comment changes |
| Android | native target build, SAF/IME/back/lifecycle checks, stable signing key for updates |
| iPad | Codemagic build, existing headless iOS tests, fullscreen/windowed touch/Pencil and save/reopen on device |

The current core workflow runs core tests and Clippy for core/FFI on Windows/Linux.
It has no explicit `cargo test -p kritzel-ffi` step. The desktop workflow tests
Windows/Linux. The GitHub iOS workflow checks compilation; Codemagic packages the
device IPA. Neither substitutes for iPad device tests.

For each future change, first identify its existing entry points and preservation
tests, then make the smallest compatible change. Verify old documents/settings
and the affected platform paths as well as the newly requested behavior.
Record unverified device behavior explicitly.

This review inventoried source modules, test declarations, documents and history,
and traced critical storage, settings, input, UI, import/export and sync paths.
Full project test execution remains blocked in this environment by the missing
offline `i_overlay` dependency. The iOS adapter's four isolated headless egui
tests have passed locally. Whole-app and device acceptance remain separate checks.
