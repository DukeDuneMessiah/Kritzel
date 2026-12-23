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
- A free sine or rectangular pulse, or two consecutive crossing strokes, can become a chart via a four-second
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

- **Formulas beside the chart** (this was a window of the app at first; since 2026-12-22 the formulas are part of the
  drawing, section 11). Rows: each signal named `x₁(t)`, `x₂(t)`, … with its color and formula (exponents raised), the
  integral of a hatched range `∫ₐᵇ x₁ dt = …`, each filled area `∫ₐᵇ (x₁ − x₃) dt = …` (or `min(x₁, x₂)` across
  crossing curves) and, in s-plane, z-plane and Bode charts, `H(s) = …` / `H(z) = …`.
- **Smart fill.** A scribble (back and forth, including horizontal strokes inside narrow peaks or with the highlighter)
  inside a coordinate system traces the full enclosed 2D face (`kritzel_core::signal_region`): upper and lower boundary
  curves switch seamlessly where curves cross (signals, drawn `LINE` shapes, the t axis), closing where upper meets
  lower, at a vertical line drawn into the chart (or an impulse) or at the end of the axis. The whole face is filled in
  the scribble's color, as a bucket fill shape just above the chart, and its integral appears in the formula box.
  Whenever a signal or axis changes (dragging handles, editing equations, moving/scaling the chart), every filled area
  of that chart automatically refits its polygon and integral live (`signal_region::refit_chart_areas`). Its look
  (smooth, hand-hatched, crossed, highlighter) is chosen in the bar of the selected area.
- **Straight lines and constants.** Any straight non-vertical stroke drawn into a chart (horizontal constant `y = c` or
  slanted line `m·t + c`, at any height and shallow or steep slope) is recognized as `Form::Line` (`"f": "line"`). For
  ~2.5 s after lift-off, chips near the line ask **Strecke** (point-to-point) vs **Durchgehende Gerade** (across the
  whole axis, plus **Rampe** when starting near `y = 0`). The selection bar also offers **Durchgehend** to toggle at
  any time.
- **Just drawing.** Settings › Kurze Hinweise › "Formeln automatisch zeigen" (on by default): off, curves and fills
  write no formula beside the chart until `ƒ(x)` in the bar asks for it.

## 3.9 Pen handles, picture menus, phasors and control engineering (user feedback 2026-12-18)

"With the pen I cannot reliably lengthen, resize and drag the coordinate system; the menu of a selected coordinate
system is not intuitive and not pretty; with two sine curves I want to say: make me a transfer function, and show it
in polar form and in the complex plane; make it the universal tool for signals & systems and control engineering."

**Why the pen missed** (found by trying it): the axis-end handles were 12 px dots exactly at the arrow tips; a pen
tap had to land within 6.5 px of an axis line to select the chart; moving needed the thin dashed frame; the eight
generic scale handles of a selection sat on top of the axis ends; axis ends moved only in whole steps, so a short
drag did nothing and a missed drag selected instead; the move and resize spots were outside the focus zone.

- **Dedicated chart grips** (`kritzel_core::chart_grips`): a move grip (four-way arrows) just outside the top left
  corner, a resize grip (diagonal arrows) just outside the bottom right corner, and a pill with a double arrow on
  each axis end. They show faintly on hover (focus) and fully when selected; the generic scale handles are left out
  for charts. The axis end is a capsule from the tip 22 screen points towards the origin, so the pen grabs the arrow
  short of its tip. Nearest grip wins.
- **Half steps and a ghost line**: the far ends of the axes snap to half steps when a step is at least 40 px on the
  screen (the near ends keep whole steps, at least one step remains); while dragging, a dashed line runs from the
  axis end to the pen.
- **Free resize**: the resize grip stretches width and height on their own (x/y charts), the s- and z-plane keep
  their proportions; a chart never gets smaller than 120 × 90 pt. Moving takes the chart's signals, areas and
  formula box along (one undo step).
- **Focus zone**: a chart is in focus while the pointer is anywhere over its frame plus 24 pt, so the grips appear
  where they are needed.
- **Picture menus** (`editor_chart_menus.rs`, `widgets::picture_tile`): the kind of chart and the signal forms are
  grids of tiles with a small picture drawn from the signal model itself (`signal::pictogram`) instead of word lists;
  the bar's buttons carry a picture or icon with a short name (`x(t) ▾`, `ƒ(x) Formeln`, `Signal ▾`, `Umwandeln ▾`,
  `Ansicht ▾`, `Achsen`); "Ansicht" shows the grid as one segmented row and numbers and look as switches; the hints
  under the bar are short.
- **Phasors and H(jω) from two sines** (`kritzel_core::phasor`, `kritzel_core::control::phasor_diagram`): when two or
  more periodic signals of one chart share a frequency, "Umwandeln ▾" offers `H(jω) = Y/X: x₁ → x₂` (instead of a
  Bode plot that would know only one frequency) and `Zeigerdiagramm`. A complex plane at equal scale appears beside
  the chart with the phasors as arrows in their signals' colors (`X = A·e^{jφ}`, sine reference, so
  `A·sin(ωt + φ)`), `H` as a dashed arrow and the phase shift as an arc. Its formula box shows `H(jω) = Y/X` in polar
  form (`0,707∠−45°`), exponential form (`0,707·e^(−jπ/4)`), cartesian form (`0,5 − j0,5`), the gain in dB, whether
  the output leads or lags and by how much time `Δt = Δφ/ω`, and each phasor with its time form. Other periodic forms
  (rectangle, triangle, sawtooth, impulse train) use their fundamental and are marked `≈`.
- **Control engineering on H(s)** (`kritzel_core::control`): an s-plane with a typed `H(s)` (or poles and zeros)
  offers besides Bode and h(t): **Ortskurve (Nyquist)** — `H(jω)` for ω ≥ 0 with a direction arrow, its mirror for
  ω < 0 dashed, the critical point −1 in red, and in the formula box the phase margin φR, the gain margin AR (dB, with
  their ω) and whether the closed loop is stable; **Sprungantwort y(t)** — with final value `H(0)`, overshoot, rise
  time 10–90 % and settling time ±2 %; **Geschlossener Regelkreis** — `T = H/(1 + H)` as a new s-plane with its
  formula, poles and zeros (so Bode, Nyquist and step response of the closed loop are one tap away).
- Everything is computed once on the tap; nothing of it runs per frame or while writing.

Next in this direction (see `docs/FEATURE_WISHES.md`, 2026-12-18): root locus over a gain K, phasor arithmetic
(impedances R, jωL, 1/(jωC)), convolution and correlation of two signals beside them, Bode markers at
the margins, sampling with aliasing, a PID block that writes its H(s).

## 3.10 First the whole, then the part; the wave's axis; proposals (user feedback 2026-12-18, second round)

"I often wanted to enlarge or move the coordinate system and hit the function instead and dragged it. When I draw a
sine it must ask: is it y or which time range? With two sines it should guess I probably want H(jω) or a Bode plot;
with three sines I want to see their phase shifts."

**Why the curve was hit** (found in the code): a tap on a curve always picked the curve, never the chart, so the
easiest way to select a chart (tapping what is drawn in it) selected a curve; with the chart selected, a mouse or
finger drag that started on a curve moved the curve instead of the chart; with a curve selected, the chart's size
handle was not checked before the curve's line; and with the chart selected, the invisible handles of the curve
under the pen could still be grabbed.

