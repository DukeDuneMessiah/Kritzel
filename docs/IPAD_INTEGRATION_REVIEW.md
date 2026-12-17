# iPad workspace integration review

Integration base: `dev` at `bee733e` (2026-12-17). The existing iPad workspace
commit `6052bc9` was rebased onto this base and consolidated with the integration
corrections. No history from the older fork was imported.

## Ownership and reuse

- The UIKit entry point, sandbox paths, safe-area adaptation and Pencil identity
  stay in the thin host. There is one Rust editor and one library for all hosts.
- Standard eraser geometry and setup profiles live in `kritzel-core`; the shared
  UI calls these rules. Standard, precision and whole-stroke modes share the same
  eraser session, filtering and undo machinery.
- Workspace library cards reuse the existing preview, sorting, selection, stack,
  context-menu and file operations. Archive, quick notes, storage selection and
  cloud/sync actions remain reachable through the shared commands.
- Workspace controls use the shared widget and scrolling helpers. iPad controls
  get the same 44-point minimum row targets as Android.

## Preferences and compatibility

- Ribbon, classic and Workspace remain selectable in Appearance. The workspace
  toolbar style, library layout, page navigation, pen presets, pen-only drawing,
  eraser mode, radius and filters use the existing preferences.
- Switching Workspace on/off preserves its layout-specific choices separately.
  Global language, theme and prediction choices remain unchanged. Existing
  configuration and unknown fields survive loading and saving.
- The new header, tool row and tape controls follow the chosen theme in both
  light and dark mode. Duplicate eraser preferences were removed from General.
- The stored `goodnotesView`, `goodnotesStyle` and legacy pixel-eraser setting
  remain compatible. The user-facing view is named Workspace.
- Quick setup changes a draft and only saves after confirmation. Existing
  installations keep their preferences; fresh installs start with the Ribbon
  profile offered by the shared setup guide.

## Hygiene

- Only the original `DukeDuneMessiah/Kritzel` repository is a remote. The integration
  uses the contributor's GitHub login and anonymous noreply identity.
- The tracked training directory and its public history contain only READMEs and
  empty `.gitkeep` files. Raw recordings, session files and corpus manifests are
  ignored. The recording script's old publishing option was removed.
- The eraser example contains no personal absolute paths. No raw recordings,
  private folders, build output or recovery files belong to the integration.
- UI tests are prevented from synchronizing the source checkout through the app's
  Git storage adapter. A regression test checks refusal before any Git mutation;
  Git storage integration tests still use isolated temporary repositories.
- Development and iPad build instructions now use `dev`. The iOS compilation
  workflow runs for changes on `dev`/`main` and pull requests targeting `dev`.

## Validation

- `cargo fmt --all -- --check`: passed.
- `cargo clippy --locked -p kritzel-core -p kritzel-ffi -p kritzel-desktop --all-targets -- -D warnings`: passed.
  Existing dependency/manifest warnings remain outside the workspace lint result.
- `cargo test --locked -p kritzel-core -p kritzel-ffi -p kritzel-desktop --quiet`:
  1,864 passed, zero failed, 180 intentionally ignored across 29 suites, including
  UI/scrolling guards and the Git-storage integration tests.
- Regression checks cover profile persistence, unchanged global theme preferences,
  every header theme in light/dark mode, archive/quick-note navigation, source
  checkout sync refusal, safe areas and Pencil input. The existing Windows subject
  switch test now compares canonical paths rather than short/long path spellings.
- The recorder rejects the removed `--publish` argument before starting any work.
  Training paths are ignored; the eraser example has no personal absolute paths.
- Writing performance is measured against the unchanged dev base with the
  windowless release benchmark, LTO disabled and 16 codegen units, using its
  default synthetic input, 12 pages of 600 strokes and an 8 MB attachment.

Windows, Intel Arc 140V, Vulkan; one run per configuration, UI thread including
tessellation (milliseconds):

| Configuration | Writing p50 | Lift-off p99 | Largest quiet frame | Full redraws while writing |
|---|---:|---:|---:|---:|
| Unchanged dev | 0.235 | 1.042 | 5.412 | 0 |
| Integrated Ribbon | 0.213 | 0.737 | 5.739 | 0 |
| Integrated Workspace | 0.173 | 0.929 | 5.312 | 0 |

These runs show no writing-time regression and remain within the documented
budgets. They measure synthetic app-frame work, not physical pen-to-display
latency. No private recording corpus was available in the fresh public clone.

## Remaining iPad limitations

The UIKit file picker and system clipboard integration remain unimplemented.
Picker requests cancel rather than inventing paths or reporting successful
exports. The app uses local sandbox storage. Codemagic packages an unsigned IPA
with Xcode 26.2; the GitHub workflow checks compilation only. UIScene adoption is
still needed before moving the legacy winit host to SDK 27.

Headless tests cover safe-area layout, zoomed hit targets, Pencil identity and
widget takeover with a resting finger. Actual iPad pressure, drawing latency,
rotation behavior, signing and update data retention still require device
verification. These limitations are not covered by the Windows checks.

## Follow-up 2026-12-17: Workspace folded into the classic view

After talking with the contributor, the separate Workspace view was removed again; the project keeps one header bar,
one tool row and one library (`AGENTS.md`, "One app, not one per developer"). Its place in Settings › Darstellung ›
Anordnung is now the third tile "Werkzeugzeile oben": the classic view with the tool row at the top
(`goodnotesStyle`), which replaces the former switch of that name. The quick setup's second profile selects it.

Kept: the iPad host, safe areas and Pencil routing, 44-point targets, the three eraser modes (standard, precision,
stroke) in every view, the live refresh of erased shapes, quick setup, and the hygiene fixes. Removed: the Workspace
header bar, its document library, its tool row variant, the greyed-out entries for features that do not exist yet,
the per-view copy of the settings (`inactiveViewOptions`) and the paper copying for new notebooks (wanted later as a
general setting, `docs/FEATURE_WISHES.md`). Stored settings with `goodnotesView` on open in the top tool row variant
(`Settings::migrate_removed_views`).
