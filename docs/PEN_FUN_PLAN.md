# Plan: pens that are fun

As of 2026-11-12. Wish: writing should be fun. The stroke must **not become slower** in the process
(`docs/stift-latenz/PERFORMANCE_RULES.md`). The legacy Android app is no longer in use; no consideration for its formats. The
new Android app and the desktop share the core and must work.

## Decisions
- Wanted: stroke effects for fountain pen and pencil, new pen icons, sharing pen looks, a pen set menu at the star, more pens.
- Not wanted: pencil wear, mood-based color palettes.
- Open/not asked: sound and haptics, ballpoint skipping, paper types, shadow under the stroke, edge spring, stickers/washi tape.
- Marker: crossings intentionally do not get darker (`render.rs`). No marker blending in scope.
- Pen sets: today there are three (`pen_presets.rs`); new: a menu with any number.

## Part A: stroke effects (core, `kritzel-core/src/ink_style.rs`)
Level off / subtle / strong (factor L = 0 / 1 / 1.8), default subtle, setting "Stifteffekte" (pen effects). File format unchanged.
Computed only from position, pressure, point spacing (speed) and stroke seed (hash of the first coordinates in page points,
zoom-independent).
- Geometry: quads between cross sections (radius r, opacity a), each extended by 0.3 px along the tangent; round caps. Base
  widths (px at 100 %): ballpoint 2.2, fountain pen 3.0, pencil 2.8; r = base × `width_factor` / 2, at least 0.35.
- Fountain pen: `v` = distance to the predecessor, averaged over 3 points, divided by the average distance;
  `flow = clamp(1 − v, −1, 1)`. Radius × (1 + (0.12 if flow > 0, otherwise 0.10) × flow × L); opacity = 1 − L × 0.14 × (1 − flow)
  / 2; ink dot at start and end (3 points each, radius × (1 + 0.15 × L × (1 − e/3))).
- Pencil: `amt = 0.30 × (1 − pressure) + 0.10`; per side (left/right separately) `alpha = clamp(1 − L × amt × noise × 1.6, 0.4, 1)`;
  value noise with smoothstep, correlation ~8 px arc length (better in page points).
- Ballpoint and marker: no effects.
- Change the live stroke (`StrokeStream`/`StrokeTessellator`) and the finished stroke (`stroke_mesh_min`/`centerline`) at the same
  time, otherwise the stroke jumps on pen up. Tests: stream = reference, off = previous result.
- Reference: prototype `claude/stift-entwuerfe/stift-prototyp.html`.

## Part B: new pen icons (`kritzel-desktop/src/pen_art.rs`)
**Design: the project's icon draft (2026-11-12), files in `docs/referenzen/stift-symbole/`.** It replaces an earlier
approximation (40° nib with a body filled in the pen color). Tile and label stay as in the reference image (grey rounded tile
only for the selected pen, label below).
- Look: grid 64 × 64, pen rotated 135° counterclockwise (tip at the bottom left), outline 1.8 px, round corners. **Only the tip
  carries the pen color**, the body is neutral dark (`#1C1C1E`, at small sizes `#222327`), the outline light (`#E8E8EA`). For the
  fountain pen only the upper half of the nib is colored (clipped to the upper half), with a slit stroke and hole. Ballpoint:
  body, cone, round colored tip. Pencil: body with two grooves, cone, colored lead. Marker: body, shoulder, slanted chisel tip in
  the pen color.
- The template is drawn for dark surfaces. There is no template for **light mode**: outline and body come from the theme (light →
  outline almost black, body light; dark → like the template). Because only the tip is colored, a black pen on a dark background
  is readable thanks to the light outline; a tip with too little contrast to the body (below 3:1) gets a thin contrasting edge
  (`symbol_colors(fill, background)` with tests for black on black, white on white, yellow on white, mid grey).
- New pen types (part E) need their own icons in the same style (brush: tip with a tuft of hair, calligraphy nib: flat nib,
  crayon: like the pencil with a thicker lead); request a draft or draw them in the same style.
- Cache per type/color/theme, nothing rebuilt per frame. Tablet: at least 48 dp; when space is short, drop the label first.

## Part C: share pen looks (F03)
`pen_presets.rs`: `export_json` / `import_json` with a version field, field whitelist (k/c/w/name), validation, reject unknown pen
types, at most 16 entries. Desktop via file dialog, tablet via "save as"/system file picker. Update UniFFI.