- **First the whole, then the part** (`Editor::chart_pick`, as with charts in office programs): the first tap on a
  curve, an axis or anything drawn in a coordinate system selects the whole chart; once the chart (or one of its
  curves) is selected, a tap on a curve selects that curve; a tap on an axis goes back to the chart; the bar's
  "▦ Diagramm" segment does the same. Pen, mouse, finger and the lasso tap follow the same rule.
- **A drag never moves a curve by accident**: with the mouse or finger, pressing on a curve that is not the
  selected one and dragging moves the whole chart with everything in it; a tap without moving picks the curve.
- **Visible handles win**: with a curve selected the chart's move and size handles stay in sight (faint) and win
  over the curve's line and ends; only a closer handle dot of the curve itself beats them. With a chart or curve
  selected, handles that are not drawn do not catch the pen.
- **A drawn wave asks for its axis** (`signal_domain::WaveAxis`, `wave_axis`): the offer after a free wave asks
  first what it is (x(t) and y(x) first), then in a second row which x axis: **ωt in π** (period 2π, ticks 0, π/2,
  π …, phase snapped to 15°; the usual axis for phase shifts), **t in ms · 50 Hz** (period 20 ms), **t in s · T =
  1 s**, or **ohne Einheit** (period 2, as before); for y(x) **x in π** gives y = sin(x). "In Koordinatensystem ▾"
  for a selected free wave offers the same choices as a menu. The curve stays where it was drawn. A π axis named
  `ωt`, `x`, `φ` or `θ` is no longer read as a spectrum.
- **Proposals in the bar** (`signal_domain::suggest`, cached per change): beside "Umwandeln" the bar shows up to two
  buttons with a wand icon for the likely next step: two sines of one frequency → `H(jω) = x₂/x₁` and
  `Zeigerdiagramm`; three or more → `Zeigerdiagramm` first; an input and a response (not two sines) → `Bode H =
  x₂/x₁`; one sine → its phasor; otherwise the spectrum; an s-plane → Bode and step response; a z-plane → Bode and
  impulse response. With a curve selected (e.g. right after drawing the second sine) the proposal that pairs it with
  another curve shows too.
- **All phase shifts at once** (`control::phasor_diagram` without a pair): every phasor, the shift of each against
  the first as an arc (growing radii) with `∠X₂ − ∠X₁ = −120°`, lead or lag and `Δt`, and the **sum phasor**
  `X₁ + X₂ + …` dashed with its time form (superposition, e.g. `u = u_R + u_L`). A zero sum is a row instead; three
  equal phasors 120° apart are named a symmetric three-phase system. Over an ωt axis formulas read `sin(ωt − 120°)`
  and `H(jω)`, without Δt. With three or more sines the H rows list each pair once (x₁ → x₂, x₁ → x₃, x₂ → x₃).

## 3.11 User test: what still goes wrong and what comes next (screen recording, 2026-12-18 evening)

The user recorded 7½ minutes of trying the charts after the second round (dark theme, then cream, blue and white
squared paper) and said: "When I turn two sines into another chart (complex plane, Fourier, Bode, whatever) and
then change the first chart, the second must change live: both hang on the same function. The complex plane is a
different, odd coordinate system: I cannot set its grid, it looks like a pasted picture, the others are
transparent. Segment buttons like 'Nur Achsen', 'Fein', 'Grob', 'Keins': sometimes the word fits, sometimes it
touches the edge. Tapping 'Achsen' opens a pop-up, and I hate pop-ups: a pop-up means the UX went wrong."

What the recording shows (minute:second), with the cause found in the code:

| When | What happens | Cause |
|---|---|---|
| 0:03–0:14 | Two sines and an axis cross drawn as plain ink: no offer to make a chart, so the user deletes them and inserts an empty chart from the menu | `after_sketch` only looks at a recognized `CURVE` or `LINE` shape (pen held still at the end); a plain ink stroke never gets the offer |
| 1:32 | "Zeigerdiagramm" places a glaring white box with a grid next to the dark page | `Spec::gauss_plane()` (and `control::phasor_diagram`, built on it) keeps the legacy white background (`transparent: false`) and a coarse grid; signal and function charts are transparent without a grid |
| 1:36 | Tapping the phasor arrow names it "Spektrum / Kurve" and offers "Fläche" | every computed curve gets the same chip name; areas are offered for arrows |
| 1:44–2:00, 4:52–5:00 | The sine is changed (offset, period, phase); the phasor stays where it was; the user draws over it and finally erases the arrow | a transform is a one-off copy: `transform_chart` writes new sampled curves and keeps no link to its source |
| 2:04 | The formula box opens on top of the phasor plane | the formula panel is placed without looking at neighbouring charts |
| 2:20–2:24 | Drawing a third curve changes the hatched area from `∫(x₁ − x₂)` to `∫(x₁ − max(x₂, x₃))` | the area is recomputed against all curves below it instead of keeping the curves it was drawn between |
| 2:52 | The spectrum lands above the visible part of the page, half off screen | `free_spot` searches the page, not the visible part; right of the source was taken |
| 3:16, 3:32 | The kind menu (picture tiles) runs off the bottom of the screen | the menu does not flip up or scroll when there is no room below |
| 3:48–4:00 | The "ƒ(x) Formeln" tab is drawn on top of the selection bar | the tab is painted after the bar |
| 4:08, 6:28 | The phasor plane (after erasing its arrow) calls itself "s-Ebene" with "+ Pol ×", "+ Nullstelle ○", "H(s) = …" | `Kind::of` maps every chart with an imaginary y axis to the s-plane; there is no phasor-plane role |
| 4:16–4:44 | On cream and squared paper the plane stays an opaque white rectangle that covers the paper | as at 1:32 |
| 4:36–5:16 | Faint move/resize grips show as grey blobs at the corners on light paper | the faint grip look drops the icon and outline |
| 6:36–7:04 | "Gitter: Keins · Grob · Fein · Nur Achsen": "Nur Achsen" touches the edge, "Keins" floats; "Nur Achsen" hides the numbers while both number switches stay on | `pointer::menu_segments` gives every option a fixed 54 pt cell whatever its text; grid 3 also hides numbers |
| 7:08–7:28 | "Achsen" dims the page and opens "Achsen & Darstellung" with Cancel/Apply; the white background switch is only there; "x-Achse", "y-Achse", "von", "Spektrum frei" stay German in the English interface | `diagram_action("Achsen")` opens a modal `Dialog`; the background switch is missing from "Ansicht"; the four labels have no `en.tsv` entries |

**Principles for the next round** (they apply to every chart kind, so the complex plane, s-, z-plane, Bode,
spectrum and phasor plane stop being "different"):

1. **Derived charts stay linked to their source.** A chart made by "Umwandeln" or a proposal remembers its source
   chart, the source signals and the transform (`ln: {src, mode, ids}` on the diagram). When a source signal
   changes (drag, typed formula, new or deleted signal), the derived curves and formula rows are recomputed and
   replaced in place, keeping their colour and line style; while dragging at most every 100 ms, never per frame and
   never during a stroke (only charts linked to the changed chart are touched). It is the same undo step as the
   source change. A small chip on the derived chart ("↔ aus x(t)") shows the link, highlights the source on tap
   and can freeze it ("Lösen"); if the source is deleted, the result stays as it is. Later: two-way, dragging a
   phasor tip changes amplitude and phase of its sine. Older versions show the last result as before.
