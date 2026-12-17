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
- **Selected** (tap or lasso): full handles, modernized **Achsen & Darstellung** card (`material::card`), and an
  **adaptive selection bar**:
  - Standard Signal / Function chart: type dropdown (`Signal ▾`), `f(x)` equation editor, `→ Spektrum` (when signals
    are present), and a 1-tap `Zahlen` toggle to hide/show x-axis numbers.
  - Unit Circle (`Einheitskreis`, z-plane for LTI systems): `+ Pol ×`, `+ Nullstelle ○`, `→ h[k]` (impulse response),
    `→ |H(Ω)|` (frequency response on `−π…π`), and a live `Stabil`/`Instabil` indicator.
  - Spectrum (`−π…π` or free `f`): `f(x)`, `→ Zeitbereich` (inverse Fourier / inverse DTFT), and `Zahlen`.
  - Rarely used tools (`Werte ablesen`, `Linien glätten`, `Kurve ziehen`, `Eigene Ziffern …`) live in the `⋮` More menu
    (and `Eigene Ziffern` is also under *Einstellungen › Schreiben und Radieren › Koordinatensysteme*).
- The old floating diagram bar and its modes are gone.

### 3.3 Drawing signals, area hatching, poles/zeros and custom ticks

- With the pen, draw into the coordinate system as on paper. When the pen lifts, a stroke that clearly is a signal
  becomes one, snapped to half steps (finer when zoomed in), so 1.5 stays 1.5: two undo steps, undo gives the ink
  back. Small strokes (labels such as "T", "1", "x(t)") and anything that is not clearly a signal stay handwriting.
- **Area hatching & fill:** drawing 2+ short diagonal strokes (`///`) or a zig-zag scribble strictly between an
  existing signal curve and the x-axis (`y = 0`) converts those strokes into clean 45° clipped diagonal hatching
  (two undo steps). Selected signals also have a 1-tap **Fläche** toggle (`Keine` → `Schraffiert` → `Gefüllt`) with
  a live integral readout `∫ = …`.
- **Unit circle poles & zeros:** inside a `unit_circle` chart, drawing a small `×` adds a pole and drawing a small `○`
  adds a zero (snapped to axes, unit circle, or 0.05 grid). Existing poles and zeros can be dragged interactively
  (conjugate pairs move symmetrically) with a live `|z|, ∠, Stabil/Instabil` pill.
- **Custom symbolic axis marks:** when numeric x-axis labels are hidden (`Zahlen` off), drawing a short vertical tick
  crossing the x-axis snaps a clean tick mark; symbolic labels (`-fc, 0, fc, fs/2, fs`) can also be entered in the
  **Achsen & Darstellung** card.
- **Automatic mathematical formulas:** every drawn signal displays its derived formula (e.g. `2·sin(π·t)`,
  `cos(π·t)`, `rect((t − 1)/2)`) in the selection bar; tapping it opens the live equation editor pre-filled with that
  formula.
- **Drawing over** a signal replaces it only when a single existing curve matches the form, color, line pattern,
  period and approximate start and baseline, with at least 60% horizontal overlap. A different color or line
  pattern adds another curve. The counter in the selection bar cycles through overlapping signals.
  A small arrow head drawn onto an impulse that already has one is absorbed.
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
  **Periodisch**, T, A and phase anchor for periodic signals, Handgezeichnet, color, width and a line-style preview.

### 3.5 Editing and conversion

- Only axes, handles and visible curves are hit targets in a linear plot. A selected frame can be moved by its
  border. Keep writing inside it. A second input source cannot cancel an active pen drag.
- **Periodisch** always fills the entire time axis, including negative time and partial cycles at both ends.
  Lengthening the axis extends the graph with the same timing. Dragging an open endpoint selects an excerpt
  and clears **Periodisch**. Turn it back on to restore the full range with the same T.
- Tap the repetition you want to edit. **A** changes its amplitude and **T** changes the period of the entire signal.
  Open endpoints change the extent. Overlapping handles separate with a leader to the original point. Tap the
  numbers in the bar to type exact values. **Anker** starts at the last contact time. Confirm it to preserve the
  phase there when T changes. **Lösen** removes it. A sine or sawtooth toggles between one cycle and the full axis.
- A tapped color dot offers palette colors and a full picker including hex input. Tap the line preview to choose
  solid, dashed, dotted or dash-dot. Changes to signal values preserve the style.
