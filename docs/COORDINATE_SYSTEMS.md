# Coordinate systems and signals

Plan and design notes (user wish 2026-12-14: "draw into a coordinate system and it is taken over; one coordinate
system instead of several; hand-drawn look; move and change signals by dragging, without pop-ups").

## 1. What was there before

| Piece | Where | Problem |
|---|---|---|
| Function chart (`g` element: x/y, x/y/z, complex plane, Bode) | `kritzel_core::diagram`, `editor_diagram.rs` | Insert asks to record ten digits first (modal), then a modal dialog with number fields; a floating bar with modes ("Ziehen", "Werte", "Glätten") that scans the page every frame; drawn lines are plain ink that only "Glätten" fits afterwards |
| Sine shape | `shapes::sine_points`, shape menu "Sinus" | A wave without axes |
| Wave panel "Welle …" | `editor_geometry.rs`, `kritzel_core::wave` | Numbers in millimetres, typed into a floating panel; no axes, no dragging |
| Curve fit in charts | `diagram_edit::smooth_curves` (lines, parabolas, cubics, sines) | Only on request, result is plain ink again, no parameters kept |
| Charts from tables | `kritzel_core::chart` | Data charts (Excel-like), a different thing; they stay as they are |

## 2. Goal in one sentence

There is **one** coordinate system object. It is inserted with one tap, looks clean or hand-drawn, and whatever is
drawn into it that looks like a signal (Dirac impulse, rectangle, step, triangle, ramp, sawtooth, sine, exponential)
becomes that signal with exact, snapped values, which can then be dragged directly: shift, height, width, period.

## 3. UX

### 3.1 Inserting

- Ribbon › Einfügen › **Koordinatensystem**, the canvas menu (right-click / long press) › Tabellen und Diagramme ›
  **Koordinatensystem**: inserts at once, no dialog, no digit recording. Preset "Signal": t axis −1 … 6, x(t) axis
  −1 … 2, axes through the origin, ticks and numbers, no grid, transparent background, selected right away so its
  handles show. Look follows the shape look setting (Glatt / Handgezeichnet / Skizze). The insert entry is called
  "Koordinatensystem" everywhere; "Diagramm aus Tabelle" stays for data charts.
- Digits are a built-in single-stroke handwriting; digits recorded earlier ("Eigene Ziffern") are still used.
- A selected free wave (sine shape, held wave) gets **In Koordinatensystem**: a coordinate system is built around it
  and the wave becomes a sine signal with round values (period 2, amplitude 1).

### 3.2 Focus instead of selecting first

User wish 2026-12-14: "it should not be handled like a picture that I have to click first; it should notice: he
wants to drag the axis, so let him; he drew over it, so take it over; he is drawing, so show the helper lines".

- **Focus:** the coordinate system under the hovering pen or mouse (on the tablet: the one last pressed in) is in
  focus. Its four axis ends and the handles of the signal nearest to the pointer show faintly. Nothing is selected.
- **Grab right away:** pressing on a faint handle drags it at once: an axis end lengthens or shortens that axis
  (whole steps, a unit keeps its length on the page, signals stay put and periodic ones grow along), a signal's
  height, width, period or "+" handle changes that number (the signal becomes selected while you work on it).
  Pressing anywhere else draws, as on paper; the reach is a little smaller than for a selected object so strokes that
  start near a handle still draw.
- **Helper lines:** while the pen draws into a coordinate system without a grid, and while a handle is dragged, faint
  helper lines at every (half) step show; they go when the pen lifts.
- **Selected** (tap or lasso): full handles, the selection bar with **Koordinatensystem ▾** (template, insert a
  signal, own digits), **Hilfslinien** (grid on/off, one tap) and **Handgezeichnet**; the frame corners scale the
  whole system and its signals exactly. No rotate handle (nothing to turn on axes).
- The old floating diagram bar and its modes are gone.

### 3.3 Drawing signals

- With the pen, draw into the coordinate system as on paper. When the pen lifts, a stroke that clearly is a signal
  becomes one, snapped to half steps (finer when zoomed in), so 1.5 stays 1.5: two undo steps, undo gives the ink
  back. Small strokes (labels such as "T", "1", "x(t)") and anything that is not clearly a signal stay handwriting.
- **Drawing over** a signal of the same color (covering most of it) replaces it: drawing it again is correcting it.
  Another color adds a second signal (x(t) and h(t) in one plot). A small arrow head drawn onto an impulse that has
  one is taken in.
- Recognized: Dirac impulse (vertical line from the axis, with or without arrow head), step, rectangle pulse and
  periodic rectangle (square wave, duty cycle), triangle pulse and triangle wave, sawtooth, ramp, sine/cosine,
  exponential decay. The color, width and pen of the stroke are kept; in a hand-drawn coordinate system the signal is
  hand-drawn too.

### 3.4 Changing a signal: drag, no pop-ups

- A pen tap on a signal (or mouse click, finger tap) selects it; its handles then show in full:
  - drag the line itself: shift in time (t₀) and up/down (offset), snapped;
  - a round handle on top: height / weight / amplitude;
  - a handle on the falling edge (rectangle), base corner (triangle), at 1/e (decay): width or time constant;
  - for a periodic signal a handle on the start of the second period sets **T**; a single pulse shows a faint
    **"+"** with a dashed copy to its right: drag it and the signal becomes periodic;
  - the two ends of the drawn range (small open handles): where the signal starts and ends; a single pulse stays
    whole inside its range.
- While dragging: a value pill ("T = 2", "A = 1,5", "t₀ = 0,5", "τ = 1") and dashed guide lines to the axes.
- Selection bar for a signal: **Signal ▾** (change the kind, keeping position, width, height and period),
  **Periodisch** (one tap), Handgezeichnet, color, width, line style as for every shape.

## 4. Architecture

- `kritzel_core::signal` (new): the signal model in axis units (kind, t₀, width, height, offset, period, range),
  stored on a shape of kind `SIGNAL` under `sig`. Its points `p` are the drawn polyline in page points (what older
  versions draw); impulses add arrow heads through `geom::paths_of`, so screen, PDF, SVG, eraser and the hand-drawn
  look work unchanged. Functions: `paths`, `polyline`, `grips`, `hit` and `dragged` (handles), `follow` (after a
  move or scale: redraw signals on their chart's new axes, or take a signal's own move as a shift), `resync`.
  `kritzel_core::signal_recognition::recognize` turns a stroke into a signal.
- `kritzel_core::diagram`: built-in handwritten digits and axis names, hand-drawn axes (`sk` like shapes' `sketch`),
  the "Signal" preset, `frame_of` (axis mapping for every x/y system, also "axes only").
- `kritzel-desktop/src/editor_signal.rs` (new): focus, recognition on lift (replacing a signal drawn over), tap to
  select, handle dragging with live values and helper lines, axis handles, selection bar buttons, wave → coordinate
  system; `editor_diagram.rs` loses the floating bar and the insert dialog (the "Achsen" dialog for exact values
  stays for now).
- A signal belongs to the coordinate system it lies in (containment, like the chart content today); no ids to keep in
  step when copying.
- Speed: recognition runs only on lift and only when the page has a coordinate system (the coordinate systems and
  their signals are cached per page and change generation, rebuilt once after a change). The focus check per frame
  looks only at that cache (a few charts), never at the page; nothing runs while writing except the helper lines of
  the chart being drawn into (a few dozen line segments). The per-frame page scan of the old diagram bar is gone.
  Signals are ordinary shapes for the page layer cache.

## 5. File format

- Shape `"k": "SIGNAL"`, `"p"`: polyline (page points), `"sig": {"f": "rect", "t0": 0, "w": 1, "a": 1, "y0": 0, "T": 2,
  "from": -1, "to": 6}` (axis units; `T` absent = single, `from`/`to` absent = whole axis). Older versions draw the
  polyline.
- Chart `s`: `"sk": {"seed": n, "rough": r}` (hand-drawn axes), `"xn"`, `"yn"` (axis names). Older versions ignore
  them.

## 6. Order of work

1. Core signal model, paths, grips, drag, tests.
2. Core recognition with synthetic strokes (positive and negative cases).
3. Diagram: built-in digits, axis names, hand-drawn axes, signal preset, frame mapping.
4. Editor: insert without dialog, recognition on lift, tap to select, handles, axis handles, selection bar, resync.
5. Wave → coordinate system, example notebook, translations, docs, measurements.

## 7. Not yet

- Sum and cross-correlation of signals, convolution with a mirrored operand (the earlier signal diagram had them).
- Typing a formula (`x(t) = 2·rect((t−1)/2)`) and showing the formula of a signal; typed values at a handle.
- Axis names edited in place; discrete-time stem plots; the "Achsen" dialog as an in-place panel.