2. **One look for every chart.** All kinds are transparent by default and follow the theme and paper; grid,
   numbers, background and hand-drawn are the same switches in "Ansicht" for every kind. Existing documents keep
   their stored background.
3. **A chart knows what it is.** Phasor plane, s-plane, z-plane, spectrum and Bode get their own role, bar and
   hint; a phasor is called "Zeiger X₁", has no "Fläche", and an empty phasor plane does not turn into an s-plane.
4. **No pop-ups.** "Achsen" becomes direct work on the chart: ranges by dragging the axis ends (exists), a tick
   number tapped becomes an inline field, everything else (numbers, π scale, log, j axis, marks, digit height,
   background, hand-drawn) is in the "Ansicht" dropdown and applies at once, with undo instead of Cancel/Apply.
   The modal dialog goes away.
5. **Controls fit their words.** Segment rows size their cells to the widest label (measured), shorten or wrap
   when the menu is too narrow, and never let a label touch the edge; "Nur Achsen" and the number switches agree.
6. **Results land where the user looks.** New charts, formula boxes and menus stay inside the visible area, next
   to the source (right, else below, else left), without covering another chart; tabs never cover the bar; menus
   flip up or scroll near the screen edge.
7. **Ink is enough.** A plain ink wave gets the same non-blocking offer as a snapped one; an axis cross drawn with
   two strokes becomes a coordinate system.
8. **Nothing changes behind the user's back.** An area keeps the curves it was drawn between when more curves are
   drawn; grips stay recognizable (outlined icons) on every paper.

## 3.12 The next round, built (2026-12-19)

What became of the eight principles of section 3.11:

1. **Live link.** `kritzel_core::chart_link`: a chart made by "Umwandeln" stores `ln` = {source chart, transform,
   source signal ids (empty = all), the pair for H(jω) and Bode, which part of a multi-chart result, and a
   fingerprint}. The fingerprint (FNV-1a) covers only what the result depends on: the source's axes, scales,
   poles, zeros, transfer function, axis names and its signals' models, formulas and samples, not positions,
   colours or grid. `Editor::follow_links` runs once per change generation of the page (shapes generation), not
   per frame and never while a stroke is drawn, at most every 100 ms while a grip is dragged, and touches only charts
   whose source fingerprint changed: it recomputes the transform, keeps the derived chart's look and place
   (`follow_spec`: grid, colours, background, formula box, hand-drawn; axes only grow when the result no longer
   fits), keeps each curve's id, colour and line style by its formula name (`restyle`), refits its filled areas and
   writes no undo step of its own, so one undo takes back the source change and the follow together. The chart bar
   shows "↔ x(t) ▾" with "Quelle zeigen" and "Verbindung lösen"; a selected derived chart frames its source and draws
   a dashed line to it. A deleted source leaves the result as it is ("↔ Quelle fehlt").
2. **One look.** The complex plane, s- and z-plane, phasor plane and both Bode charts are transparent without a
   grid by default (`Spec::gauss_plane`, `control::plane`, `Spec::bode_magnitude`). "Ansicht ▾" holds the same
   switches for every kind: grid, numbers, white background, hand-drawn, digit height.
3. **Phasor plane.** `Kind::Phasor` (stored as `ph`), with its own chip, hint, picture and bar; it keeps its role when
   empty. Curves of a computed chart are named by their formula: "Zeiger X₁", "Summenzeiger", "Phasenverschiebung".
   Arrows, phasor planes, the complex plane and Bode charts offer no "Fläche".
4. **No pop-ups.** "Achsen" no longer opens a dialog for a chart: "Ansicht ▾" has per axis name, from, to and step as
   small fields that apply when left (Enter, Tab or a tap elsewhere), the symbolic marks, π scale, log x axis, j axis
   and digit height; every change is one undo step, a value that does not fit says why in a toast. A tick number
   tapped on the chart becomes an inline field (section 3.13).
5. **Segment rows** size their cells to the widest label (measured, 12 pt semibold plus padding, at least 44 pt) and
   put the caption above when the row would not fit; with "Nur Achsen" the number switches show off and say why.
6. **Placement.** `diagram::place_beside` puts a result right of its source, else below, left or above, inside the
   visible area and the page, never over another chart (falling back to the nearest free spot). The formula box
   starts beside its chart without covering another one, its tab avoids the selection bar, and selection bar menus
   scroll when the screen is too short.
7. **Ink is enough.** `chart_proposal::propose_recent` looks at the newest six elements: two strokes that meet like
   axes (a cross, a T or an L, an arrowhead drawn in the same stroke is fine) become a coordinate system, and the
   plain ink waves drawn just before or after them between the axes become its signals, all in one offer and one
   undo step. A wave drawn alone gets the offer as before. Arrowheads, ticks, names and numbers drawn as strokes of
   their own keep the offer (section 3.13).
8. **Stable areas.** A filled area is refitted only against the curves it was drawn between (`up`, `lo` and their
   lists), so a new curve through it no longer changes its outline or integral. Chart grips are drawn on the paper:
   filled with the paper colour, outline and icon in the accent darkened or lightened until it stands out (3:1).

## 3.13 Every scenario, gone through (2026-12-19, second round)

The user asked for the coordinate system to always do what was meant. Every way of drawing into, next to and onto a
chart was played through as a test with synthetic strokes; what went wrong is fixed below, each with a test in
`signal_recognition`, `chart_proposal`, `signal_domain` or `editor_signal`.

**Writing into a chart stays writing.**

- Words and digits written into a chart stay ink. A wavy signal (sine, triangle, pulses) needs to be at least 18 pt
  tall (`signal_recognition::MIN_HEIGHT`; lines and ramps may be flat), and ink that runs back along t by more than a
  quarter of its width (cursive loops, letters) is no signal (`runs_back`). Before, a cursive word became a triangle.
- Helper lines stay ink (`signal_recognition::helper_line`): a dashed stroke, an upright line without arrowhead from the
  axis to a curve (before, an impulse), and a level line from the y axis to a point of a curve (before, a constant).
  "On" a curve or an axis means within 10 screen points.
- Numbers written by hand at drawn ticks stay: the wave offer no longer switches the chart's own numbers back on.

**Drawing past the axis.** A curve drawn past an arrow tip grows that axis (`chart_grips::grown_to_fit`): the end
moves by whole steps to take the curve, the frame grows with it so a unit keeps its length on the page, the signals
already drawn keep their place, and one undo step takes back both the growth and the curve. At most twice the old
range and 40 steps; not for rotated charts or a straight line (a line from outside, an arrow pointing at the chart,
stays ink). At least 60 % of the curve must lie inside the chart.

**Names at the arrow tips go with the tips.** Ink or text written at the x or y arrow tip (small, centred within about
24 pt of it: `chart_grips::tip_riders`) moves when that axis end is dragged, and is moved, copied and deleted with the
chart (`selection::tip_riders`, also in the clipboard). A chart made from hand-drawn axes with names written at the
tips hides its own names (`hxn`/`hyn`); "Ansicht ▾ › Achsennamen" shows them again.

**Axes drawn by hand.** `chart_proposal::propose_recent` now looks at the newest twelve elements:

- An L in one stroke is an axis cross (split at its corner, both legs straight and about upright to each other; a
  check mark is not one).