- Ramps continue to the plot boundary, including when either axis changes. Set a finite end by dragging the
  open handle or switching off **Bis zum Rand**. Ordinary line segments retain their endpoints.
- Choose **Gleichung** on a selected chart and enter e.g. `sin(pi*t)`, `y = x^2 - 1` or `2·rect((t−1)/2)`. The source
  becomes editable on the selected curve. The parser accepts x or t, pi, e, +, -, *, /, powers, parentheses,
  sin, cos, tan, sqrt, abs, exp, ln, log (base 10), rect, tri, step and ramp. Angles are in radians. The parser
  limits input to 256 bytes, nesting to 24 and compiled operations to 64. Graphs are sampled at 256–1024 intervals.
  Very fast oscillations or narrow features can be undersampled.
- A free sine or rectangular pulse, or two consecutive crossing strokes, can become a chart via a two-second
  action. Ignoring it leaves the sketch as drawn. The chart and angle actions can be turned off independently
  under **Kurze Hinweise**. A held wave or sine shape within existing axes uses those axes.
- Choose **Eigene Ziffern** to record individual digits, minus and comma. Missing characters use the built-in
  handwriting. Characters are saved in the existing local glyph settings, outside the notebook.

## 3.6 UX overhaul (user feedback 2026-12-17)

Feedback from a screencast: "you never know what you are actually doing", "is one signal or everything selected?",
"numbers need a keypad I can use with the pen", "not every signal can sensibly be converted into everything", "I want
Bode plots from two signals (transfer function)", and "when it offers a coordinate system, ask whether it is t, f, π …".

What the screencast showed:

| Seen | Why it confuses |
|---|---|
| The bar of a whole chart and of one signal look the same; "Signale (2)" is a hidden *next signal* button | Nothing says what the next tap changes |
| `Spektrum ▾` holds templates, view options and "insert signal" in one chip grid | Switching a spectrum full of lines to "Funktion" or "Einheitskreis" re-labels the axes and leaves nonsense |
| Every form can be inserted into every chart (an exponential into a spectrum) | The menu offers what makes no sense |
| `T = 1,27` opens a small text field | With the pen there is no keyboard |
| "In Koordinatensystem umwandeln?" always makes a t/x(t) system | Frequency sketches, π axes and sequences need a second step |

Strategy: **scope first, then only what makes sense in that scope, every value by tap.**
(This replaces the bar layout described in 3.2; the rest of 3.2 stays.)

1. **Scope switch at the start of the bar.** A segmented control `[▦ Diagramm | ● Sinus | ● Rechteck]`: the whole
   chart, then each signal with its color dot. The active segment is filled. Tapping a segment selects it; there is no
   hidden cycle button any more. On the page the selected signal gets a soft accent halo, the selected chart a faint
   tint of its plot area, so the canvas says the same as the bar.
2. **One domain per chart** (`kritzel_core::signal_domain`): time x(t), function y(x), sequence x[k], spectrum |X(f)|,
   normalized spectrum |X(Ω)| on −π…π, z-plane, Bode. The core answers per domain which chart kinds it may be
   re-labelled to (with content only the compatible ones: x(t) ↔ y(x), |X(f)| ↔ free spectrum; others are greyed with
   "Nur bei leerem Koordinatensystem – sonst Umwandeln"), which signal forms can be inserted or switched to
   (spectrum: Dirac, rectangle, triangle; sequence, z-plane, Bode: none), and which transforms exist.
3. **The chart bar is four clear menus instead of one grid:** `Art ▾` (what the chart is), `+ Signal ▾` (only valid
   forms, plus `f(x)`), `Umwandeln ▾` (only valid transforms, each row says what comes out and where), `Ansicht ▾`
   (grid, numbers, π-scale where it fits, hand-drawn). The z-plane keeps `+ Pol ×`, `+ Nullstelle ○` and the
   stable badge in the bar.
4. **Transforms that make sense:** x(t) → |X(f)|; x[k] → |X(Ω)|; spectrum → x(t) or x[k]; z-plane → h[k], |H(Ω)|,
   Bode; **two or more signals → Bode of H = Y/X** (one row per ordered pair, with both color dots, so input and
   output are chosen in the same tap). In the scope of one signal, `Umwandeln` works on that signal only.