## Part D: pen set menu at the star
Today: three sets (`Settings.preset_set` 0..2, `presets_json`/`presets1`/`presets2`); star in `editor.rs` (click = next set, three
dots), OneNote view `editor_ribbon.rs` (arrow next to `+`).
- Desktop interaction: left-click on the star opens the menu, mouse wheel/right-click switch. Tablet: long press (~450 ms) opens
  the menu, a short tap switches as today. One menu function for both views.
- Menu: list of all sets (name, up to 5 color dots/mini icons, count), active set marked; per row rename, duplicate, move up/down,
  delete (with confirmation; the last set stays). Footer: new set, from template (school, math, drawing, pastel highlighter,
  presentation), import, export.
- Sidebar: up to 5 sets as dots below the star, otherwise a short name; the menu opens to the side (tablet: as a bottom sheet when
  space is short, open).
- Data: new core module `pen_sets.rs` with `PenSet { id, name, presets }`, a list `penSets` + `activePenSet`; migration on first
  start from the old three keys (they stay, but are no longer written). Limits: 24 sets, 16 pens per set, names ≤ 24 characters.
  Replace all fixed threes (`% 3`, `0..3`, `clamp(0, 2)`); pen actions "favorites forward/back" across all sets; check settings
  sync.

## Part E: more pens
Real new pen types, added everywhere the four known ones are handled (`rg FOUNTAIN`, `rg PENCIL`): `pen_kind`, `width_factor`,
`ink_style`, drawing, icons, gestures, selection, shapes, tests.
First round (only width/opacity per vertex): **brush** `BRUSH` (width 0.05 + 1.9 × pressure^1.1, taper ~12 px, attack ~4 px),
**calligraphy nib** `CALLIGRAPHY` (radius = base × (0.25 + 0.75 × |sin(stroke angle − 40°)|)), **crayon/wax** `CRAYON` (like the
pencil, wider, alpha 0.55–1, opacity 0.9).
Second round only after measurement (needs color per vertex, changes to geometry/WetLayer): gradient pen, glitter, neon (neon only
if the glow does not slow down the stroke).

## Status 2026-11-16
Parts A to C have been built since 2026-11-12. **Part D and part E (first round) were implemented on 2026-11-16**, checked
headless, device acceptance open.
- Part E: `BRUSH`, `CALLIGRAPHY`, `CRAYON` in `ink_geometry::width_factor`, `ink_style` (the shape belongs to the pen and also
  applies with "pen effects: off"), `pen_presets::{pen_kind, PEN_KINDS, EXTRA_KINDS}`, icons in `pen_symbol.rs` and `pen_art.rs`
  (drawn in the style of the template, no separate draft). Classic header bar: fifth pen slot, tapping again chooses the type (since 2026-11-30 one pen button for all pens, its menu
  lists them all).
  OneNote view: pen dialog with seven types. Deviations from the plan: brush taper over the last five points instead of 12 px arc
  length (the live stroke does not know its end; the taper appears on pen up); calligraphy nib with base width 1.4 + 0.4 ×
  pressure.
- Part D: `pen_sets.rs` (`PenSet`, commands, templates, `Settings::pen_set_command`), settings field `penSets`; `presetSet` stays
  the number of the active set. Deviation from the plan: the old three keys stay in effect until the first command from the menu
  takes them over into `penSets` (no silent rewrite at start); a damaged old key prevents the takeover. Menu in
  `editor_pen_sets.rs` for both views. Import/export in the menu apply to the active set (as in the settings).
- Open: part E second round (gradient, glitter, neon), mouse wheel on the star, menu as a bottom sheet on the tablet, mini icons
  instead of color dots in the menu, "favorites forward/back" across set boundaries.

## Order and checks
1. Baseline: `write_bench`, `app_write_bench`, `ink_tests.rs`. 2. Part A. 3. Parts B and C. 4. Part D. 5. Part E first round.
6. Part E second round (optional).
Checks: `cargo fmt && cargo clippy -p kritzel-core -p kritzel-desktop -p kritzel-ffi --all-targets -- -D warnings`,
`cargo test -p kritzel-core`, `cargo test -p kritzel-desktop --lib`, snapshots (`--ignored snapshots`). Commit message with
"Tempo: …" and "Tablet: …". Example notebooks under `claude/beispiele/`, docs in
`docs/PLATFORM_DIFFERENCES.md`.