- Arrowheads, ticks, names and numbers drawn as strokes of their own (or typed as text) at the axes keep the offer.
  Ticks set the unit: a chart whose whole numbers sit on the drawn ticks (the nearest tick or the smallest gap, every
  tick on a whole multiple). Names at the tips and uneven ticks stay as the user's ink (`Proposal::keep`) and the
  chart hides its own names; numbers written under the ticks (or left of them) stay too and the chart hides its own
  numbers. Waves drawn before or after the axes become its signals. Anything else nearby (a note far off) ends the
  offer, so text next to a cross is never swallowed.
- Small strokes (arrowheads, ticks, letters under 60 screen points) only look for such axes
  (`chart_proposal::axes_recent`), never for a wave; ink too short to hold an axis is skipped without collecting its
  points, so handwriting pays nothing measurable on lift.

**Inserting.** "Koordinatensystem" puts the new chart at the spot the user looks at, clamped into the page, and
beside the writing when that spot is taken (`diagram::place_beside`), no longer on top of it.

**Tick numbers become fields.** A tap (pen, finger or mouse) on a number of the selected coordinate system makes it a
small field on the spot (`chart_grips::tick_at`: below the x axis or left of the y axis, the nearest tick). Typing
another number relabels that axis (`signal_domain::relabel_axis`): the tapped tick reads the new number and range, step
and symbolic marks are multiplied by the same factor, as if other numbers were written at the same ticks. Nothing
moves on the page: the drawn signals keep their place and their numbers follow (`signal::relabel`: t₀, width, period,
range, phase pin, shading span, samples). A typed formula keeps its formula and is drawn anew on the new axes. Enter,
Tab or a tap elsewhere applies, Escape cancels, one undo step. Refused with a reason in a toast: zero, a change of sign
(drag the axis instead), a linked chart (unlink first); log axes and hidden numbers offer no field. A π axis stays one
while its step is still a simple part of π.

**Checked and fine as it was:** the eraser and the scribble gesture never delete a chart (only its strokes, shapes and
text); a finger dragged over a chart that is not selected pans the page.

**Still open:** all three points left here were built the same day, see section 3.14.

Speed: recognition still runs only on lift. Measured on Linux (RTX 5060 Ti, Vulkan, windowless, release without LTO),
`app_write_bench` alternately against the state before this round, three runs each: writing p50 0.213–0.221 ms before
and 0.213–0.214 ms after, lift-off p50 0.250–0.266 ms before and 0.252–0.258 ms after; `write_bench` writing p50 0.173 /
0.182 ms before and 0.174 / 0.184 ms after. The tick field costs nothing while it is closed.

## 3.14 The three open points, and more cases (2026-12-19, third round)

- **Erasing part of a signal changes the signal.** After an eraser stroke (in its undo step), each signal the pixel
  eraser cut keeps what is left as its model (`signal::settle_cut`, `Editor::settle_erased_signals`): erasing an end
  shortens its range, erasing a stretch in the middle makes two signals with their own ranges (the first keeps the id,
  so the formula box and filled areas keep pointing at it), erased impulses of a comb split it into combs with their
  own ranges (a single impulse erased is gone), erased stems of a sequence are taken out of it. The outer ends keep
  following the axis when they did before. Only the cut of an upright edge or an arrowhead, where nothing of t is
  lost, stays a drawn cut, and so does the cut of a curve that does not run along t (a phasor, a Nyquist curve).
  Spectrum, formula box and later drags now see what is drawn.
- **A "1" under the axis stays a number.** An impulse downward must start on the time axis (within 3 pt) or end in
  an arrowhead; a stroke that starts a little below the axis without a head is what the numbers there look like.
- **Drag a phasor, the sine follows.** Every phasor arrow in a phasor plane made by "Umwandeln" stores its source
  signal (`of`). Its tip has a handle (faint while the plane is in focus, full when the plane or the phasor is
  selected, a grab cursor for the mouse). Dragging it sets the phasor: amplitude on the steps of the plane, angle on
  whole degrees and caught at multiples of 15°, shown as `X₁ = 1,5∠45°` beside the tip. The source signal takes it
  (`phasor::steer`: height scaled, start shifted by the nearest amount, also for the fundamental of a square or
  triangle wave), the plane follows its source like after any other change, H(jω), Δφ and the formula box included,
  and one undo step takes back both. A phasor arrow cannot be shifted sideways any more (it meant nothing).
- **The number field** stays on its number while the chart is moved or an undo changes it, and closes when the
  number is no longer on the axis. In a complex plane both axes are relabeled by the same factor, so angles and
  circles stay true; the k axis of a sequence is not relabeled (it counts samples). With the mouse, a number of the
  selected chart shows a text cursor.

Speed: nothing of this runs while writing. The eraser settles signals once per eraser stroke, only those with a cut;
the phasor handles look only at the cached charts. `app_write_bench` against the state before the second round, five
runs each, alternately: writing p50 0.213–0.215 ms before and 0.211–0.214 ms after, lift-off p50 0.250–0.253 ms before
and 0.253–0.257 ms after (one run of 0.271 ms after, with writing slow in the same run too).

Still open: hiding the chart's own axis name when a name is written at the tip of a chart that was inserted (today
only charts made from hand-drawn axes do it; "Ansicht ▾ › Achsennamen" hides it by hand). Built in the fourth round,
section 3.15.

## 3.15 More edge cases and the next wishes (2026-12-19, fourth round)

Edge cases of the rounds before, played through:

- **A signal erased apart stays one signal where only its model matters.** Its pieces (`Signal::same_model`: the same
  numbers apart from the range) are one phasor (`phasor::phasors` lets the first piece stand for them), so a linked
  phasor plane and the proposals do not see two equal sines; dragging the phasor's tip steers every piece, each keeps
  its range. A chart made from that one signal (its spectrum) takes the new pieces into its link
  (`chart_link::Link::adopt_pieces`) and is computed from all of them, so erasing a stretch shows in the spectrum.
- **A name written at the arrow tip of an inserted chart** replaces the chart's own name there, as for hand-drawn
  axes: a stroke at or beyond the arrowhead (`chart_grips::names_axis`; a number under the last tick is no name)
  sets `hxn`/`hyn` in the stroke's own undo step (`Editor::try_tip_name`), so one undo takes back both. Erasing all
  handwriting at that tip brings the name back in the eraser's step (`named_tips`, `restore_tip_names`). Such a
  stroke is never read as an impulse.
- **A time axis with a unit reads as time.** `t/ms`, `t in s`, `t [µs]` count as time axes everywhere
  (`signal_domain::is_time_axis`): the chart's role, the formula box (`x₁(t)` like the bar and the phasors, no longer
  `f₁(x)`) and the keypad; frequency axes with a unit (`f/kHz`, `ω/(1/ms)`) count as spectra.

Wishes of section 3.9 and 3.10 built:

- **Units through the transforms** (`signal_domain::frequency_name`, `time_name`, `time_unit`): a spectrum of a chart
  in `t/ms` is in `f/kHz` (`t/s` → `f/Hz`, `t/µs` → `f/MHz`, `t/ns` → `f/GHz`, written in the same style: `/`,
  ` in `, ` [ ]`), its inverse goes back to `t/ms`, the Bode plot of two signals runs over `ω/(1/ms)`, and the time
  shifts of the phasor diagram say `Δt = 0,25 ms`. The handwriting glyphs got `M` and `µ` for those units.