5. **Bode** is a pair of charts (magnitude in dB above phase in degrees) on a logarithmic ω axis. From two signals
   the core evaluates Y(s)/X(s) on s = σ + jω with a small damping σ = 3/span, which removes the zeros a cut-off step
   or pulse would have on a finite axis; ω where the input has almost no energy is left out instead of dividing
   by noise. From the z-plane it is exact.
6. **Pen keypad.** Every number or formula in the bar opens a keypad below the bar with 44 pt keys (52 dp on the
   tablet): digits, comma, minus, π, ⌫ and ✓; for formulas a second row set with t, (, ), ^, ·, /, sin, cos, exp,
   rect, tri, step. Numbers accept expressions (`2π/3`, `1/4`). The keyboard still works.
7. **Ask the kind when offering a chart.** The offer after a free sketch shows one chip per kind: `x(t)`, `|X(f)|`,
   `Ω (−π…π)`, `x[k]`, `y(x)`. One tap builds that system: names, π-scale (one drawn unit becomes π/2) or stems at
   whole k. The offer stays 4 s instead of 2 s because it has more than one choice.

Speed: all of this runs on a tap (transforms, menus) or only for the selected chart (halo, one polyline); nothing on
the pen path or per stroke.

## 3.7 What typical Signals & Systems exercises need (reviewed 2026-12-17)

A semester of exercise solutions (sequences, z-transform, LTI systems, Laplace, Fourier, Bode, sampling, discrete
frequency response) was checked against the coordinate systems. In order of how often it comes up:

| Need | Example | State |
|---|---|---|
| Type a transfer function H(s) / H(z) | `10^3·s/(s^2+100s+10^6)`, `(z^2+z/2-1/2)/(z^2+z+1/2)` | done: `H(s) = …` / `H(z) = …` in the bar with a keypad (s, s², z⁻¹, 10^ keys); poles and zeros follow, the gain is kept (`kritzel_core::transfer`) |
| Pole-zero plot in the s-plane | poles −1, −3, zero −2, stable left half-plane | done: "s-Ebene" kind, × / ○ drawn or typed, Stabil badge, → Bode, → h(t) |
| Bode in Hz | f from 1 Hz to 10 kHz, −40 dB/decade | done for a typed H(s) (decades around the corners); markers at corner/peak next |
| Phase as well as magnitude | ∠H(Ω) on −π…π, ∠X(f) | done for the z-plane (`Phasengang ∠H(Ω)`); spectra next |
| Sequences x[k] drawn as stems, typed `2δ[k]−δ[k−4]` or `[1, 2, −1]` | energy, autocorrelation | next |
| Convolution and correlation of two signals, beside them | rect∗rect = triangle, rect∗δ(t−a), e^−at∗e^−bt, discrete y = x∗h | next |
| Difference equation → h[k], H(z) | y[k] = ⅓y[k−1] − ½y[k−2] + 3x[k] + x[k−2] | later |
| Sampling with fs, periodic spectrum (aliasing) | x[k] = x(kT), X(Ω) repeats every 2π | later |
| Block diagrams of LTI systems | adders, z⁻¹, gains | not here (schematic mode) |

## 3.8 Formula box and smart area fill (user wishes 2026-12-17)

"Boxes with the formulas that belong to the graph, shown or hidden as you like; more like a table where you pick
quickly" and "scribble a little and it paints the rest, cleverly, and writes the integral".