- **The table pair in the formula box** (`correspondence::row`, user wish "Laplace/z table lookup"): under each signal
  of a time chart its pair with its own numbers, Laplace for a step, ramp or decaying exponential and an impulse at
  t ≥ 0 (`X₁(s) = 1.5/(s + 1)`, `e^(−3s)/s`), Fourier for a pulse, triangle, periodic sine or cosine and an impulse
  comb (`2·sinc(2f)·e^(−j2πf)`, `j[δ(f + 0.5) − δ(f − 0.5)]`, `0.5·Σ δ(f − n/2)`), the z-transform for a sequence
  (`H(z) = 1 + 2·z⁻¹ − z⁻²`). No row where the table has no exact pair (a square wave, a cut-off sine, a step on an
  offset, a step that starts before t = 0): a row that is only nearly right would teach the wrong pair.
- **Line-to-line voltages:** in a balanced three-phase phasor diagram the three line phasors `X₁₂ = X₁ − X₂` are
  drawn dashed from tip to tip, with `√3·X₁·e^(j30°)` in the formula box.
- **Propose without selecting:** a sine drawn into a chart that holds another sine of its frequency gets a short offer
  above it (`Editor::offer_pair`, four seconds, gone with the next step): "H(jω) = x₂/x₁" and "Zeigerdiagramm". Not
  when a phasor plane made from that chart already follows it.
- **Bode markers** (`signal_transform::bode_rows`): a Bode magnitude names its −3 dB point in the formula box, as
  `f_g` or `ω_g` (low pass flat at the low end, high pass flat at the high end), a band pass its pass band and
  bandwidth. Both for charts made by "Umwandeln" and for a typed H(s).

Speed: none of this runs while writing. On lift-off a stroke that no recognizer took is checked against the arrow tips
of the page's cached charts (a few distance tests per chart); the offer after a sine computes the chart's proposals
once; the formula rows are formatted only while a formula box shows. `app_write_bench` against the third round, five
runs each, alternately (Linux, RTX 5060 Ti, Vulkan, release without LTO): writing p50 0.212–0.215 ms before and
0.214–0.215 ms after, lift-off p50 0.253–0.256 ms before and 0.253–0.260 ms after.

## 3.16 The open wishes of signals & systems and control (2026-12-19, fifth round)

The derived wishes of sections 3.9 and 3.10 that build on what is there, each a new entry of "Umwandeln ▾", each a
linked chart beside the source (it follows when the source changes, one undo step with the change):

- **Margins drawn into the Bode pair** (`control::s_bode_margins`): the Bode plot of an s-plane reads its `L(s)` as
  an open loop (as the Nyquist plot does). On the magnitude a dashed line at the crossover frequency `f_D`
  (|L| = 0 dB) and the gain margin `AR` as a dashed arrow from |L| up to 0 dB where the phase is −180°; on the phase
  the −180° line on the drawn branch and the phase margin `φR` as a dashed arrow from it to the phase at `f_D`. The
  axes grow to show 0 dB and −180°. The formula box gives both with f and ω, the −3 dB point and whether the closed
  loop is stable; a negative margin is drawn red. Without a crossover and a −180° phase (a plain low pass) it is the
  plain pair. A formula typed into a Bode chart stays plain.
- **Root locus** (`root_locus::root_locus`, "Wurzelortskurve"): the roots of `D(s) + K·N(s) = 0` for K from 0 over
  ten decades, each branch one line (roots followed to their nearest), with an arrow towards a rising K, cut where
  it leaves the view. Dashed asymptotes from `σ_a` at `(2k+1)·180°/(n − m)`, the closed-loop poles for K = 1 (the L
  as typed) as red squares. Formula box: asymptotes, breakaway points (real roots of `N'D − ND' = 0` with K > 0),
  the stability limit `K_krit` with `s = ±jω` (bisection on K; a pole on the axis at K = 0, an integrator, is no
  crossing) and whether K = 1 is stable with its poles (`−1 (2×)` for a double one). The result is an s-plane with
  L's poles, zeros and formula, so Bode, Nyquist and step response of L are one tap away. None for an improper L.
- **Convolution and correlation** (`convolution::combine`, section "Faltung und Korrelation" of the menu): for each
  pair of the first three signals `x₁ * x₂` and the cross-correlation `φ₁₂(τ) = ∫ x₁(t)·x₂(t + τ) dt`, for one or two
  signals the autocorrelation `φ₁₁`, for a single signal also `x₁ * x₁` (a pulse becomes a triangle). Only what is
  drawn counts (a range limits the signal). Numerically on a grid of 500 steps over the result's range, each signal
  sampled as the mean over its cells (64 points), so areas and plateaus come out right; impulses exactly
  (`δ(t − a) * x = x(t − a)`, two impulses give one arrow `4·δ(t − 2)`); sequences give sequences
  (`Σ x₁[i]·x₂[k − i]`); two periodic signals of one period are correlated over one period (power,
  `φ₁₁(0) = P`). The result's range covers where it can be non-zero (the lengths add up) and the chart's range.
  Formula box: the integral, the range (`t = 1 … 4`), the area (product of the areas), the maximum (`y = 1 bei
  t = 1 … 2` on a plateau), the energy `φ₁₁(0) = E` (integrated exactly, not read off the grid) and the shift of
  best match (`τ = 2: x₂(t) ≈ x₁(t − 2)`). An integral that does not exist (a sine with a step, two steps
  correlated) is not offered (`convolution::exists`, no sampling, cheap for the menu).
- **Fourier series** (`fourier_series::series`): for a periodic signal the partial sums `S₁` (dashed) and `S₉` over
  the signal (grey), and below the line spectrum `Aₙ` over n. Coefficients from 16384 samples of one period
  (cos and sin by rotation), shown as fractions of π where they are (`2/(3π)`, `−8/π²`, simplest fraction first)
  and as a general term when they follow a textbook pattern (`bₙ = 2/(nπ)` for odd n, `(−1)^(n+1)·…`); the series
  written out to its third term; Gibbs' overshoot named for waves with jumps.
- **Sampling and aliasing** (`sampling::sample`): `x[k] = x(k·T_s)` as stems on the signal and as a sequence chart.
  The rate follows the signal, so a linked result stays meaningful: a sine ten times per period (theorem holds) or,
  as "Abtasten: Aliasing", 1,25 times; then the samples lie on the dashed red alias `A·sin(2π(f₀ − m·f_s)t + φ)`,
  `f = |f₀ − f_s|` in the formula box. Other periodic signals eight times per period, anything else four times per
  axis step; more than 400 samples on the chart are refused.

Edge case found on the way: a result chart beside a wide source on an A4 page landed half off the page although
there was room below (`diagram::free_spot` returned a free `want` without checking the page). It now counts as
taken, so the result goes to the nearest free place on the page (this also moved the step response of example
page 6 onto the page). When there is no room anywhere it still lands at the wanted place, on top of other content.

Speed: all of it is computed on the tap and when a linked source changes (at most every 100 ms while a handle is
dragged): a convolution of two signals over a chart about 1 ms (two cell-mean samplings and a product of at most a
few thousand cells), the Fourier coefficients 160 000 multiply-adds, the root locus some hundred root solves of the
characteristic polynomial. Nothing runs per frame or while writing; the menu only calls the cheap `exists`,
`has_series`, `can_sample` checks while it is open.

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
  are stored in `poles`/`zeros` as well, moving one by hand clears `tf`), `"fp"` (formulas shown), `"fpa"` (their
  offset from the chart's top right corner, page points) and `"fph"` (rows shown only while working on the chart:
  signal ids or `<id>#area`). Older versions ignore them.
- Computed curves (`f: "sampled"`, 2026-12-18) may run in any direction (Nyquist curves, phasors) and carry
  `"arrow": true` (arrow head at the end, phasors) or `"arrow": "mid"` (halfway, direction of rising ω) and
  `"rows": [["Phasenreserve", "φR = 67,6° (ω = 0,766)"], ["", "= 0,5 − j0,5"]]`: further formula box rows, a German
  word the app translates (may be empty) and a formula. Dashed curves use the shape's line style `d`. Older versions
  draw the curve without head and rows.
- Chart `s` (2026-12-19): `"ph": true` marks a phasor plane; `"ln": {"src", "m", "ids", "pair", "part", "fp"}`
  links a computed chart to its source chart (`m` names the transform, e.g. `"spectrum"`, `"phasors"`,
  `"bode2"`; `ids` the source signals, absent = all; `pair` input and output for H(jω) and Bode; `part` which chart
  of a two-chart result; `fp` the source fingerprint as 16 hex digits). Older versions ignore both and show the last
  result. `"hxn"`/`"hyn"` hide the chart's x/y axis name because the user wrote their own at the arrow tip; older
  versions draw the chart's name next to it.
- A phasor arrow (`f: "sampled"`, 2026-12-19) may carry `"of"`: the id of the source signal it is the phasor of, so
  dragging its tip steers that signal. Older versions ignore it.
- No new keys in the fourth round: the −3 dB rows of a Bode magnitude are `"rows"` of its curve, the line phasors of
  a three-phase diagram are dashed computed curves, the table pairs of the formula box are computed when shown, and a
  name written at an inserted chart's tip uses `"hxn"`/`"hyn"`. Units live in the axis names (`"t/ms"`, `"f/kHz"`).
- Fifth round: new link modes `"convolve"` and `"correlate"` (`pair` = the two signals, the same id twice for the
  autocorrelation), `"fourier"`, `"sample"` and `"sample-alias"` (`ids` = the signal) and `"s-locus"`. The margin
  markers of a Bode pair and the branches and asymptotes of a root locus are computed curves with `"rows"`, dashed
  ones with `d`. Older versions show the last result and do not follow.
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

## 7. Remaining limits

Sections 9 and 10 cover signal tools and graphs of two variables. General state-space models, arbitrary
parametric surfaces and guaranteed collision-free placement on full pages still need work.

## 8. Coordinate system interaction checks (2026-12-20)

| Intent | Expected result |
| --- | --- |
| Loop around both axes with the default lasso | A rounded loop may miss the transparent frame corners. All four axis ends and the origin must be inside. Whole mode still requires the corners. A loop around only the signal can select it independently. |
| Pan past an axis tip | A finger can edit a grip only after explicit selection. Pen and mouse still reach a focused chart directly. A lasso on an unselected chart starts a loop. |
| Draw a level in either direction | A short lift hook does not tilt a long flat interior. From zero across at least 70% of the chart a level defaults to the entire axis. Other lines need 75%. The segment choice restores the endpoints. |
| Add a level without drawing | Choose Konstante in the signal tiles. The same choice converts an existing curve. Both use a zero-slope line. |
| Shade under a line, then extend the axis | A scribbled face follows the line to the new edge. A segment ends at its own endpoint. A vertical boundary still cuts the face. The integral follows the fill. |
| Paste a graph | The pasted face follows the copied curves. A copied source and result use the new ids. A face alone becomes a plain polygon. |
| Compare a pulse with DC or a tone | An unbounded nonzero constant gives a single magnitude line at zero frequency. A bounded sinusoid uses the visible window. A pure tone as input does not offer a broadband Bode estimate. Two matching tones offer phasors and H(jω). |
| Change a linked experiment | Select either new result and tap N (1–32) or Tₛ (positive, 1–400 samples). Fractions and decimal commas work. Clear and confirm to restore the default. The pair updates in one undo step. Legacy charts without a group change individually. |
| Personalize notation | Settings → Coordinate systems uses the existing recording card. Pick a character group, write a symbol and save. Missing glyphs use the built-in fallback. Formula boxes retain the font spacing, including for partial alphabets. |

Headless checks use the chart_intent tests, the signal editor tests, the digit recording tests and the signal example
generator. Device checks still needed include palm contact during a real stylus stroke, small-screen keyboard placement
and contrast on textured paper.

## 9. Interactive integration and measurements (2026-12-20)

### Interaction checks

1. Insert a coordinate system and open **∬ 3D**. A plain empty signal chart becomes the model. With signals,
   links, measurements or other chart settings the editor inserts a separate chart. One undo restores the page.
2. Select the diagram. Drag inside to orbit or use the edge to move it. Choose φ, R, h or θ to control that
   parameter with a drag. The hint gives the direction. The step buttons and angle presets also work by tap.
   Return to the orbit tool or reset the camera without resetting the bounds. The top view projects the sector.
3. Switch models without changing the sector or camera. Check the highlighted element, height or normal and
   the direction of the boundary arrows. Hide guides to inspect the mesh. Front and back grid lines differ
   in contrast. The wireframe is deliberately transparent, including the far side of a sphere.
4. The selected diagram owns a gesture after the existing pointer checks. A tap leaves the model untouched.
   A second input source cannot steer the first. A finger needs explicit selection. Cancellation restores
   the diagram. The complete drag is one undo step.
5. Reopen the example notebook. The value and formula are selection controls. The projected diagram itself
   consists of ordinary chart strokes and is available to the existing drawing and export paths.

### Mathematical models

Angles are entered in degrees and evaluated in radians. The base sector covers 0 ≤ r ≤ R, 0 ≤ φ ≤ α.
The height z is h, h(1 − r/R) or h(1 − r²/R²). The parameter ranges are R from 0.25 to 10, h from 0 to 10,
α from 5° to 360° and polar extent β from 5° to 180°. The value comes from the model, independent of mesh density.

| Model | Integral and check |
| --- | --- |
| Double | Integrate z r dr dφ. For the paraboloid, V = h R² α / 4. |
| Surface | Integrate √(1 + (dz/dr)²) r dr dφ. Flux of (0,0,1) through the upward surface is R² α / 2. |
| Sphere | From the north pole to θ = β, area is R² α (1 − cos β). For F = (x,y,z), outward flux equals R times area. |
| Boundary | For F = (−y/2,x/2,0), counterclockwise circulation is R² α / 2. The radial segments contribute zero. Compare with the surface flux of curl F. |

Reversing the normal or boundary changes the sign of the oriented integral. Area stays positive.
The vector fields are fixed. Section 10 extends the height and planar region beyond these presets.

### Measurements and signal experiments

- A time chart has a Δt bracket. Drag either cap. Both times are stored in axis units.
- On complex and phasor axes, add Cartesian or polar vectors or an RLC series impedance. The last two
  points are A and B for addition, difference, product, quotient and parallel impedance. The balanced
  three-phase model toggles between phase and line-to-line vectors. Measurements never become poles.
- Use semicolons between numeric fields, including on the tablet keypad. PID uses Kp + Ki/s + Kd s.
  For a continuous two-state, single-input, single-output system, enter A in row order, B, C and D.
  The editor passes D + C(sI − A)⁻¹B to the existing transfer-function tools as an editable rational expression.