- **Formula box.** A small table beside its chart on the page: it moves with the chart (offset stored relative to the
  chart, so moving the chart takes it along), keeps a fixed compact UI size regardless of canvas zoom, caps its row
  list height with Kritzel's smooth vertical scrolling, and while the chart is worked on a dashed line links the two.
  Rows: each signal named `x₁(t)`, `x₂(t)`, … with its color and formula (exponents raised), the integral of a hatched
  range `∫ₐᵇ x₁ dt = …`, each filled area `∫ₐᵇ (x₁ − x₃) dt = …` (or `min(x₁, x₂)` across crossing curves), then
  `+ f(t) = …` and, in s-plane, z-plane and Bode charts, `H(s) = …` / `H(z) = …`. Tapping a row selects that signal on
  the graph (hovering makes it glow); tapping it again or ✎ edits it in place, with the keypad right below the box.
  The eye of a row decides whether it stays visible when the chart is not being worked on: then the box is a quiet
  legend with only those rows. × hides the box; `ƒ(x)` (the tab at the chart's corner, or in the bar) shows it again.
- **Smart fill.** A scribble (back and forth, including horizontal strokes inside narrow peaks or with the highlighter)
  inside a coordinate system traces the full enclosed 2D face (`kritzel_core::signal_region`): upper and lower boundary
  curves switch seamlessly where curves cross (signals, drawn `LINE` shapes, the t axis), closing where upper meets
  lower, at a vertical line drawn into the chart (or an impulse) or at the end of the axis. The whole face is filled in
  the scribble's color, as a bucket fill shape just above the chart, and its integral appears in the formula box.
  Whenever a signal or axis changes (dragging handles, editing equations, moving/scaling the chart), every filled area
  of that chart automatically refits its polygon and integral live (`signal_region::refit_chart_areas`). For four
  seconds chips below the area offer the look: Glatt, Handschraffur, Kreuz, Leuchtstift.
- **Straight lines and constants.** Any straight non-vertical stroke drawn into a chart (horizontal constant `y = c` or
  slanted line `m·t + c`, at any height and shallow or steep slope) is recognized as `Form::Line` (`"f": "line"`). For
  ~2.5 s after lift-off, chips near the line ask **Strecke** (point-to-point) vs **Durchgehende Gerade** (across the
  whole axis, plus **Rampe** when starting near `y = 0`). The selection bar also offers **Durchgehend** to toggle at
  any time.
- **Just drawing.** Settings › Kurze Hinweise › "Formeln automatisch zeigen" (on by default): off, a fill does not
  open the box and charts show no `ƒ(x)` tab; the box is then only opened from the bar.
- **Own handwriting later.** Every formula of the box is drawn through one function (`formula_job`), so it can be
  switched to the user's recorded handwriting (as the chart digits already use "Eigene Ziffern") without touching the
  rows. Recording letters and operators is the next step for that.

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
- Optional fields on a signal shape include `phaseAnchor` in axis units, `expr` for typed equations, `breaks`
  containing the point indices at which separate visible paths start after clipping, `shade` (`"hatch"` / `"solid"`),
  optional `shadeFrom`/`shadeTo`/`shadeBase`, and `stems` / `pts` for discrete-time (`f: "discrete"`) and sampled
  (`f: "sampled"`) curves.
- Chart `s`: `"sk": {"seed": n, "rough": r}` (hand-drawn axes), `"xn"`, `"yn"` (axis names), `"hx"`/`"hy"` (hide x/y
  axis numbers), `"xp"` (π-scale x-axis), `"uc"` (unit circle `|z| = 1`), `"poles"`/`"zeros"` (complex coordinates),
  and `"xm"` (custom symbolic x-axis marks), `"tf"` (a typed transfer function, 2026-12-17; its poles and zeros
  are stored in `poles`/`zeros` as well, moving one by hand clears `tf`), `"fp"` (formula box shown), `"fpa"` (its
  offset from the chart's top right corner, page points) and `"fph"` (rows shown only while working on the chart:
  signal ids or `<id>#area`). Older versions ignore them.
- A filled area is a bucket fill shape (`"k": "POLY"`, `"region": true`, outline in `p`, fill `f`) with
  `"area": {"chart", "a", "b", "up", "lo", "A"}`: its chart, range, upper and lower curve (signal ids, empty for the t
  axis) and the integral. Older versions show the filled polygon.

## 6. Order of work

1. Core signal model, paths, grips, drag, tests.
2. Core recognition with synthetic strokes (positive and negative cases).
3. Diagram: built-in digits, axis names, hand-drawn axes, signal preset, frame mapping, unit circle, π-scale, hidden
   numbers, symbolic marks.
4. Editor: insert without dialog, recognition on lift (signals, hatching, poles/zeros, axis ticks), tap to select,
   handles, axis handles, adaptive selection bar, 1-click domain transforms, modernized axes card, resync.
5. Wave → coordinate system, example notebook, translations, docs, measurements.

## 7. Not yet

- Typing a transfer function `H(s) = 1/(1 + s)` straight into a Bode chart (complex evaluation of the formula).
- Sampling x(t) into x[k] with a chosen Ts (aliasing demos), and the inverse with a chosen reconstruction.
- Bode of a pair of signals in two different charts (today both lie in one chart).
- Sum and cross-correlation of signals, convolution with a mirrored operand (the earlier signal diagram had them).