- Enter a positive frequency in the units on the Bode axis. A new grouped pair accepts frequency, dB and
  phase in one edit. Both points must fit. Legacy panels without a shared group take individual measurements.
  Two separate time charts with the same time name and bounds can supply the input and output of H.
- On a sequence, choose linear interpolation or zero-order hold between stored samples in normalized time.
  For two continuous curves, sum them or step through a mirrored product using the arrows or the signed t field.
  The product area is an 800-cell midpoint estimate over the displayed window. Use the existing convolution
  command for the full result. Results on crowded fixed pages retry smaller layouts down to 55% of normal size.
  A completely full page can still force an overlap.

## 10. Functions of two variables and drawn integration domains

Select a double or surface integral, then **z = f(x,y)**. The existing bounded expression parser has a separate
two-variable entry point. Try `sin(2x)·cos(2y)` or `(x²-y²)/2`. A negative height contributes negatively to the
double integral. The surface integral uses the area density √(1 + fₓ² + fᵧ²). The camera does not change the result.

### Pen workflow

1. Select **Gebiet zeichnen** for the top view. Trace the new outer boundary with a pen or mouse, returning to
   the start ring. For a rectangle, drag from one corner to the opposite one. Snap uses the visible grid.
   The plus and minus buttons change the extent of the drawing grid.
2. Select **Loch oder Insel** to add another closed contour. Nesting determines whether it cuts out area or adds
   it. Boundary circulation follows opposite orientations around holes and islands. To replace the region, draw
   without that option. **Zum Kreissektor** restores the sector and keeps the formula.
3. Alternatively, enter `a ; b ; g(x) ; h(x)` under **Grenzen eingeben**. For `0 ; 1 ; x² ; x` the shaded
   domain lies between y = x² and y = x on [0,1]. The bounds are sampled over 80 intervals and stored as vertices.
   Choose the domain before entering a function that is undefined on the default sector.
4. An open or crossing contour is rejected. A trace is a temporary preview until the owning pointer lifts.
   A completed change is one undo step. A cancelled gesture never changes the stored model.

### Accuracy and limits

The shared core accepts up to 12 simple, mutually nonintersecting contours with 192 vertices in total after
simplification. The integration rule splits horizontal strips at vertex heights and uses paired intersections
with two-point Gaussian quadrature on subdivided cells. A free expression on a sector uses polar quadrature.
Graph derivatives use finite differences. The surface mesh and numerical result are cached independently of
camera motion. Work is capped at 16,000 integration points. Values are numerical estimates. Narrow features,
singularities between sample sites and rapid oscillations may be missed. Nonfinite samples and excessive
complexity cancel the edit. Curves on a sphere still use angular bounds. The free contours are planar.
General parametric surfaces, freely specified vector fields and unrestricted 3D paths are still open.

### Resize and linked charts

During a selection preview the transformed frame is the only selection overlay. Complex planes have no
selection tint. A link between two separated frames uses a normalized ray in each direction and skips
overlapping frames. The headless tests cover a long ray, coincident centers, and resizing s and z planes.

## 11. Drawing intent, fill ownership and formulas on the page

Two rules decide every doubtful case. In doubt a stroke stays exactly as it was drawn. Everything the app does on its
own can be taken back with one undo, which returns the user's own strokes.

Nothing here opens a window over the drawing. The app has three places to say something: ink that is part of the page,
the bar of the selected object, and one small strip at the bottom of the canvas.

### Formulas beside a chart

The formulas are part of the chart's drawing (`kritzel_core::chart_legend`, drawn by `diagram::build` like the axis
names). They zoom, pan, print and adapt to the paper with it, and appear in thumbnails, PDF and SVG. The rows are
derived from the curves and areas in the chart. They are stored with the chart so that every drawing path can write
them, and brought up to date when the page changes (`refreshed`), without an undo step. Deleting a curve therefore
takes its formula and its integral along. Before an export `refresh_notebook` does the same for pages nobody opened.

- **Their place.** Right of the chart, else the nearest free place around it (`chart_legend::place`), never on writing,
  on another chart or closer to another chart than to their own. On a crowded page they are written up to 30 % smaller
  first. Formulas that already stand somewhere stay there when a row is added. A place or size the user chose is never
  touched. New charts keep clear of the formulas of the others (`element_boxes`). The explanations of computed curves
  are shortened to a word or two (`brief`).
- **Resizing.** Formulas beside the chart follow its right edge, formulas below it its bottom edge (`carry`). While a
  chart is dragged, turned or scaled, `signal::previewed` computes its curves and areas the way letting go leaves them,
  so nothing slides off the axes or jumps at the end. The base line of a filled curve goes along with every mapping
  (`map_shade_base`).
- **Handwriting or print.** `Aa` in the bar switches the numbers and formulas of one chart. The last choice is the
  default for new charts (setting "Diagramme in Druckschrift", off at first). Handwriting uses the user's recorded signs
  first and the built-in letters (`hand_letters`) for the rest. Print uses the outlines in `print_letters.txt`
  (`tools/print_letters.py`).
- **Working on them.** With the chart selected, tap a row to select its curve and tap it again to type. The eye hides
  a row, one grip moves the block, the other scales it. The controls disappear with the selection.
- **Writing.** Write on the row of the selected curve or on the empty line below it with the pen, using separate
  characters, for example `2t+1`, `x²`, `sin(π·t)` or `5`. The strokes stay where they were written. 780 ms after the
  last one a worker reads them (`formula_ink`). A new stroke discards the running job. What cannot be read stays as
  written and says so. Reading again after more strokes belongs to the same formula. Joined words and stacked fractions
  are outside this recognizer's scope.
- **Typing.** "Gleichung …" in the bar or a tap opens the same line for the keyboard and the pen keypad. If the line is
  outside the view, the page scrolls to it. An invalid formula stays available for corrections. A constant creates a
  horizontal line, and the vertical axis grows in the same undo step when the value lies outside.

### Numbers and letters

A number that a curve runs through moves to the free side of its tick, and the name of the x axis rises above the curve
(`chart_numbers`). Letters are cut at their real corners (`hand_letters::pieces`), because the renderers round a pen line
and took the tip off an A in small lettering. Ink that would be too close to
the color of the paper is lightened or darkened, and over images and PDFs it gets an opposing outline.

### Strokes that become curves

A nearly level stroke is a constant and a wobbly straight one a line; only a stroke that really swings is fitted with a
wave (`signal_recognition`, checked with thousands of simulated hands). A held line keeps its end points unless the user
chooses a signal in the strip. An axis cross with a wave, drawn as plain ink, gets the offer "Als Diagramm: …", also with
the circuit tools on and on squared paper. Components and wires are excluded. Offers disappear with the next stroke.

### Hatching

`kritzel_core::signal_hatch` is the only reader. It looks at the last strokes on pen lift and answers whether they hatch
a face of the chart: one stroke back and forth, or at least three parallel ones side by side, as in a textbook. A scribble
needs several turns and a good part of the face's height, so that an m or w beside a curve stays writing. The first
slanted line inside a face stays ink until the next ones show what it was. `signal_region::find` then gives the face,
bounded by all curves around it, and the hatching strokes disappear into the fill.

The filled face is the preview. The strip asks how far the filling should reach (this face, all of the curve, or keep the
strokes) and ignoring it keeps the face. A selected area asks the same question again. Further strokes with the same slant
continue the hatching.

A little hatching fills the rest of its face. Where only the end of the axis closes that face (a ramp, a decay), the
strip also offers "Nur hier": as far as the hatching goes, with ends near a tick on that tick (`own_limits`). Under a
normal density this is the default, because its whole area is always 1. The limits stay with the area (`from`, `to` in
its `area` entry) through every change of the curve. Tapping the row of an area opens them for typing, `1,96 ; 4`; an
empty side reaches to the end of the axis. Limits beyond a zero of the curve turn the area into the signed fill of the
curve.

A single face references its boundary IDs. Marking the same face again changes its appearance. Whole-curve shading and
interval shading belong to the signal itself. Their visible limits also bound the signed integral. A zero-height face is
dormant until its boundaries separate. Deleting a boundary prunes dependent faces in the same undo operation. Sine
integrals use the analytic antiderivative.

For a newly marked sine lobe without vertical dividers or other curves, the area stores the chosen extremum in cycles
(`wavePeak`). This keeps the same half-wave selected when the period changes, even if it leaves the visible range and
later returns. An amplitude sign change reverses its side. Older marks and regions between curves retain their geometric
seed.

### Bar, menus and strip

The bar shows the parts of the chart as segments and a few named menus. A menu opens right below the bar, only as wide as
its content, inside the free canvas. The bar keeps clear of the floating tool row and the side panels. The strip stands
directly below the chart or sketch it asks about (`strip_beside_chart`), above it or beside it where there is no room, and
only as a last resort at the lower edge of the page. It keeps clear of the formulas, the selection bar and the floating
bars, and never moves the page. It is hidden while a stroke, a drag or a text entry is running. The blue bracket of a time measurement opens its limits in the same way as a
formula. The page strip ignores presses through controls.

The finished layer adapts transparent chart meshes to paper and workspace colors independently. Triangles crossing the
page boundary are split at the edge. Images and PDFs use an opposing outline without reading pixels back from the GPU.
The original document colors and exported geometry stay intact.

### Reproducing interaction checks

The standard desktop tests include short layouts where a toolbar obscured the new line or a tap on a digit reached the
page strip, 900 simulated hatchings, and letters written beside a curve. Replay larger ranges with the following
commands. Set the first seed and the number of rounds independently to isolate a failing case.

```sh
KRITZEL_CHART_FIRST=0 KRITZEL_CHART_ROUNDS=240 cargo test -p kritzel-desktop --lib chart_pen_layout_matrix -- --ignored
KRITZEL_FUZZ_FIRST=16 KRITZEL_FUZZ_STEPS=192 cargo test -p kritzel-desktop --lib random_input_of_every_kind
KRITZEL_TEST_PAGE_EDGE=1 KRITZEL_PAGES=4 cargo test -p kritzel-desktop --lib example_signals_snapshot -- --ignored
cargo test --release -p kritzel-desktop --lib chart_lift_bench -- --ignored --nocapture
```

The third command renders a transparent chart across the edge of white paper on a dark workspace to
`target/onenote-qa/signale-4.png`. The tests named `chart_look_*` render menus, formulas, questions and small windows to
the same folder. Run one picture test per process. The last command measures lifting the pen in a chart (2026-12-23, desktop: a
scribble 0.63 ms, a line 0.46 ms, writing 0.03 ms).

## 12. Handwritten look, solutions and statistics (2026-12-23)

### Looks drawn by hand

Axes, ticks, curves and fills of a chart with handwriting swing a little, like lines drawn without a ruler
(`kritzel_core::hand_line`), the same in the app, thumbnails, PDF and SVG. They all swing through one field fixed to the
crossing of the axes, so a curve still meets the axis where it crosses it and nothing trembles while dragging. Only the
drawing changes: values, handles and integrals use the exact curve. `Aa` switches the whole chart back to clean lines and
print.

### An area and its integral

Each area gets a color of its own when another one is there already (`area_mark::color`). The integral is written in
that color, and with two or more areas both carry the same letter, `A₁`, `A₂`.

### A wave on empty paper

The strip shows six small pictures of what the wave would become: seconds, angle in π, mains 50 Hz, `f(x)`, a sequence
`x[k]` and axes without numbers (`signal_domain::Reading`). One tap makes the chart. For eight seconds another picture
changes it, still as one undo step back to the ink. On a phone the tiles take the place of the selection bar meanwhile.

### Impulses in one equation

Impulses of one color are one signal with one equation, `x[k] = 2δ[k] + 3δ[k−1] − δ[k−2]` (`impulses`). Another color
starts the next signal. The equation can be typed, too, also as a rule over `k`. Long sums go on in the next line, and
the fill of a sequence is a sum `Σ x[k]`.

### Typed formulas are signals

`2·sin(2π·t)`, `rect((t−1)/2)` or `2·e^(−t)·ε(t)` become the signal form they are (`typed_signal`), with its handles,
exact line spectrum, Laplace transform and solution. The text stays as typed while it says the same as the curve. Any
other function stays an equation.

### The way to a result

After a transform the strip offers "Rechenweg dazu schreiben" for a moment; "Rechenweg" in the bar does it later or takes
it away. The steps (`solution`) are rows of the chart's formulas, so they print, export and follow the source: z, Laplace
and Fourier transforms, convolution, correlation, `h[k]` from `H(z)`, `H(z) = Y/X` and the regression line. Signals with
more than a handful of values get no steps, because nobody would write them out.

### Functions for drawn data

- **System function H = Y/X.** Two sequences in one chart, the first as input: the fraction is cancelled, poles, zeros,
  `h[k]` and stability follow.
- **Line of best fit.** Dots or small crosses drawn into a chart are points (`statistics::drawn_points`). "Einfügen ›
  Ausgleichsgerade" draws the line, its steps show means, sums, slope, offset and correlation. After more points the same
  command moves the line.
- **Normal distribution.** `N(μ; σ)` is a function like any other. A filled part of it reads `P(X ≥ 1,96) = 0,0250`.

Limits: the steps cover the signal forms of the usual tables, not every typed equation. Magnitude axes name the sum of
their lines `|X(f)|`, since the lines of a sine have phases.

## 13. Corrections after a user test (screen recordings, 2026-12-23)

### Hatching in several goes

A stroke that goes back and forth but is not sure enough stays ink and waits for six seconds (`signal_hatch::may_go_on`,
`SignalState::waiting`). A second one in the same face fills it and takes the first along (`Kind::Together`); before, the
second one was read as scratching out the first. Until then the strip offers "Fläche ausmalen". Strokes that go over the
same ground many times (`dense`) and large, coarse zigzags on a small part of the axis (`coarse`) fill at once if they lie
in the face. A zigzag as small as writing never does: it could be a word. Hatching a filled face again changes that area
instead of adding a second one (`signal_region::same_face`).

### An integral is a formula, too

A tap on the row of an area opens the integrand as well as the limits (`integrand`): `x²`, `t·x`, `2·x` or `x₁ − x₂` over the
same interval. The area is drawn for the curve, the row says what is integrated.

### Erasing and deleting

The eraser and scratching out take an area without its curve, wherever the area is hit and the curve is not. Deleting a curve
takes its areas, integrals, formula and letters along, in one undo step, no matter how it is deleted (eraser, bar, Delete
key, scratching out, the whole chart).

### Dragging

A dragged curve keeps its form: no recognition runs while a handle moves. Lengths on eighths are written exactly (0,625).
Helper lines are single faint lines, and the letter of an area stands beside the numbers of the axis.
