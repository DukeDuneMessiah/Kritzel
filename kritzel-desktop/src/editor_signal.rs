//! Coordinate systems and the signals in them (user wish 2026-12-14, `docs/COORDINATE_SYSTEMS.md`): insert a
//! coordinate system with one tap, draw into it and the stroke becomes a signal, tap a signal and drag its handles
//! (height, width, period, shift, range) with the values shown while dragging, drag the axis ends to make the axes
//! longer. No dialogs; the computation is in the core (`kritzel_core::signal`, `kritzel_core::signal_recognition`).
use super::*;
#[path = "editor_signal/domain.rs"]
mod domain;
#[path = "editor_signal/handwriting.rs"]
mod handwriting;
#[path = "editor_signal/integrals.rs"]
mod integrals;
#[path = "editor_signal/intent.rs"]
mod intent;
#[path = "editor_signal/legend.rs"]
mod legend;
#[path = "editor_signal/study.rs"]
mod study;
use diagram::integral::{Adjust, Plot};
use diagram::study::Input as StudyInput;
use kritzel_core::chart_grips::{self, ChartGrip};
use kritzel_core::chart_legend::{self, Content as ChartInfo};
use kritzel_core::diagram::{self, Spec};
use kritzel_core::model::{Diagram, Shape as DocShape};
use kritzel_core::signal::{self, Axes, Form, Role, Shade, Signal};
use kritzel_core::signal_domain::{self, Kind, Transform};
use kritzel_core::signal_hatch;
use kritzel_core::signal_recognition;
use kritzel_core::signal_transform::{self, TransformResult, TransformedContent};

/// A ray needs a unit vector. Overlapping frames have no outside gap to connect.
fn chart_connector(a: Rect, b: Rect) -> Option<[Pos2; 2]> {
    if a.intersects(b) {
        return None;
    }
    let d = (b.center() - a.center()).normalized();
    d.is_normalized().then(|| {
        [
            a.intersects_ray_from_center(d),
            b.intersects_ray_from_center(-d),
        ]
    })
}

/// Reach of a handle, in screen points: pen and mouse are precise, a finger gets more (48 dp targets on the tablet).
const REACH_PEN: f64 = 12.0;
const REACH_FINGER: f64 = 24.0;
/// Values snap to steps at least this far apart on screen while dragging.
const DRAG_SNAP_PX: f64 = 12.0;
/// Smallest size of a coordinate system on the page (points), for the size handle.
const CHART_MIN_W: f64 = 120.0;
const CHART_MIN_H: f64 = 90.0;
/// How long the offer to turn a sketch into a coordinate system stays: it has a choice of kinds, so a little longer
/// than the one-button hints.
const OFFER_MS: u64 = 4000;
/// How long the choice between point-to-point segment and full continuous line stays open.
const LINE_OFFER_MS: u64 = 6000;

fn hatch_mark(s: &kritzel_core::model::Stroke) -> signal_hatch::Mark {
    signal_hatch::Mark {
        id: s.id.clone(),
        points: (s.p.as_chunks::<3>().0.iter())
            .map(|p| [p[0], p[1]])
            .collect(),
    }
}

/// An area made from separate hatching strokes, for the lines that follow ([`Editor::goes_on_hatching`]).
struct Hatched {
    face: String,
    /// The undo step it was made in: anything done since ends the hatching.
    undo: usize,
    slant: f64,
    /// Time of the last line, in ms.
    at: i64,
}

/// Lines of one hatching follow each other quickly; after a longer pause a stroke is something new.
const HATCH_PAUSE_MS: i64 = 1500;

/// How long a stroke that was not enough of a hatching waits for the next one.
const HATCH_WAIT_MS: i64 = 6000;

#[derive(Default)]
pub(super) struct SignalState {
    /// The x/y coordinate systems of the open page with their signals: page id, change generation, charts.
    charts: Option<(String, u64, Vec<ChartInfo>)>,
    /// What the bar proposes for a chart's signals (`signal_domain::suggest`): chart id, change generation, list.
    /// Made once per change, not per frame (phasors of non-sines need a short DFT).
    suggestions: Option<(String, u64, Vec<signal_domain::Suggestion>)>,
    drag: Option<Drag>,
    question: Option<intent::Question>,
    /// The visible formulas of each chart as they stand on the page (chart id, layout), made with `charts`.
    blocks: Vec<(String, chart_legend::Block)>,
    /// Lines that take the pen, and what is painted over the page beside them (both of this frame).
    zones: Vec<handwriting::Zone>,
    overlay: Vec<Shape>,
    /// Around the formulas of the selected chart (screen), so the selection bar keeps clear of them.
    legend_frame: Option<Rect>,
    legend_drag: Option<legend::LegendDrag>,
    hatched: Option<Hatched>,
    /// Strokes that stayed ink but may be the beginning of a hatching, each with its time in ms.
    waiting: Vec<(String, i64)>,
    /// Where the ✓ of the keypad is.
    #[cfg(test)]
    check: Pos2,
    /// Handwriting or print, just chosen for a chart: the settings take it over.
    print_chosen: Option<bool>,
    /// The page moved up by this much for the keypad, and where it stood then.
    lifted: Option<(f32, Vec2)>,
    writing: Option<handwriting::Draft>,
    domain: Option<domain::Pad>,
    integral_tool: Option<(String, Adjust)>,
    integral_bounds: Vec<(String, geom::Bounds)>,
    /// Last signal contact in axis units. Hover never moves an already selected set of handles.
    contact: Option<(String, f64)>,
    hover_t: Option<f64>,
    pub(super) offer: Option<ChartOffer>,
    pub(super) picker: Option<crate::color_picker::ColorPicker>,
    entry: Option<Entry>,
    /// Actual edit widget, shared by keyboard and pen keypad.
    field: Option<(egui::Id, Rect, egui::text::CCursorRange)>,

    /// What holds the handle (pen, mouse or finger); other sources do not move it.
    source: Option<Source>,
    /// The coordinate system the pen or mouse is over, or was last pressed in (touch has no hover): its axis ends
    /// and the handles of the signal near the pointer show faintly and can be grabbed without selecting first.
    focus: Option<String>,
    /// The signal near the pointer in the focused coordinate system.
    near: Option<String>,
    /// A pen stroke runs in this coordinate system: its helper lines show while drawing.
    drawing_in: Option<String>,
    /// Where the keypad for the open entry was drawn (screen), so a press there does not draw on the page.
    pub(super) pad: Option<Rect>,
    /// Where the strip with the current question was drawn (screen), for the same reason.
    pub(super) strip: Option<Rect>,
    /// The area whose choices the strip already offered since it was selected.
    asked_area: Option<String>,
    /// Why the last entry was refused (set by `save_entry`, shown by the entry).
    reason: Option<&'static str>,
    /// What reacts to a press beside a chart (rows, lines, grips; chart id, screen), so it does not draw there.
    pub(super) panels: Vec<(String, Rect)>,
    /// The signal whose row in a formula box the pointer is over: it glows on the graph.
    row_hover: Option<String>,
    pub(super) line_offer: Option<LineOffer>,
    /// What to make of a sine just drawn beside another one of its frequency.
    pair_offer: Option<PairOffer>,
    way_offer: Option<WayOffer>,
    fill_offer: Option<FillOffer>,
    /// The axis field of the "Ansicht" menu being typed in: chart, field, text so far.
    axis_edit: Option<(String, AxisField, String)>,
    /// Page and change generation whose linked charts were last checked against their sources (`follow_links`).
    links_seen: Option<(String, u64)>,
    /// When a linked chart was last computed again (ms), to space the work out while a handle is dragged.
    links_at: u64,
    /// A tapped number of the selected chart being typed over.
    tick_edit: Option<TickEdit>,
}

/// A tick number of the selected chart being typed over (`chart_grips::tick_at`, user principle 2026-12-18: "no
/// pop-ups", a tapped number becomes a field on the chart).
struct TickEdit {
    chart: String,
    /// On the x axis (else y).
    x: bool,
    /// The number the tick showed.
    value: f64,
    text: String,
    /// The field has had the keyboard focus, so losing it means "done".
    focused: bool,
}

/// A field of the axes rows in the "Ansicht" menu.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum AxisField {
    XName,
    XMin,
    XMax,
    XStep,
    YName,
    YMin,
    YMax,
    YStep,
    Marks,
}

#[derive(Clone, Copy, PartialEq)]
enum Field {
    Bounds,
    Surface,
    Shift,
    Study(StudyInput),
    Interval,
    Order,
    Equation,
    Period,
    Height,
    Anchor,
    /// A transfer function H(s) or H(z) typed into an s-plane, z-plane or Bode chart.
    Transfer,
    /// The length of the Δt bracket.
    Bracket,
    /// From where to where an area reaches: `1,96 ; 4`.
    Limits,
    /// What is integrated over an area: `x₁²`, `x₂ − x₁`.
    Integrand,
}

struct Entry {
    id: String,
    text: String,
    kind: Field,
    focus: bool,
    error: bool,
    /// Why the input was not taken (from the parser), shown instead of the general hint.
    reason: Option<&'static str>,
    /// Edited on the page beside this chart instead of in the selection bar.
    panel: Option<String>,
}

impl SignalState {
    /// Whether the tiles of a sketch that just became a chart stand where the selection bar would go.
    pub(super) fn tiles_cover(&self, bar: Rect) -> bool {
        let switching = self.offer.as_ref().is_some_and(|o| o.made.is_some());
        switching && self.strip.is_some_and(|r| r.intersects(bar))
    }

    fn bind_field(&mut self, edit: &egui::Response, e: &mut Entry) {
        use egui::{text::CCursorRange, text_edit::TextEditState};
        if e.focus {
            if !e.error {
                // Each new entry gets its own selection and undo history, even
                // if a previous formula happened to occupy the same widget.
                let mut state = TextEditState::default();
                state
                    .cursor
                    .set_char_range(Some(CCursorRange::select_all_str(&e.text)));
                state.store(&edit.ctx, edit.id);
            }
            // Avoid opening the system keyboard on top of the pen keypad.
            if !cfg!(target_os = "android") {
                edit.request_focus();
            }
        }
        // egui collapses the range on the frame the keypad gets focus.
        // Retain the previous range until the user changes the edit itself.
        let prior = self
            .field
            .filter(|(id, _, _)| *id == edit.id)
            .map(|(_, _, range)| range);
        let range = if edit.has_focus() || edit.changed() || e.focus || prior.is_none() {
            TextEditState::load(&edit.ctx, edit.id).and_then(|s| s.cursor.char_range())
        } else {
            prior
        };
        self.field = Some((
            edit.id,
            edit.rect,
            range.unwrap_or_else(|| CCursorRange::one(egui::text::CCursor::end_of_str(&e.text))),
        ));
        e.focus = false;
        if edit.changed() {
            e.error = false;
        }
    }

    fn apply_key(&mut self, ctx: &egui::Context, text: &mut String, key: &str) {
        use egui::{
            text::{CCursor, CCursorRange},
            text_edit::TextEditState,
        };
        let field = self.field.map(|(id, _, _)| id);
        let mut state = field
            .and_then(|id| TextEditState::load(ctx, id))
            .unwrap_or_default();
        let count = text.chars().count();
        let (mut a, b) = self.field.map_or((count, count), |(_, _, range)| {
            let r = range.as_sorted_char_range();
            (r.start.0.min(count), r.end.0.min(count))
        });
        let insert = match key {
            "⌫" => {
                if a == b {
                    a = a.saturating_sub(1);
                }
                String::new()
            }
            "−" => "-".into(),
            "sqrt" | "ln" | "abs" | "sin" | "cos" | "exp" | "rect" | "tri" | "step" | "δ" => {
                format!("{key}(")
            }
            _ => key.to_owned(),
        };
        let byte = |index| {
            text.char_indices()
                .nth(index)
                .map_or(text.len(), |(pos, _)| pos)
        };
        text.replace_range(byte(a)..byte(b), &insert);
        if let Some(id) = field {
            let next = CCursorRange::one(CCursor::new(a + insert.chars().count()));
            state.cursor.set_char_range(Some(next));
            if let Some((_, _, range)) = &mut self.field {
                *range = next;
            }
            state.store(ctx, id);
            if !cfg!(target_os = "android") {
                ctx.memory_mut(|m| m.request_focus(id));
            }
        }
    }
}

pub(super) struct ChartOffer {
    proposal: kritzel_core::chart_proposal::Proposal,
    page: String,
    ids: Vec<String>,
    undo: usize,
    until: u64,
    /// The chart is made; the other tiles stay in reach for a moment and change it with one tap.
    made: Option<Made>,
}

/// What a tapped tile of the offer turned the sketch into.
struct Made {
    reading: signal_domain::Reading,
    /// The elements of the sketch (`ChartOffer::ids` now lists those of the chart).
    sketch: Vec<String>,
}

/// What was tapped in the offer after a sketch.
enum OfferPick {
    Dismiss,
    Line(LineMode),
    Pair(usize),
    /// Fill the face the last stroke lies in.
    Fill,
    /// Write the steps to the result.
    Way,
    /// How the sketch is read as a chart.
    Reading(signal_domain::Reading),
}

/// Look of a filled area.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum AreaLook {
    Smooth,
    Hatch,
    Cross,
    Highlighter,
}

impl AreaLook {
    const ALL: [AreaLook; 4] = [
        AreaLook::Smooth,
        AreaLook::Hatch,
        AreaLook::Cross,
        AreaLook::Highlighter,
    ];

    fn label(self) -> &'static str {
        match self {
            AreaLook::Smooth => "Glatt",
            AreaLook::Hatch => "Handschraffur",
            AreaLook::Cross => "Kreuz",
            AreaLook::Highlighter => "Leuchtstift",
        }
    }
}

/// How a just-drawn straight line or constant extends in the chart.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum LineMode {
    Drawing,
    Segment,
    Full,
    Ramp,
}

/// The six-second choice after drawing a straight line or constant into a coordinate system:
/// point-to-point segment ("Strecke") vs full line across the axis ("Durchgehende Gerade", plus "Rampe" if near y = 0).
pub(super) struct LineOffer {
    id: String,
    chart_id: String,
    drawn_from: f64,
    drawn_to: f64,
    drawn_t0: f64,
    drawn_width: f64,
    drawn_height: f64,
    drawn_base: f64,
    can_ramp: bool,
    undo: usize,
    until: u64,
    mode: LineMode,
}

/// A short offer after a sine was drawn into a chart that has another sine of its frequency (user wish 2026-12-18,
/// "propose without selecting"): H(jω) and the phasor diagram beside the new curve, ignorable. Gone after a few
/// seconds, with the next step (a stroke, an undo) or when the curve is gone.
struct PairOffer {
    chart: String,
    /// The curve just drawn.
    id: String,
    undo: usize,
    until: u64,
    choices: Vec<(String, &'static str, TransformMode)>,
}

/// Asked for a few seconds after a transform that one solves by hand: write down how?
struct WayOffer {
    /// The result chart.
    chart: String,
    undo: usize,
    until: u64,
}

/// A stroke that goes back and forth in a face but is not surely a hatching stays ink; for a few seconds one tap
/// fills the face after all.
struct FillOffer {
    chart: String,
    stroke: String,
    undo: usize,
    until: u64,
}

/// A handle being dragged.
struct PlotDrag {
    chart: Diagram,
    initial: Plot,
    mode: Adjust,
    grab: [f64; 2],
    stepped: bool,
}

struct BracketDrag {
    chart: Diagram,
    axes: Axes,
    index: usize,
    grab: [f64; 2],
    stepped: bool,
    current: f64,
}
enum Drag {
    Trace(Box<domain::Trace>),
    Bracket(Box<BracketDrag>),
    Plot(Box<PlotDrag>),
    Signal(Box<SignalDrag>),
    Axis(Box<AxisDrag>),
    PoleZero(Box<PoleZeroDrag>),
    Phasor(Box<PhasorDrag>),
}

/// The tip of a phasor arrow being dragged: the source signal follows (user wish 2026-12-18, "drag a phasor, the
/// sine follows"), the phasor plane is computed again from it like after any change of its source.
struct PhasorDrag {
    /// The phasor plane.
    plane: String,
    /// The source signal the phasor stands for.
    of: String,
    source_original: DocShape,
    /// The other pieces of the source signal when erasing split it: one phasor, so they follow together.
    siblings: Vec<DocShape>,
    phasor_original: Option<DocShape>,
    /// Its name in the formula box (`X₁`).
    name: String,
    grab: [f64; 2],
    /// The phasor now, complex (plane units).
    current: [f64; 2],
    stepped: bool,
}

struct PoleZeroDrag {
    chart_id: String,
    is_pole: bool,
    index: usize,
    /// Optional index of a matching complex-conjugate partner moved symmetrically.
    conjugate: Option<usize>,
    chart: Diagram,
    axes: Axes,
    grab: [f64; 2],
    current: [f64; 2],
    stepped: bool,
}

#[derive(Clone, PartialEq, Eq)]
enum TransformMode {
    Overlay {
        a: String,
        b: String,
        slide: bool,
    },
    Recover {
        id: String,
        linear: bool,
    },
    ZPlaneToImpulse,
    ZPlaneToFreq,
    ZPlaneToBode,
    ZPlaneToPhase,
    SPlaneToBode,
    SPlaneToImpulse,
    TimeToSpectrum,
    SpectrumToTime,
    /// H = Y/X between two signals of the chart (shape ids of input and output).
    TransferBode {
        input: String,
        output: String,
    },
    /// Phasor diagram of these periodic signals (shape ids); with a pair (input, output) also H(jω) = Y/X at their
    /// frequency in polar, exponential and cartesian form.
    Phasors {
        ids: Vec<String>,
        pair: Option<(String, String)>,
    },
    SPlaneStep,
    SPlaneNyquist,
    SPlaneClosedLoop,
    SPlaneRootLocus,
    /// `(a * b)(t)` of two signals of the chart (shape ids; the same id twice convolves a signal with itself).
    Convolve {
        a: String,
        b: String,
    },
    /// `φ_ab(τ) = ∫ a(t)·b(t + τ) dt`; the same id twice is the autocorrelation.
    Correlate {
        a: String,
        b: String,
    },
    /// The Fourier series of one periodic signal (shape id): partial sums and line spectrum.
    FourierSeries {
        id: String,
    },
    /// `X(z)` of a sequence (shape id): its poles and zeros in the unit circle.
    ZTransform {
        id: String,
    },
    /// `H(z) = Y(z)/X(z)` of two sequences (shape ids of input and output).
    System {
        input: String,
        output: String,
    },
    /// `X(s)` of a signal that starts at t = 0 (shape id).
    Laplace {
        id: String,
    },
    /// `x[k] = x(k·Tₛ)` of one signal; `alias`: a sine below twice its frequency (`sampling::rate`).
    Sample {
        id: String,
        alias: bool,
    },
}

impl TransformMode {
    /// The key of the transform in a chart's link (`chart_link::Link::mode`).
    fn key(&self) -> &'static str {
        match self {
            TransformMode::Overlay { slide, .. } => {
                if *slide {
                    "slide"
                } else {
                    "sum"
                }
            }
            TransformMode::Recover { linear, .. } => {
                if *linear {
                    "linear"
                } else {
                    "hold"
                }
            }
            TransformMode::ZPlaneToImpulse => "z-impulse",
            TransformMode::ZPlaneToFreq => "z-freq",
            TransformMode::ZPlaneToBode => "z-bode",
            TransformMode::ZPlaneToPhase => "z-phase",
            TransformMode::SPlaneToBode => "s-bode",
            TransformMode::SPlaneToImpulse => "s-impulse",
            TransformMode::TimeToSpectrum => "spectrum",
            TransformMode::SpectrumToTime => "inverse",
            TransformMode::TransferBode { .. } => "bode2",
            TransformMode::Phasors { .. } => "phasors",
            TransformMode::SPlaneStep => "s-step",
            TransformMode::SPlaneNyquist => "s-nyquist",
            TransformMode::SPlaneClosedLoop => "s-closed",
            TransformMode::SPlaneRootLocus => "s-locus",
            TransformMode::Convolve { .. } => "convolve",
            TransformMode::Correlate { .. } => "correlate",
            TransformMode::FourierSeries { .. } => "fourier",
            TransformMode::ZTransform { .. } => "z-transform",
            TransformMode::System { .. } => "z-system",
            TransformMode::Laplace { .. } => "laplace",
            TransformMode::Sample { alias: false, .. } => "sample",
            TransformMode::Sample { alias: true, .. } => "sample-alias",
        }
    }

    /// The transform a chart's link names.
    fn from_link(link: &kritzel_core::chart_link::Link) -> Option<TransformMode> {
        Some(match link.mode.as_str() {
            "slide" | "sum" => {
                let (a, b) = link.pair.clone()?;
                TransformMode::Overlay {
                    a,
                    b,
                    slide: link.mode == "slide",
                }
            }
            "linear" | "hold" => TransformMode::Recover {
                id: link.ids.first()?.clone(),
                linear: link.mode == "linear",
            },
            "z-impulse" => TransformMode::ZPlaneToImpulse,
            "z-freq" => TransformMode::ZPlaneToFreq,
            "z-bode" => TransformMode::ZPlaneToBode,
            "z-phase" => TransformMode::ZPlaneToPhase,
            "s-bode" => TransformMode::SPlaneToBode,
            "s-impulse" => TransformMode::SPlaneToImpulse,
            "spectrum" => TransformMode::TimeToSpectrum,
            "inverse" => TransformMode::SpectrumToTime,
            "bode2" => {
                let (input, output) = link.pair.clone()?;
                TransformMode::TransferBode { input, output }
            }
            "phasors" => TransformMode::Phasors {
                ids: link.ids.clone(),
                pair: link.pair.clone(),
            },
            "s-step" => TransformMode::SPlaneStep,
            "s-nyquist" => TransformMode::SPlaneNyquist,
            "s-closed" => TransformMode::SPlaneClosedLoop,
            "s-locus" => TransformMode::SPlaneRootLocus,
            "convolve" => {
                let (a, b) = link.pair.clone()?;
                TransformMode::Convolve { a, b }
            }
            "correlate" => {
                let (a, b) = link.pair.clone()?;
                TransformMode::Correlate { a, b }
            }
            "z-system" => {
                let (input, output) = link.pair.clone()?;
                TransformMode::System { input, output }
            }
            "z-transform" => TransformMode::ZTransform {
                id: link.ids.first()?.clone(),
            },
            "laplace" => TransformMode::Laplace {
                id: link.ids.first()?.clone(),
            },
            "fourier" => TransformMode::FourierSeries {
                id: link.ids.first()?.clone(),
            },
            "sample" | "sample-alias" => TransformMode::Sample {
                id: link.ids.first()?.clone(),
                alias: link.mode == "sample-alias",
            },
            _ => return None,
        })
    }
}

/// What a transform gives for a chart.
struct Computed {
    results: Vec<TransformResult>,
    /// Color of the result curves.
    color: i64,
    /// Colors of the source signals the result curves refer to (`Curve::source`).
    source_colors: Vec<i64>,
    /// Ids of those source signals (a phasor arrow keeps the one it stands for, `Curve::phasor_of`).
    source_ids: Vec<String>,
    approximate: bool,
    /// The source chart.
    source: Diagram,
    /// Its settings, whose look new result charts take over (`Spec::look_like`).
    look: Spec,
}

struct SignalDrag {
    id: String,
    role: Role,
    /// The handle's axis position when grabbed (for the line itself: where it was grabbed).
    grip: [f64; 2],
    /// Axis position of the pointer when grabbed.
    grab: [f64; 2],
    axes: Axes,
    original: Signal,
    /// The shape when grabbed, to put back when the press is cancelled.
    original_shape: DocShape,
    /// Filled areas of the chart when grabbed, to put back when the press is cancelled.
    original_areas: Vec<DocShape>,
    /// The signal as it is now.
    current: Signal,
    /// The impulses as they are now, while the tip of one is dragged.
    stems: Vec<[f64; 2]>,
    /// An undo step was made (on the first real change).
    stepped: bool,
}

pub(super) use kritzel_core::chart_grips::AxisEnd;

struct AxisDrag {
    id: String,
    end: AxisEnd,
    /// Page point where it was grabbed.
    grab: [f64; 2],
    /// Page point of the pointer now: a dashed line runs from the axis end to it, so the pull shows before the
    /// range reaches the next step.
    at: [f64; 2],
    /// The chart, its signals and its filled areas when grabbed.
    chart: Diagram,
    signals: Vec<DocShape>,
    areas: Vec<DocShape>,
    /// Handwriting at the arrow tips (axis names written by hand) as it was: it moves with its tip.
    riders: Vec<(AxisEnd, Element)>,
    stepped: bool,
}

impl Editor {
    /// The x/y coordinate systems of the open page with their signals, rebuilt only when the page or its elements
    /// change (`shapes_gen`), so hovering and lifting the pen cost no scan of the page.
    fn chart_cache(&mut self) -> &[ChartInfo] {
        let page = self.page_ref().id.clone();
        let fresh = self
            .signal
            .charts
            .as_ref()
            .is_some_and(|(id, generation, _)| *id == page && *generation == self.shapes_gen);
        if !fresh {
            let integral_bounds = self
                .elements()
                .iter()
                .filter_map(|e| match e {
                    Element::Diagram(d)
                        if d.s.contains_key("integral3d")
                            && !e.locked()
                            && d.rot.unwrap_or_default() == 0. =>
                    {
                        Some((d.id.clone(), geom::element_bounds(e)?))
                    }
                    _ => None,
                })
                .collect();
            let charts = self.fresh_charts();
            self.signal.integral_bounds = integral_bounds;
            self.signal.charts = Some((page, self.shapes_gen, charts));
        }
        self.signal
            .charts
            .as_ref()
            .map_or(&[], |(_, _, c)| c.as_slice())
    }

    /// The charts of the page with their formulas brought up to date: a formula always says what its curve is now,
    /// whatever changed it (drawing, dragging, undo, a deleted area). Not an undo step and no reason to save.
    fn fresh_charts(&mut self) -> Vec<ChartInfo> {
        let mut charts = chart_legend::contents(self.elements());
        let page = self.page_ref();
        let limits = (!self.is_endless_page()).then_some((page.w, page.h));
        let tr = |w: &str| crate::i18n::tx(w);
        for c in &mut charts {
            for shape in c.redrawn() {
                self.cache.remove(&shape.id);
                let found = self
                    .elements_mut()
                    .iter_mut()
                    .find(|e| e.id() == Some(shape.id.as_str()));
                if let Some(e) = found {
                    *e = Element::Shape(shape);
                }
            }
            // One after the other: the next chart sees where the formulas of this one went.
            let around = || chart_legend::obstacles(self.elements(), c);
            let glyphs = &self.diagram.glyphs;
            let Some(spec) = chart_legend::refreshed(c, glyphs, limits, &around, &tr) else {
                continue;
            };
            let id = c.axes.id().to_owned();
            self.cache.remove(&id);
            if let Some(Element::Diagram(d)) = self
                .elements_mut()
                .iter_mut()
                .find(|e| e.id() == Some(id.as_str()))
            {
                spec.write_into(&mut d.s);
                if let Some(axes) = Axes::of(d) {
                    c.axes = axes;
                }
            }
        }
        self.signal.blocks = charts
            .iter()
            .map(|c| c.axes.geo())
            .filter(|g| g.spec.formulas && !g.spec.legend.is_empty())
            .map(|g| {
                let block = chart_legend::layout(g, &self.diagram.glyphs, false);
                (g.id.clone(), block)
            })
            .collect();
        charts
    }

    /// The cached chart with this id (as built for the current state; `None` when stale).
    fn cached_chart(&self, id: &str) -> Option<&ChartInfo> {
        let (page, generation, charts) = self.signal.charts.as_ref()?;
        (*page == self.page_ref().id && *generation == self.shapes_gen)
            .then(|| charts.iter().find(|c| c.axes.id() == id))
            .flatten()
    }

    /// The page is known to have no coordinate system (cache fresh and empty): nothing to focus.
    fn no_charts(&self) -> bool {
        self.signal
            .charts
            .as_ref()
            .is_some_and(|(page, generation, charts)| {
                charts.is_empty() && *page == self.page_ref().id && *generation == self.shapes_gen
            })
    }

    /// The x/y coordinate systems of the open page.
    #[cfg(test)]
    pub(super) fn page_charts(&mut self) -> Vec<Axes> {
        self.chart_cache().iter().map(|c| c.axes.clone()).collect()
    }

    /// The coordinate system at page point `p` (with room for its arrow tips) and the signal nearest to `p` in it.
    fn focus_at(&mut self, p: [f64; 2]) {
        let zoom = f64::from(self.zoom.max(0.05));
        let (pad, near_reach) = (30.0 / zoom, 40.0 / zoom);
        // The frame with room for the move and size handles on its corners counts too (2026-12-18), so the
        // handles stay while the pen goes to them.
        let corner_room = 24.0 / zoom;
        let found = self
            .chart_cache()
            .iter()
            .rev()
            .find(|c| {
                let g = c.axes.geo();
                c.axes.contains(p, pad + diagram::eff_size(g) * 0.8)
                    || (g.rot == 0.0
                        && p[0] >= g.x - corner_room
                        && p[0] <= g.x + g.w + corner_room
                        && p[1] >= g.y - corner_room
                        && p[1] <= g.y + g.h + corner_room)
            })
            .map(|c| {
                let near = c
                    .signals
                    .iter()
                    .filter_map(|shape| {
                        let line = signal::distance(shape, p);
                        let grips = Signal::of(shape)
                            .map(|sig| {
                                sig.grips_near(&c.axes, Some(c.axes.axis(p)[0]), 0.)
                                    .iter()
                                    .map(|g| (g.point[0] - p[0]).hypot(g.point[1] - p[1]))
                                    .fold(f64::INFINITY, f64::min)
                            })
                            .unwrap_or(f64::INFINITY);
                        let d = line.min(grips);
                        (d <= near_reach).then(|| (shape.id.clone(), d))
                    })
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|(id, _)| id);
                (c.axes.id().to_owned(), near, c.axes.axis(p)[0])
            });
        (self.signal.focus, self.signal.near, self.signal.hover_t) = match found {
            Some((chart, near, t)) => (Some(chart), near, Some(t)),
            None => (None, None, None),
        };
    }

    /// Every frame: the coordinate system under the hovering pen or mouse comes into focus. Constant work (the
    /// charts are cached); without a hover (finger) the focus stays where the last press was.
    pub(super) fn update_signal_focus(&mut self, ui: &Ui, view: View) {
        if self.signal.domain.is_some()
            && !matches!(self.sel.as_slice(),[id] if self.editing_domain(id))
        {
            self.signal.domain = None;
        }
        if self.signal.drag.is_some() || self.read_only || self.no_charts() {
            return;
        }
        let Some(pos) = self
            .hover_tip
            .or_else(|| ui.input(|i| i.pointer.hover_pos()))
        else {
            return;
        };
        if !self.canvas_rect.is_some_and(|r| r.contains(pos))
            || self.drawing()
            || ui.input(|i| i.pointer.any_down())
        {
            return;
        }
        let (x, y) = view.to_page(pos);
        self.focus_at([f64::from(x), f64::from(y)]);
    }

    /// A finished pen stroke inside a coordinate system that is a signal becomes one. Two undo steps: undo gives
    /// the ink back, undo again removes it. Drawn over a signal of the same color, it replaces that one (drawing it
    /// again is correcting it); an arrow head drawn onto an impulse that has one already is taken in.
    pub(super) fn try_signal(&mut self, element: &Element) -> bool {
        let Element::Stroke(stroke) = element else {
            return false;
        };
        if self.hl() && !self.read_only && matches!(self.tool, Tool::Pen(_)) {
            return self.try_fill(element, stroke);
        }
        if self.read_only || self.hl() || !matches!(self.tool, Tool::Pen(_)) || stroke.p.len() < 6 {
            return false;
        }
        let Some(b) = geom::element_bounds(element) else {
            return false;
        };
        let zoom = f64::from(self.zoom.max(0.05));
        let middle = [(b.l + b.r) / 2.0, (b.t + b.b) / 2.0];
        let Some(chart) = self
            .chart_cache()
            .iter()
            .rev()
            .find(|c| c.axes.contains(middle, 10.0))
        else {
            return false;
        };
        // A name written at an arrow tip (a "t" whose stem touches the axis there) is a name, not an impulse:
        // `try_tip_name` takes it.
        if chart_grips::names_axis(&chart.axes, element).is_some() {
            return false;
        }
        // Bode plots keep what is drawn as ink (asymptotes, notes); the s-plane only takes poles and zeros.
        let kind = Kind::of(&chart.axes.geo().spec);
        if matches!(kind, Kind::BodeMagnitude | Kind::BodePhase) {
            return false;
        }
        // Keep paths in the cache even when there are many dense graphs on this page.
        let axes = chart.axes.clone();
        let signals_snapshot = chart.signals.clone();
        // A small head drawn at the tip of an impulse: the impulse already has one.
        if (b.r - b.l).max(b.b - b.t) * zoom < 30.0 {
            let tip_near = signals_snapshot.iter().any(|s| {
                Signal::of(s).is_some_and(|sig| {
                    sig.form == Form::Dirac || kritzel_core::impulses::is_train(s)
                }) && s.p.as_chunks::<6>().0.iter().any(|t| {
                    let (tx, ty) = (t[2], t[3]);
                    (middle[0] - tx).hypot(middle[1] - ty) * zoom < 18.0
                })
            });
            if tip_near {
                return true;
            }
        }
        self.signal.focus = Some(axes.id().to_owned());

        // A smooth wave inside another curve can reverse direction as often as
        // hatching. Prefer its fit over both fill recognizers on a wide stroke.
        let candidate = if kind.recognizes_drawing() {
            signal_recognition::recognize(&stroke.p, &axes, zoom)
        } else {
            None
        };
        let wave = (b.r - b.l) > (b.b - b.t) && candidate.is_some_and(|s| s.form == Form::Sine);
        // Unless its lines stand so close in one face that it can only be a hatching.
        let hatches = candidate.is_some_and(|s| s.period.is_some())
            && !signals_snapshot.is_empty()
            && self.hatches_instead(stroke, &axes);
        // A scribble in an area enclosed by curves, the axis or drawn lines: the whole area is filled.
        if kind.recognizes_drawing()
            && !matches!(kind, Kind::ZPlane | Kind::Complex)
            && (!wave || hatches)
            && self.try_area(
                element,
                stroke,
                &axes,
                &signals_snapshot,
                // A signal of its own is wider than the few strokes it takes to hatch a narrow face.
                hatches
                    || candidate.is_none_or(|s| s.form == Form::Line)
                    || (b.r - b.l) * zoom < 45.0,
            )
        {
            return true;
        }
        if hatches {
            return false;
        }

        // Trailing recent strokes on the page plus the just-finished stroke (for multi-stroke gestures).
        let mut recent: Vec<&kritzel_core::model::Stroke> = self
            .elements()
            .iter()
            .rev()
            .take(6)
            .filter_map(|e| match e {
                Element::Stroke(s) => Some(s),
                _ => None,
            })
            .collect();
        recent.reverse();
        recent.push(stroke);

        // 1. Pole (×) or Zero (○) drawn inside a unit-circle z-plane chart.
        if let Some(pz) = signal_transform::recognize_pole_zero(&recent, &axes) {
            self.append_element(element.clone());
            self.snapshot();
            let remove_ids = pz.stroke_ids;
            let chart_id = axes.id().to_owned();
            let els = self.elements_mut();
            els.retain(|e| !e.id().is_some_and(|id| remove_ids.iter().any(|r| r == id)));
            if let Some(Element::Diagram(d)) =
                els.iter_mut().find(|e| e.id() == Some(chart_id.as_str()))
            {
                let mut sp = Spec::from_map(&d.s);
                if pz.is_pole {
                    sp.poles.push(pz.at);
                } else {
                    sp.zeros.push(pz.at);
                }
                sp.tf.clear();
                sp.way.clear();
                sp.write_into(&mut d.s);
            }
            self.sel = vec![chart_id];
            self.selection_scene = None;
            self.invalidate_shapes();
            return true;
        }

        if !kind.recognizes_drawing() {
            return false;
        }

        // 2. Short vertical tick mark crossing the x-axis when x-numbers are hidden.
        if let Some(tick_x) = signal_transform::recognize_axis_tick(stroke, &axes) {
            self.append_element(element.clone());
            self.snapshot();
            let stroke_id = stroke.id.clone();
            let chart_id = axes.id().to_owned();
            let els = self.elements_mut();
            els.retain(|e| e.id() != Some(stroke_id.as_str()));
            if let Some(Element::Diagram(d)) =
                els.iter_mut().find(|e| e.id() == Some(chart_id.as_str()))
            {
                let mut sp = Spec::from_map(&d.s);
                if !sp.x_marks.iter().any(|(v, _)| (v - tick_x).abs() < 0.15) {
                    sp.x_marks.push((tick_x, String::new()));
                }
                sp.write_into(&mut d.s);
            }
            self.selection_scene = None;
            self.invalidate_shapes();
            return true;
        }

        // Drawn past an axis end: the axis grows as if its arrow tip had been dragged (user test 2026-12-19).
        let (found, grown) = match candidate {
            Some(found) => (found, None),
            None => match self.grown_for(&axes, stroke, zoom) {
                Some((found, old, grown, bigger)) => (found, Some((old, grown, bigger))),
                None => return false,
            },
        };
        let axes = match &grown {
            Some((_, _, bigger)) => bigger.clone(),
            None => axes,
        };
        // A short slanted stroke inside a face may be the first line of a hatching: ink until it is clear.
        // An impulse stands upright, give or take an unsteady hand.
        let steepest = match found.form {
            Form::Line | Form::Step | Form::Ramp => 90.,
            Form::Dirac => 78.,
            _ => 0.,
        };
        if !signals_snapshot.is_empty() && self.may_be_hatching(stroke, &axes, zoom, steepest) {
            return false;
        }
        // A straight helper line to a curve (to t₁, to the amplitude, a tangent) or a dashed line stays ink.
        let curves: Vec<&DocShape> = signals_snapshot.iter().collect();
        if signal_recognition::helper_line(
            &stroke.p,
            &found,
            &axes,
            &curves,
            crate::ink::dash_kind(stroke.d) != 0,
            zoom,
        ) {
            return false;
        }
        let axes = &axes;
        self.next_id += 1;
        let id = format!("sg{}-{}", now_ms(), self.next_id);
        let mut shape = found.shape(axes, id.clone(), &stroke.pen, stroke.c, stroke.w);
        shape.d = stroke.d;
        if let Some((seed, rough)) = axes.geo().spec.sketch {
            let seed = kritzel_core::sketch::seed(i64::from(seed), self.next_id);
            kritzel_core::sketch::Sketch::new(seed, rough).store(&mut shape);
        }
        if found.form == Form::Dirac
            && self.join_impulses(element, stroke, axes, &found, &mut shape, grown.as_ref())
        {
            return true;
        }
        // Drawn again over a signal of the same color and kind of line: the new one replaces it.
        let span =
            |s: &DocShape| geom::element_bounds(&Element::Shape(s.clone())).map(|b| (b.l, b.r));
        let Some(chart) = self.cached_chart(axes.id()) else {
            return false;
        };
        let replaced: Vec<String> = span(&shape)
            .map(|(l, r)| {
                chart
                    .signals
                    .iter()
                    .filter(|old| {
                        old.c == shape.c
                            && crate::ink::dash_kind(old.d) == crate::ink::dash_kind(shape.d)
                    })
                    .filter(|old| {
                        Signal::of(old).is_some_and(|o| {
                            o.form == found.form
                                && (found.form != Form::Line
                                    || signal_recognition::retraces_line(&o, &found, axes, zoom))
                                && o.period == found.period
                                && (o.base - found.base).abs() < axes.step_y() * 0.5
                                && (o.t0 - found.t0).abs() <= axes.step_x() * 0.55
                        })
                    })
                    .filter(|old| {
                        span(old).is_some_and(|(ol, or)| {
                            let pad = 6.0 / zoom;
                            let cover = (r.min(or + pad) - l.max(ol - pad)).max(0.0);
                            cover >= 0.6 * (or - ol + 2.0 * pad)
                        })
                    })
                    .map(|old| old.id.clone())
                    .collect()
            })
            .unwrap_or_default();
        let replaced = if replaced.len() == 1 {
            replaced
        } else {
            Vec::new()
        };
        if let Some(old) = chart.signals.iter().find(|s| replaced.contains(&s.id)) {
            signal::inherit_shade(old, &mut shape, axes);
        }
        let chart_id = axes.id().to_owned();
        self.append_element(element.clone());
        if replaced.is_empty() && grown.is_none() {
            self.undo.push(
                kritzel_core::history::ElementEdit::SwapLast(Box::new(element.clone())).into(),
            );
        } else {
            self.snapshot();
        }
        if let Some((old, chart, _)) = &grown {
            let riders = self.chart_tip_riders(old);
            self.reshape_chart(old, chart, &signals_snapshot, &riders);
        }
        let els = self.elements_mut();
        if let Some(last) = els.last_mut() {
            *last = Element::Shape(shape);
        }
        if !replaced.is_empty() {
            // If an area referenced the replaced curve id, point it to the new curve id before refitting.
            if let Some(old_id) = replaced.first() {
                remap_area_curve_id(els, &chart_id, old_id, &id);
            }
            els.retain(|e| !e.id().is_some_and(|i| replaced.iter().any(|r| r == i)));
            self.refit_chart_areas(&chart_id);
        }
        if found.form == Form::Line {
            self.offer_line(id.clone(), axes, &found, false);
        }
        self.sel.retain(|s| !replaced.contains(s));
        self.selection_scene = None;
        self.invalidate_shapes();
        if found.form != Form::Line && kritzel_core::phasor::Phasor::of_signal(&found).is_some() {
            self.offer_pair(&chart_id, &id);
        }
        true
    }

    /// Impulses of one color are one signal with one equation: `x[k] = 2δ[k] + 3δ[k−1]`. An impulse drawn beside
    /// others of its color joins them. A single one stays as it is, with its handles; in a sequence it starts one.
    fn join_impulses(
        &mut self,
        element: &Element,
        stroke: &kritzel_core::model::Stroke,
        axes: &Axes,
        found: &Signal,
        shape: &mut DocShape,
        grown: Option<&(Diagram, Diagram, Axes)>,
    ) -> bool {
        use kritzel_core::impulses;
        let Some(chart) = self.cached_chart(axes.id()) else {
            return false;
        };
        let signals = chart.signals.clone();
        let partners: Vec<&DocShape> = signals
            .iter()
            .filter(|s| impulses::joins(s) && s.c == stroke.c)
            .collect();
        let new = [found.t0, found.height];
        if partners.is_empty() {
            if impulses::on_whole_numbers(axes) {
                impulses::set(shape, axes, &[new]);
            }
            return false;
        }
        let stems = partners.iter().filter_map(|s| impulses::of(s)).flatten();
        let stems: Vec<[f64; 2]> = stems.collect();
        let gone: Vec<String> = partners[1..].iter().map(|s| s.id.clone()).collect();
        let first = partners[0].id.clone();
        self.append_element(element.clone());
        self.snapshot();
        if let Some((old, chart, _)) = grown {
            let riders = self.chart_tip_riders(old);
            self.reshape_chart(old, chart, &signals, &riders);
        }
        let els = self.elements_mut();
        els.retain(|e| {
            e.id() != Some(stroke.id.as_str())
                && !e.id().is_some_and(|i| gone.iter().any(|g| g == i))
        });
        if let Some(Element::Shape(s)) = els.iter_mut().find(|e| e.id() == Some(&first)) {
            impulses::set(s, axes, &stems);
            impulses::add(s, axes, new);
        }
        self.refit_chart_areas(axes.id());
        self.sel.retain(|s| !gone.contains(s));
        self.selection_scene = None;
        self.invalidate_shapes();
        true
    }

    fn offer_line(&mut self, id: String, axes: &Axes, found: &Signal, drawing: bool) {
        self.signal.line_offer = Some(LineOffer {
            id,
            chart_id: axes.id().to_owned(),
            drawn_from: found.t0,
            drawn_to: found.t0 + found.width,
            drawn_t0: found.t0,
            drawn_width: found.width,
            drawn_height: found.height,
            drawn_base: found.base,
            can_ramp: found.height.abs() > 1e-9 && found.base.abs() <= axes.step_y() * 0.35,
            undo: self.undo.len(),
            until: now_ms() as u64 + LINE_OFFER_MS,
            mode: if drawing {
                LineMode::Drawing
            } else if found.from.is_none() && found.to.is_none() {
                LineMode::Full
            } else {
                LineMode::Segment
            },
        });
    }

    /// In a chart the pen edits signals even when circuit tools are enabled.
    pub(super) fn held_in_chart(&mut self, parts: &[Element]) -> bool {
        if self.no_charts() {
            return false;
        }
        let Some(b) = parts.first().and_then(geom::element_bounds) else {
            return false;
        };
        let (x, y) = b.center();
        self.chart_cache().iter().any(|c| {
            c.axes.contains([x, y], 0.) && Kind::of(&c.axes.geo().spec).recognizes_drawing()
        })
    }

    /// Use adjusted endpoints after drag-and-hold. An ignored offer leaves a geometric line.
    pub(super) fn offer_held_line(&mut self) {
        if self.read_only || self.hl() || self.no_wire || self.no_charts() {
            return;
        }
        let Some(Element::Shape(s)) = self.elements().last() else {
            return;
        };
        if s.k != "LINE" || crate::ink::dash_kind(s.d) != 0 {
            return;
        }
        let &[x, y, u, v] = s.p.as_slice() else {
            return;
        };
        let id = s.id.clone();
        let Some(axes) = self
            .chart_cache()
            .iter()
            .rev()
            .find(|c| c.axes.contains([(x + u) / 2., (y + v) / 2.], 0.))
            .map(|c| c.axes.clone())
        else {
            return;
        };
        if Kind::of(&axes.geo().spec).recognizes_drawing()
            && let Some(line) =
                signal_recognition::recognize(&[x, y, 0.5, u, v, 0.5], &axes, self.zoom.into())
            && line.form == Form::Line
        {
            self.offer_line(id, &axes, &line, true);
        }
    }

    /// After a sine was drawn: when the chart now holds another sine of its frequency, offer H(jω) and the phasors
    /// (unless a phasor plane of all the chart's sines already follows it; one made for a pair does not take a new
    /// sine in).
    fn offer_pair(&mut self, chart_id: &str, id: &str) {
        self.signal.pair_offer = None;
        if self.read_only {
            return;
        }
        let followed = self.chart_cache().iter().any(|c| {
            c.axes.geo().spec.link.as_ref().is_some_and(|l| {
                l.src == chart_id && l.mode == "phasors" && l.ids.is_empty() && l.pair.is_none()
            })
        });
        if followed {
            return;
        }
        let choices: Vec<(String, &'static str, TransformMode)> = self
            .suggestion_choices(chart_id, Some(id))
            .into_iter()
            .filter(
                |(_, _, mode)| matches!(mode, TransformMode::Phasors { ids, .. } if ids.len() >= 2),
            )
            .collect();
        if choices.is_empty() {
            return;
        }
        self.signal.pair_offer = Some(PairOffer {
            chart: chart_id.to_owned(),
            id: id.to_owned(),
            undo: self.undo.len(),
            until: now_ms() as u64 + OFFER_MS,
            choices,
        });
    }

    /// A stroke drawn past the end of an axis of `axes` (or above its top): the chart grown to fit it
    /// (`chart_grips::grown_to_fit`) and the signal read on the grown axes, with the chart as it was. Only when most
    /// of the stroke lies in the chart already and it is not a straight line (an arrow drawn into the chart from
    /// outside is a note).
    fn grown_for(
        &self,
        axes: &Axes,
        stroke: &kritzel_core::model::Stroke,
        zoom: f64,
    ) -> Option<(Signal, Diagram, Diagram, Axes)> {
        let pts: Vec<[f64; 2]> = stroke
            .p
            .as_chunks::<3>()
            .0
            .iter()
            .map(|q| [q[0], q[1]])
            .collect();
        let inside = pts
            .iter()
            .filter(|p| axes.contains(**p, 14.0 / zoom))
            .count();
        if inside * 10 < pts.len() * 6 {
            return None;
        }
        let old = self.elements().iter().find_map(|e| match e {
            Element::Diagram(d) if d.id == axes.id() && !e.locked() => Some(d.clone()),
            _ => None,
        })?;
        let grown = chart_grips::grown_to_fit(&old, &pts)?;
        let bigger = Axes::of(&grown)?;
        let found = signal_recognition::recognize(&stroke.p, &bigger, zoom)?;
        (found.form != Form::Line).then_some((found, old, grown, bigger))
    }

    /// A highlighter stroke painted under a curve (2026-12-17): the area over that range becomes shaded and its
    /// integral shows in the chart's formula box. Two undo steps, like a recognized signal.
    fn try_fill(&mut self, element: &Element, stroke: &kritzel_core::model::Stroke) -> bool {
        let Some(b) = geom::element_bounds(element) else {
            return false;
        };
        let middle = [(b.l + b.r) / 2.0, (b.t + b.b) / 2.0];
        let Some(chart) = self
            .chart_cache()
            .iter()
            .rev()
            .find(|c| c.axes.contains(middle, 6.0))
            .cloned()
        else {
            return false;
        };
        if !Kind::of(&chart.axes.geo().spec).recognizes_drawing() || chart.signals.is_empty() {
            return false;
        }
        // A highlighter scribble enclosed between curves fills the entire enclosed face in highlighter look.
        if self.try_area_with_look(
            element,
            stroke,
            &chart.axes,
            &chart.signals,
            Some(AreaLook::Highlighter),
            false,
        ) {
            return true;
        }
        let refs: Vec<&DocShape> = chart.signals.iter().collect();
        let Some(fill) = signal_transform::recognize_fill(stroke, &refs, &chart.axes) else {
            return false;
        };
        self.append_element(element.clone());
        self.snapshot();
        let axes = chart.axes.clone();
        let rgb = self.area_color(&axes, stroke.c, |_| false);
        let els = self.elements_mut();
        els.retain(|e| e.id() != Some(stroke.id.as_str()));
        if let Some(Element::Shape(sh)) = els
            .iter_mut()
            .find(|e| e.id() == Some(fill.signal_id.as_str()))
        {
            signal::set_shade(sh, &axes, Shade::Solid, fill.span);
            sh.extra.insert("shadeColor".into(), rgb.into());
        }
        self.ask_fill(&axes, None, vec![fill.signal_id], stroke, None, rgb);
        if self.chart_formulas {
            self.edit_chart(axes.id(), false, |s| s.formulas = true);
        }
        self.selection_scene = None;
        self.invalidate_shapes();
        true
    }

    /// A scribble inside an area enclosed by curves, the t axis or drawn vertical lines (user wish 2026-12-17:
    /// "scribble a little and it paints the rest, cleverly, and writes the formula"): the whole area is filled in
    /// the scribble's color and its integral shows in the chart's formula box. Two undo steps, like a recognized
    /// signal. For about four seconds chips offer the look (smooth, hand hatching, cross, highlighter).
    pub(super) fn try_chart_fill_before_erase(
        &mut self,
        element: &Element,
        stroke: &kritzel_core::model::Stroke,
        loose: bool,
    ) -> bool {
        if self.read_only || !matches!(self.tool, Tool::Pen(_)) {
            return false;
        }
        let Some(b) = geom::element_bounds(element) else {
            return false;
        };
        let middle = [(b.l + b.r) * 0.5, (b.t + b.b) * 0.5];
        let Some(chart) = self
            .chart_cache()
            .iter()
            .rev()
            .find(|c| c.axes.contains(middle, 10.))
            .cloned()
        else {
            return false;
        };
        let kind = Kind::of(&chart.axes.geo().spec);
        kind.recognizes_drawing()
            && !matches!(kind, Kind::ZPlane | Kind::Complex)
            && self.try_area(element, stroke, &chart.axes, &chart.signals, loose)
    }

    /// `loose`: also a hatching that is not beyond doubt (separate strokes, a zigzag of three lines).
    fn try_area(
        &mut self,
        element: &Element,
        stroke: &kritzel_core::model::Stroke,
        axes: &Axes,
        signals: &[DocShape],
        loose: bool,
    ) -> bool {
        self.try_area_with_look(element, stroke, axes, signals, None, loose)
    }

    /// The last strokes of the page and the one just drawn, for a gesture of several strokes.
    fn recent_marks(&self, stroke: &kritzel_core::model::Stroke) -> Vec<signal_hatch::Mark> {
        let mut out: Vec<_> = (self.elements().iter().rev().take(24))
            .map_while(|e| match e {
                Element::Stroke(s) if !e.locked() && s.id != stroke.id => Some(hatch_mark(s)),
                _ => None,
            })
            .collect();
        out.reverse();
        out.push(hatch_mark(stroke));
        out
    }

    /// A stroke that stays ink though it goes back and forth: the next one may show that both hatch a face.
    pub(super) fn wait_for_more(&mut self, element: &Element) {
        let Element::Stroke(stroke) = element else {
            return;
        };
        if self.read_only || self.hl() || !matches!(self.tool, Tool::Pen(_)) {
            return;
        }
        let points: Vec<[f64; 2]> = (stroke.p.as_chunks::<3>().0.iter())
            .map(|p| [p[0], p[1]])
            .collect();
        if !signal_hatch::may_go_on(&points, f64::from(self.zoom.max(0.05))) {
            return;
        }
        let now = now_ms();
        (self.signal.waiting).retain(|(_, at)| now - at < HATCH_WAIT_MS);
        self.signal.waiting.push((stroke.id.clone(), now));
        if self.chart_suggestions
            && let Some((chart, ..)) = self.face_around(stroke)
        {
            self.signal.fill_offer = Some(FillOffer {
                chart: chart.axes.id().to_owned(),
                stroke: stroke.id.clone(),
                // With the stroke itself, which goes onto the page next.
                undo: self.undo.len() + 1,
                until: (now + HATCH_WAIT_MS) as u64,
            });
        }
    }

    /// The face a stroke that goes back and forth lies in, whether or not that is enough for a hatching.
    fn face_around(
        &mut self,
        stroke: &kritzel_core::model::Stroke,
    ) -> Option<(
        ChartInfo,
        signal_hatch::Hatching,
        kritzel_core::signal_region::Region,
    )> {
        let b = geom::element_bounds(&Element::Stroke(stroke.clone()))?;
        let middle = [(b.l + b.r) * 0.5, (b.t + b.b) * 0.5];
        let chart = (self.chart_cache().iter().rev())
            .find(|c| c.axes.contains(middle, 10.))?
            .clone();
        let kind = Kind::of(&chart.axes.geo().spec);
        if !kind.recognizes_drawing()
            || matches!(kind, Kind::ZPlane | Kind::Complex)
            || chart.signals.is_empty()
        {
            return None;
        }
        let waiting = self.waiting_marks(stroke);
        let hatching = signal_hatch::asked(hatch_mark(stroke), &waiting);
        let (curves, bounds) = kritzel_core::signal_region::chart_curves_and_bounds(
            self.elements(),
            &chart.axes,
            Some(&stroke.id),
        );
        let face = signal_hatch::face(&hatching, &chart.axes, &curves, &bounds)?;
        drop(curves);
        Some((chart, hatching, face))
    }

    /// Fills the face the last stroke lies in, as offered. One undo step gives the stroke back.
    fn accept_fill(&mut self) {
        let Some(offer) = self.signal.fill_offer.take() else {
            return;
        };
        let stroke = self.elements().iter().rev().find_map(|e| match e {
            Element::Stroke(s) if s.id == offer.stroke => Some(s.clone()),
            _ => None,
        });
        if let Some(stroke) = stroke
            && let Some((chart, hatching, face)) = self.face_around(&stroke)
        {
            let (axes, signals) = (&chart.axes, &chart.signals);
            self.fill_face(None, &stroke, axes, signals, None, hatching, face);
        }
    }

    /// Whether the stroke with this id is still waiting for the rest of its hatching.
    pub(super) fn waits(&self, id: &str) -> bool {
        // One after the other: each new stroke gives the ones before it more time.
        let last = self.signal.waiting.iter().map(|w| w.1).max();
        last.is_some_and(|at| now_ms() - at < HATCH_WAIT_MS)
            && self.signal.waiting.iter().any(|w| w.0 == id)
    }

    /// The strokes of this color that wait for the rest of their hatching.
    fn waiting_marks(&self, stroke: &kritzel_core::model::Stroke) -> Vec<signal_hatch::Mark> {
        if self.signal.waiting.is_empty() {
            return Vec::new();
        }
        (self.elements().iter().rev().take(24))
            .filter_map(|e| match e {
                Element::Stroke(s) if !e.locked() && s.c == stroke.c && self.waits(&s.id) => {
                    Some(hatch_mark(s))
                }
                _ => None,
            })
            .collect()
    }

    /// Whether a slanted stroke is short enough for one line of a hatching and lies in a face it could belong to.
    fn may_be_hatching(
        &self,
        stroke: &kritzel_core::model::Stroke,
        axes: &Axes,
        zoom: f64,
        steepest: f64,
    ) -> bool {
        use kritzel_core::signal_region as region;
        let pts: Vec<[f64; 2]> = (stroke.p.as_chunks::<3>().0.iter())
            .map(|p| [p[0], p[1]])
            .collect();
        let (Some(a), Some(b)) = (pts.first(), pts.last()) else {
            return false;
        };
        let steep = signal_hatch::slant(&pts).map(|v| 90. - (90. - v).abs());
        if steep.is_none_or(|v| v > steepest) || (b[0] - a[0]).hypot(b[1] - a[1]) * zoom > 110. {
            return false;
        }
        let (curves, bounds) =
            region::chart_curves_and_bounds(self.elements(), axes, Some(&stroke.id));
        let (y0, y1) = axes.y_range();
        let own: Vec<[f64; 2]> = pts.iter().map(|p| axes.axis(*p)).collect();
        region::find(&own, &curves, &bounds, axes.x_range(), y1 - y0).is_some()
    }

    /// Whether a stroke that fits a wave as well is a hatching ([`signal_hatch::instead_of_wave`]).
    fn hatches_instead(&self, stroke: &kritzel_core::model::Stroke, axes: &Axes) -> bool {
        let pts: Vec<[f64; 2]> = (stroke.p.as_chunks::<3>().0.iter())
            .map(|p| [p[0], p[1]])
            .collect();
        let (curves, bounds) = kritzel_core::signal_region::chart_curves_and_bounds(
            self.elements(),
            axes,
            Some(&stroke.id),
        );
        signal_hatch::instead_of_wave(&pts, axes, &curves, &bounds)
    }

    /// One more line of the hatching that just became a filled face: it belongs to it, no ink stays on top.
    fn goes_on_hatching(&mut self, stroke: &kritzel_core::model::Stroke, axes: &Axes) -> bool {
        use kritzel_core::signal_region as region;
        let Some(last) = (self.signal.hatched.as_ref())
            .filter(|h| h.undo == self.undo.len() && now_ms() - h.at < HATCH_PAUSE_MS)
        else {
            return false;
        };
        let pts: Vec<[f64; 2]> = (stroke.p.as_chunks::<3>().0.iter())
            .map(|p| [p[0], p[1]])
            .collect();
        let area = self.elements().iter().find_map(|e| match e {
            Element::Shape(s) if s.id == last.face => s.extra.get("area"),
            _ => None,
        });
        // An area that ended with the hatching grows along with it.
        if let Some(area) = area
            && region::limits_of(area) != [None; 2]
            && let (Some(a), Some(b)) = (area["a"].as_f64(), area["b"].as_f64())
        {
            let (y0, y1) = axes.y_range();
            let mut own: Vec<[f64; 2]> = pts.iter().map(|p| axes.axis(*p)).collect();
            let (curves, bounds) =
                region::chart_curves_and_bounds(self.elements(), axes, Some(&stroke.id));
            let whole = region::find(&own, &curves, &bounds, axes.x_range(), y1 - y0)
                .filter(|f| f.a <= a + 1e-6 && f.b >= b - 1e-6)
                .filter(|f| signal_hatch::goes_on(&pts, last.slant, &f.polygon, axes));
            let Some(whole) = whole else {
                return false;
            };
            own.extend([[a, 0.], [b, 0.]]);
            let limits = region::own_limits(&whole, &own, axes, &curves, &bounds);
            let (face, chart) = (last.face.clone(), axes.id().to_owned());
            drop(curves);
            for e in self.elements_mut() {
                if let Element::Shape(s) = e
                    && s.id == face
                    && let Some(area) = s.extra.get_mut("area")
                {
                    region::set_limits(area, limits);
                }
            }
            self.refit_chart_areas(&chart);
            return true;
        }
        self.elements().iter().any(|e| {
            matches!(e, Element::Shape(s) if s.id == last.face && {
                let face: Vec<[f64; 2]> =
                    s.p.as_chunks::<2>().0.iter().map(|p| axes.axis(*p)).collect();
                signal_hatch::goes_on(&pts, last.slant, &face, axes)
            })
        })
    }

    /// The color of a new area hatched with `pen`: its own, so that its integral can be told from the others.
    /// `replaced`: whether the area with this `area` entry makes way for the new one.
    fn area_color(
        &self,
        axes: &Axes,
        pen: i64,
        replaced: impl Fn(&serde_json::Value) -> bool,
    ) -> i64 {
        let (mut curves, mut areas) = (vec![axes.geo().spec.color], Vec::new());
        for c in kritzel_core::chart_legend::contents(self.elements()) {
            if c.axes.id() != axes.id() {
                continue;
            }
            for s in &c.signals {
                curves.push(s.c);
                if signal::shade(s) != Shade::None {
                    areas.extend(s.extra.get("shadeColor").and_then(|c| c.as_i64()));
                }
            }
            let other = c.areas.iter().filter(|a| !replaced(&a.extra["area"]));
            areas.extend(other.map(|a| a.f.unwrap_or(a.c)));
        }
        kritzel_core::area_mark::color(pen, &curves, &areas)
    }

    fn try_area_with_look(
        &mut self,
        element: &Element,
        stroke: &kritzel_core::model::Stroke,
        axes: &Axes,
        signals: &[DocShape],
        forced_look: Option<AreaLook>,
        loose: bool,
    ) -> bool {
        use kritzel_core::signal_region as region;
        if self.goes_on_hatching(stroke, axes) {
            if let Some(h) = &mut self.signal.hatched {
                h.at = now_ms();
            }
            return true;
        }
        let zoom = f64::from(self.zoom.max(0.05));
        let one = signal_hatch::hatching(&self.recent_marks(stroke), zoom)
            .map(|h| match forced_look {
                Some(AreaLook::Highlighter) => h.painted(),
                _ => h,
            })
            .filter(|h| loose || h.is_sure());
        let waiting = self.waiting_marks(stroke);
        // Several that were not enough one by one.
        let several = || signal_hatch::together(&waiting, &hatch_mark(stroke), zoom);
        if one.is_none() && !(loose && !waiting.is_empty()) {
            return false;
        }
        let (curves, bounds) =
            region::chart_curves_and_bounds(self.elements(), axes, Some(&stroke.id));
        let in_face = |h: signal_hatch::Hatching| {
            signal_hatch::face(&h, axes, &curves, &bounds).map(|face| (h, face))
        };
        let Some((mut hatching, found)) =
            (one.and_then(in_face)).or_else(|| several().filter(|_| loose).and_then(in_face))
        else {
            return false;
        };
        hatching.take_in(&waiting, &found, axes);
        drop(curves);
        self.fill_face(
            Some(element),
            stroke,
            axes,
            signals,
            forced_look,
            hatching,
            found,
        )
    }

    /// The face hatched with `stroke` becomes a filled area. `element`: the stroke while it is not on the page yet.
    #[allow(clippy::too_many_arguments)]
    fn fill_face(
        &mut self,
        element: Option<&Element>,
        stroke: &kritzel_core::model::Stroke,
        axes: &Axes,
        signals: &[DocShape],
        forced_look: Option<AreaLook>,
        hatching: signal_hatch::Hatching,
        found: kritzel_core::signal_region::Region,
    ) -> bool {
        use kritzel_core::signal_region as region;
        let (curves, bounds) =
            region::chart_curves_and_bounds(self.elements(), axes, Some(&stroke.id));
        let ink: Vec<[f64; 2]> = (hatching.marks.iter().flat_map(|m| &m.points))
            .map(|p| axes.axis(*p))
            .collect();
        // A little hatching fills the rest. Only a density is asked for in parts, its whole area is always 1.
        let here = region::own_limits(&found, &ink, axes, &curves, &bounds);
        let density = signals.iter().any(|s| {
            [&found.upper, &found.lower].contains(&&Some(s.id.clone()))
                && signal::equation(s)
                    .is_some_and(|e| kritzel_core::statistics::Normal::read(e).is_some())
        });
        let limits = if density { here } else { [None; 2] };
        let limited = limits != [None; 2];
        let found = region::limited(found, limits, &curves, &bounds, axes.x_range());
        drop(curves);
        // The area as a fill shape (like the paint bucket's), just above the chart so its curves stay on top.
        let next = &found;
        let rgb = self.area_color(axes, stroke.c, |old| {
            let near = |key: &str, v: f64| old[key].as_f64().is_some_and(|o| (o - v).abs() < 1e-6);
            near("a", next.a) && near("b", next.b) && {
                let is = |key: &str, id: &Option<String>| {
                    old[key].as_str().unwrap_or("") == id.as_deref().unwrap_or("")
                };
                is("up", &next.upper) && is("lo", &next.lower)
            }
        });
        let mut extra = kritzel_core::model::Extra::new();
        extra.insert(kritzel_core::region_fill::REGION_KEY.into(), true.into());
        self.next_id += 1;
        let id = format!("ar{}-{}", now_ms(), self.next_id);
        let mut shape = DocShape {
            id: id.clone(),
            k: "POLY".into(),
            pen: "BALLPOINT".into(),
            c: rgb,
            w: 1.5,
            p: Vec::new(),
            d: None,
            f: Some(rgb | 0x5900_0000),
            extra,
        };
        if limited {
            region::write_area_meta(&mut shape, axes, &found);
            region::set_limits(shape.extra.get_mut("area").unwrap(), limits);
        } else {
            region::write_marked_area(&mut shape, axes, &found, signals, &bounds);
        }
        let look = forced_look.unwrap_or_else(|| {
            if axes.geo().spec.sketch.is_some() || hatching.is_lines() {
                AreaLook::Hatch
            } else {
                AreaLook::Smooth
            }
        });
        self.next_id += 1;
        set_area_look(&mut shape, look, self.next_id as u32);
        if let Some(element) = element {
            self.append_element(element.clone());
        }
        self.snapshot();
        let chart_id = axes.id().to_owned();
        let els = self.elements_mut();
        // Recolor a face instead of stacking identical translucent fills and integrals.
        els.retain(|e| {
            if hatching.marks.iter().any(|m| e.id() == Some(m.id.as_str())) {
                return false;
            }
            let Element::Shape(old) = e else {
                return true;
            };
            let Some(previous) = old.extra.get("area") else {
                return true;
            };
            !region::same_face(previous, &shape.extra["area"])
        });
        // Above the areas before it, so that A₁ stays A₁.
        let at = els
            .iter()
            .rposition(|e| match e {
                Element::Diagram(d) => d.id == chart_id,
                Element::Shape(s) => s.extra.get("area").is_some_and(|a| a["chart"] == *chart_id),
                _ => false,
            })
            .map_or(els.len(), |i| i + 1);
        els.insert(at, Element::Shape(shape));
        if self.chart_formulas {
            self.edit_chart(&chart_id, false, |s| s.formulas = true);
        }
        let sources = signals
            .iter()
            .filter(|s| found.upper.as_ref() == Some(&s.id) || found.lower.as_ref() == Some(&s.id))
            .map(|s| s.id.clone())
            .collect();
        self.signal.hatched =
            (hatching.slant().filter(|_| hatching.is_lines())).map(|slant| Hatched {
                face: id.clone(),
                undo: self.undo.len(),
                slant,
                at: now_ms(),
            });
        self.ask_fill(axes, Some(id), sources, stroke, Some(look), rgb);
        if let Some(q) = self.signal.question.as_mut().filter(|_| !limited) {
            q.here = here;
        }
        self.selection_scene = None;
        self.invalidate_shapes();
        true
    }

    /// Recomputes every filled area of `chart_id` after any curve or axis change. Zero work when the chart has none.
    fn refit_chart_areas(&mut self, chart_id: &str) {
        if kritzel_core::signal_region::refit_chart_areas(self.elements_mut(), chart_id) {
            self.invalidate_shapes();
        }
    }

    /// The six-second choice after drawing a straight line or constant into a coordinate system:
    /// point-to-point segment ("Strecke") vs continuous line across the whole axis ("Durchgehende Gerade").
    fn apply_line_offer(&mut self, mode: LineMode, now: u64) {
        let Some(o) = self.signal.line_offer.as_mut() else {
            return;
        };
        let (id, chart_id) = (o.id.clone(), o.chart_id.clone());
        let next = match mode {
            LineMode::Drawing => return,
            LineMode::Segment => Signal {
                form: Form::Line,
                t0: o.drawn_t0,
                width: o.drawn_width,
                height: o.drawn_height,
                base: o.drawn_base,
                period: None,
                from: Some(o.drawn_from),
                to: Some(o.drawn_to),
            },
            LineMode::Full => Signal {
                form: Form::Line,
                t0: o.drawn_t0,
                width: o.drawn_width,
                height: o.drawn_height,
                base: o.drawn_base,
                period: None,
                from: None,
                to: None,
            },
            LineMode::Ramp => Signal {
                form: Form::Ramp,
                t0: o.drawn_t0,
                width: o.drawn_width,
                height: o.drawn_height,
                base: o.drawn_base,
                period: None,
                from: None,
                to: None,
            },
        };
        o.mode = mode;
        o.until = now + LINE_OFFER_MS;
        let Some(axes) = self.elements().iter().find_map(|e| match e {
            Element::Diagram(d) if d.id == chart_id => Axes::of(d),
            _ => None,
        }) else {
            return;
        };
        if let Some(Element::Shape(s)) = self
            .elements_mut()
            .iter_mut()
            .find(|e| e.id() == Some(id.as_str()))
        {
            s.k = signal::KIND.into();
            next.apply(s, &axes);
        }
        self.refit_chart_areas(&chart_id);
        self.dirty = true;
        self.selection_scene = None;
        self.invalidate_shapes();
    }

    /// What a pen tap at (x, y) selects in a coordinate system (`chart_pick`).
    pub(super) fn signal_tap_target(&mut self, x: f64, y: f64) -> Option<String> {
        self.chart_pick([x, y], 10.)
    }

    /// What a tap selects in a coordinate system: first the whole chart, also on a curve; a curve only once its
    /// chart or another curve of it is selected (user feedback 2026-12-18: moving or resizing the chart picked up a
    /// curve by accident; "first the whole, then the part", as with charts in office programs). The bar's
    /// "Diagramm" segment goes back up.
    pub(super) fn chart_pick(&mut self, p: [f64; 2], pixels: f64) -> Option<String> {
        if let Some(chart) = self.bracket_at(p, pixels) {
            return Some(chart);
        }
        let (hit, chart) = self.chart_hit(p, pixels).or_else(|| self.integral_hit(p))?;
        Some(if hit == chart || self.inside_chart(&chart) {
            hit
        } else {
            chart
        })
    }

    /// Whether the selection is this chart or one of its curves.
    pub(super) fn inside_chart(&mut self, chart: &str) -> bool {
        let [id] = self.sel.as_slice() else {
            return false;
        };
        let id = id.clone();
        id == chart
            || (self.chart_cache().iter())
                .filter(|c| c.axes.id() == chart)
                .any(|c| c.signals.iter().chain(&c.areas).any(|s| s.id == id))
    }

    pub(super) fn is_chart_area(&self, id: &str) -> bool {
        (self.elements().iter())
            .any(|e| matches!(e, Element::Shape(s) if s.id == id && s.extra.contains_key("area")))
    }

    /// The selected area under or between curves, with its chart.
    fn selected_area(&mut self) -> Option<(DocShape, String)> {
        let [id] = self.sel.as_slice() else {
            return None;
        };
        let id = id.clone();
        (self.chart_cache().iter()).find_map(|c| {
            let area = c.areas.iter().find(|a| a.id == id)?;
            Some((area.clone(), c.axes.id().to_owned()))
        })
    }

    /// The coordinate system a curve belongs to (a chart's own id gives the chart).
    pub(super) fn owning_chart(&mut self, id: &str) -> Option<String> {
        self.chart_cache()
            .iter()
            .find(|c| c.axes.id() == id || c.signals.iter().chain(&c.areas).any(|s| s.id == id))
            .map(|c| c.axes.id().to_owned())
    }

    /// The nearest curve or axis line at `p`: closest visible path wins before either axis, independent of the order
    /// in the file.
    pub(super) fn chart_target(&mut self, p: [f64; 2], pixels: f64) -> Option<String> {
        self.chart_hit(p, pixels).map(|(hit, _)| hit)
    }

    /// Like `chart_target`, with the chart the hit belongs to.
    fn chart_hit(&mut self, p: [f64; 2], pixels: f64) -> Option<(String, String)> {
        let reach = pixels / f64::from(self.zoom.max(0.05));
        let charts = self.chart_cache();
        let nearest = charts
            .iter()
            .rev()
            .flat_map(|c| c.signals.iter().rev().map(move |s| (s, c)))
            .filter(|(_, c)| c.axes.contains(p, reach))
            .map(|(s, c)| (s, c, signal::distance(s, p)))
            .filter(|(s, _, d)| *d <= reach + s.w * 0.5)
            .min_by(|a, b| a.2.total_cmp(&b.2));
        if let Some((s, c, _)) = nearest {
            let id = s.id.clone();
            let chart = c.axes.id().to_owned();
            self.signal.contact = Some((id.clone(), c.axes.axis(p)[0]));
            return Some((id, chart));
        }
        if let Some(axis) = charts
            .iter()
            .rev()
            .find(|c| c.axes.axis_hit(p, reach * 0.65))
        {
            return Some((axis.axes.id().to_owned(), axis.axes.id().to_owned()));
        }
        // A written formula stands for its curve, a filled place for its area.
        self.legend_at(p, reach * 0.4).or_else(|| self.area_at(p))
    }

    /// The filled area at `p`, the one on top first.
    fn area_at(&mut self, p: [f64; 2]) -> Option<(String, String)> {
        (self.chart_cache().iter().rev())
            .flat_map(|c| c.areas.iter().rev().map(move |a| (a, c)))
            .find(|(a, _)| geom::polygon_contains(a.p.as_chunks::<2>().0, p))
            .map(|(a, c)| (a.id.clone(), c.axes.id().to_owned()))
    }

    pub(super) fn chart_selection(&self) -> bool {
        let [id] = self.sel.as_slice() else {
            return false;
        };
        self.elements().iter().any(|e| match e {
            Element::Shape(s) => {
                s.id == *id && (s.k == signal::KIND || s.extra.contains_key("area"))
            }
            Element::Diagram(d) => d.id == *id && Axes::of(d).is_some(),
            _ => false,
        })
    }

    fn contact(&self, id: &str) -> Option<f64> {
        self.signal
            .contact
            .as_ref()
            .filter(|(s, _)| s == id)
            .map(|(_, t)| *t)
    }

    fn spacing(&self) -> f64 {
        (if cfg!(target_os = "android") {
            50.
        } else {
            28.
        }) / f64::from(self.zoom.max(0.05))
    }

    pub(super) fn signal_owner(&self) -> Option<Source> {
        self.signal.drag.as_ref().and(self.signal.source)
    }

    /// The selected signal with its axes, when exactly one signal in a coordinate system is selected.
    pub(super) fn selected_signal(&self) -> Option<(DocShape, Signal, Axes)> {
        let [id] = &self.sel[..] else {
            return None;
        };
        let shape = self.elements().iter().find_map(|e| match e {
            Element::Shape(s) if &s.id == id && s.k == signal::KIND && !e.locked() => Some(s),
            _ => None,
        })?;
        let sig = Signal::of(shape)?;
        let axes = signal::axes_for(self.elements(), shape)?;
        Some((shape.clone(), sig, axes))
    }

    /// The selected coordinate system, when exactly one unturned x/y one is selected.
    pub(super) fn selected_coordinate_system(&self) -> Option<(Diagram, Axes)> {
        let [id] = &self.sel[..] else {
            return None;
        };
        self.elements().iter().find_map(|e| match e {
            Element::Diagram(d) if &d.id == id && !e.locked() && d.rot.unwrap_or(0.0) == 0.0 => {
                Axes::of(d).map(|a| (d.clone(), a))
            }
            _ => None,
        })
    }

    /// After an eraser stroke (in its undo step): a signal the eraser cut keeps what is left as its model, a shorter
    /// range or two signals (`signal::settle_cut`), so the spectrum, the formula box and a later drag see what is drawn.
    /// Looks only at signals with a cut, once per eraser stroke.
    pub(super) fn settle_erased_signals(&mut self) {
        kritzel_core::signal_region::prune_areas(self.elements_mut());
        let cut: Vec<String> = self
            .elements()
            .iter()
            .filter_map(|e| match e {
                Element::Shape(s)
                    if s.k == signal::KIND && s.extra.contains_key(kritzel_core::geom::CUT_KEY) =>
                {
                    Some(s.id.clone())
                }
                _ => None,
            })
            .collect();
        if cut.is_empty() {
            return;
        }
        let homes: Vec<(String, Axes)> = cut
            .iter()
            .filter_map(|id| {
                let chart = self
                    .chart_cache()
                    .iter()
                    .find(|c| c.signals.iter().any(|s| &s.id == id))?;
                Some((id.clone(), chart.axes.clone()))
            })
            .collect();
        let mut changed = false;
        for (id, axes) in homes {
            let Some(index) = self
                .elements()
                .iter()
                .position(|e| matches!(e, Element::Shape(s) if s.id == id))
            else {
                continue;
            };
            let Element::Shape(shape) = &self.elements()[index] else {
                continue;
            };
            let shape = shape.clone();
            let mut n = self.next_id;
            let stamp = now_ms();
            let Some(parts) = signal::settle_cut(&shape, &axes, || {
                n += 1;
                format!("sg{stamp}-{n}")
            }) else {
                continue;
            };
            self.next_id = n;
            let pieces: Vec<String> = parts.iter().map(|p| p.id.clone()).collect();
            self.elements_mut()
                .splice(index..=index, parts.into_iter().map(Element::Shape));
            // A chart made from this signal alone (its spectrum) takes in every piece of it.
            if pieces.len() > 1 {
                for e in self.elements_mut().iter_mut() {
                    if let Element::Diagram(d) = e {
                        let mut spec = Spec::from_map(&d.s);
                        if spec
                            .link
                            .as_mut()
                            .is_some_and(|l| l.adopt_pieces(&id, &pieces))
                        {
                            spec.write_into(&mut d.s);
                        }
                    }
                }
            }
            self.refit_chart_areas(axes.id());
            changed = true;
        }
        if changed {
            kritzel_core::signal_region::prune_areas(self.elements_mut());
            self.selection_scene = None;
            self.invalidate_shapes();
        }
    }

    /// Handwriting at the arrow tip of a chart that writes its own name there (an inserted chart, user test
    /// 2026-12-19): the user names the axis, so the chart's own name steps aside (`hxn`, `hyn`). The stroke and the
    /// hidden name are one undo step; erasing the handwriting brings the name back (`restore_tip_names`). Runs on
    /// lift only, over the cached charts.
    pub(super) fn try_tip_name(&mut self, element: &Element) -> bool {
        if self.read_only || self.hl() || !matches!(element, Element::Stroke(_)) {
            return false;
        }
        let hit = self.chart_cache().iter().find_map(|c| {
            let spec = &c.axes.geo().spec;
            let end = chart_grips::names_axis(&c.axes, element)?;
            let shown = match end {
                AxisEnd::XMax => !spec.x_name.trim().is_empty() && !spec.hide_x_name,
                AxisEnd::YMax => !spec.y_name.trim().is_empty() && !spec.hide_y_name,
                _ => false,
            };
            shown.then(|| (c.axes.id().to_owned(), end))
        });
        let Some((chart, end)) = hit else {
            return false;
        };
        // One step: the snapshot before the stroke is what undo brings back, the stroke's own step goes.
        self.snapshot();
        self.append_element(element.clone());
        self.undo.pop();
        self.edit_chart(&chart, false, |s| match end {
            AxisEnd::XMax => s.hide_x_name = true,
            _ => s.hide_y_name = true,
        });
        self.invalidate_shapes();
        true
    }

    /// The arrow tips of charts with a hidden name that have handwriting at them now (before an eraser stroke).
    pub(super) fn named_tips(&mut self) -> Vec<(String, AxisEnd)> {
        let charts: Vec<Axes> = self
            .chart_cache()
            .iter()
            .filter(|c| {
                let s = &c.axes.geo().spec;
                s.hide_x_name || s.hide_y_name
            })
            .map(|c| c.axes.clone())
            .collect();
        if charts.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::new();
        for axes in charts {
            for (end, _) in chart_grips::tip_riders(&axes, self.elements()) {
                let item = (axes.id().to_owned(), end);
                if !out.contains(&item) {
                    out.push(item);
                }
            }
        }
        out
    }

    /// After an eraser stroke: a tip whose handwriting is all gone shows the chart's own name again (in the eraser's
    /// undo step). `before`: [`Self::named_tips`] from before the stroke.
    pub(super) fn restore_tip_names(&mut self, before: Vec<(String, AxisEnd)>) {
        if before.is_empty() {
            return;
        }
        let now = self.named_tips();
        let mut changed = false;
        for (chart, end) in before {
            if now.contains(&(chart.clone(), end)) {
                continue;
            }
            self.edit_chart(&chart, false, |s| match end {
                AxisEnd::XMax => s.hide_x_name = false,
                _ => s.hide_y_name = false,
            });
            changed = true;
        }
        if changed {
            self.invalidate_shapes();
        }
    }

    /// A tap on a number of the selected coordinate system: the number becomes a field there (no pop-up). Typing
    /// another number relabels that axis, the drawing stays (`signal_domain::relabel_axis`).
    pub(super) fn open_tick_edit(&mut self, x: f64, y: f64) -> bool {
        if self.read_only {
            return false;
        }
        if let Some(id) = self.bracket_at([x, y], 12.) {
            return self.edit_bracket(id);
        }
        let Some((chart, axes)) = self.selected_coordinate_system() else {
            return false;
        };
        let px = 1.0 / f64::from(self.zoom.max(0.05));
        let Some((on_x, value)) = chart_grips::tick_at(&axes, [x, y], px) else {
            return false;
        };
        let spec = &axes.geo().spec;
        // The k of a sequence counts samples: it stays whole.
        if on_x && Kind::of(spec) == Kind::Sequence {
            return false;
        }
        let text = if on_x && spec.x_pi {
            diagram::format_pi(value, spec.x.step)
        } else {
            signal::format_value(value)
        };
        self.signal.tick_edit = Some(TickEdit {
            chart: chart.id,
            x: on_x,
            value,
            text,
            focused: false,
        });
        true
    }

    /// Relabels the axis of a typed tick number: the tick reads the typed number, the other numbers of that axis
    /// follow, signals keep their place (one undo step). A chart that follows its source keeps its axes.
    fn apply_tick_edit(&mut self, edit: &TickEdit) {
        let Some(chart) = self.elements().iter().find_map(|e| match e {
            Element::Diagram(d) if d.id == edit.chart && !e.locked() => Some(d.clone()),
            _ => None,
        }) else {
            return;
        };
        let spec = Spec::from_map(&chart.s);
        let Some(new) = number_value(&edit.text) else {
            if !edit.text.trim().is_empty() {
                self.pending_toast = Some("Bitte eine Zahl eingeben, z. B. 10 oder 2π".into());
            }
            return;
        };
        if (new - edit.value).abs() < 1e-12 {
            return;
        }
        if spec.link.is_some() {
            self.pending_toast =
                Some("Folgt seiner Quelle – erst „Verbindung lösen“, dann neu beschriften".into());
            return;
        }
        let (mut next, factor) = match signal_domain::relabel_axis(&spec, edit.x, edit.value, new) {
            Ok(done) => done,
            Err(why) => {
                self.pending_toast = Some(why.into());
                return;
            }
        };
        // A complex plane keeps one scale on both axes (angles and circles stay true): both are relabeled.
        let plane = spec.y_imag && !spec.x_log && !spec.y_log;
        if plane && let Ok((both, _)) = signal_domain::relabel_axis(&next, !edit.x, 1.0, factor) {
            next = both;
        }
        let mut relabeled = chart.clone();
        next.write_into(&mut relabeled.s);
        let Some(axes) = Axes::of(&relabeled) else {
            return;
        };
        let (fx, fy) = if plane {
            (factor, factor)
        } else if edit.x {
            (factor, 1.0)
        } else {
            (1.0, factor)
        };
        let signals: Vec<String> = self
            .chart_cache()
            .iter()
            .find(|c| c.axes.id() == chart.id)
            .map(|c| c.signals.iter().map(|s| s.id.clone()).collect())
            .unwrap_or_default();
        self.snapshot();
        for e in self.elements_mut().iter_mut() {
            match e {
                Element::Diagram(d) if d.id == chart.id => *d = relabeled.clone(),
                Element::Shape(s) if signals.contains(&s.id) => {
                    signal::relabel(s, &axes, fx, fy);
                }
                _ => {}
            }
        }
        self.refit_chart_areas(&chart.id);
        self.selection_scene = None;
        self.invalidate_shapes();
    }

    /// Where the axis end handles of a chart sit (page points).
    fn axis_ends(axes: &Axes) -> Vec<(AxisEnd, [f64; 2])> {
        chart_grips::axis_ends(axes).to_vec()
    }

    /// Reach of a handle in screen points for this input.
    fn screen_reach(src: Source) -> f64 {
        if src == Source::Touch {
            REACH_FINGER
        } else {
            REACH_PEN
        }
    }

    fn reach(&self, src: Source) -> f64 {
        Self::screen_reach(src) / f64::from(self.zoom.max(0.05))
    }

    /// The handle of a coordinate system (move, size, axis end) at page point (x, y) for this input
    /// (`kritzel_core::chart_grips`).
    fn chart_grip_at(&self, axes: &Axes, x: f64, y: f64, src: Source) -> Option<ChartGrip> {
        let px = 1.0 / f64::from(self.zoom.max(0.05));
        chart_grips::grip_at(axes, [x, y], px, Self::screen_reach(src))
    }

    /// Starts dragging a handle of a coordinate system: an axis end changes its range, the move handle selects the
    /// chart and moves it with what lies in it, the size handle selects it and stretches it (`start_chart_resize`).
    fn start_chart_grip(
        &mut self,
        chart: Diagram,
        axes: &Axes,
        grip: ChartGrip,
        src: Source,
        press: [f64; 2],
    ) -> bool {
        match grip {
            ChartGrip::Axis(end) => {
                self.start_axis_grab(chart, end, press);
                true
            }
            ChartGrip::Move | ChartGrip::Resize => {
                self.signal.focus = Some(chart.id.clone());
                self.signal.drawing_in = None;
                self.sel = vec![chart.id.clone()];
                self.sel_bar = None;
                self.selection_scene = None;
                self.cancel_signal_entry();
                let (x, y) = (press[0] as f32, press[1] as f32);
                if grip == ChartGrip::Move {
                    self.begin_selection_move(src, x, y)
                } else {
                    self.start_chart_resize(
                        x,
                        y,
                        chart_grips::keeps_proportions(axes),
                        (CHART_MIN_W, CHART_MIN_H),
                    )
                }
            }
        }
    }

    /// Press on a handle: of the selected signal (or its line, to shift it), of an axis end of the selected or the
    /// focused coordinate system, or of the signal near the pointer in the focused one. No selecting first (user wish
    /// 2026-12-14): pressing where a handle is means dragging it; pressing anywhere else draws as usual. A pen press in
    /// a coordinate system shows its helper lines while drawing. Pen, mouse and finger.
    pub(super) fn begin_signal_drag(&mut self, src: Source, x: f32, y: f32) -> bool {
        if self.read_only
            || self.signal.drag.is_some()
            || self.hl()
            || !matches!(
                self.tool,
                Tool::Pen(_) | Tool::Lasso | Tool::Hand | Tool::Shape
            )
        {
            return false;
        }
        // An implicit selection (e.g. just inserted) is not consent to edit with a finger.
        // An unselected chart must also leave the start of a lasso loop alone.
        if (src == Source::Touch && !self.explicit_pinch_selection())
            || (self.tool == Tool::Lasso
                && !self.chart_selection()
                && self.selected_integral().is_none())
        {
            return false;
        }
        self.signal.source = Some(src);
        if let Some((chart, initial)) = self.selected_integral() {
            let pad = 10. / f64::from(self.zoom);
            let grab = [f64::from(x), f64::from(y)];
            if grab[0] <= chart.x + pad
                || grab[0] >= chart.x + chart.w - pad
                || grab[1] <= chart.y + pad
                || grab[1] >= chart.y + chart.h - pad
            {
                return false;
            }
            if self
                .signal
                .entry
                .as_ref()
                .is_some_and(|e| matches!(e.kind, Field::Surface | Field::Bounds))
            {
                return false;
            }
            if self.editing_domain(&chart.id) {
                return self.begin_trace(&chart, src, grab);
            }
            let mode = self.plot_mode(&chart.id, initial);
            self.signal.drag = Some(Drag::Plot(Box::new(PlotDrag {
                chart,
                initial,
                mode,
                grab,
                stepped: false,
            })));
            return true;
        }
        let (x, y) = (f64::from(x), f64::from(y));
        let reach = self.reach(src);
        // A curve is selected: the move and size handles of its chart, drawn beside the frame, still win over the
        // curve's line and ends, unless one of the curve's own handle dots is closer (user feedback 2026-12-18:
        // resizing the chart dragged the curve instead).
        if let Some((shape, _, axes)) = self.selected_signal()
            && let Some(grip @ (ChartGrip::Move | ChartGrip::Resize)) =
                self.chart_grip_at(&axes, x, y, src)
            && signal::hit_near(
                &shape,
                &axes,
                [x, y],
                reach,
                self.contact(&shape.id),
                self.spacing(),
            )
            .is_none_or(|(role, at)| {
                let grip_at = chart_grips::grips(&axes, 1.0 / f64::from(self.zoom.max(0.05)))
                    .into_iter()
                    .find(|(g, _)| *g == grip)
                    .map_or(f64::INFINITY, |(_, p)| (p[0] - x).hypot(p[1] - y));
                matches!(role, Role::Shift | Role::Start | Role::End)
                    || (at[0] - x).hypot(at[1] - y) > grip_at
            })
            && let Some(Element::Diagram(chart)) = self
                .elements()
                .iter()
                .find(|e| e.id() == Some(axes.id()) && !e.locked())
                .cloned()
        {
            return self.start_chart_grip(chart, &axes, grip, src, [x, y]);
        }
        // The tip of a phasor (its plane or the phasor selected): the source signal follows the drag.
        let plane = self
            .selected_signal()
            .map(|(_, _, a)| a.id().to_owned())
            .or_else(|| self.selected_coordinate_system().map(|(c, _)| c.id));
        if let Some(plane) = plane
            && let Some(of) = self.phasor_tip_at(&plane, x, y, reach)
        {
            self.start_phasor_grab(plane, of, [x, y]);
            return true;
        }
        if let Some((shape, sig, axes)) = self.selected_signal()
            && let Some((role, at)) = signal::hit_near(
                &shape,
                &axes,
                [x, y],
                reach,
                self.contact(&shape.id),
                self.spacing(),
            )
            && (role != Role::Shift
                || (sig.form != Form::Equation
                    // A phasor is steered by its tip; shifting the arrow sideways means nothing in its plane.
                    && signal::phasor_of(&shape).is_none()
                    && self.chart_target([x, y], 10.).as_ref() == Some(&shape.id)))
        {
            // At low zoom the last value and the arrow tip may be closer than one pen target.
            if matches!(role, Role::End | Role::Start | Role::Shift)
                && let Some(ChartGrip::Axis(end)) = self.chart_grip_at(&axes, x, y, src)
                && let Some((_, tip)) = Self::axis_ends(&axes).into_iter().find(|(e, _)| *e == end)
                && (x - tip[0]).hypot(y - tip[1]) < signal::distance(&shape, [x, y])
                && let Some(Element::Diagram(chart)) = self
                    .elements()
                    .iter()
                    .find(|e| e.id() == Some(axes.id()) && !e.locked())
                    .cloned()
            {
                self.start_axis_grab(chart, end, [x, y]);
                return true;
            }
            self.start_signal_grab(shape, sig, axes, role, at, [x, y]);
            return true;
        }
        if let Some((chart, axes)) = self.selected_coordinate_system() {
            if let Some(pair) = axes.geo().spec.bracket_handles()
                && let Some((index, _)) = pair
                    .iter()
                    .enumerate()
                    .map(|(i, q)| {
                        let [a, b] = axes.page(*q);
                        (i, (a - x).hypot(b - y))
                    })
                    .filter(|(_, dist)| *dist <= reach)
                    .min_by(|a, b| a.1.total_cmp(&b.1))
            {
                self.signal.drag = Some(Drag::Bracket(Box::new(BracketDrag {
                    chart,
                    axes,
                    index,
                    grab: [x, y],
                    stepped: false,
                    current: pair[index][0],
                })));
                return true;
            }
            if let Some((is_pole, index)) = Self::pole_zero_at(&axes, x, y, reach) {
                self.start_pole_zero_grab(chart, axes, is_pole, index, [x, y]);
                return true;
            }
            if let Some(grip) = self.chart_grip_at(&axes, x, y, src) {
                return self.start_chart_grip(chart, &axes, grip, src, [x, y]);
            }
        }
        if src == Source::Touch || self.tool == Tool::Lasso {
            return false;
        }
        // Not selected: what is in focus where the press lands (a press focuses too, touch has no hover).
        self.focus_at([x, y]);
        let focus = self.signal.focus.clone();
        if let Some(chart_id) = &focus {
            // Smaller reach than for a selected object, so strokes that start near a handle still draw.
            let grip_reach = reach * 0.75;
            if let Some(of) = self.phasor_tip_at(chart_id, x, y, grip_reach) {
                self.start_phasor_grab(chart_id.clone(), of, [x, y]);
                return true;
            }
            let axes = self.cached_chart(chart_id).map(|c| c.axes.clone());
            if let Some(axes) = axes {
                if let Some((is_pole, index)) = Self::pole_zero_at(&axes, x, y, reach)
                    && let Some(Element::Diagram(chart)) = self
                        .elements()
                        .iter()
                        .find(|e| e.id() == Some(chart_id.as_str()))
                        .cloned()
                {
                    self.start_pole_zero_grab(chart, axes, is_pole, index, [x, y]);
                    return true;
                }
                if let Some(grip) = self.chart_grip_at(&axes, x, y, src)
                    && let Some(Element::Diagram(chart)) = self
                        .elements()
                        .iter()
                        .find(|e| e.id() == Some(chart_id.as_str()))
                        .cloned()
                {
                    return self.start_chart_grip(chart, &axes, grip, src, [x, y]);
                }
            }
            // Only drawn handles can be grabbed: with a chart or a curve selected the faint handles of the curve under
            // the pen are not shown, so they do not catch the pen either (user feedback 2026-12-18).
            let near = self
                .signal
                .near
                .clone()
                .filter(|_| !self.chart_selection())
                .and_then(|id| {
                    let c = self.cached_chart(chart_id)?;
                    let shape = c.signals.iter().find(|s| s.id == id)?.clone();
                    Some((shape, c.axes.clone()))
                });
            if let Some((shape, axes)) = near
                && let Some(sig) = Signal::of(&shape)
                && let Some((role, at)) = signal::hit_near(
                    &shape,
                    &axes,
                    [x, y],
                    grip_reach,
                    self.signal.hover_t,
                    self.spacing(),
                )
                && !matches!(role, Role::Shift | Role::Start | Role::End)
            {
                self.signal.contact = Some((shape.id.clone(), axes.axis([x, y])[0]));
                self.sel = vec![shape.id.clone()];
                self.sel_bar = None;
                self.start_signal_grab(shape, sig, axes, role, at, [x, y]);
                return true;
            }
        }
        if matches!(self.tool, Tool::Pen(_)) && !self.hl() {
            self.signal.drawing_in = focus;
        }
        false
    }

    /// The phasor arrows of chart `plane` that can steer their source signal: (source signal id, tip on the page).
    fn steerable_tips(&self, plane: &str) -> Vec<(String, [f64; 2])> {
        let Some(chart) = self.cached_chart(plane) else {
            return Vec::new();
        };
        if self.read_only {
            return Vec::new();
        }
        chart
            .signals
            .iter()
            .filter_map(|s| {
                let of = signal::phasor_of(s)?;
                let sig = Signal::of(s)?;
                let tip = *signal::sampled_points(s).last()?;
                // Only the cached charts are looked at (painted every frame): never the whole page.
                let steerable = self.signal.charts.as_ref().is_some_and(|(_, _, charts)| {
                    charts.iter().flat_map(|c| c.signals.iter()).any(|src| {
                        src.id == of
                            && Signal::of(src).is_some_and(|g| {
                                g.period.is_some()
                                    && !matches!(
                                        g.form,
                                        Form::Equation | Form::Discrete | Form::Sampled
                                    )
                            })
                    })
                });
                steerable.then(|| {
                    (
                        of.to_owned(),
                        chart.axes.page([tip[0] + sig.t0, tip[1] + sig.base]),
                    )
                })
            })
            .collect()
    }

    fn phasor_tip_at(&self, plane: &str, x: f64, y: f64, reach: f64) -> Option<String> {
        self.steerable_tips(plane)
            .into_iter()
            .map(|(of, p)| (of, (p[0] - x).hypot(p[1] - y)))
            .filter(|(_, d)| *d <= reach)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(of, _)| of)
    }

    fn start_phasor_grab(&mut self, plane: String, of: String, press: [f64; 2]) {
        let Some(Element::Shape(source)) = self
            .elements()
            .iter()
            .find(|e| e.id() == Some(of.as_str()) && !e.locked())
            .cloned()
        else {
            return;
        };
        let model = Signal::of(&source);
        let siblings: Vec<DocShape> = self
            .chart_cache()
            .iter()
            .find(|c| c.signals.iter().any(|s| s.id == of))
            .map(|c| {
                c.signals
                    .iter()
                    .filter(|s| {
                        s.id != of
                            && model
                                .is_some_and(|m| Signal::of(s).is_some_and(|o| o.same_model(&m)))
                    })
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        let Some(chart) = self.cached_chart(&plane) else {
            return;
        };
        let axes = chart.axes.clone();
        let phasor = chart
            .signals
            .iter()
            .find(|s| signal::phasor_of(s) == Some(of.as_str()))
            .cloned();
        let current = phasor
            .as_ref()
            .and_then(|s| signal::sampled_points(s).last().copied())
            .unwrap_or_else(|| axes.axis(press));
        let name = phasor
            .as_ref()
            .and_then(|s| signal::equation(s))
            .and_then(|l| l.split(" = ").next())
            .map(|n| n.trim_start_matches("≈ ").to_owned())
            .unwrap_or_else(|| "X".into());
        self.signal.focus = Some(plane.clone());
        self.signal.drag = Some(Drag::Phasor(Box::new(PhasorDrag {
            plane,
            of,
            source_original: source,
            siblings,
            phasor_original: phasor,
            name,
            grab: press,
            current,
            stepped: false,
        })));
    }

    fn pole_zero_at(axes: &Axes, x: f64, y: f64, reach: f64) -> Option<(bool, usize)> {
        let sp = &axes.geo().spec;
        if !sp.unit_circle && sp.poles.is_empty() && sp.zeros.is_empty() {
            return None;
        }
        let mut best: Option<(bool, usize, f64)> = None;
        for (i, &p) in sp.poles.iter().enumerate() {
            let pp = axes.page(p);
            let d = (pp[0] - x).hypot(pp[1] - y);
            if d <= reach && best.is_none_or(|b| d < b.2) {
                best = Some((true, i, d));
            }
        }
        for (i, &z) in sp.zeros.iter().enumerate() {
            let pp = axes.page(z);
            let d = (pp[0] - x).hypot(pp[1] - y);
            if d <= reach && best.is_none_or(|b| d < b.2) {
                best = Some((false, i, d));
            }
        }
        best.map(|(is_pole, i, _)| (is_pole, i))
    }

    fn start_pole_zero_grab(
        &mut self,
        chart: Diagram,
        axes: Axes,
        is_pole: bool,
        index: usize,
        press: [f64; 2],
    ) {
        let sp = &axes.geo().spec;
        let list = if is_pole { &sp.poles } else { &sp.zeros };
        let Some(&pt) = list.get(index) else {
            return;
        };
        let conjugate = if pt[1].abs() > 0.04 {
            list.iter().enumerate().find_map(|(i, &[re, im])| {
                (i != index && (re - pt[0]).abs() < 0.03 && (im + pt[1]).abs() < 0.03).then_some(i)
            })
        } else {
            None
        };
        self.signal.focus = Some(chart.id.clone());
        self.signal.drag = Some(Drag::PoleZero(Box::new(PoleZeroDrag {
            chart_id: chart.id.clone(),
            is_pole,
            index,
            conjugate,
            chart,
            axes,
            grab: press,
            current: pt,
            stepped: false,
        })));
    }

    fn start_signal_grab(
        &mut self,
        shape: DocShape,
        sig: Signal,
        axes: Axes,
        role: Role,
        at: [f64; 2],
        press: [f64; 2],
    ) {
        let grab = axes.axis(press);
        let original_areas = self
            .chart_cache()
            .iter()
            .find(|c| c.axes.id() == axes.id())
            .map(|c| c.areas.clone())
            .unwrap_or_default();
        self.signal.contact = Some((
            shape.id.clone(),
            if role == Role::Shift { grab[0] } else { at[0] },
        ));
        self.signal.drag = Some(Drag::Signal(Box::new(SignalDrag {
            id: shape.id.clone(),
            role,
            grip: if role == Role::Shift { grab } else { at },
            grab,
            axes,
            original: sig,
            stems: kritzel_core::impulses::of(&shape).unwrap_or_default(),
            original_shape: shape,
            original_areas,
            current: sig,
            stepped: false,
        })));
    }

    fn start_axis_grab(&mut self, chart: Diagram, end: AxisEnd, press: [f64; 2]) {
        let (signals, areas) = self
            .chart_cache()
            .iter()
            .find(|c| c.axes.id() == chart.id)
            .map(|c| (c.signals.clone(), c.areas.clone()))
            .unwrap_or_default();
        let riders = self.chart_tip_riders(&chart);
        self.signal.focus = Some(chart.id.clone());
        self.signal.drag = Some(Drag::Axis(Box::new(AxisDrag {
            id: chart.id.clone(),
            end,
            grab: press,
            at: press,
            chart,
            signals,
            areas,
            riders,
            stepped: false,
        })));
    }

    /// Handwriting at the arrow tips of `chart` (`chart_grips::tip_riders`), as it is now.
    fn chart_tip_riders(&self, chart: &Diagram) -> Vec<(AxisEnd, Element)> {
        let Some(axes) = Axes::of(chart) else {
            return Vec::new();
        };
        let elements = self.elements();
        chart_grips::tip_riders(&axes, elements)
            .into_iter()
            .map(|(end, i)| (end, elements[i].clone()))
            .collect()
    }

    /// Puts `chart` (the same chart with other ranges or another frame) in place of the old one: its signals (as they
    /// were in `signals`) are drawn again on the new axes, the handwriting at its arrow tips (`riders`, as it was)
    /// moves with the tips, and its filled areas refit. No undo step of its own.
    fn reshape_chart(
        &mut self,
        old: &Diagram,
        chart: &Diagram,
        signals: &[DocShape],
        riders: &[(AxisEnd, Element)],
    ) {
        let (Some(before), Some(axes)) = (Axes::of(old), Axes::of(chart)) else {
            return;
        };
        let tips = |a: &Axes| Self::axis_ends(a);
        let (from, to) = (tips(&before), tips(&axes));
        let shift = |end: AxisEnd| {
            let a = from.iter().find(|(e, _)| *e == end).map(|(_, p)| *p)?;
            let b = to.iter().find(|(e, _)| *e == end).map(|(_, p)| *p)?;
            Some((b[0] - a[0], b[1] - a[1]))
        };
        let moved: Vec<Element> = riders
            .iter()
            .filter_map(|(end, e)| {
                let (dx, dy) = shift(*end)?;
                let id = e.id()?.to_owned();
                let command = kritzel_core::selection::Command::Transform {
                    transform: kritzel_core::selection::Transform {
                        dx,
                        dy,
                        ..Default::default()
                    },
                };
                kritzel_core::selection::apply(std::slice::from_ref(e), &[id], &command)
                    .ok()?
                    .pop()
            })
            .collect();
        for e in self.elements_mut().iter_mut() {
            match e {
                Element::Diagram(c) if c.id == chart.id => {
                    *c = chart.clone();
                    chart_legend::carry(old, c);
                }
                Element::Shape(s) if s.k == signal::KIND => {
                    if let Some(sig) = signals.iter().find(|o| o.id == s.id).and_then(Signal::of) {
                        sig.apply(s, &axes);
                    }
                }
                _ => {
                    if let Some(m) = moved.iter().find(|m| m.id().is_some() && m.id() == e.id()) {
                        *e = m.clone();
                    }
                }
            }
        }
        self.refit_chart_areas(&chart.id);
    }

    /// The pointer moved while a handle is held: change the signal or the axes live.
    pub(super) fn move_signal_drag(&mut self, src: Source, x: f32, y: f32) -> bool {
        if self.signal.drag.is_none() {
            return false;
        }
        if self.signal.source.is_some_and(|owner| owner != src) {
            return true;
        }
        self.move_signal_to(x, y)
    }

    fn move_signal_to(&mut self, x: f32, y: f32) -> bool {
        let Some(drag) = self.signal.drag.take() else {
            return false;
        };
        let (x, y) = (f64::from(x), f64::from(y));
        // Do not snap anything on a tap. Pen jitter and a palm cancelling a second pointer are common.
        let (start, stepped) = match &drag {
            Drag::Trace(_) => ([x, y], true),
            Drag::Signal(d) => (d.axes.page(d.grab), d.stepped),
            Drag::Bracket(d) => (d.grab, d.stepped),
            Drag::Plot(d) => (d.grab, d.stepped),
            Drag::Axis(d) => (d.grab, d.stepped),
            Drag::PoleZero(d) => (d.grab, d.stepped),
            Drag::Phasor(d) => (d.grab, d.stepped),
        };
        let threshold = if self.signal.source == Some(Source::Touch) {
            9.
        } else {
            5.
        };
        if !stepped && (x - start[0]).hypot(y - start[1]) * f64::from(self.zoom) < threshold {
            self.signal.drag = Some(drag);
            return true;
        }
        let drag = match drag {
            Drag::Signal(mut d) => {
                let now = d.axes.axis([x, y]);
                let unit = d.axes.unit(f64::from(self.zoom), DRAG_SNAP_PX);
                if let Role::Stem(i) = d.role {
                    self.drag_stem(&mut d, usize::from(i), now, unit);
                    self.signal.drag = Some(Drag::Signal(d));
                    return true;
                }
                let mut next = if d.role == Role::Period {
                    d.original.drag_period(
                        d.grip[0],
                        now[0] - d.grab[0],
                        unit[0],
                        signal::pin(&d.original_shape),
                    )
                } else {
                    d.original.dragged(d.role, d.grip, d.grab, now, unit)
                };
                if d.role == Role::Period || d.role == Role::Shift {
                    self.signal.contact = Some((d.id.clone(), d.grip[0] + now[0] - d.grab[0]));
                }
                if matches!(d.role, Role::Start | Role::End) {
                    next = next.fit_range(&d.axes);
                }
                if next != d.current {
                    if !d.stepped {
                        self.snapshot();
                        d.stepped = true;
                    }
                    d.current = next;
                    let (id, axes) = (d.id.clone(), d.axes.clone());
                    let chart_id = axes.id().to_owned();
                    if let Some(Element::Shape(shape)) = self
                        .elements_mut()
                        .iter_mut()
                        .find(|e| e.id() == Some(id.as_str()))
                    {
                        next.apply(shape, &axes);
                        if d.role == Role::Shift
                            && let Some(a) = signal::pin(&d.original_shape)
                        {
                            signal::set_pin(shape, Some(a + next.t0 - d.original.t0));
                        }
                    }
                    self.refit_chart_areas(&chart_id);
                    self.selection_scene = None;
                    self.invalidate_shapes();
                }
                Drag::Signal(d)
            }
            Drag::Bracket(mut d) => {
                let (lo, hi) = d.axes.x_range();
                let mut pair = d.axes.geo().spec.bracket_handles().unwrap().map(|q| q[0]);
                let next =
                    (pair[d.index] + d.axes.axis([x, y])[0] - d.axes.axis(d.grab)[0]).clamp(lo, hi);
                if next != d.current {
                    if !d.stepped {
                        self.snapshot();
                        d.stepped = true;
                    }
                    d.current = next;
                    pair[d.index] = next;
                    self.edit_chart(&d.chart.id, false, |s| s.study.bracket = Some(pair));
                    self.selection_scene = None;
                    self.invalidate_shapes();
                }
                Drag::Bracket(d)
            }
            Drag::Trace(mut d) => {
                d.push([x, y]);
                Drag::Trace(d)
            }
            Drag::Plot(mut d) => {
                let p = d.initial.dragged(
                    d.mode,
                    (x - d.grab[0]) / d.chart.w,
                    (y - d.grab[1]) / d.chart.h,
                );
                if self.selected_integral().is_some_and(|(c, current)| {
                    c.id == d.chart.id && current != p && domain::region(&c).value(p).is_some()
                }) {
                    if !d.stepped {
                        self.snapshot();
                        d.stepped = true;
                    }
                    self.write_plot(&d.chart.id, p);
                }
                Drag::Plot(d)
            }
            Drag::Axis(mut d) => {
                d.at = [x, y];
                if let Some(chart) = self.dragged_chart(&d, x, y)
                    && self
                        .elements()
                        .iter()
                        .any(|e| matches!(e, Element::Diagram(c) if c.id == d.id && *c != chart))
                {
                    if !d.stepped {
                        self.snapshot();
                        d.stepped = true;
                    }
                    self.reshape_chart(&d.chart, &chart, &d.signals, &d.riders);
                    self.selection_scene = None;
                    self.invalidate_shapes();
                }
                Drag::Axis(d)
            }
            Drag::PoleZero(mut d) => {
                let raw = d.axes.axis([x, y]);
                let (x0, x1) = d.axes.x_range();
                let (y0, y1) = d.axes.y_range();
                let mut re = raw[0].clamp(x0, x1);
                let mut im = raw[1].clamp(y0, y1);
                if re.abs() < 0.06 {
                    re = 0.0;
                }
                if im.abs() < 0.06 {
                    im = 0.0;
                }
                let r = re.hypot(im);
                if (r - 1.0).abs() < 0.05 && r > 0.1 {
                    re /= r;
                    im /= r;
                } else {
                    re = (re * 20.0).round() / 20.0;
                    im = (im * 20.0).round() / 20.0;
                }
                let next = [re, im];
                if next != d.current {
                    if !d.stepped {
                        self.snapshot();
                        d.stepped = true;
                    }
                    d.current = next;
                    let chart_id = d.chart_id.clone();
                    if let Some(Element::Diagram(c)) = self
                        .elements_mut()
                        .iter_mut()
                        .find(|e| e.id() == Some(chart_id.as_str()))
                    {
                        let mut sp = Spec::from_map(&c.s);
                        let list = if d.is_pole {
                            &mut sp.poles
                        } else {
                            &mut sp.zeros
                        };
                        if let Some(slot) = list.get_mut(d.index) {
                            *slot = next;
                        }
                        if let Some(ci) = d.conjugate
                            && let Some(slot) = list.get_mut(ci)
                        {
                            *slot = [next[0], -next[1]];
                        }
                        // Moved by hand: the typed formula no longer describes the plot.
                        sp.tf.clear();
                        sp.way.clear();
                        sp.write_into(&mut c.s);
                    }
                    self.selection_scene = None;
                    self.invalidate_shapes();
                }
                Drag::PoleZero(d)
            }
            Drag::Phasor(mut d) => {
                self.steer_phasor(&mut d, x, y);
                Drag::Phasor(d)
            }
        };
        self.signal.drag = Some(drag);
        true
    }

    /// The phasor tip at page point (x, y): amplitude on the steps of the plane, angle on whole degrees and caught
    /// at multiples of 15°. The source signal takes that phasor (`phasor::steer`, from its state before the drag, so
    /// nothing drifts), the arrow moves at once, the formula box follows with the next refresh of the plane.
    fn steer_phasor(&mut self, d: &mut PhasorDrag, x: f64, y: f64) {
        let Some(axes) = self.cached_chart(&d.plane).map(|c| c.axes.clone()) else {
            return;
        };
        let raw = axes.axis([x, y]);
        let unit = axes.unit(f64::from(self.zoom), DRAG_SNAP_PX)[0].max(1e-9);
        let amp = ((raw[0].hypot(raw[1]) / unit).round() * unit).max(unit);
        let deg = raw[1].atan2(raw[0]).to_degrees();
        let caught = (deg / 15.0).round() * 15.0;
        let deg = if (deg - caught).abs() < 4.0 {
            caught
        } else {
            deg.round()
        };
        let (sin, cos) = deg.to_radians().sin_cos();
        let r = |v: f64| (v * 1e9).round() / 1e9;
        let next = [r(amp * cos), r(amp * sin)];
        if next == d.current {
            return;
        }
        let Some(sig) = Signal::of(&d.source_original).and_then(|s| {
            kritzel_core::phasor::steer(&s, kritzel_core::transfer::Cx(next[0], next[1]))
        }) else {
            return;
        };
        let Some(source_axes) = self
            .chart_cache()
            .iter()
            .find(|c| c.signals.iter().any(|s| s.id == d.of))
            .map(|c| c.axes.clone())
        else {
            return;
        };
        if !d.stepped {
            self.snapshot();
            d.stepped = true;
        }
        d.current = next;
        let plane_signals: Vec<String> = self
            .cached_chart(&d.plane)
            .map(|c| c.signals.iter().map(|s| s.id.clone()).collect())
            .unwrap_or_default();
        // The other pieces of an erased-apart sine take the same phasor (their own ranges stay).
        let pieces: Vec<(String, Signal)> = d
            .siblings
            .iter()
            .filter_map(|s| {
                let steered = kritzel_core::phasor::steer(
                    &Signal::of(s)?,
                    kritzel_core::transfer::Cx(next[0], next[1]),
                )?;
                Some((s.id.clone(), steered))
            })
            .collect();
        for e in self.elements_mut().iter_mut() {
            let Element::Shape(shape) = e else { continue };
            if shape.id == d.of {
                sig.apply(shape, &source_axes);
            } else if let Some((_, piece)) = pieces.iter().find(|(id, _)| *id == shape.id) {
                piece.apply(shape, &source_axes);
            } else if plane_signals.contains(&shape.id)
                && signal::phasor_of(shape) == Some(d.of.as_str())
                && let Some(arrow) = Signal::of(shape)
            {
                shape.extra.insert(
                    "pts".into(),
                    serde_json::json!([[0.0, 0.0], [next[0] - arrow.t0, next[1] - arrow.base]]),
                );
                arrow.apply(shape, &axes);
            }
        }
        self.refit_chart_areas(source_axes.id());
        self.selection_scene = None;
        self.invalidate_shapes();
    }

    /// The chart after dragging an axis end to page point (x, y): the range changes by steps (half steps at the arrow
    /// tips when a step is roomy on screen, `chart_grips::dragged_axis`) and the frame grows or shrinks with it, so a
    /// unit keeps its length on the page and the signals stay where they are.
    fn dragged_chart(&self, d: &AxisDrag, x: f64, y: f64) -> Option<Diagram> {
        let axes = Axes::of(&d.chart)?;
        let [sx, sy] = axes.scale();
        let zoom = f64::from(self.zoom.max(0.05));
        let mut spec = Spec::from_map(&d.chart.s);
        let (dx, dy) = ((x - d.grab[0]) / sx, (d.grab[1] - y) / sy);
        let mut chart = d.chart.clone();
        match d.end {
            AxisEnd::XMax | AxisEnd::XMin => {
                let next = chart_grips::dragged_axis(spec.x, d.end, dx, spec.x.step * sx * zoom);
                let grow_right = (next.max - spec.x.max) * sx;
                let grow_left = (spec.x.min - next.min) * sx;
                chart.x -= grow_left;
                chart.w += grow_left + grow_right;
                spec.x = next;
            }
            AxisEnd::YMax | AxisEnd::YMin => {
                let next = chart_grips::dragged_axis(spec.y, d.end, dy, spec.y.step * sy * zoom);
                let grow_top = (next.max - spec.y.max) * sy;
                let grow_bottom = (spec.y.min - next.min) * sy;
                chart.y -= grow_top;
                chart.h += grow_top + grow_bottom;
                spec.y = next;
            }
        }
        if chart.w < 60.0 || chart.h < 50.0 {
            return None;
        }
        spec.write_into(&mut chart.s);
        Some(chart)
    }

    /// Lifted after dragging a handle: one undo step (made on the first change), the handles settle in view.
    /// One impulse of several moves with its tip.
    fn drag_stem(&mut self, d: &mut SignalDrag, i: usize, now: [f64; 2], unit: [f64; 2]) {
        use kritzel_core::impulses;
        let by = [now[0] - d.grab[0], now[1] - d.grab[1]];
        let stems = impulses::dragged(&d.original_shape, &d.axes, i, by, unit);
        if stems == d.stems {
            return;
        }
        if !d.stepped {
            self.snapshot();
            d.stepped = true;
        }
        let id = d.id.clone();
        if let Some(Element::Shape(shape)) = self
            .elements_mut()
            .iter_mut()
            .find(|e| e.id() == Some(id.as_str()))
        {
            // As it stands: two may meet on the way.
            Signal::set_discrete(shape, &d.axes, &stems, None);
        }
        d.stems = stems;
        self.selection_scene = None;
        self.invalidate_shapes();
    }

    pub(super) fn finish_signal_drag(&mut self, src: Source, x: f32, y: f32) -> bool {
        if self.signal.drag.is_none() {
            self.signal.drawing_in = None;
            return false;
        }
        if self.signal.source.is_some_and(|owner| owner != src) {
            return true;
        }
        self.move_signal_to(x, y);
        let Some(drag) = self.signal.drag.take() else {
            return true;
        };
        if let Drag::Trace(trace) = drag {
            self.finish_trace(*trace);
            return true;
        }
        if let Drag::Bracket(d) = &drag
            && !d.stepped
        {
            self.edit_bracket(d.chart.id.clone());
        }
        if let Drag::Axis(d) = &drag
            && !d.stepped
        {
            self.sel = vec![d.id.clone()];
            self.sel_bar = None;
        }
        if let Drag::Signal(d) = &drag
            && matches!(d.role, Role::Stem(_))
        {
            let stems = kritzel_core::impulses::merged(d.stems.clone());
            // Pushed down to the axis an impulse is gone, but not the last one.
            let id = Some(d.id.as_str());
            if let Some(Element::Shape(shape)) =
                self.elements_mut().iter_mut().find(|e| e.id() == id)
                && d.stepped
            {
                if stems.is_empty() {
                    *shape = d.original_shape.clone();
                } else {
                    kritzel_core::impulses::set(shape, &d.axes, &stems);
                }
                self.refit_chart_areas(d.axes.id());
                self.invalidate_shapes();
            }
            self.selection_scene = None;
            self.tip_gestures.cancel();
            return true;
        }
        if let Drag::Signal(d) = drag
            && d.stepped
        {
            let settled = d.current.settled(&d.axes);
            if settled != d.current
                && let Some(Element::Shape(shape)) = self
                    .elements_mut()
                    .iter_mut()
                    .find(|e| e.id() == Some(d.id.as_str()))
            {
                settled.apply(shape, &d.axes);
                self.refit_chart_areas(d.axes.id());
                self.invalidate_shapes();
            }
        }
        self.selection_scene = None;
        self.tip_gestures.cancel();
        true
    }

    /// A cancelled press (palm, focus lost): everything back as it was, its undo step gone again.
    pub(super) fn cancel_signal_drag(&mut self) {
        self.signal.drawing_in = None;
        let (stepped, originals): (bool, Vec<Element>) = match self.signal.drag.take() {
            Some(Drag::Signal(d)) => (
                d.stepped,
                std::iter::once(Element::Shape(d.original_shape))
                    .chain(d.original_areas.into_iter().map(Element::Shape))
                    .collect(),
            ),
            Some(Drag::Axis(d)) => (
                d.stepped,
                std::iter::once(Element::Diagram(d.chart))
                    .chain(d.signals.into_iter().map(Element::Shape))
                    .chain(d.areas.into_iter().map(Element::Shape))
                    .chain(d.riders.into_iter().map(|(_, e)| e))
                    .collect(),
            ),
            Some(Drag::Bracket(d)) => (d.stepped, vec![Element::Diagram(d.chart)]),
            Some(Drag::Trace(_)) => return,
            Some(Drag::Plot(d)) => (d.stepped, vec![Element::Diagram(d.chart)]),
            Some(Drag::PoleZero(d)) => (d.stepped, vec![Element::Diagram(d.chart)]),
            Some(Drag::Phasor(d)) => (
                d.stepped,
                std::iter::once(Element::Shape(d.source_original))
                    .chain(d.siblings.into_iter().map(Element::Shape))
                    .chain(d.phasor_original.map(Element::Shape))
                    .collect(),
            ),
            None => return,
        };
        if !stepped {
            return;
        }
        for e in self.elements_mut().iter_mut() {
            if let Some(old) = originals
                .iter()
                .find(|o| o.id().is_some() && o.id() == e.id())
            {
                *e = old.clone();
            }
        }
        self.undo.pop();
        self.selection_scene = None;
        self.invalidate_shapes();
    }

    /// Mouse cursor over a handle: sideways, up and down or both, so the handles explain themselves.
    pub(super) fn signal_cursor(&self, x: f32, y: f32, zoom: f32) -> Option<egui::CursorIcon> {
        use egui::CursorIcon as C;
        let (x, y) = (f64::from(x), f64::from(y));
        let reach = REACH_PEN / f64::from(zoom.max(0.05));
        let role = match &self.signal.drag {
            Some(Drag::Signal(d)) => Some(d.role),
            Some(Drag::Axis(d)) => {
                return Some(match d.end {
                    AxisEnd::XMax | AxisEnd::XMin => C::ResizeHorizontal,
                    _ => C::ResizeVertical,
                });
            }
            Some(
                Drag::Trace(_)
                | Drag::Bracket(_)
                | Drag::Plot(_)
                | Drag::PoleZero(_)
                | Drag::Phasor(_),
            ) => {
                return Some(C::Grabbing);
            }
            None => None,
        };
        let role = match role {
            Some(role) => role,
            None => {
                // A phasor tip that steers its sine.
                let plane = self
                    .selected_signal()
                    .map(|(_, _, a)| a.id().to_owned())
                    .or_else(|| self.selected_coordinate_system().map(|(c, _)| c.id))
                    .or_else(|| self.signal.focus.clone());
                if plane.is_some_and(|p| self.phasor_tip_at(&p, x, y, reach).is_some()) {
                    return Some(C::Grab);
                }
                if let Some((shape, _, axes)) = self.selected_signal() {
                    signal::hit_near(
                        &shape,
                        &axes,
                        [x, y],
                        reach,
                        self.contact(&shape.id),
                        self.spacing(),
                    )?
                    .0
                } else {
                    // The selected coordinate system, else the one in focus: its handles show either way.
                    let axes = self
                        .selected_coordinate_system()
                        .map(|(_, a)| a)
                        .or_else(|| {
                            let id = self.signal.focus.as_deref()?;
                            self.cached_chart(id).map(|c| c.axes.clone())
                        })?;
                    let px = 1.0 / f64::from(zoom.max(0.05));
                    // A number of the selected chart can be typed over: the text cursor says so.
                    if self.selected_coordinate_system().is_some()
                        && !self.read_only
                        && chart_grips::tick_at(&axes, [x, y], px).is_some()
                        && chart_grips::grip_at(&axes, [x, y], px, REACH_PEN).is_none()
                    {
                        return Some(C::Text);
                    }
                    let grip = chart_grips::grip_at(&axes, [x, y], px, REACH_PEN)?;
                    return Some(match grip {
                        ChartGrip::Move => C::Grab,
                        ChartGrip::Resize => C::ResizeNwSe,
                        ChartGrip::Axis(end) if end.horizontal() => C::ResizeHorizontal,
                        ChartGrip::Axis(_) => C::ResizeVertical,
                    });
                }
            }
        };
        Some(match role {
            Role::Shift => C::Move,
            r if r.sideways() => C::ResizeHorizontal,
            _ => C::ResizeVertical,
        })
    }

    /// Handles of the selected signal or coordinate system (full), of the coordinate system in focus and the signal
    /// near the pointer (faint, grabbable without selecting), the faint copy that makes a pulse periodic, helper lines
    /// while drawing or dragging, and while dragging the value and guide lines to the axes.
    pub(super) fn paint_signal_ui(&self, painter: &egui::Painter, th: &Theme, view: View) {
        painter.extend(self.signal.overlay.iter().cloned());
        // Selection preview already paints the transformed frame. Never leave the original
        // tint, pole rings or link connector behind during a resize, pinch or move.
        if self.selection_preview().is_some() || self.paint_domain(painter, th, view) {
            return;
        }
        let to_screen = |p: [f64; 2]| view.to_screen(p[0] as f32, p[1] as f32);
        let dragging = self.signal.drag.as_ref();
        // Helper lines while drawing into a coordinate system or dragging one of its handles (user wish 2026-12-14).
        let busy = match dragging {
            Some(Drag::Signal(d)) => Some(d.axes.id().to_owned()),
            Some(Drag::Trace(_) | Drag::Bracket(_) | Drag::Plot(_)) => None,
            Some(Drag::Axis(d)) => Some(d.id.clone()),
            Some(Drag::PoleZero(d)) => Some(d.chart_id.clone()),
            Some(Drag::Phasor(d)) => Some(d.plane.clone()),
            None => self
                .signal
                .drawing_in
                .clone()
                .filter(|_| self.live.is_some()),
        };
        if let Some(id) = &busy {
            self.paint_helper_lines(painter, th, view, id);
        }
        let accent = th.acc;
        let handle = |p: Pos2, active: bool, hollow: bool, faint: bool| {
            let r = if cfg!(target_os = "android") {
                9.0
            } else {
                6.5
            } + if active { 2.0 } else { 0.0 }
                - if faint { 1.0 } else { 0.0 };
            let (fill, edge) = if faint {
                (
                    accent.gamma_multiply(0.65),
                    Color32::WHITE.gamma_multiply(0.9),
                )
            } else {
                (accent, Color32::WHITE)
            };
            if hollow {
                painter.circle(
                    p,
                    r - 1.5,
                    Color32::WHITE.gamma_multiply(0.9),
                    Stroke::new(2.0, fill),
                );
            } else {
                painter.circle(p, r, fill, Stroke::new(2.0, edge));
            }
        };
        if let Some(Drag::PoleZero(d)) = dragging {
            let origin = to_screen(d.axes.page([0.0, 0.0]));
            let cur = to_screen(d.axes.page(d.current));
            painter.extend(Shape::dashed_line(
                &[origin, cur],
                Stroke::new(1.2, th.acc.gamma_multiply(0.7)),
                4.0,
                3.0,
            ));
            let r = d.current[0].hypot(d.current[1]);
            let deg = d.current[1].atan2(d.current[0]).to_degrees();
            let status = if d.is_pole {
                if r < 1.0 - 1e-4 {
                    crate::i18n::t("Stabil")
                } else {
                    crate::i18n::t("Instabil")
                }
            } else {
                crate::i18n::t("Nullstelle")
            };
            let text = format!(
                "|z| = {}   ∠ = {}°   ({status})",
                signal::format_value(r),
                signal::format_value(deg)
            );
            pill(painter, th, cur + vec2(0.0, -28.0), &text);
            return;
        }
        // A phasor tip being dragged: the arrow, its handle and its value in polar form.
        if let Some(Drag::Phasor(d)) = dragging {
            if let Some(chart) = self.cached_chart(&d.plane) {
                let origin = to_screen(chart.axes.page([0.0, 0.0]));
                let cur = to_screen(chart.axes.page(d.current));
                painter.extend(Shape::dashed_line(
                    &[origin, cur],
                    Stroke::new(1.2, th.acc.gamma_multiply(0.7)),
                    4.0,
                    3.0,
                ));
                handle(cur, true, false, false);
                let r = d.current[0].hypot(d.current[1]);
                let deg = d.current[1].atan2(d.current[0]).to_degrees();
                let text = format!(
                    "{} = {}∠{}°",
                    d.name,
                    signal::format_value(r),
                    signal::format_value((deg * 10.0).round() / 10.0)
                );
                pill(painter, th, cur + vec2(0.0, -28.0), &text);
            }
            return;
        }
        // An axis end being dragged: that chart's axis handles and its range.
        if let Some(Drag::Axis(d)) = dragging {
            let Some(Element::Diagram(chart)) = self
                .elements()
                .iter()
                .find(|e| e.id() == Some(d.id.as_str()))
            else {
                return;
            };
            let Some(axes) = Axes::of(chart) else {
                return;
            };
            paint_chart_grips(
                self.grip_paper(),
                painter,
                th,
                &to_screen,
                &axes,
                1.0 / f64::from(view.zoom.max(0.05)),
                GripLook::Dragging(ChartGrip::Axis(d.end)),
            );
            // From the axis end to the pen along the axis: the pull shows before the next step is reached.
            if let Some((_, tip)) = Self::axis_ends(&axes)
                .into_iter()
                .find(|(e, _)| *e == d.end)
            {
                let to = if d.end.horizontal() {
                    [d.at[0], tip[1]]
                } else {
                    [tip[0], d.at[1]]
                };
                painter.extend(Shape::dashed_line(
                    &[to_screen(tip), to_screen(to)],
                    Stroke::new(1.5, th.acc.gamma_multiply(0.7)),
                    5.0,
                    4.0,
                ));
            }
            let spec = Spec::from_map(&chart.s);
            let (name, axis) = match d.end {
                AxisEnd::XMax | AxisEnd::XMin => ("x", spec.x),
                AxisEnd::YMax | AxisEnd::YMin => ("y", spec.y),
            };
            let text = format!(
                "{name}: {} … {}",
                signal::format_value(axis.min),
                signal::format_value(axis.max)
            );
            if let Some((_, p)) = Self::axis_ends(&axes)
                .into_iter()
                .find(|(e, _)| *e == d.end)
            {
                // Beside the handle, away from the frame's own handles.
                let offset = match d.end {
                    AxisEnd::XMax => vec2(-48.0, -30.0),
                    AxisEnd::XMin => vec2(48.0, -30.0),
                    AxisEnd::YMax | AxisEnd::YMin => vec2(64.0, 0.0),
                };
                pill(painter, th, to_screen(p) + offset, &text);
            }
            return;
        }
        let paint_grips =
            |sig: &Signal, axes: &Axes, active: Option<Role>, faint: bool, near: Option<f64>| {
                // The faint copy that makes a single pulse periodic (selected only, it would be busy on hover).
                if !faint
                    && active.is_none_or(|r| r == Role::Repeat)
                    && let Some(ghost) = sig.ghost(axes)
                {
                    let pts: Vec<Pos2> = ghost.into_iter().map(to_screen).collect();
                    painter.extend(Shape::dashed_line(
                        &pts,
                        Stroke::new(1.5, accent.gamma_multiply(0.55)),
                        5.0,
                        4.0,
                    ));
                }
                for g in sig.grips_near(axes, near, self.spacing()) {
                    let p = to_screen(g.point);
                    let on = active == Some(g.role);
                    let actual = to_screen(axes.page(g.at));
                    if !faint && p.distance(actual) > 1. {
                        painter.line_segment([actual, p], Stroke::new(1., accent));
                    }
                    match g.role {
                        Role::Start | Role::End if faint => {}
                        Role::Start | Role::End => handle(p, on, true, false),
                        Role::Repeat => {
                            let a = if faint { 0.5 } else { 1.0 };
                            painter.circle(
                                p,
                                8.0,
                                th.surface.gamma_multiply(a),
                                Stroke::new(1.5, accent.gamma_multiply(a)),
                            );
                            painter.text(
                                p,
                                Align2::CENTER_CENTER,
                                "+",
                                font(14.0, W::Semi),
                                accent.gamma_multiply(a),
                            );
                        }
                        Role::Period | Role::Height if !faint => {
                            let r = if cfg!(target_os = "android") {
                                15.
                            } else if on {
                                12.
                            } else {
                                10.
                            };
                            painter.circle(p, r, accent, Stroke::new(1.5, th.surface));
                            painter.text(
                                p,
                                Align2::CENTER_CENTER,
                                if g.role == Role::Period { "T" } else { "A" },
                                font(12., W::Semi),
                                th.onacc,
                            );
                        }
                        _ => handle(p, on, false, faint),
                    }
                }
            };
        // A row of a formula box under the pointer: its signal glows, so box and graph read as one.
        if let Some(id) = &self.signal.row_hover
            && self.sel.as_slice() != [id.clone()]
            && let Some(Element::Shape(shape)) = self.elements().iter().find(|e| e.id() == Some(id))
        {
            let paths = signal::paths(shape).unwrap_or_else(|| {
                vec![
                    shape
                        .p
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|p| [p[0], p[1]])
                        .collect(),
                ]
            });
            for path in paths {
                let pts: Vec<Pos2> = path.into_iter().map(to_screen).collect();
                if pts.len() > 1 {
                    painter.add(Shape::line(
                        pts,
                        Stroke::new(8.0, th.acc.gamma_multiply(0.18)),
                    ));
                }
            }
        }
        if let Some((shape, sig, axes)) = self.selected_signal() {
            let active = match dragging {
                Some(Drag::Signal(d)) if d.id == shape.id => Some(d.role),
                _ => None,
            };
            if let Some(a) = signal::pin(&shape).filter(|_| sig.period.is_some()) {
                let [x, y] = axes.page([a, sig.value(a, true)]);
                let p = to_screen([x, y]);
                let (lo, hi) = axes.y_range();
                let path = [to_screen(axes.page([a, lo])), to_screen(axes.page([a, hi]))];
                painter.extend(Shape::dashed_line(&path, Stroke::new(1.5, th.acc), 5., 4.));
                painter.circle_stroke(p, 14., Stroke::new(2., th.acc));
            }
            // The selected signal glows, so the page says the same as the bar: this one, not the whole chart.
            if dragging.is_none() {
                // A plain polyline has no separate paths: its points are the line.
                let paths = signal::paths(&shape).unwrap_or_else(|| {
                    vec![
                        shape
                            .p
                            .as_chunks::<2>()
                            .0
                            .iter()
                            .map(|p| [p[0], p[1]])
                            .collect(),
                    ]
                });
                let glow = Stroke::new(9.0, th.acc.gamma_multiply(0.22));
                for path in paths {
                    let pts: Vec<Pos2> = path.into_iter().map(to_screen).collect();
                    if pts.len() > 1 {
                        painter.add(Shape::line(pts, glow));
                    }
                }
            }
            // The chart's own handles stay in sight (faint): moving or resizing it does not need going back first.
            if dragging.is_none() {
                paint_chart_grips(
                    self.grip_paper(),
                    painter,
                    th,
                    &to_screen,
                    &axes,
                    1.0 / f64::from(view.zoom.max(0.05)),
                    GripLook::Faint,
                );
            }
            paint_grips(&sig, &axes, active, false, self.contact(&shape.id));
            for (i, _, tip) in kritzel_core::impulses::tips(&shape, &axes) {
                let on = active == Some(Role::Stem(i as u16));
                handle(to_screen(tip), on, false, false);
            }
            if let Some(of) = signal::phasor_of(&shape) {
                for (_, tip) in self
                    .steerable_tips(axes.id())
                    .into_iter()
                    .filter(|(o, _)| o == of)
                {
                    handle(to_screen(tip), false, false, false);
                }
            }
            if let Some(Drag::Signal(d)) = dragging
                && d.id == shape.id
            {
                self.paint_signal_readout(painter, th, view, d);
            }
            return;
        }
        if let Some((_, axes)) = self.selected_coordinate_system() {
            // The whole chart is selected: its plot area is tinted, so it is clear everything in it is meant.
            let (x0, x1) = axes.x_range();
            let (y0, y1) = axes.y_range();
            let area = Rect::from_two_pos(
                to_screen(axes.page([x0, y0])),
                to_screen(axes.page([x1, y1])),
            );
            if !chart_grips::keeps_proportions(&axes) {
                painter.rect_filled(area, 4.0, th.acc.gamma_multiply(0.06));
            }
            paint_chart_grips(
                self.grip_paper(),
                painter,
                th,
                &to_screen,
                &axes,
                1.0 / f64::from(view.zoom.max(0.05)),
                GripLook::Full,
            );
            let sp = &axes.geo().spec;
            // A chart that follows another one: its source framed, a dashed line between them.
            if let Some(source) = sp.link.as_ref().and_then(|l| self.cached_chart(&l.src)) {
                let g = source.axes.geo();
                let frame =
                    Rect::from_two_pos(to_screen([g.x, g.y]), to_screen([g.x + g.w, g.y + g.h]))
                        .expand(4.0);
                let stroke = Stroke::new(1.2, th.acc.gamma_multiply(0.55));
                let corners = [
                    frame.left_top(),
                    frame.right_top(),
                    frame.right_bottom(),
                    frame.left_bottom(),
                    frame.left_top(),
                ];
                painter.extend(Shape::dashed_line(&corners, stroke, 5.0, 4.0));
                let own = axes.geo();
                let own_frame = Rect::from_two_pos(
                    to_screen([own.x, own.y]),
                    to_screen([own.x + own.w, own.y + own.h]),
                );
                if let Some(connector) = chart_connector(frame, own_frame) {
                    painter.extend(Shape::dashed_line(&connector, stroke, 5., 4.));
                }
            }
            for (_, tip) in self.steerable_tips(axes.id()) {
                handle(to_screen(tip), false, false, false);
            }
            if sp.unit_circle {
                for &p in &sp.poles {
                    painter.circle_stroke(
                        to_screen(axes.page(p)),
                        10.0,
                        Stroke::new(1.5, Color32::from_rgb(203, 58, 49).gamma_multiply(0.55)),
                    );
                }
                for &z in &sp.zeros {
                    painter.circle_stroke(
                        to_screen(axes.page(z)),
                        10.0,
                        Stroke::new(1.5, Color32::from_rgb(23, 105, 170).gamma_multiply(0.55)),
                    );
                }
            }
            return;
        }
        // In focus, nothing selected: faint handles that can be grabbed right away. Hidden while drawing.
        if self.drawing() || self.read_only {
            return;
        }
        let Some(chart) = self
            .signal
            .focus
            .as_deref()
            .and_then(|id| self.cached_chart(id))
        else {
            return;
        };
        paint_chart_grips(
            self.grip_paper(),
            painter,
            th,
            &to_screen,
            &chart.axes,
            1.0 / f64::from(view.zoom.max(0.05)),
            GripLook::Faint,
        );
        for (_, tip) in self.steerable_tips(chart.axes.id()) {
            handle(to_screen(tip), false, false, true);
        }
        if let Some(shape) = self
            .signal
            .near
            .as_deref()
            .and_then(|id| chart.signals.iter().find(|s| s.id == id))
            && let Some(sig) = Signal::of(shape)
        {
            paint_grips(&sig, &chart.axes, None, true, self.signal.hover_t);
            for (_, _, tip) in kritzel_core::impulses::tips(shape, &chart.axes) {
                handle(to_screen(tip), false, false, true);
            }
        }
    }

    /// Faint helper lines at every step of the axes (only when the coordinate system shows no grid of its own).
    fn paint_helper_lines(&self, painter: &egui::Painter, th: &Theme, view: View, id: &str) {
        let Some(Element::Diagram(chart)) = self.elements().iter().find(|e| e.id() == Some(id))
        else {
            return;
        };
        let spec = Spec::from_map(&chart.s);
        if (1..=2).contains(&spec.grid) {
            return;
        }
        let Some(axes) = Axes::of(chart) else {
            return;
        };
        let to_screen = |p: [f64; 2]| view.to_screen(p[0] as f32, p[1] as f32);
        let paper = if spec.transparent {
            self.grip_paper()
        } else {
            Color32::WHITE
        };
        let accent = crate::render::chart::readable(th.acc, paper, 4.5);
        // Faint enough that the curves and areas under it keep their color and stay in one piece.
        let guide = |value: f64, step: f64| {
            let major = (value / step - (value / step).round()).abs() < 1e-6;
            let (width, part) = if major { (1., 0.38) } else { (0.8, 0.2) };
            Stroke::new(width, accent.gamma_multiply(part))
        };
        let (x0, x1) = axes.x_range();
        let (y0, y1) = axes.y_range();
        let ticks = |lo: f64, hi: f64, step: f64| {
            let first = (lo / step).ceil() as i64;
            let last = (hi / step).floor() as i64;
            (first..=last)
                .take(400)
                .map(move |k| k as f64 * step)
                .collect::<Vec<_>>()
        };
        // Half steps too, when they are far enough apart on screen.
        let [sx, sy] = axes.scale();
        let zoom = f64::from(view.zoom);
        let fine = |step: f64, scale: f64| {
            if step / 2.0 * scale * zoom >= 14.0 {
                step / 2.0
            } else {
                step
            }
        };
        for t in ticks(x0, x1, fine(axes.step_x(), sx)) {
            painter.line_segment(
                [to_screen(axes.page([t, y0])), to_screen(axes.page([t, y1]))],
                guide(t, axes.step_x()),
            );
        }
        for v in ticks(y0, y1, fine(axes.step_y(), sy)) {
            painter.line_segment(
                [to_screen(axes.page([x0, v])), to_screen(axes.page([x1, v]))],
                guide(v, axes.step_y()),
            );
        }
    }

    /// While a signal handle is dragged: dashed guide lines from the handle to the axes and its value in a pill.
    fn paint_signal_readout(
        &self,
        painter: &egui::Painter,
        th: &Theme,
        view: View,
        d: &SignalDrag,
    ) {
        let to_screen = |p: [f64; 2]| view.to_screen(p[0] as f32, p[1] as f32);
        let sig = d.current;
        let [zx, zy] = d.axes.origin();
        let stem = match d.role {
            Role::Stem(i) => d.stems.get(usize::from(i)).copied(),
            _ => None,
        };
        let guide = |path: &[Pos2]| {
            let c = accent_on(th.acc, self.grip_paper());
            let edge = if crate::render::chart::luminance(c) < 0.18 {
                Color32::WHITE
            } else {
                Color32::BLACK
            };
            for stroke in [
                Stroke::new(3., edge.gamma_multiply(0.85)),
                Stroke::new(1.5, c),
            ] {
                painter.extend(Shape::dashed_line(path, stroke, 4., 3.));
            }
        };
        let at = match d.role {
            Role::Stem(_) => stem.unwrap_or(d.grip),
            Role::Shift => {
                let p = [sig.t0, sig.value(sig.t0, true)];
                if sig.form == Form::Dirac {
                    [sig.t0, sig.base + sig.height]
                } else {
                    p
                }
            }
            _ => sig
                .grips_near(&d.axes, self.contact(&d.id), self.spacing())
                .into_iter()
                .find(|g| g.role == d.role)
                .map_or(d.grip, |g| g.at),
        };
        let point = to_screen(d.axes.page(at));
        // To the time axis (where the time is read) and to the value axis (where the value is read).
        if d.role != Role::Height || matches!(sig.form, Form::Ramp | Form::Line) {
            let foot = to_screen(d.axes.page([at[0], zy]));
            guide(&[point, foot]);
        }
        if matches!(d.role, Role::Height | Role::Shift | Role::Stem(_)) {
            let side = to_screen(d.axes.page([zx, at[1]]));
            guide(&[point, side]);
        }
        let var = &d.axes.geo().spec.x_name;
        let values: Vec<(&str, f64)> = match stem {
            Some([t, w]) => vec![(var, t), ("Gewicht", w)],
            None => sig.readout(d.role),
        };
        let text = values
            .into_iter()
            .map(|(name, value)| {
                format!(
                    "{} = {}",
                    crate::i18n::tx(name),
                    signal::format_value(value)
                )
            })
            .collect::<Vec<_>>()
            .join("   ");
        pill(painter, th, point + vec2(0.0, -26.0), &text);
    }

    /// Insert a coordinate system at once (no dialog), with the "Signal" preset, at `at` (top left, page points) or
    /// in the middle of the view; selected so its handles show.
    pub(super) fn insert_coordinate_system(&mut self, at: Option<(f64, f64)>) {
        let mut spec = Spec::signal();
        spec.print = self.chart_print;
        if let Some(rough) = self.sketch_roughness() {
            self.next_id += 1;
            spec.sketch = Some((kritzel_core::sketch::seed(now_ms(), self.next_id), rough));
        }
        let page = self.page_ref();
        let (pw, ph) = (page.w, page.h);
        let w = 380.0;
        let h = diagram::natural_height(&spec, w);
        let limits = (!self.is_endless_page()).then_some((pw, ph));
        let (x, y) = at.unwrap_or_else(|| {
            let (cx, cy) = self.canvas_rect.map_or((pw / 2.0, ph / 3.0), |rect| {
                let (x, y) = self.view(rect).to_page(rect.center());
                (f64::from(x), f64::from(y))
            });
            (cx - w / 2.0, cy - h / 2.0)
        });
        let (x, y) = match limits {
            Some((pw, ph)) => (
                x.clamp(0.0, (pw - w).max(0.0)),
                y.clamp(0.0, (ph - h).max(0.0)),
            ),
            None => (x, y),
        };
        let others: Vec<geom::Bounds> = self
            .elements()
            .iter()
            .flat_map(chart_legend::element_boxes)
            .collect();
        // Where it was asked for, else beside that place where the user looks, never on writing (user test
        // 2026-12-19: a chart inserted on a full page landed out of sight).
        let busy = others
            .iter()
            .any(|o| o.l < x + w && o.r > x && o.t < y + h && o.b > y);
        let (x, y) = if busy {
            let want = geom::Bounds {
                l: x,
                t: y,
                r: x + w,
                b: y + h,
            };
            diagram::place_beside(want, (w, h), self.visible_page_area(), limits, &others)
        } else {
            (x, y)
        };
        let mut s = serde_json::Map::new();
        spec.write_into(&mut s);
        self.next_id += 1;
        let id = format!("dg{}-{}", now_ms(), self.next_id);
        self.append_element(Element::Diagram(Diagram {
            id: id.clone(),
            x,
            y,
            w,
            h,
            rot: None,
            s,
            extra: Default::default(),
        }));
        self.sel = vec![id];
        self.selection_scene = None;
        self.dirty = true;
        self.invalidate_shapes();
    }

    /// The coordinate systems, curves and areas as the running gesture `tf` will leave them, their numbers clear of the
    /// curves. Costs what lies in the charts of the page, not its ink.
    pub(super) fn live_charts(&self, tf: kritzel_core::selection::Transform) -> Vec<Element> {
        let mut live = signal::previewed(self.elements(), |id| self.preview_moves(id), tf);
        if tf.reshapes() {
            let nudges: Vec<_> = (chart_legend::contents(&live).iter())
                .map(|c| {
                    let geo = c.axes.geo();
                    let nudged =
                        kritzel_core::chart_numbers::nudges(geo, &c.signals, &self.diagram.glyphs);
                    (c.axes.id().to_owned(), nudged)
                })
                .collect();
            for e in &mut live {
                if let Element::Diagram(d) = e
                    && let Some((_, nudged)) = nudges.iter().find(|(id, _)| *id == d.id)
                {
                    let mut spec = Spec::from_map(&d.s);
                    spec.nudged = nudged.clone();
                    spec.write_into(&mut d.s);
                }
            }
        }
        live
    }

    /// Changes the selected coordinate system (preset, grid, look), keeping its place and its signals' values.
    fn change_coordinate_system(&mut self, edit: impl FnOnce(&mut Spec, &mut Diagram)) {
        let Some((chart, _)) = self.selected_coordinate_system() else {
            return;
        };
        let mut spec = Spec::from_map(&chart.s);
        let mut changed = chart.clone();
        edit(&mut spec, &mut changed);
        spec.write_into(&mut changed.s);
        if changed == chart {
            return;
        }
        let before = self.elements().to_vec();
        let mut after = before.clone();
        for e in after.iter_mut() {
            if let Element::Diagram(d) = e
                && d.id == chart.id
            {
                *d = changed.clone();
            }
        }
        kritzel_core::signal::follow(&before, &mut after);
        self.snapshot();
        *self.elements_mut() = after;
        self.selection_scene = None;
        self.invalidate_shapes();
    }

    /// Changes the selected signal (form, periodic), one undo step.
    fn change_signal(&mut self, edit: impl FnOnce(Signal, &Axes) -> Signal) {
        let Some((shape, sig, axes)) = self.selected_signal() else {
            return;
        };
        let next = edit(sig, &axes).settled(&axes);
        if next == sig {
            return;
        }
        self.snapshot();
        if let Some(Element::Shape(s)) = self
            .elements_mut()
            .iter_mut()
            .find(|e| e.id() == Some(shape.id.as_str()))
        {
            next.apply(s, &axes);
        }
        self.refit_chart_areas(axes.id());
        self.selection_scene = None;
        self.invalidate_shapes();
    }

    /// A signal of `form` inserted into the selected coordinate system, without drawing.
    fn add_signal(&mut self, preset: signal::Preset) {
        let Some((_, axes)) = self.selected_coordinate_system() else {
            return;
        };
        let sig = preset.inserted(&axes);
        self.next_id += 1;
        let id = format!("sg{}-{}", now_ms(), self.next_id);
        let mut shape = sig.shape(
            &axes,
            id.clone(),
            "BALLPOINT",
            self.pen_color as i32 as i64,
            2.0,
        );
        shape.d = (self.pen_dash != 0).then_some(self.pen_dash);
        if let Some((seed, rough)) = axes.geo().spec.sketch {
            kritzel_core::sketch::Sketch::new(
                kritzel_core::sketch::seed(i64::from(seed), self.next_id),
                rough,
            )
            .store(&mut shape);
        }
        self.snapshot();
        self.elements_mut().push(Element::Shape(shape));
        self.sel = vec![id];
        self.selection_scene = None;
        self.invalidate_shapes();
    }

    /// Points drawn with the pen in this chart, in its units.
    fn drawn_points(&self, chart: &str) -> Vec<[f64; 2]> {
        let axes = self.elements().iter().find_map(|e| match e {
            Element::Diagram(d) if d.id == chart => Axes::of(d),
            _ => None,
        });
        axes.map_or_else(Vec::new, |a| {
            kritzel_core::statistics::drawn_points(self.elements(), &a)
        })
    }

    /// A formula as a new curve of the chart (or in place of the curve `id`), without an undo step of its own when
    /// `step` is false.
    fn insert_formula(&mut self, id: &str, text: &str, step: bool) -> bool {
        self.sel = vec![id.to_owned()];
        let before = self.undo.len();
        let saved = self.save_entry(&Entry {
            id: id.to_owned(),
            text: text.to_owned(),
            kind: Field::Equation,
            focus: false,
            error: false,
            reason: None,
            panel: None,
        });
        if saved && !step && self.undo.len() > before {
            self.undo.pop();
        }
        if saved && self.chart_formulas {
            let chart = (self.sel.first()).and_then(|id| self.shape_by_id(id));
            let chart = chart.and_then(|s| signal::axes_for(self.elements(), s));
            if let Some(chart) = chart.map(|a| a.id().to_owned()) {
                self.edit_chart(&chart, false, |s| s.formulas = true);
            }
        }
        saved
    }

    /// The standard normal density; an empty chart gets axes that fit it.
    fn insert_normal(&mut self, chart: &str) {
        let empty = (self.cached_chart(chart)).is_none_or(|c| c.signals.is_empty());
        let before = self.undo.len();
        if empty {
            self.change_coordinate_system(|s, _| {
                (s.x.min, s.x.max, s.x.step) = (-4., 4., 1.);
                (s.y.min, s.y.max, s.y.step) = (0., 0.5, 0.1);
                s.x_pi = false;
            });
        }
        let step = self.undo.len() == before;
        self.insert_formula(chart, "N(0; 1)", step);
    }

    /// The line of best fit through the points drawn in the chart; a line fitted before is replaced.
    fn insert_regression(&mut self, chart: &str) {
        let points = self.drawn_points(chart);
        let Some(fit) = kritzel_core::statistics::fit(&points) else {
            self.pending_toast = Some("Die Punkte liegen genau übereinander.".into());
            return;
        };
        let term = |v: f64| signal::format_value(v.abs());
        let sign = |v: f64| if v < 0. { "−" } else { "+" };
        let text = format!(
            "{}{}·x {} {}",
            if fit.slope < 0. { "−" } else { "" },
            term(fit.slope),
            sign(fit.offset),
            term(fit.offset)
        );
        let old = self.cached_chart(chart).and_then(|c| {
            let line = &c.axes.geo().spec.way.last()?.text;
            let line = line.strip_prefix("y = ")?.to_owned();
            let same = |s: &&DocShape| signal::formula_of(s, "x").as_deref() == Some(&line);
            c.signals.iter().find(same).map(|s| s.id.clone())
        });
        if !self.insert_formula(old.as_deref().unwrap_or(chart), &text, true) {
            return;
        }
        let Some(line) = (self.sel.first())
            .and_then(|id| self.shape_by_id(id))
            .and_then(|s| signal::formula_of(s, "x"))
        else {
            return;
        };
        let way = kritzel_core::solution::regression_steps(points.len(), &fit, &line);
        self.edit_chart(chart, false, |s| s.way = way);
        self.signal.way_offer = Some(WayOffer {
            chart: chart.to_owned(),
            undo: self.undo.len(),
            until: now_ms() as u64 + OFFER_MS,
        });
    }

    fn enter_value(&mut self, id: &str, kind: Field, text: String) {
        self.signal.field = None;
        self.signal.entry = Some(Entry {
            id: id.to_owned(),
            kind,
            text,
            focus: true,
            error: false,
            reason: None,
            panel: None,
        });
    }

    /// A typed constant has the same handles, shading and transforms as a drawn one.
    /// Rescaling the chart and inserting/editing the line are one undo step.
    fn save_level(&mut self, shape: DocShape, axes: &Axes, value: f64, insert: bool) -> bool {
        if !value.is_finite() || value.abs() > 1e9 {
            return false;
        }
        let mut spec = axes.geo().spec.clone();
        signal::Signal::include_level(&mut spec, value);
        let step = axes.step_x();
        self.put_curve(shape, axes, &spec, insert, |shape, next| {
            let mut line = Signal::of(shape)
                .filter(|s| s.form == Form::Line)
                .unwrap_or_else(|| Signal::new(Form::Line, 0., step));
            line.height = 0.;
            line.base = value;
            shape.extra.remove("expr");
            line.apply(shape, next);
            true
        })
    }

    /// Gives a chart the axes `spec` and puts a typed curve into it (`draw` lays it out on the new axes): one undo
    /// step. Nothing changes when `draw` cannot.
    fn put_curve(
        &mut self,
        mut shape: DocShape,
        axes: &Axes,
        spec: &Spec,
        insert: bool,
        draw: impl FnOnce(&mut DocShape, &Axes) -> bool,
    ) -> bool {
        let Some(old) = self.elements().iter().find_map(|e| match e {
            Element::Diagram(d) if d.id == axes.id() && !e.locked() => Some(d.clone()),
            _ => None,
        }) else {
            return false;
        };
        let mut chart = old.clone();
        spec.write_into(&mut chart.s);
        let Some(next) = Axes::of(&chart) else {
            return false;
        };
        if !draw(&mut shape, &next) {
            return false;
        }
        self.snapshot();
        if axes.y_range() != next.y_range() {
            let riders = self.chart_tip_riders(&old);
            let signals = self
                .chart_cache()
                .iter()
                .find(|c| c.axes.id() == old.id)
                .map(|c| c.signals.clone())
                .unwrap_or_default();
            self.reshape_chart(&old, &chart, &signals, &riders);
        }
        if insert {
            self.sel = vec![shape.id.clone()];
            self.elements_mut().push(Element::Shape(shape));
        } else if let Some(slot) = self
            .elements_mut()
            .iter_mut()
            .find(|e| e.id() == Some(&shape.id))
        {
            *slot = Element::Shape(shape);
            self.refit_chart_areas(&old.id);
        }
        self.selection_scene = None;
        self.invalidate_shapes();
        true
    }

    fn save_entry(&mut self, entry: &Entry) -> bool {
        if self.read_only || self.sel.as_slice() != [entry.id.as_str()] {
            return false;
        }
        if entry.kind == Field::Bounds {
            return self.save_limits(&entry.text);
        }
        if entry.kind == Field::Surface {
            return self.save_surface(&entry.text);
        }
        if let Field::Study(input) = entry.kind {
            return self.study_input(input, &entry.text);
        }
        if matches!(entry.kind, Field::Interval | Field::Order | Field::Shift) {
            return self.set_result_parameter(entry);
        }
        if entry.kind == Field::Transfer {
            return self.save_transfer(&entry.text);
        }
        if entry.kind == Field::Bracket {
            return self.save_duration(&entry.id, &entry.text);
        }
        if entry.kind == Field::Limits {
            return self.save_area_limits(&entry.id, &entry.text);
        }
        if entry.kind == Field::Integrand {
            return self.save_integrand(&entry.id, &entry.text);
        }
        if entry.kind == Field::Equation {
            let (mut shape, axes, insert) =
                if let Some((_, axes)) = self.selected_coordinate_system() {
                    self.next_id += 1;
                    let mut shape = Signal::new(Form::Equation, 0., 1.).shape(
                        &axes,
                        format!("sg{}-{}", now_ms(), self.next_id),
                        "BALLPOINT",
                        self.pen_color as i32 as i64,
                        self.width(),
                    );
                    shape.d = (self.pen_dash != 0).then_some(self.pen_dash);
                    if let Some((seed, rough)) = axes.geo().spec.sketch {
                        kritzel_core::sketch::Sketch::new(seed, rough).store(&mut shape);
                    }
                    (shape, axes, true)
                } else if let Some((shape, _sig, axes)) = self.selected_signal() {
                    (shape, axes, false)
                } else {
                    return false;
                };
            signal::remember_name(&mut shape, &entry.text);
            if let Some(saved) = self.save_impulses(&shape, &axes, &entry.text, insert) {
                return saved;
            }
            if let Some(v) = kritzel_core::plot_expression::Expression::parse(&entry.text)
                .and_then(|expr| expr.constant())
            {
                return self.save_level(shape, &axes, v, insert);
            }
            let mut spec = axes.geo().spec.clone();
            Signal::include_formula(&mut spec, &entry.text);
            return self.put_curve(shape, &axes, &spec, insert, |shape, next| {
                kritzel_core::typed_signal::set(shape, next, &entry.text)
                    || Signal::set_equation(shape, next, &entry.text)
            });
        }
        let Some(v) = number_value(&entry.text) else {
            return false;
        };
        let Some((mut shape, sig, axes)) = self.selected_signal() else {
            return false;
        };
        match entry.kind {
            Field::Period => {
                let Some(next) = sig.with_period(v) else {
                    return false;
                };
                let next = sig.pin_period(next, signal::pin(&shape));
                self.change_signal(|_, _| next);
            }
            Field::Height => {
                if sig.form == Form::Line {
                    if v.abs() > 1e9 {
                        return false;
                    }
                    if sig.height.abs() < 1e-9 {
                        // Horizontal constant: entered value sets y = c.
                        return self.save_level(shape, &axes, v, false);
                    } else {
                        // Slanted line: entered value sets slope m = height / width.
                        self.change_signal(|s, _| Signal {
                            height: v * s.width,
                            ..s
                        });
                    }
                } else {
                    if v.abs() < 1e-6 || v.abs() > 1e9 {
                        return false;
                    }
                    self.change_signal(|s, _| Signal { height: v, ..s });
                }
            }
            Field::Anchor => {
                let (lo, hi) = axes.x_range();
                if !(lo..=hi).contains(&v) {
                    return false;
                }
                signal::set_pin(&mut shape, Some(v));
                self.replace_signal(shape);
            }
            _ => return false,
        }
        true
    }

    /// A typed sum of impulses, or in a sequence any rule over `k`. `None`: the text is neither.
    fn save_impulses(
        &mut self,
        shape: &DocShape,
        axes: &Axes,
        text: &str,
        insert: bool,
    ) -> Option<bool> {
        use kritzel_core::impulses;
        let mut spec = axes.geo().spec.clone();
        let mut shape = shape.clone();
        if let Some(stems) = impulses::parse(text) {
            for [t, w] in &stems {
                Signal::include_level(&mut spec, *w);
                spec.x.min = spec.x.min.min(*t);
                spec.x.max = spec.x.max.max(*t);
            }
            shape.extra.remove("expr");
            return Some(self.put_curve(shape, axes, &spec, insert, |shape, next| {
                impulses::set(shape, next, &stems);
                true
            }));
        }
        if !impulses::on_whole_numbers(axes) {
            return None;
        }
        let body = text.replace('[', "(").replace(']', ")");
        Signal::include_formula(&mut spec, &body);
        Some(self.put_curve(shape, axes, &spec, insert, |shape, next| {
            impulses::set_rule(shape, next, text)
        }))
    }

    fn replace_signal(&mut self, shape: DocShape) {
        let chart_id = signal::axes_for(self.elements(), &shape).map(|a| a.id().to_owned());
        if let Some(i) = self
            .elements()
            .iter()
            .position(|e| e.id() == Some(&shape.id) && !e.locked())
            && !matches!(&self.elements()[i],Element::Shape(s) if *s==shape)
        {
            self.snapshot();
            self.elements_mut()[i] = Element::Shape(shape);
            if let Some(cid) = chart_id {
                self.refit_chart_areas(&cid);
            }
            self.selection_scene = None;
            self.invalidate_shapes();
        }
    }

    /// The entry replaces the parameter chips within the bar; the keypad below the bar (`signal_keypad_ui`) feeds
    /// it with the pen. Outside presses discard incomplete input.
    fn entry_ui(&mut self, ui: &mut Ui, lk: sel_bar::Look, th: &Theme) -> bool {
        let Some(mut e) = self.signal.entry.take() else {
            return false;
        };
        if self.sel.as_slice() != [e.id.as_str()] {
            return false;
        }
        // Edited in the formula box beside the chart: the bar keeps its buttons.
        if e.panel.is_some() {
            self.signal.entry = Some(e);
            return false;
        }
        let equation = matches!(
            e.kind,
            Field::Surface | Field::Bounds | Field::Study(_) | Field::Equation | Field::Transfer
        );
        let var = self.transfer_var().unwrap_or('s');
        let name = match e.kind {
            Field::Bounds => "a ; b ; g(x) ; h(x)",
            Field::Surface => "z = ",
            Field::Shift => "t",
            Field::Study(input) => input.fields(),
            Field::Equation => "f(x)",
            Field::Period => "T",
            Field::Height => "A",
            Field::Interval => "Tₛ",
            Field::Order => "N",
            Field::Anchor => "t",
            Field::Transfer if var == 'z' => "H(z) =",
            Field::Transfer => "H(s) =",
            Field::Bracket => "Δt =",
            Field::Limits => "a ; b",
            Field::Integrand => "∫",
        };
        sel_bar::caption(ui, lk, name);
        let edit = crate::widgets::text_field(
            ui,
            th,
            &mut e.text,
            match e.kind {
                Field::Bounds => "0 ; 1 ; x² ; x",
                Field::Surface => "sin(x)·cos(y)",
                Field::Interval => "auto",
                Field::Order => "9",
                Field::Equation => "2·sin(π·t)",
                Field::Transfer if var == 'z' => "(z+1)/(z−0,5)",
                Field::Transfer => "1/(s+1)",
                Field::Integrand => "x²",
                _ => "1",
            },
            if equation { 210. } else { 110. },
        );
        self.signal.bind_field(&edit, &mut e);
        let submit = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let ok = sel_bar::icon_button(ui, &mut self.text_icons, "mi_Check", true, lk, "Übernehmen")
            .clicked()
            || submit;
        let close =
            sel_bar::icon_button(ui, &mut self.text_icons, "mi_Close", false, lk, "Abbrechen")
                .clicked()
                || ui.input(|i| i.key_pressed(egui::Key::Escape));
        if e.kind == Field::Anchor
            && let Some((mut shape, _, _)) = self.selected_signal()
            && signal::pin(&shape).is_some()
            && sel_bar::text_button(
                ui,
                0.,
                egui::RichText::new(crate::i18n::t("Lösen")),
                false,
                lk,
                "Anker lösen",
            )
            .clicked()
        {
            signal::set_pin(&mut shape, None);
            self.replace_signal(shape);
            return true;
        }
        if ok && !self.save_entry(&e) {
            e.error = true;
            e.reason = self.signal.reason.take();
            e.focus = true;
        } else if ok || close {
            return true;
        }
        if e.error {
            let msg = e.reason.unwrap_or(entry_error(e.kind));
            ui.label(egui::RichText::new(crate::i18n::tx(msg)).color(lk.ink));
        }
        self.signal.entry = Some(e);
        true
    }

    fn chart_footer_space(&self, mut row: Rect) -> Rect {
        for r in &self.float_rects {
            if !row.intersects(*r) {
                continue;
            }
            if r.height() > r.width() {
                if r.center().x < row.center().x {
                    row.min.x = row.min.x.max(r.right() + 6.);
                } else {
                    row.max.x = row.max.x.min(r.left() - 6.);
                }
            } else if r.bottom() > row.center().y {
                row = row.translate(vec2(0., r.top() - row.bottom() - 4.));
            }
        }
        row
    }

    /// Reserve space below the page. Keys never float above a graph or an input.
    fn signal_keypad_ui(&mut self, ui: &mut Ui, th: &Theme, canvas: &mut Rect) {
        let Some(kind) = self
            .signal
            .entry
            .as_ref()
            .filter(|e| self.sel.as_slice() == [e.id.as_str()])
            .map(|e| e.kind)
        else {
            self.signal.pad = None;
            return;
        };
        let axes = self
            .selected_signal()
            .map(|(_, _, a)| a)
            .or_else(|| self.selected_coordinate_system().map(|(_, a)| a))
            .or_else(|| {
                let chart = self.active_chart()?;
                Some(self.cached_chart(&chart)?.axes.clone())
            });
        let var: &'static str = axes
            .as_ref()
            .map_or("x", |a| chart_legend::variable(&a.geo().spec));
        // In a chart of signals the impulse has a key of its own.
        let signals = matches!(var, "t" | "k" | "f");
        let tvar: &'static str = if self.transfer_var() == Some('z') {
            "z"
        } else {
            "s"
        };
        let inverse: &'static str = if tvar == "z" { "z⁻¹" } else { "s²" };
        let second: &'static str = if kind == Field::Bounds { ";" } else { "y" };
        // Groups that belong together, each two rows high: side by side where there is room, else one above the other.
        const DIGITS: [&[&str]; 2] = [&["1", "2", "3", "4", "5"], &["6", "7", "8", "9", "0"]];
        const END: [&[&str]; 2] = [&["⌫"], &["✓"]];
        type Group<'a> = [Vec<&'a str>; 2];
        fn group<'a>(a: &[&'a str], b: &[&'a str]) -> Group<'a> {
            [a.to_vec(), b.to_vec()]
        }
        // What an integral can be about: the curves of the chart by name.
        let names = (axes.as_ref().filter(|_| kind == Field::Integrand))
            .and_then(|a| self.cached_chart(a.id()))
            .map(|c| kritzel_core::integrand::names(&c.signals, var))
            .unwrap_or_default();
        let mut curves: Vec<&str> = names.iter().take(4).map(String::as_str).collect();
        curves.extend([var, "²", "^", ",", "π"]);
        if curves.len() % 2 == 1 {
            curves.push("e");
        }
        let digits = group(DIGITS[0], DIGITS[1]);
        let end = group(END[0], END[1]);
        let signs = group(&["+", "−", "("], &["·", "/", ")"]);
        let groups: Vec<Group> = match kind {
            Field::Bounds | Field::Surface => vec![
                digits,
                signs,
                group(&["x", "^", "π"], &[second, ",", "e"]),
                group(&["sin", "cos", "exp"], &["sqrt", "ln", "abs"]),
                end,
            ],
            Field::Equation => vec![
                digits,
                signs,
                group(&[var, "^", "e"], &["π", ",", "sqrt"]),
                if signals {
                    group(&["sin", "cos", "δ"], &["rect", "exp", "step"])
                } else {
                    group(&["sin", "cos", "exp"], &["rect", "tri", "step"])
                },
                end,
            ],
            Field::Transfer => vec![
                digits,
                signs,
                group(&[tvar, "^", ","], &[inverse, "10^", "π"]),
                end,
            ],
            Field::Limits => vec![digits, group(&[",", ";"], &["−", "π"]), end],
            Field::Integrand => {
                let (first, second) = curves.split_at(curves.len() / 2);
                vec![
                    digits,
                    signs,
                    group(first, second),
                    group(&["sin", "cos", "exp"], &["abs", "sqrt", "ln"]),
                    end,
                ]
            }
            Field::Study(_) => vec![digits, group(&["−", ","], &["/", ";"]), end],
            _ => vec![digits, group(&["−", ","], &["/", "π"]), end],
        };
        let gap = crate::widgets::KEYPAD_GAP;
        let key = crate::widgets::keypad_key();
        let mut dock = *canvas;
        dock.min.y = dock.bottom() - canvas.height() * 0.40;
        dock = self.chart_footer_space(dock);
        if dock.width() < 160. || dock.bottom() < canvas.top() + 140. {
            return;
        }
        const APART: f32 = 12.;
        let wide = |groups: &[Group], key: f32| {
            groups
                .iter()
                .map(|g| g[0].len() as f32 * (key + gap) - gap)
                .sum::<f32>()
                + APART * groups.len().saturating_sub(1) as f32
        };
        // Groups per line of the keypad: all, or as many as fit.
        let room = dock.width() - 12.;
        let mut lines: Vec<Vec<Group>> = vec![vec![]];
        for g in groups {
            let line = lines.last_mut().unwrap();
            line.push(g);
            if line.len() > 1 && wide(line, key.min(40.)) > room {
                let g = line.pop().unwrap();
                lines.push(vec![g]);
            }
        }
        let widest = lines
            .iter()
            .map(|l| (l.iter().map(|g| g[0].len()).sum::<usize>(), l.len()))
            .max()
            .unwrap_or((1, 1));
        let fits =
            (room + gap - (APART - gap) * (widest.1 - 1) as f32) / widest.0.max(1) as f32 - gap;
        let key_w = fits.min(key);
        let count = lines.len() * 2;
        let key_h = ((canvas.height() * 0.40 - 10. + gap) / count as f32 - gap).clamp(23., key);
        dock.min.y = dock.bottom() - count as f32 * (key_h + gap) + gap - 10.;
        canvas.max.y = dock.top();
        ui.painter().rect_filled(dock, 0., th.surface);
        ui.painter().line_segment(
            [dock.left_top(), dock.right_top()],
            Stroke::new(1., th.line2),
        );
        let look = crate::widgets::KeypadLook {
            key: th.surface2,
            hover: th.accc,
            ink: th.ink,
            accent: th.acc,
            on_accent: th.onacc,
        };
        let mut pressed = None;
        for (l, line) in lines.iter().enumerate() {
            let mut x = dock.center().x - wide(line, key_w) / 2.;
            let y = dock.top() + 5. + (2 * l) as f32 * (key_h + gap);
            for (n, group) in line.iter().enumerate() {
                let size = vec2(wide(std::slice::from_ref(group), key_w), 2. * (key_h + gap));
                let mut keys = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt(("signal_keys", &self.file.meta.id, l, n))
                        .max_rect(Rect::from_min_size(pos2(x, y), size)),
                );
                let rows: [&[&str]; 2] = [&group[0], &group[1]];
                pressed =
                    crate::widgets::keypad(&mut keys, look, vec2(key_w, key_h), &rows).or(pressed);
                #[cfg(test)]
                if rows[1] == ["✓"] {
                    self.signal.check = pos2(x + key_w / 2., y + 1.5 * key_h + gap);
                }
                x += size.x + APART;
            }
        }
        let ctx = ui.ctx();
        self.signal.pad = Some(dock.shrink(4.));
        let Some(pressed) = pressed else {
            return;
        };
        let Some(mut e) = self.signal.entry.take() else {
            return;
        };
        e.error = false;
        if pressed == "✓" {
            if self.save_entry(&e) {
                self.signal.pad = None;
                ctx.request_repaint();
                return;
            }
            e.error = true;
            e.reason = self.signal.reason.take();
        } else {
            self.signal.apply_key(ctx, &mut e.text, pressed);
        }
        self.signal.entry = Some(e);
        ctx.request_repaint();
    }

    /// The scope of the bar, as one segmented control: the whole coordinate system, then each of its signals with
    /// its color (user feedback 2026-12-17: "you don't know whether one signal or everything is selected"). The
    /// active segment is filled; tapping another one selects it. Returns `true` when the selection changed.
    fn scope_switch(
        &mut self,
        ui: &mut Ui,
        lk: sel_bar::Look,
        th: &Theme,
        chart: &str,
        current: Option<&str>,
    ) -> bool {
        if self.signal.drag.is_some() {
            return false;
        }
        let (signals, names): (Vec<DocShape>, Vec<String>) = self
            .chart_cache()
            .iter()
            .find(|c| c.axes.id() == chart)
            .map(|c| (c.signals.clone(), segment_names(c)))
            .unwrap_or_default();
        let mut pick: Option<String> = None;
        let shown = if signals.len() <= 4 { signals.len() } else { 3 };
        egui::Frame::new()
            .stroke(Stroke::new(1.0, lk.line))
            .corner_radius(lk.radius)
            .inner_margin(egui::Margin::same(1))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 1.0;
                    let whole = crate::i18n::t("Diagramm");
                    if sel_bar::text_button(
                        ui,
                        0.,
                        egui::RichText::new(whole),
                        current.is_none(),
                        lk,
                        "Ganzes Koordinatensystem: Art, Signale hinzufügen, Umwandeln, Ansicht",
                    )
                    .clicked()
                        && current.is_some()
                    {
                        pick = Some(chart.to_owned());
                    }
                    for (shape, name) in signals.iter().zip(&names).take(shown) {
                        let on = current == Some(shape.id.as_str());
                        if signal_segment(ui, lk, shape, name, on).clicked() && !on {
                            pick = Some(shape.id.clone());
                        }
                    }
                    // An area is a part of its chart like a curve.
                    if let Some(id) = current.filter(|id| self.is_chart_area(id)) {
                        let row = self.cached_chart(chart).and_then(|c| {
                            let mut rows = c.axes.geo().spec.legend.iter();
                            rows.find(|r| r.owner == id)?.mark.clone()
                        });
                        let name = row.map_or("∫".to_owned(), |(letter, _)| letter);
                        sel_bar::text_button(
                            ui,
                            lk.btn,
                            egui::RichText::new(name),
                            true,
                            lk,
                            "Fläche",
                        );
                    }
                    if signals.len() > shown {
                        let hidden = signals.len() - shown;
                        let on = current
                            .is_some_and(|id| signals.iter().skip(shown).any(|s| s.id == id));
                        let resp = sel_bar::text_button(
                            ui,
                            0.,
                            egui::RichText::new(format!("+{hidden} ▾")),
                            on,
                            lk,
                            "Weitere Signale",
                        );
                        sel_bar::menu_sized(&resp, 280., |ui| {
                            ui.set_min_width(220.);
                            super::pointer::menu_caption(ui, th, "Signal auswählen");
                            for (shape, name) in signals.iter().zip(&names) {
                                let word = signal_name(shape);
                                let word = if word == *name { "" } else { &word };
                                let dot = [argb(shape.c as u32)];
                                let chosen = current == Some(shape.id.as_str());
                                if crate::widgets::detail_row(
                                    ui, th, name, word, &dot, chosen, true,
                                )
                                .clicked()
                                {
                                    pick = Some(shape.id.clone());
                                    ui.close();
                                }
                            }
                        });
                    }
                });
            });
        match pick {
            Some(id) => {
                self.sel = vec![id];
                self.signal.entry = None;
                self.sel_bar = None;
                self.selection_scene = None;
                true
            }
            None => false,
        }
    }

    /// First row of the bar for a coordinate system or one of its signals: what is selected, as a segmented control
    /// (user feedback 2026-12-17). Returns `true` when the selection changed.
    pub(super) fn signal_scope_header(
        &mut self,
        ui: &mut Ui,
        lk: sel_bar::Look,
        th: &Theme,
    ) -> bool {
        if let Some((shape, _, axes)) = self.selected_signal() {
            let chart = axes.id().to_owned();
            return self.scope_switch(ui, lk, th, &chart, Some(&shape.id));
        }
        if let Some((chart, _)) = self.selected_coordinate_system() {
            return self.scope_switch(ui, lk, th, &chart.id, None);
        }
        if let Some((area, chart)) = self.selected_area() {
            return self.scope_switch(ui, lk, th, &chart, Some(&area.id));
        }
        false
    }

    /// Selection bar: first the scope (whole chart or one signal), then only what makes sense there
    /// (`kritzel_core::signal_domain`): for a signal its form, values, area and transform; for a chart its kind,
    /// signals to add, transforms and view.
    pub(super) fn signal_buttons(&mut self, ui: &mut Ui, lk: sel_bar::Look, th: &Theme) {
        if self.entry_ui(ui, lk, th) {
            return;
        }
        if let Some((shape, sig, axes)) = self.selected_signal() {
            self.signal_scope_buttons(ui, lk, th, shape, sig, axes);
            return;
        }
        if let Some((chart, _)) = self.selected_coordinate_system() {
            self.chart_scope_buttons(ui, lk, th, chart);
            return;
        }
        // An area: how far it reaches and how it looks, as right after hatching it.
        if self.signal.question.as_ref().is_some_and(|q| !q.is_fresh()) {
            self.fill_choices(ui, th, Some(lk));
        }
    }

    fn signal_scope_buttons(
        &mut self,
        ui: &mut Ui,
        lk: sel_bar::Look,
        th: &Theme,
        shape: DocShape,
        sig: Signal,
        axes: Axes,
    ) {
        let action = |ui: &mut Ui, label: &str, on: bool, tip: &str| {
            sel_bar::text_button(ui, 0., egui::RichText::new(label), on, lk, tip).clicked()
        };
        self.signal_style(ui, lk, th, &shape);
        let var = chart_legend::variable(&axes.geo().spec);
        let kind = Kind::of(&axes.geo().spec);

        // The formula; tapping it edits it as an equation with the keypad. Not twice: beside the chart it can be
        // tapped or written on itself.
        let beside =
            axes.geo().spec.formulas && !axes.geo().spec.formulas_hidden.contains(&shape.id);
        if let Some(formula) = signal::formula_of(&shape, var).filter(|_| !beside) {
            let shown = if formula.chars().count() > 24 {
                format!("{}…", formula.chars().take(23).collect::<String>())
            } else {
                formula.clone()
            };
            if sig.form == Form::Equation {
                let src = signal::equation(&shape).unwrap_or_default().to_owned();
                if action(ui, &shown, false, "Gleichung bearbeiten") {
                    self.type_formula(&shape.id, Field::Equation, src);
                }
            } else if kritzel_core::impulses::of(&shape).is_some()
                && signal::equation(&shape).is_none()
            {
                if action(ui, &shown, false, "Gleichung bearbeiten") {
                    self.type_formula(&shape.id, Field::Equation, formula);
                }
            } else if matches!(sig.form, Form::Discrete | Form::Sampled) {
                action(ui, &shown, false, "Berechnetes Signal");
            } else if let Some(edit_src) = kritzel_core::typed_signal::text(&shape)
                .map(str::to_owned)
                .or_else(|| sig.editable_expr(var))
                && action(ui, &shown, false, "Als mathematische Formel bearbeiten")
            {
                self.type_formula(&shape.id, Field::Equation, edit_src);
            }
        }

        if !matches!(sig.form, Form::Equation | Form::Discrete | Form::Sampled) {
            let forms = kind.forms();
            let mut pick: Option<signal::Preset> = None;
            if forms.len() > 1 {
                let form_now = signal::Preset::of(sig);
                let label = format!("{} ▾", crate::i18n::tx(form_now.label()));
                let resp = sel_bar::picture_button(
                    ui,
                    &label,
                    false,
                    lk,
                    "Art des Signals ändern (Lage, Breite und Höhe bleiben)",
                    |p, r, ink| super::chart_menus::paint_preset(p, r, form_now, ink),
                );
                sel_bar::menu_sized(&resp, 490., |ui| {
                    super::pointer::menu_caption(
                        ui,
                        th,
                        "Signal ändern zu (Lage, Breite und Höhe bleiben)",
                    );
                    if let Some(form) = super::chart_menus::form_grid(ui, th, forms, Some(form_now))
                    {
                        if form != form_now {
                            pick = Some(form);
                        }
                        ui.close();
                    }
                });
            }
            let full = sig.fills_axis();
            // A place along the axis as its numbers are written: `2π` over an angle.
            let x = &axes.geo().spec.x;
            let (pi, step) = (axes.geo().spec.x_pi, x.step);
            let along = |v: f64| {
                if pi {
                    diagram::format_pi(v, step)
                } else {
                    signal::format_value(v)
                }
            };
            if sig.form.repeats() || sig.form.periodic() {
                if action(
                    ui,
                    crate::i18n::t("Periodisch"),
                    full,
                    "Wiederholen oder einmal",
                ) {
                    self.change_signal(|s, a| s.repeat_on_axis(!full, a));
                }
                if let Some(t) = sig.period {
                    let t = along(t);
                    if action(ui, &format!("T = {t}"), false, "Periode eingeben") {
                        self.enter_value(&shape.id, Field::Period, t);
                    }
                    let a = signal::format_value(sig.height);
                    if action(ui, &format!("A = {a}"), false, "Amplitude eingeben") {
                        self.enter_value(&shape.id, Field::Height, a);
                    }
                    let pin = signal::pin(&shape);
                    let label = crate::i18n::t("Anker");
                    let label =
                        pin.map_or_else(|| label.to_owned(), |a| format!("{label} {}", along(a)));
                    // Only where it means something: at a place just touched, or while one is held.
                    if (pin.is_some() || self.contact(&shape.id).is_some())
                        && action(ui, &label, pin.is_some(), "Phase an dieser Stelle fixieren")
                    {
                        let v = self.contact(&shape.id).or(pin).unwrap_or(sig.t0);
                        self.enter_value(&shape.id, Field::Anchor, along(v));
                    }
                } else {
                    let a = signal::format_value(sig.height);
                    if action(ui, &format!("A = {a}"), false, "Höhe eingeben") {
                        self.enter_value(&shape.id, Field::Height, a);
                    }
                }
            } else if sig.form == Form::Line {
                if sig.height.abs() < 1e-9 {
                    let y = signal::format_value(sig.base);
                    if action(
                        ui,
                        &format!("y = {y}"),
                        false,
                        "Wert der Konstante eingeben",
                    ) {
                        self.enter_value(&shape.id, Field::Height, y);
                    }
                } else {
                    let m = signal::format_value(sig.height / sig.width.max(1e-6));
                    if action(ui, &format!("m = {m}"), false, "Steigung eingeben") {
                        self.enter_value(&shape.id, Field::Height, m);
                    }
                }
                let full_line = sig.from.is_none() && sig.to.is_none();
                if action(
                    ui,
                    crate::i18n::t("Durchgehend"),
                    full_line,
                    "Durchgehende Gerade oder Strecke (Punkt zu Punkt)",
                ) {
                    self.change_signal(|s, _| {
                        if s.from.is_none() && s.to.is_none() {
                            Signal {
                                from: Some(s.t0),
                                to: Some(s.t0 + s.width),
                                ..s
                            }
                        } else {
                            Signal {
                                from: None,
                                to: None,
                                ..s
                            }
                        }
                    });
                }
            } else {
                let a = signal::format_value(sig.height);
                if action(ui, &format!("A = {a}"), false, "Höhe eingeben") {
                    self.enter_value(&shape.id, Field::Height, a);
                }
                if matches!(sig.form, Form::Ramp | Form::Step | Form::Exp)
                    && action(
                        ui,
                        crate::i18n::t("Bis zum Rand"),
                        sig.to.is_none(),
                        "Bis zum Rand",
                    )
                {
                    self.change_signal(|s, _| Signal {
                        to: s.to.is_none().then_some(s.t0 + s.width),
                        ..s
                    });
                }
            }
            if let Some(form) = pick {
                self.change_signal(|s, a| form.apply(s, a));
            }
        }

        // Area shading / hatching toggle with live integral value when active.
        if !matches!(sig.form, Form::Dirac | Form::Discrete)
            && !matches!(
                kind,
                Kind::BodeMagnitude | Kind::BodePhase | Kind::Phasor | Kind::Complex
            )
            && !signal::has_arrow(&shape)
        {
            let cur_shade = signal::shade(&shape);
            let shade_label = if cur_shade == Shade::None {
                crate::i18n::t("Fläche").to_owned()
            } else {
                let area = sig.integral_area(&axes, Some(&shape), signal::shade_span(&shape));
                match area {
                    Some(v) => format!(
                        "{} · ∫={}",
                        crate::i18n::tx(cur_shade.label()),
                        signal::format_value(v)
                    ),
                    None => crate::i18n::tx(cur_shade.label()).to_owned(),
                }
            };
            if action(
                ui,
                &shade_label,
                cur_shade != Shade::None,
                "Fläche unter dem Signal schraffieren oder füllen (oder mit dem Stift schraffieren)",
            ) {
                let mut next = shape.clone();
                signal::set_shade(
                    &mut next,
                    &axes,
                    cur_shade.next(),
                    signal::shade_span(&shape),
                );
                self.replace_signal(next);
            }
        }

        // Together with another curve of the chart (e.g. right after drawing the second sine): the likely next step.
        let chart_id = axes.id().to_owned();
        if let Some(mode) = self.suggestion_buttons(ui, lk, &chart_id, Some(&shape.id)) {
            self.transform_chart(&chart_id, mode, None);
        }
        // Transforms of this one signal only.
        let options = signal_domain::transforms(&axes.geo().spec, 1, true);
        let own = [shape.clone()];
        if let Some(mode) = self.transform_menu(ui, lk, th, kind, &options, &own, true) {
            let chart_id = axes.id().to_owned();
            self.transform_chart(&chart_id, mode, Some(shape.id.clone()));
        }
    }

    fn chart_scope_buttons(&mut self, ui: &mut Ui, lk: sel_bar::Look, th: &Theme, chart: Diagram) {
        let action = |ui: &mut Ui, label: &str, on: bool, tip: &str| {
            sel_bar::text_button(ui, 0., egui::RichText::new(label), on, lk, tip).clicked()
        };
        let spec = Spec::from_map(&chart.s);
        let kind = Kind::of(&spec);
        let signals: Vec<DocShape> = self
            .chart_cache()
            .iter()
            .find(|c| c.axes.id() == chart.id)
            .map(|c| c.signals.clone())
            .unwrap_or_default();
        let has_content = spec.study != Default::default()
            || !signals.is_empty()
            || !spec.poles.is_empty()
            || !spec.zeros.is_empty();

        enum Pick {
            Kind(Kind),
            Grid(i64),
            ToggleHideX,
            ToggleHideY,
            ToggleNames,
            ToggleSketch,
            ToggleWhite,
            ToggleXPi,
            ToggleXLog,
            ToggleYImag,
            LabelSize(f64),
            Field(AxisField, String),
            Add(signal::Preset),
            Equation,
            Normal,
            Regression,
            AddConjPolePair,
            ClearPolesZeros,
            Bracket,
            Model(diagram::integral::Integral, bool),
            Print(bool),
            TogglePairs,
        }
        let mut pick: Option<Pick> = None;

        // What the chart is, as a picture of its axes. With content only the kinds that read the numbers the same
        // way; the menu is a grid of pictures (2026-12-18).
        let resp = sel_bar::picture_button(
            ui,
            &format!("{} ▾", crate::i18n::tx(kind.short())),
            false,
            lk,
            kind.label(),
            |p, r, ink| super::chart_menus::paint_kind(p, r, kind, ink),
        );
        sel_bar::menu_sized(&resp, 540., |ui| {
            super::pointer::menu_caption(ui, th, "Art des Koordinatensystems");
            if let Some(k) = super::chart_menus::kind_grid(ui, th, &spec, has_content) {
                pick = Some(Pick::Kind(k));
                ui.close();
            }
        });

        self.study_controls(ui, lk, th, &chart, &spec, kind);
        // Made from another chart: it follows that one; show it or freeze this result.
        if let Some(link) = &spec.link {
            let parameter = match link.mode.as_str() {
                "slide" => Some((
                    Field::Shift,
                    "t",
                    "Verschiebung der gespiegelten Kurve",
                    "0",
                )),
                "fourier" => Some((Field::Order, "N", "Ordnung der Partialsumme", "9")),
                "sample" | "sample-alias" => Some((
                    Field::Interval,
                    "Tₛ",
                    "Abtastintervall in Achseneinheiten",
                    "auto",
                )),
                _ => None,
            };
            if let Some((field, symbol, tip, default)) = parameter {
                let number = link
                    .parameter
                    .as_ref()
                    .map(|n| n.as_f64().map_or_else(|| n.to_string(), |v| v.to_string()))
                    .unwrap_or_else(|| default.into());
                if action(
                    ui,
                    &format!("{symbol} = {}", kritzel_core::locale::decimal(&number)),
                    false,
                    tip,
                ) {
                    self.enter_value(
                        &chart.id,
                        field,
                        if number == "auto" {
                            String::new()
                        } else {
                            kritzel_core::locale::decimal(&number)
                        },
                    );
                }
            }
            if link.mode == "slide" {
                let t = link
                    .parameter
                    .as_ref()
                    .and_then(|n| n.as_f64())
                    .unwrap_or_default();
                for (dir, label) in [(-1., "←"), (1., "→")] {
                    if action(ui, label, false, "Gespiegelte Kurve verschieben") {
                        let next = t + dir * spec.x.step / 4.;
                        self.set_result_parameter(&Entry {
                            id: chart.id.clone(),
                            kind: Field::Shift,
                            text: next.to_string(),
                            focus: false,
                            error: false,
                            reason: None,
                            panel: None,
                        });
                    }
                }
            }
            self.link_button(ui, lk, th, &chart.id, link);
        }
        if !spec.way.is_empty()
            && sel_bar::icon_text_button(
                ui,
                &mut self.text_icons,
                "mi_Assignment",
                "Rechenweg",
                spec.way_on,
                lk,
                "Schritt für Schritt neben das Diagramm schreiben",
            )
            .clicked()
        {
            self.write_way(&chart.id, !spec.way_on);
        }
        // A typed transfer function: H(s) in the s-plane and Bode charts, H(z) in the z-plane.
        if let Some(var) = kind.transfer_var() {
            let label = if spec.tf.is_empty() {
                format!("H({var}) = …")
            } else {
                let short: String = spec.tf.chars().take(22).collect();
                let more = if spec.tf.chars().count() > 22 {
                    "…"
                } else {
                    ""
                };
                if short.contains('=') {
                    format!("{short}{more}")
                } else {
                    format!("H({var}) = {short}{more}")
                }
            };
            if action(
                ui,
                &label,
                !spec.tf.is_empty(),
                "Übertragungsfunktion eintippen (Pole, Nullstellen und Verlauf folgen)",
            ) {
                self.type_formula(&chart.id, Field::Transfer, spec.tf.clone());
            }
        }
        if matches!(kind, Kind::ZPlane | Kind::Complex) {
            let z = kind == Kind::ZPlane;
            if action(
                ui,
                crate::i18n::t("+ Pol ×"),
                false,
                if z {
                    "Polstelle im Einheitskreis einfügen (oder × zeichnen)"
                } else {
                    "Polstelle einfügen (oder × zeichnen)"
                },
            ) {
                self.change_coordinate_system(|s, _| {
                    let offset = (s.poles.len() as f64) * 0.2;
                    let re = if z {
                        (0.5 - offset).clamp(-0.9, 0.9)
                    } else {
                        -1.0 - offset * 5.0
                    };
                    s.poles.push([re, 0.0]);
                    s.tf.clear();
                    s.way.clear();
                });
            }
            if action(
                ui,
                crate::i18n::t("+ Nullstelle ○"),
                false,
                if z {
                    "Nullstelle im Einheitskreis einfügen (oder ○ zeichnen)"
                } else {
                    "Nullstelle einfügen (oder ○ zeichnen)"
                },
            ) {
                self.change_coordinate_system(|s, _| {
                    let offset = (s.zeros.len() as f64) * 0.2;
                    let re = if z {
                        (-0.5 + offset).clamp(-0.9, 0.9)
                    } else {
                        -2.0 - offset * 5.0
                    };
                    s.zeros.push([re, 0.0]);
                    s.tf.clear();
                    s.way.clear();
                });
            }
            if !spec.poles.is_empty() {
                let stable = if z {
                    spec.is_stable()
                } else {
                    spec.poles.iter().all(|p| p[0] < -1e-9)
                };
                let badge = if stable {
                    crate::i18n::t("Stabil")
                } else {
                    crate::i18n::t("Instabil")
                };
                action(
                    ui,
                    badge,
                    stable,
                    match (z, stable) {
                        (true, true) => "Alle Pole liegen im Einheitskreis (|z| < 1)",
                        (true, false) => {
                            "Mindestens ein Pol liegt ausserhalb oder auf dem Einheitskreis (|z| ≥ 1)"
                        }
                        (false, true) => "Alle Pole liegen links der imaginären Achse (Re < 0)",
                        (false, false) => {
                            "Mindestens ein Pol liegt auf oder rechts der imaginären Achse"
                        }
                    },
                );
            }
        } else if !kind.forms().is_empty() || kind.takes_equation() {
            let resp = sel_bar::picture_button(
                ui,
                "Einfügen ▾",
                false,
                lk,
                "Signal einfügen (oder einfach hineinzeichnen)",
                super::chart_menus::paint_add_signal,
            );
            let time = kind == Kind::Time && !spec.x_log;
            // A chart that is still empty becomes the 3D one itself.
            let separate = has_content
                || spec.link.is_some()
                || Spec {
                    formulas: false,
                    print: false,
                    legend: Vec::new(),
                    nudged: Vec::new(),
                    formulas_auto: None,
                    ..spec.clone()
                } != Spec::signal();
            sel_bar::menu_sized(&resp, 490., |ui| {
                super::pointer::menu_caption(ui, th, "Einfügen – oder einfach hineinzeichnen");
                if let Some(form) = super::chart_menus::form_grid(ui, th, kind.forms(), None) {
                    pick = Some(Pick::Add(form));
                    ui.close();
                }
                if kind.takes_equation() {
                    super::pointer::menu_separator(ui, th);
                    if crate::widgets::detail_row(
                        ui,
                        th,
                        "Gleichung …",
                        "z. B. 2·sin(π·t), mit Tastenfeld",
                        &[],
                        false,
                        true,
                    )
                    .clicked()
                    {
                        pick = Some(Pick::Equation);
                        ui.close();
                    }
                }
                let points = if matches!(kind, Kind::Function | Kind::Time) && !spec.x_log {
                    self.drawn_points(&chart.id).len()
                } else {
                    0
                };
                if kind == Kind::Function
                    && !spec.x_log
                    && crate::widgets::detail_row(
                        ui,
                        th,
                        "Normalverteilung N(μ; σ)",
                        "Ausgemalte Fläche = Wahrscheinlichkeit, z. B. P-Wert",
                        &[],
                        false,
                        true,
                    )
                    .clicked()
                {
                    pick = Some(Pick::Normal);
                    ui.close();
                }
                if (kind == Kind::Function || points >= 3)
                    && crate::widgets::detail_row(
                        ui,
                        th,
                        "Ausgleichsgerade",
                        &if points >= 3 {
                            format!("Durch {points} gezeichnete Punkte")
                        } else {
                            "Zeichne zuerst drei Punkte • oder Kreuze × hinein".to_owned()
                        },
                        &[],
                        false,
                        points >= 3,
                    )
                    .clicked()
                {
                    pick = Some(Pick::Regression);
                    ui.close();
                }
                super::pointer::menu_separator(ui, th);
                if time {
                    let shown = spec.study.bracket.is_some();
                    if crate::widgets::detail_row(
                        ui,
                        th,
                        "Messklammer Δt",
                        "Eine Dauer in der Zeichnung ausmessen",
                        &[],
                        shown,
                        true,
                    )
                    .clicked()
                    {
                        pick = Some(Pick::Bracket);
                        ui.close();
                    }
                }
                if let Some(model) = integrals::model_rows(ui, th, separate) {
                    pick = Some(Pick::Model(model, separate));
                    ui.close();
                }
            });
        }
        // The formulas on the page and the lettering of the whole chart, one tap each.
        if kind.takes_equation() || !kind.forms().is_empty() || kind.transfer_var().is_some() {
            if action(
                ui,
                "ƒ(x)",
                spec.formulas,
                "Formeln neben das Diagramm schreiben oder ausblenden",
            ) {
                self.set_formula_panel(&chart.id, !spec.formulas);
            }
        }
        if self.lettering_button(ui, lk, &spec) {
            self.set_chart_print(&chart.id, !spec.print);
        }

        // What the user most likely wants next, one tap away; everything else under "Umwandeln".
        if let Some(mode) = self.suggestion_buttons(ui, lk, &chart.id, None) {
            self.transform_chart(&chart.id, mode, None);
        }
        // Transforms that make sense for this chart and its signals.
        let options = signal_domain::transforms(&spec, signals.len(), false);
        if let Some(mode) = self.transform_menu(ui, lk, th, kind, &options, &signals, false) {
            self.transform_chart(&chart.id, mode, None);
        }

        // View and axes in one menu that applies at once (user test 2026-12-18: "a pop-up means the UX went wrong";
        // the modal "Achsen & Darstellung" dialog is gone): grid, numbers, background, look, then the axes with
        // their names, ranges, steps and scales. Each change is one undo step instead of Cancel/Apply.
        let resp = sel_bar::icon_text_button(
            ui,
            &mut self.text_icons,
            "mi_GridOn",
            "Ansicht ▾",
            false,
            lk,
            "Gitter, Zahlen, Aussehen und Achsen",
        );
        let icons = &mut self.text_icons;
        let editing = &mut self.signal.axis_edit;
        let chart_id = chart.id.clone();
        sel_bar::menu_sized(&resp, 440., |ui| {
            ui.set_min_width(320.0);
            let grid_now = match spec.grid {
                1 => 1,
                2 => 2,
                3 => 3,
                _ => 0,
            };
            if let Some(i) = super::pointer::menu_segments(
                ui,
                th,
                "Gitter",
                &["Keins", "Grob", "Fein", "Nur Achsen"],
                grid_now,
                None,
            ) {
                pick = Some(Pick::Grid(i as i64));
            }
            super::pointer::menu_separator(ui, th);
            // "Nur Achsen" draws no numbers: the switches say so instead of staying on.
            let axes_only = spec.grid == 3;
            let no_numbers = axes_only.then_some("„Nur Achsen“ zeigt keine Zahlen");
            for (label, hidden, which) in [
                ("Zahlen an der x-Achse", spec.hide_x_nums, Pick::ToggleHideX),
                ("Zahlen an der y-Achse", spec.hide_y_nums, Pick::ToggleHideY),
            ] {
                if super::pointer::menu_toggle_ex(
                    ui,
                    icons,
                    th,
                    "mi_ShowChart",
                    label,
                    !hidden && !axes_only,
                    no_numbers,
                    0.0,
                )
                .clicked()
                {
                    pick = Some(which);
                }
            }
            // Off when the names were written by hand at the arrow tips (an axis cross drawn with ink).
            if (!spec.x_name.is_empty() || !spec.y_name.is_empty())
                && super::pointer::menu_toggle(
                    ui,
                    icons,
                    th,
                    "mi_ShowChart",
                    "Achsennamen",
                    !spec.hide_x_name && !spec.hide_y_name,
                )
                .clicked()
            {
                pick = Some(Pick::ToggleNames);
            }
            if super::pointer::menu_toggle(
                ui,
                icons,
                th,
                "mi_FormatColorFill",
                "Weisser Hintergrund",
                !spec.transparent,
            )
            .clicked()
            {
                pick = Some(Pick::ToggleWhite);
            }
            if super::pointer::menu_toggle(
                ui,
                icons,
                th,
                "mi_Gesture",
                "Handgezeichnet",
                spec.sketch.is_some(),
            )
            .clicked()
            {
                pick = Some(Pick::ToggleSketch);
            }
            if let Some(i) = super::pointer::menu_segments(
                ui,
                th,
                "Beschriftung",
                &["Handschrift", "Druckschrift"],
                usize::from(spec.print),
                None,
            ) {
                pick = Some(Pick::Print(i == 1));
            }
            if spec.formulas
                && matches!(kind, Kind::Time | Kind::Sequence)
                && super::pointer::menu_toggle(
                    ui,
                    icons,
                    th,
                    "mi_ShowChart",
                    "Transformierte zu jeder Formel",
                    spec.formula_pairs,
                )
                .clicked()
            {
                pick = Some(Pick::TogglePairs);
            }
            super::pointer::menu_separator(ui, th);
            super::pointer::menu_caption(ui, th, "Achsen: Name, von, bis, Schritt");
            if let Some((field, text)) = axis_rows(ui, th, &spec, &chart_id, editing) {
                pick = Some(Pick::Field(field, text));
            }
            let plain = spec.kind == 0;
            let mut scale_toggle = |ui: &mut Ui, label: &str, on: bool, which: Pick| {
                if super::pointer::menu_toggle(ui, icons, th, "mi_ShowChart", label, on).clicked() {
                    pick = Some(which);
                }
            };
            if plain && !spec.x_log {
                scale_toggle(ui, "x in Vielfachen von π", spec.x_pi, Pick::ToggleXPi);
            }
            if !spec.x_pi {
                scale_toggle(ui, "x logarithmisch", spec.x_log, Pick::ToggleXLog);
            }
            // No "y logarithmisch" here: signals, areas and grips need a linear y axis (`Axes::from_geo`).
            if plain && !spec.unit_circle && kind != Kind::Phasor {
                scale_toggle(
                    ui,
                    "y als j-Achse (komplex)",
                    spec.y_imag,
                    Pick::ToggleYImag,
                );
            }
            let sizes = [8.0, 10.0, 12.0, 14.0];
            let chosen = sizes
                .iter()
                .position(|v| (spec.label_size - v).abs() < 0.5)
                .unwrap_or(1);
            if let Some(i) = super::pointer::menu_segments(
                ui,
                th,
                "Ziffernhöhe",
                &["8", "10", "12", "14"],
                chosen,
                None,
            ) {
                pick = Some(Pick::LabelSize(sizes[i]));
            }
            if matches!(kind, Kind::ZPlane | Kind::Complex) {
                super::pointer::menu_separator(ui, th);
                if crate::widgets::detail_row(
                    ui,
                    th,
                    "+ Konjugiertes Polpaar",
                    "",
                    &[],
                    false,
                    true,
                )
                .clicked()
                {
                    pick = Some(Pick::AddConjPolePair);
                    ui.close();
                }
                if (!spec.poles.is_empty() || !spec.zeros.is_empty())
                    && crate::widgets::detail_row(
                        ui,
                        th,
                        "Pole & Nullstellen leeren",
                        "",
                        &[],
                        false,
                        true,
                    )
                    .clicked()
                {
                    pick = Some(Pick::ClearPolesZeros);
                    ui.close();
                }
            }
        });
        // A field still being typed in when the menu closed (a click beside it) is taken as it stands.
        if !sel_bar::menu_open(&resp)
            && let Some((id, field, text)) = self.signal.axis_edit.take()
        {
            if id == chart.id && text.trim() != axis_field_text(&spec, field).trim() {
                pick = pick.or(Some(Pick::Field(field, text)));
            }
        }

        match pick {
            Some(Pick::Kind(to)) => self.change_coordinate_system(|s, d| {
                let old = s.clone();
                let refit = !signal_domain::can_switch(&old, to, true);
                *s = signal_domain::switched(&old, to);
                (s.sketch, s.color) = (old.sketch, old.color);
                if to == Kind::ZPlane {
                    (s.poles, s.zeros) = (old.poles, old.zeros);
                }
                if refit
                    && let Some(h) = diagram::equal_scale_height(s, d.w)
                        .or_else(|| diagram::natural_height_opt(s, d.w))
                {
                    d.h = h;
                }
            }),
            Some(Pick::Grid(value)) => self.change_coordinate_system(|s, _| s.grid = value),
            Some(Pick::ToggleHideX) => {
                self.change_coordinate_system(|s, _| s.hide_x_nums = !s.hide_x_nums)
            }
            Some(Pick::ToggleHideY) => {
                self.change_coordinate_system(|s, _| s.hide_y_nums = !s.hide_y_nums)
            }
            Some(Pick::ToggleNames) => self.change_coordinate_system(|s, _| {
                let show = s.hide_x_name || s.hide_y_name;
                s.hide_x_name = !show;
                s.hide_y_name = !show;
            }),
            Some(Pick::ToggleWhite) => {
                self.change_coordinate_system(|s, _| s.transparent = !s.transparent)
            }
            Some(Pick::ToggleXPi) => self.change_coordinate_system(|s, _| {
                s.x_pi = !s.x_pi;
                if s.x_pi {
                    s.x = diagram::Axis {
                        min: (s.x.min / std::f64::consts::FRAC_PI_2).floor()
                            * std::f64::consts::FRAC_PI_2,
                        max: (s.x.max / std::f64::consts::FRAC_PI_2).ceil()
                            * std::f64::consts::FRAC_PI_2,
                        step: std::f64::consts::FRAC_PI_2,
                    };
                    s.x_log = false;
                    s.hide_x_nums = false;
                }
            }),
            Some(Pick::ToggleXLog) => self.change_coordinate_system(|s, _| {
                s.x_log = !s.x_log;
                if s.x_log {
                    s.x_pi = false;
                }
            }),
            Some(Pick::ToggleYImag) => self.change_coordinate_system(|s, _| s.y_imag = !s.y_imag),
            Some(Pick::LabelSize(v)) => self.change_coordinate_system(|s, _| s.label_size = v),
            Some(Pick::Field(field, text)) => self.apply_axis_field(field, &text),
            Some(Pick::ToggleSketch) => {
                let hand = spec.sketch.is_some();
                let rough = self
                    .sketch_roughness()
                    .unwrap_or(kritzel_core::sketch::HAND);
                self.next_id += 1;
                let seed = kritzel_core::sketch::seed(now_ms(), self.next_id);
                self.change_coordinate_system(|s, _| {
                    s.sketch = if hand { None } else { Some((seed, rough)) }
                });
                self.set_chart_signals_sketch(&chart.id, !hand, rough);
            }
            Some(Pick::Add(form)) => self.add_signal(form),
            Some(Pick::Bracket) => {
                if spec.study.bracket.is_some() {
                    self.change_coordinate_system(|s, _| s.study.bracket = None);
                } else {
                    self.change_coordinate_system(|s, _| {
                        s.study.bracket =
                            Some([0.3, 0.7].map(|t| s.x.min + t * (s.x.max - s.x.min)));
                    });
                }
            }
            Some(Pick::Model(model, separate)) => self.insert_model(&chart, model, separate),
            Some(Pick::Print(on)) => self.set_chart_print(&chart.id, on),
            Some(Pick::TogglePairs) => {
                self.change_coordinate_system(|s, _| s.formula_pairs = !s.formula_pairs);
            }
            Some(Pick::Equation) => self.type_formula(&chart.id, Field::Equation, String::new()),
            Some(Pick::Normal) => self.insert_normal(&chart.id),
            Some(Pick::Regression) => self.insert_regression(&chart.id),
            Some(Pick::AddConjPolePair) => self.change_coordinate_system(|s, _| {
                let (re, im) = if s.unit_circle {
                    (0.5, 0.5)
                } else {
                    (-1.0, 2.0)
                };
                s.poles.push([re, im]);
                s.poles.push([re, -im]);
                s.tf.clear();
                s.way.clear();
            }),
            Some(Pick::ClearPolesZeros) => self.change_coordinate_system(|s, _| {
                s.poles.clear();
                s.zeros.clear();
                s.tf.clear();
                s.way.clear();
            }),
            None => {}
        }
    }

    /// The variable of a transfer function the selected chart takes (`'s'` or `'z'`).
    fn transfer_var(&self) -> Option<char> {
        let (_, axes) = self.selected_coordinate_system()?;
        Kind::of(&axes.geo().spec).transfer_var()
    }

    /// A typed H(s) or H(z): in the s- or z-plane its poles and zeros are set (and the axes grow to show them), in a
    /// Bode chart its magnitude or phase is drawn over f in Hz. One undo step; the formula stays editable.
    fn save_transfer(&mut self, text: &str) -> bool {
        use kritzel_core::transfer::Transfer;
        let Some((chart, axes)) = self.selected_coordinate_system() else {
            return false;
        };
        let spec = axes.geo().spec.clone();
        let kind = Kind::of(&spec);
        let Some(var) = kind.transfer_var() else {
            return false;
        };
        let tf = match Transfer::parse(text, var) {
            Ok(tf) => tf,
            Err(why) => {
                self.signal.reason = Some(why);
                return false;
            }
        };
        let typed = text.trim().to_owned();
        if matches!(kind, Kind::BodeMagnitude | Kind::BodePhase) {
            let Some(bode) = signal_transform::s_bode(&tf) else {
                self.signal.reason = Some("Kein Verlauf zum Zeichnen");
                return false;
            };
            let res = if kind == Kind::BodeMagnitude {
                bode.magnitude
            } else {
                bode.phase
            };
            let old: Vec<String> = self
                .chart_cache()
                .iter()
                .find(|c| c.axes.id() == chart.id)
                .map(|c| c.signals.iter().map(|s| s.id.clone()).collect())
                .unwrap_or_default();
            let mut next = chart.clone();
            let mut sp = res.spec.clone();
            sp.look_like(&spec);
            sp.study = spec.study.clone();
            sp.tf = typed;
            sp.way.clear();
            sp.write_into(&mut next.s);
            let Some(new_axes) = Axes::of(&next) else {
                return false;
            };
            let TransformedContent::Sampled { pts, label } = res.content else {
                return false;
            };
            self.next_id += 1;
            let mut curve = Signal::new(Form::Sampled, 0.0, 1.0).shape(
                &new_axes,
                format!("sg{}-{}", now_ms(), self.next_id),
                "BALLPOINT",
                self.pen_color as i32 as i64,
                2.0,
            );
            Signal::set_sampled(&mut curve, &new_axes, &pts, Some(&label));
            bode_marks(&mut curve, &new_axes, &pts);
            self.snapshot();
            let els = self.elements_mut();
            els.retain(|e| !e.id().is_some_and(|id| old.iter().any(|o| o == id)));
            if let Some(slot) = els.iter_mut().find(|e| e.id() == Some(chart.id.as_str())) {
                *slot = Element::Diagram(next);
            }
            els.push(Element::Shape(curve));
            self.selection_scene = None;
            self.invalidate_shapes();
            return true;
        }
        let (poles, zeros) = (tf.poles(), tf.zeros());
        let reach = poles
            .iter()
            .chain(&zeros)
            .map(|p| p[0].abs().max(p[1].abs()))
            .fold(0.0_f64, f64::max);
        self.change_coordinate_system(|s, d| {
            s.poles = poles;
            s.zeros = zeros;
            s.tf = typed;
            s.way.clear();
            // Grow the axes (both alike, so circles stay round) until every pole and zero is inside.
            let shown = [s.x.min, s.x.max, s.y.min, s.y.max]
                .iter()
                .fold(f64::INFINITY, |m, v| m.min(v.abs()));
            if reach > shown * 0.9 {
                let need = reach * 1.25;
                let exp = 10f64.powf((need / 4.0).log10().floor());
                let step = [1.0, 2.0, 5.0, 10.0]
                    .into_iter()
                    .map(|k| k * exp)
                    .find(|st| st * 4.0 >= need)
                    .unwrap_or(10.0 * exp);
                let lim = (need / step).ceil() * step;
                let axis = diagram::Axis {
                    min: -lim,
                    max: lim,
                    step,
                };
                (s.x, s.y) = (axis, axis);
                if let Some(h) = diagram::equal_scale_height(s, d.w) {
                    d.h = h;
                }
            }
        });
        true
    }

    /// The names these curves have beside their chart.
    fn names_of(&mut self, signals: &[DocShape]) -> Vec<String> {
        let Some(first) = signals.first() else {
            return Vec::new();
        };
        let charts = self.chart_cache();
        let Some(chart) = charts
            .iter()
            .find(|c| c.signals.iter().any(|s| s.id == first.id))
        else {
            return Vec::new();
        };
        let var = chart_legend::variable(&chart.axes.geo().spec);
        let names = chart_legend::names(&chart.signals, var);
        let name = |s: &DocShape| {
            let i = chart.signals.iter().position(|o| o.id == s.id)?;
            names.get(i).cloned()
        };
        signals
            .iter()
            .map(|s| name(s).unwrap_or_default())
            .collect()
    }

    /// "Umwandeln ▾": one row per transform that makes sense, each saying what comes out. For a pair of signals
    /// (Bode of H = Y/X) the row shows the colors of input and output, so the order is chosen in the same tap.
    /// Greyed out with the reason when nothing can be transformed yet.
    #[allow(clippy::too_many_arguments)]
    fn transform_menu(
        &mut self,
        ui: &mut Ui,
        lk: sel_bar::Look,
        th: &Theme,
        kind: Kind,
        options: &[Transform],
        signals: &[DocShape],
        single: bool,
    ) -> Option<TransformMode> {
        if options.is_empty()
            && matches!(kind, Kind::BodeMagnitude | Kind::BodePhase | Kind::Complex)
        {
            return None;
        }
        let label = format!("{} ▾", crate::i18n::t("Umwandeln"));
        let tip = if single {
            "Dieses Signal umwandeln (daneben einfügen)"
        } else {
            "In einen anderen Bereich umwandeln (daneben einfügen)"
        };
        let called = self.names_of(signals);
        let mut out = None;
        ui.add_enabled_ui(!options.is_empty(), |ui| {
            let resp = sel_bar::picture_button(
                ui,
                &label,
                false,
                lk,
                tip,
                super::chart_menus::paint_transform,
            )
            .on_disabled_hover_text(crate::i18n::tx(if kind == Kind::ZPlane {
                "Setze zuerst einen Pol × oder eine Nullstelle ○"
            } else {
                "Zeichne zuerst ein Signal hinein"
            }));
            sel_bar::menu_sized(&resp, 380., |ui| {
                ui.set_min_width(300.0);
                super::pointer::menu_caption(
                    ui,
                    th,
                    if single {
                        "Nur dieses Signal – Ergebnis daneben"
                    } else {
                        "Ergebnis kommt daneben"
                    },
                );
                // Periodic signals of one frequency: their phasors and H(jω) at that frequency (a Bode plot would
                // only know one point of it).
                let refs: Vec<&DocShape> = signals.iter().collect();
                let phasor_pairs = kritzel_core::phasor::pairs(&refs);
                let has_phasor = !kritzel_core::phasor::phasors(&refs).is_empty();
                let mut pair_caption = false;
                for &t in options {
                    let (hint, dots, mode) = match t {
                        Transform::Spectrum => (
                            if kind == Kind::Sequence {
                                "Betrag auf −π…π"
                            } else {
                                "Betrag über f"
                            },
                            Vec::new(),
                            TransformMode::TimeToSpectrum,
                        ),
                        Transform::Inverse => (
                            "aus dem Betrag, Phase 0",
                            Vec::new(),
                            TransformMode::SpectrumToTime,
                        ),
                        Transform::ImpulseResponse => (
                            "Folge h[k], k = 0 …",
                            Vec::new(),
                            TransformMode::ZPlaneToImpulse,
                        ),
                        Transform::FrequencyResponse => {
                            ("Betrag auf −π…π", Vec::new(), TransformMode::ZPlaneToFreq)
                        }
                        Transform::ZBode => (
                            "Betrag in dB und Phase über log Ω",
                            Vec::new(),
                            TransformMode::ZPlaneToBode,
                        ),
                        Transform::PhaseResponse => (
                            "Winkel in rad auf −π…π",
                            Vec::new(),
                            TransformMode::ZPlaneToPhase,
                        ),
                        Transform::SBode => (
                            "Betrag in dB und Phase über f in Hz",
                            Vec::new(),
                            TransformMode::SPlaneToBode,
                        ),
                        Transform::SImpulse => (
                            "Antwort auf δ(t), t ≥ 0",
                            Vec::new(),
                            TransformMode::SPlaneToImpulse,
                        ),
                        Transform::SStep => (
                            "Antwort auf den Sprung: Endwert, Überschwingen, Zeiten",
                            Vec::new(),
                            TransformMode::SPlaneStep,
                        ),
                        Transform::SNyquist => (
                            "H(jω) in der komplexen Ebene, Phasen- und Amplitudenreserve",
                            Vec::new(),
                            TransformMode::SPlaneNyquist,
                        ),
                        Transform::SClosedLoop => (
                            "T = H/(1 + H) mit Rückführung −1, als neue s-Ebene",
                            Vec::new(),
                            TransformMode::SPlaneClosedLoop,
                        ),
                        Transform::SRootLocus => (
                            "Pole von 1 + K·L(s) = 0 für K = 0 … ∞, Stabilitätsgrenze",
                            Vec::new(),
                            TransformMode::SPlaneRootLocus,
                        ),
                        Transform::TransferBode { input, output } => {
                            let (Some(x), Some(y)) = (signals.get(input), signals.get(output))
                            else {
                                continue;
                            };
                            if phasor_pairs.contains(&(input, output))
                                || !signal_domain::bode_operands(x, y)
                            {
                                continue;
                            }
                            if !pair_caption {
                                super::pointer::menu_separator(ui, th);
                                super::pointer::menu_caption(
                                    ui,
                                    th,
                                    "Übertragungsfunktion H = Ausgang / Eingang",
                                );
                                pair_caption = true;
                            }
                            let title = format!("Bode: {} → {}", called[input], called[output]);
                            let dots = vec![argb(x.c as u32), argb(y.c as u32)];
                            let mode = TransformMode::TransferBode {
                                input: x.id.clone(),
                                output: y.id.clone(),
                            };
                            if crate::widgets::detail_row(
                                ui,
                                th,
                                &title,
                                "Eingang → Ausgang, Betrag und Phase",
                                &dots,
                                false,
                                true,
                            )
                            .clicked()
                            {
                                out = Some(mode);
                                ui.close();
                            }
                            continue;
                        }
                    };
                    if crate::widgets::detail_row(ui, th, t.label(kind), hint, &dots, false, true)
                        .clicked()
                    {
                        out = Some(mode);
                        ui.close();
                    }
                }
                if has_phasor && matches!(kind, Kind::Time | Kind::Function) {
                    // With three or more sines only x₁ → x₂, x₁ → x₃, x₂ → x₃ (not every direction twice).
                    let shown: Vec<(usize, usize)> = if phasor_pairs.len() > 2 {
                        phasor_pairs
                            .iter()
                            .copied()
                            .filter(|(i, o)| i < o)
                            .collect()
                    } else {
                        phasor_pairs.clone()
                    };
                    if let Some(mode) = phasor_rows(ui, th, signals, &shown, single, &called) {
                        out = Some(mode);
                        ui.close();
                    }
                }
                if matches!(kind, Kind::Time | Kind::Function | Kind::Sequence) {
                    if let Some(mode) = self.extra_transforms(ui, th, signals, kind) {
                        out = Some(mode);
                        ui.close();
                    }
                    if let Some(mode) = combine_rows(ui, th, signals, single, &called, kind) {
                        out = Some(mode);
                        ui.close();
                    }
                }
            });
        });
        out
    }

    /// The proposals for a chart's signals, cached per change of the page.
    fn chart_suggestions(&mut self, chart_id: &str) -> Vec<signal_domain::Suggestion> {
        let generation = self.shapes_gen;
        if let Some((id, g, list)) = &self.signal.suggestions
            && id == chart_id
            && *g == generation
        {
            return list.clone();
        }
        let Some((spec, signals)) = self
            .chart_cache()
            .iter()
            .find(|c| c.axes.id() == chart_id)
            .map(|c| (c.axes.geo().spec.clone(), c.signals.clone()))
        else {
            return Vec::new();
        };
        let refs: Vec<&DocShape> = signals.iter().collect();
        let list = signal_domain::suggest(&spec, &refs);
        self.signal.suggestions = Some((chart_id.to_owned(), generation, list.clone()));
        list
    }

    /// What the user most likely wants next with a chart's signals, as buttons: label, tip and the transform (user
    /// feedback 2026-12-18: "two sines – he probably wants H(jω); three – their phase shifts"). With `with`, only
    /// proposals that involve that signal and another one.
    fn suggestion_choices(
        &mut self,
        chart_id: &str,
        with: Option<&str>,
    ) -> Vec<(String, &'static str, TransformMode)> {
        let list = self.chart_suggestions(chart_id);
        if list.is_empty() {
            return Vec::new();
        }
        // Only the ids (this runs every frame while the bar shows).
        let Some((kind, signals, names)) = self.cached_chart(chart_id).map(|c| {
            let spec = &c.axes.geo().spec;
            (
                Kind::of(spec),
                c.signals
                    .iter()
                    .map(|s| s.id.clone())
                    .collect::<Vec<String>>(),
                chart_legend::names(&c.signals, chart_legend::variable(spec)),
            )
        }) else {
            return Vec::new();
        };
        let name = |i: usize| names.get(i).cloned().unwrap_or_default();
        let big = |i: usize| kritzel_core::solution::capital(&name(i));
        let index = with.and_then(|id| signals.iter().position(|s| s == id));
        let mut out = Vec::new();
        for suggestion in list {
            let involves = |ids: &[usize]| index.is_none_or(|i| ids.len() > 1 && ids.contains(&i));
            let choice = match &suggestion {
                signal_domain::Suggestion::Phasors(group) if involves(group) => (
                    crate::i18n::t("Zeigerdiagramm").to_owned(),
                    if group.len() > 1 {
                        "Alle Sinus als Zeiger: Phasenverschiebungen, Summe (daneben)"
                    } else {
                        "Das Signal als Zeiger A·e^(jφ) in der komplexen Ebene (daneben)"
                    },
                    TransformMode::Phasors {
                        ids: group
                            .iter()
                            .filter_map(|&i| signals.get(i))
                            .cloned()
                            .collect(),
                        pair: None,
                    },
                ),
                signal_domain::Suggestion::PhasorTransfer(i, o) if involves(&[*i, *o]) => {
                    let (Some(x), Some(y)) = (signals.get(*i), signals.get(*o)) else {
                        continue;
                    };
                    (
                        format!("H(jω) = {}/{}", name(*o), name(*i)),
                        "Übertragungsfunktion bei dieser Frequenz: Betrag, Phase, polar und kartesisch (daneben)",
                        TransformMode::Phasors {
                            ids: vec![x.clone(), y.clone()],
                            pair: Some((x.clone(), y.clone())),
                        },
                    )
                }
                signal_domain::Suggestion::Transform(Transform::TransferBode { input, output })
                    if involves(&[*input, *output]) =>
                {
                    let (Some(x), Some(y)) = (signals.get(*input), signals.get(*output)) else {
                        continue;
                    };
                    (
                        format!("Bode H = {}/{}", name(*output), name(*input)),
                        "Übertragungsfunktion Ausgang/Eingang als Bode-Diagramm (daneben)",
                        TransformMode::TransferBode {
                            input: x.clone(),
                            output: y.clone(),
                        },
                    )
                }
                signal_domain::Suggestion::Convolve(a, b) if involves(&[*a, *b]) => {
                    let (Some(x), Some(y)) = (signals.get(*a), signals.get(*b)) else {
                        continue;
                    };
                    (
                        format!("{} ∗ {}", name(*a), name(*b)),
                        "Faltung der beiden Folgen (daneben)",
                        TransformMode::Convolve {
                            a: x.clone(),
                            b: y.clone(),
                        },
                    )
                }
                signal_domain::Suggestion::System(a, b) if involves(&[*a, *b]) => {
                    let (Some(x), Some(y)) = (signals.get(*a), signals.get(*b)) else {
                        continue;
                    };
                    (
                        format!("H = {}/{}", big(*b), big(*a)),
                        "Systemfunktion H(z) aus Eingang und Ausgang (daneben)",
                        TransformMode::System {
                            input: x.clone(),
                            output: y.clone(),
                        },
                    )
                }
                signal_domain::Suggestion::ZTransform(i) if index.is_none_or(|n| n == *i) => {
                    let Some(id) = signals.get(*i).cloned() else {
                        continue;
                    };
                    (
                        format!("{}(z)", kritzel_core::solution::capital(&name(*i))),
                        "z-Transformation: Pole und Nullstellen im Einheitskreis (daneben)",
                        TransformMode::ZTransform { id },
                    )
                }
                signal_domain::Suggestion::Laplace(i) if index.is_none_or(|n| n == *i) => {
                    let Some(id) = signals.get(*i).cloned() else {
                        continue;
                    };
                    (
                        format!("{}(s)", kritzel_core::solution::capital(&name(*i))),
                        "Laplace-Transformation mit Polen und Nullstellen (daneben)",
                        TransformMode::Laplace { id },
                    )
                }
                signal_domain::Suggestion::Transform(t) if index.is_none() => {
                    let Some(mode) = transform_mode(*t) else {
                        continue;
                    };
                    // Without the explanation in brackets the menu has.
                    let label = crate::i18n::t(t.label(kind));
                    (
                        label.split(" (").next().unwrap_or(label).to_owned(),
                        "Vorschlag für dieses Diagramm (daneben)",
                        mode,
                    )
                }
                _ => continue,
            };
            out.push(choice);
        }
        out
    }

    /// A highlighted button for the likeliest of [`Self::suggestion_choices`]. Returns the transform to make.
    fn suggestion_buttons(
        &mut self,
        ui: &mut Ui,
        lk: sel_bar::Look,
        chart_id: &str,
        with: Option<&str>,
    ) -> Option<TransformMode> {
        let mut out = None;
        // One at a time; all others are under "Umwandeln".
        if let Some((label, tip, mode)) = self.suggestion_choices(chart_id, with).into_iter().next()
        {
            if sel_bar::icon_text_button(
                ui,
                &mut self.text_icons,
                "mi_AutoFixHigh",
                &label,
                false,
                lk,
                tip,
            )
            .clicked()
            {
                out = Some(mode);
            }
        }
        out
    }

    /// Computes a transform of chart `chart_id` (or of its signals `only`, empty: all): the result charts, their
    /// color and the colors of the source signals the result curves refer to. `None` when the chart is gone.
    fn compute_transform(
        &mut self,
        chart_id: &str,
        mode: &TransformMode,
        only: &[String],
        parameter: Option<f64>,
    ) -> Option<Computed> {
        let Some(Element::Diagram(source_chart)) = self
            .elements()
            .iter()
            .find(|e| e.id() == Some(chart_id))
            .cloned()
        else {
            return None;
        };
        let source_axes = Axes::of(&source_chart)?;
        let sp = source_axes.geo().spec.clone();
        let mut all: Vec<DocShape> = self
            .chart_cache()
            .iter()
            .find(|c| c.axes.id() == chart_id)
            .map(|c| c.signals.clone())
            .unwrap_or_default();
        if let TransformMode::TransferBode { output, .. } = mode
            && !all.iter().any(|s| s.id == *output)
        {
            let y = self
                .chart_cache()
                .iter()
                .filter(|c| study::compatible(&source_axes, &c.axes))
                .flat_map(|c| &c.signals)
                .find(|s| s.id == *output)?;
            all.push(y.clone());
        }
        // Names as in the formulas beside the chart.
        let called = chart_legend::names(&all, chart_legend::variable(&sp));
        let signals: Vec<DocShape> = all
            .iter()
            .filter(|s| only.is_empty() || only.contains(&s.id))
            .cloned()
            .collect();
        let sig_refs: Vec<&DocShape> = signals.iter().collect();
        let by_id = |id: &str| signals.iter().find(|s| s.id == id);
        let mut color = signals
            .first()
            .map(|sh| sh.c)
            .unwrap_or(0xFF1769AAu32 as i32 as i64);
        let mut approximate = false;
        // Colors of the signals a result's curves refer to (`Curve::source`).
        let mut source_colors: Vec<i64> = Vec::new();
        let mut source_ids: Vec<String> = Vec::new();

        // A typed formula keeps its gain; without one the poles and zeros describe the system.
        let ztf = (!sp.tf.is_empty())
            .then(|| kritzel_core::transfer::Transfer::parse(&sp.tf, 'z').ok())
            .flatten()
            .filter(|_| sp.unit_circle);
        let stf = kritzel_core::transfer::Transfer::parse(&sp.tf, 's')
            .ok()
            .filter(|_| !sp.unit_circle)
            .or_else(|| kritzel_core::transfer::Transfer::from_roots('s', &sp.poles, &sp.zeros));
        let results: Vec<TransformResult> = match mode {
            TransformMode::Overlay { a, b, slide } => kritzel_core::sampling::overlay(
                by_id(a)?,
                by_id(b)?,
                &source_axes,
                slide.then_some(parameter.unwrap_or(0.)),
            )
            .into_iter()
            .collect(),
            TransformMode::Recover { id, linear } => {
                kritzel_core::sampling::reconstruct(by_id(id)?, *linear)
                    .into_iter()
                    .collect()
            }
            TransformMode::ZPlaneToImpulse => vec![signal_transform::zplane_to_impulse_response(
                &sp.poles,
                &sp.zeros,
                12,
                ztf.as_ref(),
            )],
            TransformMode::ZPlaneToFreq => vec![signal_transform::zplane_to_freq_response(
                &sp.poles,
                &sp.zeros,
                ztf.as_ref(),
            )],
            TransformMode::ZPlaneToBode => {
                signal_transform::zplane_to_bode(&sp.poles, &sp.zeros, ztf.as_ref())
                    .map(|b| vec![b.magnitude, b.phase])
                    .unwrap_or_default()
            }
            TransformMode::ZPlaneToPhase => vec![signal_transform::zplane_to_phase(
                &sp.poles,
                &sp.zeros,
                ztf.as_ref(),
            )],
            TransformMode::SPlaneToBode => stf
                .as_ref()
                .and_then(kritzel_core::control::s_bode_margins)
                .map(|b| vec![b.magnitude, b.phase])
                .unwrap_or_default(),
            TransformMode::SPlaneToImpulse => stf
                .as_ref()
                .and_then(signal_transform::s_impulse)
                .into_iter()
                .collect(),
            TransformMode::TimeToSpectrum => {
                signal_transform::time_to_spectrum(&sig_refs, &source_axes)
                    .into_iter()
                    .collect()
            }
            TransformMode::SpectrumToTime => {
                signal_transform::spectrum_to_time(&sig_refs, &source_axes)
                    .into_iter()
                    .collect()
            }
            TransformMode::Phasors { ids, pair } => {
                // Names and colors follow the chart's own order (x₁, x₂, … like the formula box). No ids: every
                // signal of the chart (a linked phasor plane takes in a sine drawn later).
                let picked: Vec<&DocShape> = all
                    .iter()
                    .filter(|s| ids.is_empty() || ids.contains(&s.id))
                    .collect();
                let names: Vec<String> = picked
                    .iter()
                    .map(|s| {
                        let i = all.iter().position(|a| a.id == s.id).unwrap_or(0);
                        called[i].clone()
                    })
                    .collect();
                source_colors = picked.iter().map(|s| s.c).collect();
                source_ids = picked.iter().map(|s| s.id.clone()).collect();
                let at = |id: &str| picked.iter().position(|s| s.id == id);
                let pair = pair.as_ref().and_then(|(a, b)| Some((at(a)?, at(b)?)));
                kritzel_core::control::phasor_diagram(&picked, &names, pair, &sp.x_name)
                    .into_iter()
                    .collect()
            }
            TransformMode::SPlaneStep => stf
                .as_ref()
                .and_then(kritzel_core::control::s_step)
                .into_iter()
                .collect(),
            TransformMode::SPlaneNyquist => stf
                .as_ref()
                .and_then(kritzel_core::control::s_nyquist)
                .into_iter()
                .collect(),
            TransformMode::SPlaneClosedLoop => stf
                .as_ref()
                .map(kritzel_core::control::closed_loop_plane)
                .into_iter()
                .collect(),
            TransformMode::SPlaneRootLocus => stf
                .as_ref()
                .and_then(kritzel_core::root_locus::root_locus)
                .into_iter()
                .collect(),
            TransformMode::Convolve { a, b } | TransformMode::Correlate { a, b } => {
                let op = if matches!(mode, TransformMode::Convolve { .. }) {
                    kritzel_core::convolution::Operation::Convolution
                } else {
                    kritzel_core::convolution::Operation::Correlation
                };
                // Names as in the formula box: x₁, x₂, … in the chart's own order.
                let at = |id: &str| all.iter().position(|s| s.id == id);
                match (at(a), at(b)) {
                    (Some(i), Some(j)) => {
                        color = all[i].c;
                        let (na, nb) = (&called[i], &called[j]);
                        kritzel_core::convolution::combine(
                            &all[i],
                            &all[j],
                            [na, nb],
                            op,
                            &source_axes,
                        )
                        .into_iter()
                        .collect()
                    }
                    _ => Vec::new(),
                }
            }
            TransformMode::System { input, output } => {
                let at = |id: &String| all.iter().position(|s| &s.id == id);
                let found = at(input).zip(at(output)).and_then(|(i, j)| {
                    let names = [called[i].as_str(), called[j].as_str()];
                    kritzel_core::solution::system(&all[i], &all[j], names)
                });
                found.into_iter().collect()
            }
            TransformMode::ZTransform { id } | TransformMode::Laplace { id } => {
                let at = all.iter().position(|s| &s.id == id);
                let plane = at.and_then(|i| {
                    if matches!(mode, TransformMode::Laplace { .. }) {
                        kritzel_core::solution::s_plane(&all[i], &called[i])
                    } else {
                        kritzel_core::solution::z_plane(&all[i], &called[i])
                    }
                });
                plane.into_iter().collect()
            }
            TransformMode::FourierSeries { id } | TransformMode::Sample { id, .. } => {
                match all.iter().position(|s| &s.id == id) {
                    Some(i) => {
                        color = all[i].c;
                        source_colors = vec![all[i].c];
                        let name = called[i].clone();
                        match (mode, parameter) {
                            (TransformMode::Sample { .. }, Some(ts)) => {
                                kritzel_core::sampling::sample_interval(
                                    &all[i],
                                    &name,
                                    &source_axes,
                                    ts,
                                )
                            }
                            (TransformMode::FourierSeries { .. }, Some(n)) => {
                                kritzel_core::fourier_series::series_order(
                                    &all[i],
                                    &name,
                                    &source_axes,
                                    n as usize,
                                )
                            }
                            (TransformMode::Sample { alias, .. }, _) => {
                                kritzel_core::sampling::sample(&all[i], &name, &source_axes, *alias)
                            }
                            _ => kritzel_core::fourier_series::series(&all[i], &name, &source_axes),
                        }
                        .unwrap_or_default()
                    }
                    None => Vec::new(),
                }
            }
            TransformMode::TransferBode { input, output } => match (by_id(input), by_id(output)) {
                (Some(x), Some(y)) => {
                    color = y.c;
                    match signal_transform::transfer_bode(x, y, &source_axes) {
                        Some(b) => {
                            approximate = b.approximate;
                            vec![b.magnitude, b.phase]
                        }
                        None => Vec::new(),
                    }
                }
                _ => Vec::new(),
            },
        };
        let mut results = results;
        if let Some(first) = results.first_mut()
            && let Some(way) = self::steps(mode, &all, &called, &sig_refs, &source_axes)
        {
            first.spec.way = way;
        }
        Some(Computed {
            results,
            color,
            source_colors,
            source_ids,
            approximate,
            source: source_chart,
            look: sp.clone(),
        })
    }

    /// The curves of one result chart, on its axes.
    fn result_shapes(
        &mut self,
        content: TransformedContent,
        axes: &Axes,
        c: &Computed,
    ) -> Vec<DocShape> {
        let mark = |label: String| {
            if c.approximate {
                format!("≈ {label}")
            } else {
                label
            }
        };
        let mut out = Vec::new();
        match content {
            TransformedContent::Discrete { stems, label } => {
                self.next_id += 1;
                let mut sh = Signal::new(Form::Discrete, 0.0, 1.0).shape(
                    axes,
                    format!("sg{}-{}", now_ms(), self.next_id),
                    "BALLPOINT",
                    c.color,
                    2.0,
                );
                Signal::set_discrete(&mut sh, axes, &stems, Some(&mark(label)));
                out.push(sh);
            }
            TransformedContent::Impulses { stems, name } => {
                self.next_id += 1;
                let mut sh = Signal::new(Form::Discrete, 0.0, 1.0).shape(
                    axes,
                    format!("sg{}-{}", now_ms(), self.next_id),
                    "BALLPOINT",
                    c.color,
                    2.0,
                );
                kritzel_core::impulses::set(&mut sh, axes, &stems);
                signal::set_name(&mut sh, name);
                out.push(sh);
            }
            TransformedContent::Sampled { pts, label } => {
                self.next_id += 1;
                let mut sh = Signal::new(Form::Sampled, 0.0, 1.0).shape(
                    axes,
                    format!("sg{}-{}", now_ms(), self.next_id),
                    "BALLPOINT",
                    c.color,
                    2.0,
                );
                Signal::set_sampled(&mut sh, axes, &pts, Some(&mark(label)));
                bode_marks(&mut sh, axes, &pts);
                out.push(sh);
            }
            TransformedContent::Curves(list) => {
                for curve in list {
                    self.next_id += 1;
                    let color = match curve.tone {
                        signal_transform::Tone::Signal => curve
                            .source
                            .and_then(|i| c.source_colors.get(i).copied())
                            .unwrap_or(c.color),
                        signal_transform::Tone::Neutral => 0xFF455A64_u32 as i32 as i64,
                        signal_transform::Tone::Warning => 0xFFC62828_u32 as i32 as i64,
                    };
                    let mut sh = Signal::new(Form::Sampled, 0.0, 1.0).shape(
                        axes,
                        format!("sg{}-{}", now_ms(), self.next_id),
                        "BALLPOINT",
                        color,
                        2.0,
                    );
                    let label = (!curve.label.is_empty()).then(|| mark(curve.label.clone()));
                    Signal::set_sampled(&mut sh, axes, &curve.pts, label.as_deref());
                    signal::set_curve_extras(&mut sh, curve.arrow, &curve.rows);
                    signal::set_quiet(&mut sh, label.is_none() && curve.rows.is_empty());
                    if let Some(id) = curve.phasor_of.and_then(|i| c.source_ids.get(i)) {
                        signal::set_phasor_of(&mut sh, id);
                    }
                    if curve.dashed {
                        sh.d = Some(1);
                    }
                    out.push(sh);
                }
            }
            TransformedContent::Signals(list) => {
                for sig in list {
                    self.next_id += 1;
                    out.push(sig.shape(
                        axes,
                        format!("sg{}-{}", now_ms(), self.next_id),
                        "BALLPOINT",
                        c.color,
                        2.0,
                    ));
                }
            }
        }
        out
    }

    /// Creates companion coordinate system(s) beside `chart_id` with the transformed signal(s) (z-plane → h[k],
    /// |H(Ω)| or Bode, time ↔ spectrum, two signals → Bode of H = Y/X) in one undo step. `only`: transform just this
    /// signal of the chart. The new charts stay linked to their source (`chart_link`): when it changes, they follow.
    fn transform_chart(&mut self, chart_id: &str, mode: TransformMode, only: Option<String>) {
        let picked: Vec<String> = only.iter().cloned().collect();
        let Some(computed) = self.compute_transform(chart_id, &mode, &picked, None) else {
            return;
        };
        if computed.results.is_empty() {
            self.pending_toast = Some(
                if matches!(mode, TransformMode::TransferBode { .. }) {
                    "Der Eingang hat zu wenig Inhalt für H = Y/X."
                } else if matches!(mode, TransformMode::Phasors { .. }) {
                    "Kein periodisches Signal für einen Zeiger."
                } else if matches!(mode, TransformMode::FourierSeries { .. }) {
                    "Eine Fourier-Reihe braucht ein periodisches Signal."
                } else if matches!(mode, TransformMode::Sample { .. }) {
                    "Zu viele Abtastwerte für dieses Koordinatensystem."
                } else if matches!(
                    mode,
                    TransformMode::Convolve { .. } | TransformMode::Correlate { .. }
                ) {
                    "Dieses Integral existiert nicht: beide Signale laufen ohne Ende weiter."
                } else if matches!(
                    mode,
                    TransformMode::SPlaneStep
                        | TransformMode::SPlaneNyquist
                        | TransformMode::SPlaneRootLocus
                ) {
                    "Für diese Übertragungsfunktion lässt sich kein Verlauf zeichnen."
                } else {
                    "Zeichne zuerst ein Signal in das Koordinatensystem."
                }
                .into(),
            );
            return;
        }
        let source_chart = computed.source.clone();
        let mut link = self.new_link(chart_id, &mode, only.as_deref());
        if let Some(l) = &mut link
            && computed.results.len() == 2
            && computed.results.iter().all(|res| res.spec.bode != 0)
        {
            l.group = Some(format!("bode-{}-{}", now_ms(), self.next_id));
        }

        // Sizes of the new charts, stacked (Bode: magnitude above phase).
        let results = &computed.results;
        let w = source_chart.w.clamp(320.0, 440.0);
        let gap = 24.0;
        let heights: Vec<f64> = results
            .iter()
            .map(|r| {
                let cap = if results.len() > 1 { 240.0 } else { 320.0 };
                let mut spec = r.spec.clone();
                spec.look_like(&computed.look);
                diagram::natural_height(&spec, w).clamp(170.0, cap)
            })
            .collect();
        // A complex plane alone keeps equal scales on both axes, so angles and circles stay true.
        let (w, heights) = match results.as_slice() {
            [one] if one.spec.y_imag => {
                let mut cw = 340.0;
                let mut ch = diagram::natural_height(&one.spec, cw);
                if ch > 400.0 {
                    cw *= 400.0 / ch;
                    ch = diagram::natural_height(&one.spec, cw);
                }
                (cw, vec![ch])
            }
            _ => (w, heights),
        };
        let h: f64 = heights.iter().sum::<f64>() + gap * (heights.len() as f64 - 1.0);
        let (x, mut y, scale) = self.result_spot(&source_chart, (w, h));
        let w = w * scale;
        let gap = gap * scale;
        let heights = heights.into_iter().map(|h| h * scale);

        let mut created: Vec<Element> = Vec::new();
        let mut first_chart = None;
        let results = computed.results.clone();
        let has_way = results.iter().any(|r| !r.spec.way.is_empty());
        for (part, (res, ch)) in results.into_iter().zip(heights).enumerate() {
            let mut new_spec = res.spec;
            new_spec.look_like(&computed.look);
            new_spec.link = link
                .clone()
                .map(|l| kritzel_core::chart_link::Link { part, ..l });
            let mut s_map = serde_json::Map::new();
            new_spec.write_into(&mut s_map);
            self.next_id += 1;
            let new_chart_id = format!("dg{}-{}", now_ms(), self.next_id);
            let new_diagram = Diagram {
                id: new_chart_id.clone(),
                x,
                y,
                w,
                h: ch,
                rot: None,
                s: s_map,
                extra: Default::default(),
            };
            y += ch + gap;
            let Some(new_axes) = Axes::of(&new_diagram) else {
                continue;
            };
            first_chart.get_or_insert(new_chart_id);
            created.push(Element::Diagram(new_diagram));
            let shapes = self.result_shapes(res.content, &new_axes, &computed);
            created.extend(shapes.into_iter().map(Element::Shape));
        }
        let Some(first) = first_chart else {
            return;
        };
        self.snapshot();
        self.elements_mut().extend(created);
        self.sel = vec![first.clone()];
        self.selection_scene = None;
        self.dirty = true;
        self.invalidate_shapes();
        self.show_result(&first);
        self.signal.way_offer = has_way.then(|| WayOffer {
            chart: first,
            undo: self.undo.len(),
            until: now_ms() as u64 + OFFER_MS,
        });
    }

    /// Writes the steps to the result with the formulas of a chart, or takes them away.
    fn write_way(&mut self, chart: &str, on: bool) {
        self.edit_chart(chart, true, |s| {
            s.way_on = on;
            s.formulas |= on;
        });
        if on {
            self.show_result(chart);
        }
    }

    /// Scrolls just far enough that a new result and its formulas are in the window.
    fn show_result(&mut self, chart: &str) {
        let Some(canvas) = self.canvas_rect.filter(|_| !self.fit_pending) else {
            return;
        };
        let Some(geo) = (self.chart_cache().iter())
            .find(|c| c.axes.id() == chart)
            .map(|c| c.axes.geo().clone())
        else {
            return;
        };
        let frame = geom::Bounds {
            l: geo.x,
            t: geo.y,
            r: geo.x + geo.w,
            b: geo.y + geo.h,
        };
        let text = chart_legend::covered(&geo, &self.diagram.glyphs);
        let view = self.view(canvas);
        let screen = |b: geom::Bounds| {
            Rect::from_min_max(
                view.to_screen(b.l as f32, b.t as f32),
                view.to_screen(b.r as f32, b.b as f32),
            )
        };
        // Clear of the strip and the pills at the bottom.
        let safe = Rect::from_min_max(canvas.min + vec2(16., 20.), canvas.max - vec2(16., 72.));
        let all = text.map_or(screen(frame), |t| screen(frame).union(screen(t)));
        // Both when they fit, else the text: it was just asked for.
        let want = match text {
            Some(t) if all.height() > safe.height() => screen(t),
            _ => all,
        };
        let shift = |lo: f32, hi: f32, from: f32, to: f32| {
            if hi - lo > to - from {
                from - lo
            } else {
                (from - lo).max(0.) + (to - hi).min(0.)
            }
        };
        let by = vec2(
            shift(want.left(), want.right(), safe.left(), safe.right()),
            shift(want.top(), want.bottom(), safe.top(), safe.bottom()),
        );
        if by == Vec2::ZERO {
            return;
        }
        self.offset += by;
        self.fling = None;
        self.wheel_glide = None;
        if !self.is_endless_page() {
            self.scroll_clamp(canvas);
        } else if self.canvas_mode() == kritzel_core::endless::CanvasMode::OneNote {
            self.offset = self.offset.min(Vec2::ZERO);
        }
    }

    /// The part of the page in the window (page points), if the canvas has been laid out.
    fn visible_page_area(&self) -> Option<geom::Bounds> {
        let rect = self.canvas_rect?;
        let view = self.view(rect);
        let (l, t) = view.to_page(rect.min);
        let (r, b) = view.to_page(rect.max);
        Some(geom::Bounds {
            l: f64::from(l),
            t: f64::from(t),
            r: f64::from(r),
            b: f64::from(b),
        })
    }

    /// Where a result chart of `size` made from `source` goes: beside it in the window, never on another chart
    /// (`diagram::place_beside`).
    fn result_spot(&self, source: &Diagram, size: (f64, f64)) -> (f64, f64, f64) {
        let page = self.page_ref();
        let limits = (!self.is_endless_page()).then_some((page.w, page.h));
        let others: Vec<geom::Bounds> = self
            .elements()
            .iter()
            .flat_map(chart_legend::element_boxes)
            // With room for the frame and its handles.
            .map(|b| b.expanded(10.0))
            .collect();
        let bounds = geom::Bounds {
            l: source.x,
            t: source.y,
            r: source.x + source.w,
            b: source.y + source.h,
        };
        diagram::fit_result(bounds, size, self.visible_page_area(), limits, &others)
    }

    /// The bar button of a chart that follows another one: "↔ x(t)"; its menu selects the source or freezes the
    /// result ("Verbindung lösen", one undo step: the chart keeps what it shows and no longer follows).
    fn link_button(
        &mut self,
        ui: &mut Ui,
        lk: sel_bar::Look,
        th: &Theme,
        chart_id: &str,
        link: &kritzel_core::chart_link::Link,
    ) {
        let source = self
            .cached_chart(&link.src)
            .map(|c| c.axes.geo().spec.clone());
        let name = source.as_ref().map(|sp| {
            if sp.y_name.is_empty() {
                crate::i18n::tx(Kind::of(sp).short()).to_owned()
            } else {
                sp.y_name.clone()
            }
        });
        let label = match &name {
            Some(n) => format!("↔ {n} ▾"),
            None => format!("↔ {} ▾", crate::i18n::t("Quelle fehlt")),
        };
        let resp = sel_bar::text_button(
            ui,
            0.,
            egui::RichText::new(label),
            true,
            lk,
            "Folgt dem Diagramm, aus dem es entstand",
        );
        enum Act {
            Show,
            Freeze,
        }
        let mut act = None;
        sel_bar::menu_sized(&resp, 340., |ui| {
            ui.set_min_width(260.0);
            super::pointer::menu_caption(
                ui,
                th,
                if name.is_some() {
                    "Ändert sich mit seiner Quelle"
                } else {
                    "Die Quelle ist nicht mehr auf dieser Seite"
                },
            );
            if name.is_some()
                && crate::widgets::detail_row(
                    ui,
                    th,
                    "Quelle zeigen",
                    "wählt das Diagramm, aus dem es entstand",
                    &[],
                    false,
                    true,
                )
                .clicked()
            {
                act = Some(Act::Show);
                ui.close();
            }
            if crate::widgets::detail_row(
                ui,
                th,
                "Verbindung lösen",
                "behält das Ergebnis, folgt nicht mehr",
                &[],
                false,
                true,
            )
            .clicked()
            {
                act = Some(Act::Freeze);
                ui.close();
            }
        });
        match act {
            Some(Act::Show) => {
                self.sel = vec![link.src.clone()];
                self.sel_bar = None;
                self.selection_scene = None;
            }
            Some(Act::Freeze) => {
                let id = chart_id.to_owned();
                if self.sel.first() != Some(&id) {
                    self.sel = vec![id];
                }
                self.change_coordinate_system(|s, _| s.link = None);
            }
            None => {}
        }
    }

    /// Takes a typed axes field of the "Ansicht" menu (one undo step); a value that does not fit says why.
    fn apply_axis_field(&mut self, field: AxisField, text: &str) {
        let Some((chart, _)) = self.selected_coordinate_system() else {
            return;
        };
        match with_axis_field(&Spec::from_map(&chart.s), field, text) {
            Ok(next) => self.change_coordinate_system(|s, d| {
                *s = next;
                // Planes keep one scale on both axes, so circles stay circles.
                if s.y_imag
                    && !s.y_log
                    && !s.x_log
                    && let Some(h) = diagram::equal_scale_height(s, d.w)
                {
                    d.h = h;
                }
            }),
            Err(why) => self.pending_toast = Some(why.into()),
        }
    }

    /// The link a result of `mode` on chart `chart_id` keeps to it, with the fingerprint of the source now.
    fn new_link(
        &mut self,
        chart_id: &str,
        mode: &TransformMode,
        only: Option<&str>,
    ) -> Option<kritzel_core::chart_link::Link> {
        let (mut ids, pair) = match mode {
            TransformMode::TransferBode { input, output }
            | TransformMode::System { input, output } => (
                vec![input.clone(), output.clone()],
                Some((input.clone(), output.clone())),
            ),
            TransformMode::Phasors { ids, pair } => (ids.clone(), pair.clone()),
            TransformMode::Overlay { a, b, .. }
            | TransformMode::Convolve { a, b }
            | TransformMode::Correlate { a, b } => {
                (vec![a.clone(), b.clone()], Some((a.clone(), b.clone())))
            }
            TransformMode::Recover { id, .. }
            | TransformMode::FourierSeries { id }
            | TransformMode::ZTransform { id }
            | TransformMode::Laplace { id }
            | TransformMode::Sample { id, .. } => (vec![id.clone()], None),
            _ => (only.map(str::to_owned).into_iter().collect(), None),
        };
        // Phasors of every sine of the chart: a sine drawn in later joins them.
        if let TransformMode::Phasors { pair: None, .. } = mode {
            let periodic: Vec<String> = self
                .cached_chart(chart_id)
                .map(|c| {
                    c.signals
                        .iter()
                        .filter(|s| kritzel_core::phasor::Phasor::of(s).is_some())
                        .map(|s| s.id.clone())
                        .collect()
                })
                .unwrap_or_default();
            if periodic.iter().all(|id| ids.contains(id)) {
                ids.clear();
            }
        }
        let mut link = kritzel_core::chart_link::Link {
            src: chart_id.to_owned(),
            mode: mode.key().to_owned(),
            group: matches!(
                mode,
                TransformMode::FourierSeries { .. } | TransformMode::Sample { .. }
            )
            .then(|| format!("result-{}-{}", now_ms(), self.next_id)),
            parameter: None,
            ids,
            pair,
            part: 0,
            fp: 0,
        };
        link.fp = self.link_fingerprint(&link)?;
        Some(link)
    }

    /// The fingerprint of what a link reads from its source chart now (`None` when the source is not on the page).
    fn link_fingerprint(&mut self, link: &kritzel_core::chart_link::Link) -> Option<u64> {
        let charts = self.chart_cache();
        let chart = charts.iter().find(|c| c.axes.id() == link.src)?;
        let wanted = |id: &str| {
            link.ids.is_empty()
                || link.ids.iter().any(|i| i == id)
                || link.pair.as_ref().is_some_and(|(a, b)| a == id || b == id)
        };
        let mut signals: Vec<&DocShape> = chart.signals.iter().filter(|s| wanted(&s.id)).collect();
        if link.mode == "bode2"
            && let Some((_, output)) = &link.pair
            && !signals.iter().any(|s| s.id == *output)
        {
            signals.push(
                charts
                    .iter()
                    .filter(|c| study::compatible(&chart.axes, &c.axes))
                    .flat_map(|c| &c.signals)
                    .find(|s| s.id == *output)?,
            );
        }
        Some(kritzel_core::chart_link::fingerprint(
            &chart.axes.geo().spec,
            &signals,
        ))
    }

    /// Once per change of the page (never per frame, never while a stroke runs): every chart made by a transform
    /// whose source changed is computed again and its curves are replaced in place (user test 2026-12-18: "both
    /// hang on the same function"). While a handle is dragged at most every 100 ms. No undo step of its own: the
    /// result belongs to the change of its source, and undo brings both back.
    pub(super) fn follow_links(&mut self, ctx: &egui::Context) {
        let fresh = self
            .signal
            .links_seen
            .as_ref()
            .is_some_and(|(page, generation)| {
                *generation == self.shapes_gen && *page == self.page_ref().id
            });
        if fresh || self.read_only || self.drawing() {
            return;
        }
        let now = now_ms().max(0) as u64;
        if self.signal.drag.is_some() && now < self.signal.links_at + 100 {
            ctx.request_repaint_after(std::time::Duration::from_millis(
                self.signal.links_at + 100 - now,
            ));
            return;
        }
        let page = self.page_ref().id.clone();
        let linked: Vec<(String, kritzel_core::chart_link::Link)> = self
            .chart_cache()
            .iter()
            .filter_map(|c| Some((c.axes.id().to_owned(), c.axes.geo().spec.link.clone()?)))
            .collect();
        self.signal.links_seen = Some((page, self.shapes_gen));
        for (id, link) in linked {
            if let Some(fp) = self.link_fingerprint(&link)
                && fp != link.fp
            {
                self.refresh_linked(&id, &link, fp);
                self.signal.links_at = now;
            }
        }
    }

    /// Computes the linked chart `derived_id` again from its source and puts the new curves in place of the old
    /// ones: same frame and place, its own look, colors and line styles (`chart_link::follow_spec`, `restyle`).
    fn refresh_linked(&mut self, derived_id: &str, link: &kritzel_core::chart_link::Link, fp: u64) {
        let Some(mode) = TransformMode::from_link(link) else {
            return;
        };
        // A spectrum of one signal stays of that signal, of every piece when erasing split it.
        let only: &[String] = match mode {
            TransformMode::TimeToSpectrum | TransformMode::SpectrumToTime => &link.ids,
            _ => &[],
        };
        let Some(computed) = self.compute_transform(
            &link.src,
            &mode,
            only,
            link.parameter.as_ref().and_then(|v| v.as_f64()),
        ) else {
            return;
        };
        self.apply_result(derived_id, link, fp, &computed);
    }

    /// Validate first, then replace both panels in one undo step. Legacy links have
    /// no group, so editing one cannot silently change a different experiment.
    fn set_result_parameter(&mut self, entry: &Entry) -> bool {
        let Some((chart, axes)) = self.selected_coordinate_system() else {
            return false;
        };
        let Some(link) = &axes.geo().spec.link else {
            return false;
        };
        let Some(mode) = TransformMode::from_link(link) else {
            return false;
        };
        let value = if entry.text.trim().is_empty() {
            None
        } else {
            let Some(v) = number_value(&entry.text) else {
                return false;
            };
            if !v.is_finite()
                || (entry.kind != Field::Shift && v <= 0.)
                || (entry.kind == Field::Order && (v.fract() != 0. || v > 32.))
            {
                return false;
            }
            Some(v)
        };
        let Some(computed) = self.compute_transform(&link.src, &mode, &[], value) else {
            return false;
        };
        if computed.results.is_empty() {
            return false;
        }
        let Some(fp) = self.link_fingerprint(link) else {
            return false;
        };
        let targets: Vec<_> = self
            .elements()
            .iter()
            .filter_map(|e| {
                let Element::Diagram(d) = e else { return None };
                let mut other = kritzel_core::chart_link::Link::read(&d.s)?;
                let sibling = link.group.is_some()
                    && link.group == other.group
                    && link.src == other.src
                    && link.mode == other.mode
                    && link.ids == other.ids;
                if (d.id != chart.id && !sibling)
                    || e.locked()
                    || other.part >= computed.results.len()
                {
                    return None;
                }
                other.parameter = value.and_then(serde_json::Number::from_f64);
                Some((d.id.clone(), other))
            })
            .collect();
        if targets.is_empty() {
            return false;
        }
        self.snapshot();
        for (id, l) in targets {
            self.apply_result(&id, &l, fp, &computed);
        }
        true
    }

    fn apply_result(
        &mut self,
        derived_id: &str,
        link: &kritzel_core::chart_link::Link,
        fp: u64,
        computed: &Computed,
    ) {
        let Some(Element::Diagram(derived)) = self
            .elements()
            .iter()
            .find(|e| e.id() == Some(derived_id))
            .cloned()
        else {
            return;
        };
        let old_shapes: Vec<DocShape> = self
            .chart_cache()
            .iter()
            .find(|c| c.axes.id() == derived_id)
            .map(|c| c.signals.clone())
            .unwrap_or_default();
        let old_spec = Spec::from_map(&derived.s);
        if link.part >= computed.results.len() {
            // Nothing to show from the source now (a signal gone, no sine left): the last result stays.
            self.edit_chart(derived_id, false, |s| {
                if let Some(l) = &mut s.link {
                    l.fp = fp;
                }
            });
            return;
        }
        let res = computed.results[link.part].clone();
        let mut spec = kritzel_core::chart_link::follow_spec(&old_spec, &res.spec);
        spec.link = Some(link.clone());
        if let Some(l) = &mut spec.link {
            l.fp = fp;
        }
        let mut chart = derived.clone();
        if (spec.x != old_spec.x || spec.y != old_spec.y)
            && spec.y_imag
            && let Some(h) = diagram::equal_scale_height(&spec, chart.w)
        {
            chart.h = h;
        }
        spec.write_into(&mut chart.s);
        let Some(axes) = Axes::of(&chart) else {
            return;
        };
        let mut shapes = self.result_shapes(res.content, &axes, computed);
        let old_refs: Vec<&DocShape> = old_shapes.iter().collect();
        kritzel_core::chart_link::restyle(&old_refs, &mut shapes);
        for next in &mut shapes {
            if let Some(old) = old_refs.iter().find(|o| o.id == next.id) {
                signal::inherit_shade(old, next, &axes);
            }
        }
        let old_ids: std::collections::HashSet<String> =
            old_shapes.iter().map(|s| s.id.clone()).collect();
        let elements = self.elements_mut();
        elements.retain(|e| !matches!(e, Element::Shape(s) if old_ids.contains(&s.id)));
        let Some(at) = elements.iter().position(|e| e.id() == Some(derived_id)) else {
            return;
        };
        elements[at] = Element::Diagram(chart);
        elements.splice(at + 1..at + 1, shapes.into_iter().map(Element::Shape));
        kritzel_core::signal_region::prune_areas(elements);
        self.refit_chart_areas(derived_id);
        self.selection_scene = None;
        self.dirty = true;
        self.invalidate_shapes();
    }

    fn signal_style(&mut self, ui: &mut Ui, lk: sel_bar::Look, th: &Theme, shape: &DocShape) {
        let dash = crate::ink::dash_kind(shape.d);
        let preview = |p: &egui::Painter, r: Rect, kind, color| {
            super::tool_row::line_preview(
                p,
                pos2(r.left() + 7., r.center().y),
                pos2(r.right() - 7., r.center().y),
                2.,
                kind,
                color,
            );
        };
        let resp = sel_bar::button(ui, 52., false, lk, "Strichart", |p, r| {
            preview(p, r, dash, lk.ink)
        });
        let mut chosen = None;
        sel_bar::menu_sized(&resp, 300., |ui| {
            super::pointer::menu_caption(ui, th, "Strichart");
            ui.horizontal(|ui| {
                for (i, name) in super::tool_row::DASH_NAMES.iter().enumerate() {
                    let kind = i as i64;
                    let look = sel_bar::Look::menu(th);
                    if sel_bar::button(ui, 60., dash == kind, look, name, |p, r| {
                        preview(p, r, kind, th.ink)
                    })
                    .clicked()
                    {
                        chosen = Some(kind);
                        ui.close();
                    }
                }
            });
        });
        if let Some(kind) = chosen
            && kind != dash
        {
            self.apply_touch_command(kritzel_core::selection::Command::Dash { kind });
        }
    }

    /// The signals of a chart get (or lose) the hand-drawn look, in the same undo step as the chart.
    fn set_chart_signals_sketch(&mut self, chart: &str, on: bool, rough: f64) {
        let ids: Vec<String> = self
            .elements()
            .iter()
            .filter_map(|e| match e {
                Element::Shape(s) if s.k == signal::KIND => signal::axes_for(self.elements(), s)
                    .filter(|a| a.id() == chart)
                    .map(|_| s.id.clone()),
                _ => None,
            })
            .collect();
        let mut counter = self.next_id;
        for e in self.elements_mut().iter_mut() {
            if let Element::Shape(s) = e
                && ids.contains(&s.id)
            {
                if on {
                    counter += 1;
                    kritzel_core::sketch::Sketch::new(
                        kritzel_core::sketch::seed(now_ms(), counter),
                        rough,
                    )
                    .store(s);
                } else {
                    kritzel_core::sketch::clear(s);
                }
            }
        }
        self.next_id = counter;
        self.invalidate_shapes();
    }

    pub(super) fn cancel_signal_entry(&mut self) {
        self.signal.entry = None;
    }

    /// Hold recognition may have split a rectangular pulse into several lines. Keep the
    /// entire chain together, whether the user accepts conversion or restores the ink.
    pub(super) fn held_pulse(&mut self, parts: &[Element], ink: &mut Vec<f64>, now: u64) -> bool {
        if self.read_only
            || self.hl()
            || self.no_wire
            || !parts
                .iter()
                .all(|e| matches!(e,Element::Shape(s) if s.k=="LINE"))
        {
            return false;
        }
        let Some(Element::Shape(s)) = parts.last() else {
            return false;
        };
        let source = Element::Stroke(kritzel_core::model::Stroke {
            id: s.id.clone(),
            pen: s.pen.clone(),
            c: s.c,
            w: s.w,
            d: s.d,
            p: std::mem::take(ink),
            extra: Default::default(),
        });
        if self.try_signal(&source) {
            return true;
        }
        if self.chart_suggestions
            && let Some(b) = geom::element_bounds(&source)
            && !self
                .chart_cache()
                .iter()
                .any(|c| c.axes.contains([b.center().0, b.center().1], 6.))
            && let Some(proposal) =
                kritzel_core::chart_proposal::propose(&source, None, self.zoom.into())
        {
            self.signal.offer = Some(ChartOffer {
                proposal,
                page: self.page_ref().id.clone(),
                ids: parts
                    .iter()
                    .rev()
                    .filter_map(Element::id)
                    .map(str::to_owned)
                    .collect(),
                undo: self.undo.len() + 1,
                until: now + OFFER_MS,
                made: None,
            });
        }
        if let Element::Stroke(stroke) = source {
            *ink = stroke.p;
        }
        false
    }

    /// The hold recognizer and the shape tool both produce CURVE instead of ink. Reuse the chart
    /// directly under such a wave. Off the chart, leave ink untouched until explicitly accepted.
    pub(super) fn after_sketch(&mut self, now: u64) -> bool {
        use kritzel_core::chart_proposal;
        if self.valid_chart_offer(now) {
            return true;
        }
        if self.read_only || self.hl() || self.no_wire {
            return false;
        }
        let Some(last) = self.elements().last() else {
            return false;
        };
        let curve = matches!(last, Element::Shape(s) if s.k == "CURVE");
        if !curve
            && (!self.chart_suggestions
                || !matches!(last, Element::Stroke(_) | Element::Shape(_))
                || matches!(last, Element::Shape(s) if s.k != "LINE"))
        {
            return false;
        }
        let Some(b) = geom::element_bounds(last) else {
            return false;
        };
        // A small stroke may still belong to hand-drawn axes (an arrowhead, a tick, an axis name): only the axes
        // are looked for then, among the newest few elements, and the page's charts only when there are some.
        // Most strokes are handwriting: this keeps their lift-off free of work that grows with the page.
        let small = !curve && (b.r - b.l).max(b.b - b.t) * f64::from(self.zoom) < 60.;
        let early = if small {
            if !self.chart_suggestions {
                return false;
            }
            let elements = self.elements();
            let recent: Vec<&Element> = elements
                [elements.len().saturating_sub(chart_proposal::RECENT)..]
                .iter()
                .collect();
            let Some(proposal) = chart_proposal::axes_recent(&recent, self.zoom.into()) else {
                return false;
            };
            Some(proposal)
        } else {
            None
        };
        let (x, y) = b.center();
        let axes = self
            .chart_cache()
            .iter()
            .rev()
            .find(|c| c.axes.contains([x, y], 6.))
            .map(|c| c.axes.clone());
        let Some(last) = self.elements().last() else {
            return false;
        };
        if let Some(axes) = axes {
            if let Element::Shape(shape) = last
                && curve
                && Kind::of(&axes.geo().spec).recognizes_drawing()
                && let Some(wave) = kritzel_core::wave::Wave::from_curve(&shape.p)
                && let Some(sig) = chart_proposal::wave_signal(wave, &axes)
                && let Some(signal) = chart_proposal::as_signal(last, sig, &axes)
            {
                self.undo.push(
                    kritzel_core::history::ElementEdit::SwapLast(Box::new(last.clone())).into(),
                );
                if let Some(slot) = self.elements_mut().last_mut() {
                    *slot = Element::Shape(signal);
                }
                self.selection_scene = None;
                self.keep_ink = None;
                self.invalidate_shapes();
                return true;
            }
            return false;
        }
        if !self.chart_suggestions {
            return false;
        }
        let proposal = match early {
            Some(proposal) => proposal,
            None => {
                let elements = self.elements();
                let recent: Vec<&Element> = elements
                    [elements.len().saturating_sub(chart_proposal::RECENT)..]
                    .iter()
                    .collect();
                let Some(proposal) = chart_proposal::propose_recent(&recent, self.zoom.into())
                else {
                    return false;
                };
                proposal
            }
        };
        let ids = self
            .elements()
            .iter()
            .rev()
            .take(proposal.count)
            .filter_map(Element::id)
            .map(str::to_owned)
            .collect();
        // Actual wire segments and components remain circuit elements. The mode
        // alone must not suppress unrelated free sketches elsewhere on the sheet.
        if self.schematic_mode
            && self.elements().iter().rev().take(proposal.count).any(|e| {
                kritzel_core::schematic::is_wire(e) || kritzel_core::schematic::part_of(e).is_some()
            })
        {
            return false;
        }
        self.signal.offer = Some(ChartOffer {
            proposal,
            page: self.page_ref().id.clone(),
            ids,
            undo: self.undo.len(),
            until: now + OFFER_MS,
            made: None,
        });
        true
    }

    /// The paper of the current page as shown, for the chart grips drawn on it.
    fn grip_paper(&self) -> Color32 {
        let paper = if self.is_endless_page() {
            self.endless_config.as_ref().and_then(|c| c.paper)
        } else {
            kritzel_core::page_template::paper(self.page_ref())
        };
        self.paper_shown(super::paint::paper_fill(paper))
    }

    fn valid_chart_offer(&self, now: u64) -> bool {
        self.signal.offer.as_ref().is_some_and(|o| {
            self.chart_suggestions
                && !self.read_only
                && o.page == self.page_ref().id
                && o.undo == self.undo.len()
                && now < o.until
                && !o.ids.is_empty()
                && o.ids.len() <= self.elements().len()
                && o.ids
                    .iter()
                    .zip(self.elements().iter().rev())
                    .all(|(id, e)| e.id() == Some(id.as_str()) && !e.locked())
        })
    }

    /// Where the selection bar goes: nowhere while something is typed or written beside the chart, so nothing covers
    /// the line being worked on.
    pub(super) fn bar_beside_legend(&self, bar: Rect) -> Option<Rect> {
        // One question at a time: while the last hatching asks how far it reaches, the bar waits.
        let busy = (self.signal.question.as_ref()).is_some_and(|q| q.is_fresh())
            || self.signal.writing.is_some()
            || self.signal.legend_drag.is_some()
            || self.signal.tick_edit.is_some()
            || (self.signal.entry.as_ref()).is_some_and(|e| e.panel.is_some());
        (!busy).then_some(bar)
    }

    /// The coordinate system of the selected curve or area, on screen.
    pub(super) fn chart_around_selection(&self, view: View) -> Option<Rect> {
        let [id] = self.sel.as_slice() else {
            return None;
        };
        let (_, _, charts) = self.signal.charts.as_ref()?;
        let c = charts
            .iter()
            .find(|c| c.signals.iter().chain(&c.areas).any(|s| s.id == *id))?;
        let g = c.axes.geo();
        (g.rot == 0.).then(|| {
            Rect::from_min_max(
                view.to_screen(g.x as f32, g.y as f32),
                view.to_screen((g.x + g.w) as f32, (g.y + g.h) as f32),
            )
            .expand(6.)
        })
    }

    /// The formulas of the selected chart on screen.
    pub(super) fn legend_frame(&self) -> Option<Rect> {
        self.signal.legend_frame
    }

    pub(super) fn dismiss_chart_actions(&mut self, ctx: &egui::Context) -> bool {
        if (self.signal.question.is_some()
            || self.signal.writing.is_some()
            || self.signal.entry.is_some()
            || self.signal.tick_edit.is_some()
            || self.signal.offer.is_some()
            || self.signal.pair_offer.is_some()
            || self.signal.way_offer.is_some()
            || self.signal.fill_offer.is_some()
            || self.signal.line_offer.is_some()
            || self.angle_confirmation.is_some())
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            self.cancel_formula_work();
            self.cancel_signal_entry();
            self.signal.offer = None;
            self.signal.pair_offer = None;
            self.signal.way_offer = None;
            self.signal.fill_offer = None;
            self.signal.line_offer = None;
            self.signal.tick_edit = None;
            self.angle_confirmation = None;
            self.keep_ink = None;
            return true;
        }
        false
    }

    /// The keys for the open entry take room below the page; nothing else does.
    pub(super) fn chart_keypad_row(
        &mut self,
        ui: &mut Ui,
        th: &Theme,
        mut canvas: Rect,
        enabled: bool,
    ) -> Rect {
        self.expire_chart_controls();
        self.signal.pad = None;
        if !enabled || self.read_only || self.input_blocked || !ui.is_enabled() {
            return canvas;
        }
        if self
            .signal
            .entry
            .as_ref()
            .is_some_and(|e| self.sel.as_slice() != [e.id.as_str()])
        {
            self.cancel_signal_entry();
        }
        if self.signal.entry.is_some() {
            self.signal_keypad_ui(ui, th, &mut canvas);
        }
        canvas
    }

    /// One small strip at the bottom of the page with what the app would like to know (a sketch that could be a
    /// chart, a line that could be a constant, how far a hatching reaches). It lies over the page and never moves
    /// it, and drawing on simply takes it away.
    pub(super) fn chart_strip(&mut self, ui: &mut Ui, th: &Theme, canvas: Rect, enabled: bool) {
        self.signal.strip = None;
        if !enabled || self.read_only || self.input_blocked || !ui.is_enabled() {
            return;
        }
        self.ask_selected_area();
        // The choices for a selected area stand in its bar.
        let asked = self.signal.question.as_ref().is_some_and(|q| q.is_fresh());
        let keep = self.remaining_keep_ink();
        if keep.is_none()
            && self.angle_confirmation.is_none()
            && !asked
            && self.signal.offer.is_none()
            && self.signal.line_offer.is_none()
            && self.signal.pair_offer.is_none()
            && self.signal.way_offer.is_none()
            && self.signal.fill_offer.is_none()
        {
            return;
        }
        let now = (ui.input(|i| i.time) * 1000.) as u64;
        let angle = self.remaining_angle(now);
        let wall = now_ms() as u64;
        let undo = self.undo.len();
        if !self.valid_chart_offer(now) {
            self.signal.offer = None;
        }
        if self.signal.line_offer.as_ref().is_some_and(|o| {
            o.undo != undo
                || wall >= o.until
                || !self.elements().iter().any(|e| e.id() == Some(&o.id))
        }) {
            self.signal.line_offer = None;
        }
        if self.signal.pair_offer.as_ref().is_some_and(|o| {
            o.undo != undo
                || wall >= o.until
                || !self.elements().iter().any(|e| e.id() == Some(&o.id))
        }) {
            self.signal.pair_offer = None;
        }
        if self.signal.way_offer.as_ref().is_some_and(|o| {
            o.undo != undo
                || wall >= o.until
                || !self
                    .elements()
                    .iter()
                    .any(|e| e.id() == Some(o.chart.as_str()))
        }) {
            self.signal.way_offer = None;
        }
        if (self.signal.fill_offer.as_ref()).is_some_and(|o| o.undo != undo || wall >= o.until) {
            self.signal.fill_offer = None;
        }
        let remaining = self
            .signal
            .offer
            .as_ref()
            .map(|o| o.until - now)
            .or_else(|| self.signal.line_offer.as_ref().map(|o| o.until - wall))
            .or_else(|| self.signal.pair_offer.as_ref().map(|o| o.until - wall))
            .or_else(|| self.signal.way_offer.as_ref().map(|o| o.until - wall))
            .or_else(|| self.signal.fill_offer.as_ref().map(|o| o.until - wall));
        if let Some(ms) = remaining.into_iter().chain(keep).chain(angle).min() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(ms));
        } else if !asked {
            return;
        }
        // While a stroke runs the page belongs to the pen.
        if self.drawing() || self.signal.drag.is_some() || self.signal.entry.is_some() {
            return;
        }
        let mut pick = None;
        let wave = self
            .signal
            .offer
            .as_ref()
            .is_some_and(|o| o.proposal.signal.is_some_and(|s| s.period.is_some()));
        let chosen = (self.signal.offer.as_ref()).and_then(|o| o.made.as_ref().map(|m| m.reading));
        let salt = ui.scope_id().with(("chart_strip", &self.file.meta.id));
        let size = ui
            .ctx()
            .data(|d| d.get_temp::<Vec2>(salt))
            .unwrap_or(vec2(300., 44.));
        let mut row = Rect::from_min_max(
            pos2(canvas.left() + 8., canvas.bottom() - size.y - 12.),
            pos2(canvas.right() - 8., canvas.bottom() - 12.),
        );
        row = self.chart_footer_space(row);
        if self.has_page_navigation() {
            // Left of the zoom and page pills, or above them when it gets narrow.
            let pills = Self::zoom_rect(canvas).union(Self::nav_rect(canvas));
            if row.bottom() > pills.top() {
                if pills.left() - 8. - row.left() >= size.x {
                    row.max.x = pills.left() - 8.;
                } else {
                    row = row.translate(vec2(0., pills.top() - 8. - row.bottom()));
                }
            }
        }
        let left = (canvas.center().x - size.x / 2.)
            .min(row.right() - size.x)
            .max(row.left());
        let at = (self.strip_beside_chart(canvas, row, size))
            .unwrap_or(pos2(left, row.bottom() - size.y));
        let area = egui::Area::new(salt)
            .order(egui::Order::Middle)
            .fixed_pos(at)
            .fade_in(false)
            .movable(false)
            .show(ui.ctx(), |ui| {
                ui.set_max_width(row.width());
                egui::Frame::new()
                    .fill(th.surface)
                    .stroke(Stroke::new(1., th.line2))
                    .corner_radius(22)
                    .shadow(egui::Shadow {
                        offset: [0, 2],
                        blur: 10,
                        spread: 0,
                        color: Color32::from_black_alpha(36),
                    })
                    .inner_margin(egui::Margin::symmetric(10, 5))
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(5., 2.);
                            if asked {
                                self.fill_choices(ui, th, None);
                                return;
                            }
                            if angle.is_some()
                                && crate::widgets::chip(ui, th, true, "Winkel anzeigen").clicked()
                            {
                                self.accept_angle();
                                return;
                            }
                            if keep.is_some()
                                && crate::widgets::chip(ui, th, false, "Strich behalten")
                                    .on_hover_text(crate::i18n::tx(
                                        "So lassen, wie es gezeichnet ist",
                                    ))
                                    .clicked()
                            {
                                self.restore_ink();
                                return;
                            }
                            if remaining.is_none() {
                                return;
                            }
                            let mut choice =
                                |ui: &mut Ui, label: &str, active: bool, value: OfferPick| {
                                    if crate::widgets::chip(ui, th, active, label).clicked() {
                                        pick = Some(value);
                                    }
                                };
                            if self.signal.offer.is_some() {
                                let readings = if wave {
                                    signal_domain::Reading::WAVE
                                } else {
                                    signal_domain::Reading::SKETCH
                                };
                                if let Some(r) =
                                    super::chart_menus::reading_tiles(ui, th, &readings, chosen)
                                {
                                    pick = Some(OfferPick::Reading(r));
                                }
                            } else if let Some(o) = &self.signal.line_offer {
                                choice(
                                    ui,
                                    "Strecke",
                                    o.mode == LineMode::Segment,
                                    OfferPick::Line(LineMode::Segment),
                                );
                                let label = if o.drawn_height.abs() < 1e-9 {
                                    "Konstante"
                                } else {
                                    "Durchgehende Gerade"
                                };
                                choice(
                                    ui,
                                    label,
                                    o.mode == LineMode::Full,
                                    OfferPick::Line(LineMode::Full),
                                );
                                if o.can_ramp {
                                    choice(
                                        ui,
                                        "Rampe",
                                        o.mode == LineMode::Ramp,
                                        OfferPick::Line(LineMode::Ramp),
                                    );
                                }
                            } else if let Some(o) = &self.signal.pair_offer {
                                for (i, (label, _, _)) in o.choices.iter().enumerate() {
                                    choice(ui, label, false, OfferPick::Pair(i));
                                }
                            } else if self.signal.way_offer.is_some() {
                                choice(ui, "Rechenweg dazu schreiben", true, OfferPick::Way);
                            } else if self.signal.fill_offer.is_some() {
                                choice(ui, "Fläche ausmalen", true, OfferPick::Fill);
                            }
                            // Beside the tiles or not at all: on a phone they fill the strip, which leaves by
                            // itself.
                            let room = self.signal.offer.is_none()
                                || ui.available_size_before_wrap().x >= 36.;
                            if room
                                && crate::widgets::icon_button(
                                    ui,
                                    th,
                                    &mut self.text_icons,
                                    "mi_Close",
                                    false,
                                    "Ausblenden",
                                )
                                .clicked()
                            {
                                pick = Some(OfferPick::Dismiss);
                            }
                        });
                    });
            });
        let rect = area.response.rect;
        self.signal.strip = Some(rect);
        if (rect.size() - size).length() > 0.5 {
            ui.ctx().data_mut(|d| d.insert_temp(salt, rect.size()));
            ui.ctx().request_repaint();
        }
        match pick {
            Some(OfferPick::Dismiss) => {
                self.signal.offer = None;
                self.signal.line_offer = None;
                self.signal.pair_offer = None;
                self.signal.way_offer = None;
                self.signal.fill_offer = None;
            }
            Some(OfferPick::Fill) => self.accept_fill(),
            Some(OfferPick::Way) => {
                if let Some(o) = self.signal.way_offer.take() {
                    self.write_way(&o.chart, true);
                }
            }
            Some(OfferPick::Reading(reading)) => self.accept_chart_offer(now, reading),
            Some(OfferPick::Line(mode)) => self.apply_line_offer(mode, wall),
            Some(OfferPick::Pair(i)) => {
                if let Some(o) = self.signal.pair_offer.take()
                    && let Some((_, _, mode)) = o.choices.into_iter().nth(i)
                {
                    self.transform_chart(&o.chart, mode, None);
                }
            }
            None => return,
        }
        ui.ctx().request_repaint();
    }

    /// Where a question about something on the page stands: right under the chart or the sketch, level with what it is
    /// about. At the bottom of the window nobody looks for it (user feedback 2026-12-23: "it is at the very bottom, I
    /// did not see it"). `None`: nothing of it on screen.
    fn strip_beside_chart(&self, canvas: Rect, row: Rect, size: Vec2) -> Option<Pos2> {
        let s = &self.signal;
        let view = self.view(canvas);
        let screen = |b: geom::Bounds| {
            Rect::from_min_max(
                view.to_screen(b.l as f32, b.t as f32),
                view.to_screen(b.r as f32, b.b as f32),
            )
        };
        let find = |id: &str| {
            let e = (self.elements().iter().rev()).find(|e| e.id() == Some(id))?;
            geom::element_bounds(e).map(screen)
        };
        let (chart, part) = if let Some(q) = s.question.as_ref().filter(|q| q.is_fresh()) {
            (Some(q.chart()), q.part())
        } else if let Some(o) = &s.line_offer {
            (Some(o.chart_id.as_str()), Some(o.id.as_str()))
        } else if let Some(o) = &s.pair_offer {
            (Some(o.chart.as_str()), None)
        } else if let Some(o) = &s.way_offer {
            (Some(o.chart.as_str()), None)
        } else if let Some(o) = &s.fill_offer {
            (Some(o.chart.as_str()), Some(o.stroke.as_str()))
        } else {
            (None, None)
        };
        let frame = match (chart, &s.offer) {
            (Some(chart), _) => find(chart)?,
            (None, Some(o)) => {
                let marks = o.ids.iter().filter_map(|id| find(id));
                marks.reduce(Rect::union)?
            }
            (None, None) => screen(self.kept_ink_bounds()?),
        };
        if !frame.intersects(canvas) {
            return None;
        }
        let about = part.and_then(find).unwrap_or(frame);
        let x = (about.center().x - size.x / 2.)
            .min(row.right() - size.x)
            .max(row.left());
        let formulas = (s.blocks.iter())
            .find(|(id, _)| Some(id.as_str()) == chart)
            .map(|(_, b)| screen(b.bounds));
        let free = |r: &Rect| {
            r.top() >= canvas.top() + 6.
                && r.bottom() <= row.bottom()
                && !formulas.is_some_and(|f| f.intersects(*r))
                && !self.sel_bar.is_some_and(|bar| bar.intersects(*r))
                && !self.float_rects.iter().any(|f| f.intersects(*r))
        };
        // Clear of the numbers and handles at the frame. Below, where one expects it; over the chart only without room.
        let below = |apart: f32| Rect::from_min_size(pos2(x, frame.bottom() + apart), size);
        let above = Rect::from_min_size(pos2(x, frame.top() - 28. - size.y), size);
        let last = Rect::from_min_size(pos2(x, row.bottom() - size.y), size);
        // A chart that reaches past the end of the window has room beside it.
        let beside = last.translate(vec2(frame.right() + 14. - x, 0.));
        let fits = |r: &Rect| r.right() <= row.right() && r.top() >= frame.top();
        let worked_on = (s.charts.iter().flat_map(|c| &c.2))
            .filter(|c| Some(c.axes.id()) == chart)
            .any(|c| {
                let parts = c.signals.iter().chain(&c.areas).map(|s| s.id.as_str());
                let mut ids = parts.chain(chart);
                ids.any(|id| self.sel.iter().any(|s| s == id))
            });
        let places = [
            below(if worked_on { 28. } else { 10. }),
            below(10.),
            above,
            Some(beside).filter(fits).unwrap_or(last),
            last,
        ];
        places.into_iter().find(free).map(|r| r.min)
    }

    /// The sketch becomes a chart read as `reading`. The offer stays for a moment: another tile then changes the
    /// chart, still as one undo step from the ink.
    fn accept_chart_offer(&mut self, now: u64, reading: signal_domain::Reading) {
        if !self.valid_chart_offer(now) {
            return;
        }
        let Some(mut o) = self.signal.offer.take() else {
            return;
        };
        if let Some(made) = o.made.take() {
            if made.reading == reading {
                return;
            }
            self.do_undo();
            o.ids = made.sketch;
        }
        let signal_domain::Reading { kind, axis, .. } = reading;
        let mut chart = o.proposal.chart.clone();
        self.next_id += 1;
        chart.id = format!("dg{}-{}", now_ms(), self.next_id);
        let source = Spec::from_map(&chart.s);
        let (spec, scale) = signal_domain::offer_spec(&source, kind);
        // A wave on its chosen axis (same place on the page, other numbers and names).
        let (mut spec, scale, wave_sig) = match (axis, o.proposal.signal) {
            (Some(axis), Some(sig)) => {
                let width = Axes::of(&chart).map_or(chart.w, |a| {
                    let (l, r) = a.x_range();
                    (a.page([r, 0.])[0] - a.page([l, 0.])[0]).abs()
                });
                let (spec, sig) = signal_domain::wave_axis(&source, sig, kind, axis, width);
                (spec, 1.0, Some(sig))
            }
            _ => (spec, scale, None),
        };
        spec.print = self.chart_print;
        spec.formulas = self.chart_formulas;
        reading.dress(&mut spec);
        let mut map = serde_json::Map::new();
        spec.write_into(&mut map);
        chart.s = map;
        let Some(axes) = Axes::of(&chart) else {
            return;
        };
        let mut selected = chart.id.clone();
        let mut result = vec![Element::Diagram(chart)];
        // The drawn wave itself, or the waves drawn between hand-drawn axes (oldest first).
        let count = o.ids.len();
        let newest = self.elements().len().saturating_sub(count);
        let sources: Vec<(Element, Signal)> = match wave_sig.or(o.proposal.signal) {
            Some(sig) => self
                .elements()
                .last()
                .map(|e| (e.clone(), sig))
                .into_iter()
                .collect(),
            None => self.elements()[newest..]
                .iter()
                .filter_map(|e| {
                    let id = e.id()?;
                    let (_, sig) = o.proposal.inside.iter().find(|(i, _)| i == id)?;
                    Some((e.clone(), *sig))
                })
                .collect(),
        };
        // Labels written at the axes stay as they are, above the chart.
        let kept: Vec<Element> = self.elements()[newest..]
            .iter()
            .filter(|e| {
                e.id()
                    .is_some_and(|id| o.proposal.keep.iter().any(|k| k == id))
            })
            .cloned()
            .collect();
        let single = o.proposal.signal.is_some();
        for (source, sig) in sources {
            let sig = signal_domain::scaled(sig, scale);
            let Some(mut shape) = kritzel_core::chart_proposal::as_signal(&source, sig, &axes)
            else {
                return;
            };
            if kind == Kind::Sequence {
                let stems = signal_domain::sequence_stems(&sig, &axes);
                let mut seq = Signal::new(Form::Discrete, 0.0, 1.0).shape(
                    &axes,
                    shape.id.clone(),
                    &shape.pen,
                    shape.c,
                    shape.w,
                );
                // A sampled sine keeps its rule over k, other pulses their values.
                if !signal_domain::sine_rule(&sig)
                    .is_some_and(|r| kritzel_core::impulses::set_rule(&mut seq, &axes, &r))
                {
                    Signal::set_discrete(&mut seq, &axes, &stems, None);
                }
                shape = seq;
            }
            if single {
                selected = shape.id.clone();
            }
            result.push(Element::Shape(shape));
        }
        self.snapshot();
        let elements = self.elements_mut();
        elements.truncate(elements.len() - o.ids.len());
        let made = result.iter().chain(&kept).rev().filter_map(Element::id);
        let made = made.map(str::to_owned).collect();
        elements.extend(result);
        elements.extend(kept);
        o.made = Some(Made {
            reading,
            sketch: std::mem::replace(&mut o.ids, made),
        });
        o.undo = self.undo.len();
        o.until = now + 2 * OFFER_MS;
        self.signal.offer = Some(o);
        self.sel = vec![selected];
        self.keep_ink = None;
        self.selection_scene = None;
        self.invalidate_shapes();
    }

    /// "In Koordinatensystem" for a selected free wave: a coordinate system of `kind` is built around it and the wave
    /// becomes a sine signal with round values on the chosen x axis (`WaveAxis`: ωt in π, t in ms or s, or plain with
    /// period 2), amplitude 1, in place.
    pub(super) fn wave_to_chart(&mut self, kind: Kind, axis: signal_domain::WaveAxis) {
        let Some((id, wave)) = self.selected_wave() else {
            return;
        };
        let Some(shape) = self.shape_by_id(&id).cloned() else {
            return;
        };
        if let Some(axes) = signal::axes_for(self.elements(), &shape)
            && let Some(sig) = kritzel_core::chart_proposal::wave_signal(wave, &axes)
            && let Some(adopted) =
                kritzel_core::chart_proposal::as_signal(&Element::Shape(shape.clone()), sig, &axes)
        {
            self.replace_signal(adopted);
            self.wave_cache = None;
            return;
        }
        let wave = wave.left_to_right();
        if wave.slope.abs() > 0.2 || wave.period <= 0.0 || wave.amplitude <= 0.0 {
            self.pending_toast = Some("Die Welle ist zu schräg für ein Koordinatensystem.".into());
            return;
        }
        // One period is two units, the amplitude one: the wave stays where it is.
        let (ux, uy) = (wave.period / 2.0, wave.amplitude);
        let length = (wave.end - wave.start) / ux;
        let x_max = ((length * 2.0).round() / 2.0).max(0.5);
        let mut spec = Spec::signal();
        spec.print = self.chart_print;
        // The piece that was drawn, starting at the y axis.
        spec.x.min = 0.0;
        spec.x.max = x_max;
        spec.y.min = -2.0;
        spec.y.max = 2.0;
        spec.sketch = kritzel_core::sketch::Sketch::of(&shape).map(|k| (k.seed, k.roughness));
        let middle = wave.middle + wave.slope * (wave.end - wave.start) / 2.0;
        let (pw, ph) = (x_max * ux, 4.0 * uy);
        let Some(chart) = diagram::frame_around(&spec, wave.start, middle - 2.0 * uy, pw, ph)
        else {
            return;
        };
        self.next_id += 1;
        let chart_id = format!("dg{}-{}", now_ms(), self.next_id);
        let mut s = serde_json::Map::new();
        spec.write_into(&mut s);
        let chart = Diagram {
            id: chart_id,
            x: chart.0,
            y: chart.1,
            w: chart.2,
            h: chart.3,
            rot: None,
            s,
            extra: Default::default(),
        };
        // value = −(y − middle)/A = sin(phase + π + π t) = sin(π (t − t0)) with T = 2.
        let t0 = -(wave.phase + std::f64::consts::PI) / std::f64::consts::PI;
        let t0 = ((t0 * 2.0).round() / 2.0).rem_euclid(2.0);
        let sig = Signal {
            form: Form::Sine,
            t0,
            width: 2.0,
            height: 1.0,
            base: 0.0,
            period: Some(2.0),
            from: None,
            to: None,
        };
        // The chosen axis: same place on the page, other numbers and names.
        let (mut spec, sig) = signal_domain::wave_axis(&spec, sig, kind, axis, pw);
        spec.formulas = self.chart_formulas;
        let mut s = serde_json::Map::new();
        spec.write_into(&mut s);
        let chart = Diagram { s, ..chart };
        let Some(axes) = Axes::of(&chart) else {
            return;
        };
        let sig = sig.fit_range(&axes);
        let mut new_shape = sig.shape(&axes, shape.id.clone(), &shape.pen, shape.c, shape.w);
        new_shape.d = shape.d;
        if let Some(k) = kritzel_core::sketch::Sketch::of(&shape) {
            k.store(&mut new_shape);
        }
        self.snapshot();
        let els = self.elements_mut();
        if let Some(index) = els.iter().position(|e| e.id() == Some(id.as_str())) {
            els[index] = Element::Shape(new_shape);
            els.insert(index, Element::Diagram(chart));
        }
        self.sel = vec![id];
        self.selection_scene = None;
        self.wave_cache = None;
        self.invalidate_shapes();
    }
}

/// The message under an entry that could not be taken.
/// The text an axes field of the "Ansicht" menu shows for `spec`: names as they are, numbers in the axis' own
/// way (multiples of π on a π axis, the value itself, not its exponent, on a logarithmic one).
fn axis_field_text(spec: &Spec, field: AxisField) -> String {
    let num = |axis: diagram::Axis, v: f64, pi: bool, log: bool| {
        if pi {
            diagram::format_pi(v, axis.step)
        } else if log {
            signal::format_value(10f64.powf(v))
        } else {
            signal::format_value(v)
        }
    };
    let (x, y) = (spec.x, spec.y);
    match field {
        AxisField::XName => spec.x_name.clone(),
        AxisField::YName => spec.y_name.clone(),
        AxisField::XMin => num(x, x.min, spec.x_pi, spec.x_log),
        AxisField::XMax => num(x, x.max, spec.x_pi, spec.x_log),
        AxisField::XStep => num(x, x.step, spec.x_pi, false),
        AxisField::YMin => num(y, y.min, false, spec.y_log),
        AxisField::YMax => num(y, y.max, false, spec.y_log),
        AxisField::YStep => num(y, y.step, false, false),
        AxisField::Marks => spec.format_x_marks(),
    }
}

/// Spec after typing `text` into an axes field, or why it does not fit.
fn with_axis_field(spec: &Spec, field: AxisField, text: &str) -> Result<Spec, &'static str> {
    let mut s = spec.clone();
    let text = text.trim();
    let value = |log: bool| -> Result<f64, &'static str> {
        let v = number_value(text).ok_or("Das ist keine Zahl")?;
        if log {
            if v <= 0.0 {
                return Err("Eine logarithmische Achse braucht Zahlen über 0");
            }
            Ok(v.log10())
        } else {
            Ok(v)
        }
    };
    let too_many = |a: diagram::Axis| (a.max - a.min) / a.step > 200.0;
    match field {
        AxisField::XName => s.x_name = text.to_owned(),
        AxisField::YName => s.y_name = text.to_owned(),
        AxisField::XMin | AxisField::XMax | AxisField::YMin | AxisField::YMax => {
            let horizontal = matches!(field, AxisField::XMin | AxisField::XMax);
            let log = if horizontal { s.x_log } else { s.y_log };
            let v = value(log)?;
            let axis = if horizontal { &mut s.x } else { &mut s.y };
            if matches!(field, AxisField::XMin | AxisField::YMin) {
                axis.min = v;
            } else {
                axis.max = v;
            }
            if axis.max <= axis.min {
                return Err("„von“ muss kleiner als „bis“ sein");
            }
            if too_many(*axis) {
                return Err("So viele Schritte passen nicht auf die Achse");
            }
        }
        AxisField::XStep | AxisField::YStep => {
            let v = value(false)?;
            if v <= 0.0 {
                return Err("Der Schritt muss grösser als 0 sein");
            }
            let axis = if field == AxisField::XStep {
                &mut s.x
            } else {
                &mut s.y
            };
            axis.step = v;
            if too_many(*axis) {
                return Err("So viele Schritte passen nicht auf die Achse");
            }
        }
        AxisField::Marks => {
            let parsed = Spec::parse_x_marks(text, s.x.min, s.x.max);
            if !parsed.is_empty() && s.x_marks.is_empty() {
                s.hide_x_nums = true;
            }
            s.x_marks = parsed;
        }
    }
    Ok(s)
}

/// The axes rows of the "Ansicht" menu: per axis its name, from, to and step as small fields that take effect when
/// the field is left (Enter, Tab or a click elsewhere), and the symbolic x marks. Returns a field whose text
/// changed.
fn axis_rows(
    ui: &mut Ui,
    th: &Theme,
    spec: &Spec,
    chart_id: &str,
    editing: &mut Option<(String, AxisField, String)>,
) -> Option<(AxisField, String)> {
    let mut out = None;
    let mut field = |ui: &mut Ui, f: AxisField, hint: &str, w: f32| {
        let shown = axis_field_text(spec, f);
        let active = editing
            .as_ref()
            .is_some_and(|(c, g, _)| c == chart_id && *g == f);
        let mut text = match editing {
            Some((_, _, t)) if active => t.clone(),
            _ => shown.clone(),
        };
        let r = crate::widgets::text_field(ui, th, &mut text, hint, w);
        if r.has_focus() {
            *editing = Some((chart_id.to_owned(), f, text));
        } else if active {
            *editing = None;
            if text.trim() != shown.trim() {
                out = Some((f, text));
            }
        }
    };
    let caption = |ui: &mut Ui, text: &str| {
        let (r, _) = ui.allocate_exact_size(vec2(14.0, 20.0), Sense::hover());
        ui.painter().text(
            r.center(),
            egui::Align2::CENTER_CENTER,
            text,
            font(13.0, W::Semi),
            th.muted,
        );
    };
    for (axis, name, min, max, step, log) in [
        (
            "x",
            AxisField::XName,
            AxisField::XMin,
            AxisField::XMax,
            AxisField::XStep,
            spec.x_log,
        ),
        (
            "y",
            AxisField::YName,
            AxisField::YMin,
            AxisField::YMax,
            AxisField::YStep,
            spec.y_log,
        ),
    ] {
        crate::widgets::row(ui, |ui| {
            ui.add_space(6.0);
            caption(ui, axis);
            field(ui, name, if axis == "x" { "t" } else { "x(t)" }, 70.0);
            field(ui, min, "von", 62.0);
            field(ui, max, "bis", 62.0);
            if !log {
                field(ui, step, "Δ", 54.0);
            }
        });
    }
    if spec.kind == 0 && !spec.x_log {
        crate::widgets::row(ui, |ui| {
            ui.add_space(6.0);
            caption(ui, "x");
            let w = ui.available_width() - 8.0;
            field(ui, AxisField::Marks, "Marken: -fc, 0, fc, fs/2", w);
        });
    }
    out
}

fn entry_error(kind: Field) -> &'static str {
    match kind {
        Field::Bounds => "Grenzen prüfen. Es gilt a < b und g(x) ≤ h(x).",
        Field::Surface => "Formel mit x und y prüfen",
        Field::Shift => "Verschiebung eingeben",
        Field::Study(_) => "Werte und Einheiten prüfen",
        Field::Equation => "Formel prüfen – kein sichtbarer Graph",
        Field::Period => "T muss positiv sein und zum Puls passen",
        Field::Height => "Amplitude ungleich null eingeben",
        Field::Interval => "Positives Tₛ für 1 bis 400 Werte wählen",
        Field::Order => "Ganze Zahl von 1 bis 32 wählen",
        Field::Anchor => "Wert auf der Zeitachse wählen",
        Field::Transfer => "Formel prüfen",
        Field::Bracket => "Eine Zahl grösser als null eingeben",
        Field::Limits => "Zwei Zahlen eingeben, die kleinere zuerst: 1 ; 2",
        Field::Integrand => "Formel prüfen, zum Beispiel x² oder t·x",
    }
}

/// A number typed or tapped on the keypad: `1,5`, `-2`, `2π`, `π/2`, `1/4` (a formula without a variable).
fn number_value(text: &str) -> Option<f64> {
    let mut s = String::new();
    let mut prev: Option<char> = None;
    for c in text.trim().chars() {
        let c = match c {
            ',' => '.',
            '−' => '-',
            c => c,
        };
        if matches!(c, 'π' | '(')
            && prev.is_some_and(|p| p.is_ascii_digit() || matches!(p, ')' | 'π' | '.'))
        {
            s.push('*');
        }
        s.push(c);
        prev = Some(c);
    }
    if s.is_empty() || s.chars().any(|c| matches!(c, 'x' | 't' | 'X' | 'T')) {
        return None;
    }
    let v = kritzel_core::plot_expression::Expression::parse(&s)?.value(0.0);
    v.is_finite().then_some(v)
}

/// Short name of a signal for the scope switch and menus: its form, or the label of a computed curve.
/// The phasor rows of "Umwandeln ▾": one per pair of signals of one frequency (input → output, H(jω) at that
/// frequency in polar, exponential and cartesian form with the phasor diagram), and one with the phasors of all
/// (or of the selected signal only). Names follow the formula box (x₁, x₂, …).
fn phasor_rows(
    ui: &mut Ui,
    th: &Theme,
    signals: &[DocShape],
    pairs: &[(usize, usize)],
    single: bool,
    names: &[String],
) -> Option<TransformMode> {
    let refs: Vec<&DocShape> = signals.iter().collect();
    let periodic: Vec<String> = kritzel_core::phasor::phasors(&refs)
        .into_iter()
        .map(|(i, _)| signals[i].id.clone())
        .collect();
    let name = |i: usize| names.get(i).cloned().unwrap_or_default();
    let mut out = None;
    super::pointer::menu_separator(ui, th);
    super::pointer::menu_caption(ui, th, "Zeiger & H(jω) bei einer Frequenz");
    for &(i, o) in pairs {
        let (x, y) = (&signals[i], &signals[o]);
        let title = format!("H(jω) = Y/X: {} → {}", name(i), name(o));
        if crate::widgets::detail_row(
            ui,
            th,
            &title,
            "Betrag, Phase, Δt · polar, kartesisch · Zeigerdiagramm",
            &[argb(x.c as u32), argb(y.c as u32)],
            false,
            true,
        )
        .clicked()
        {
            out = Some(TransformMode::Phasors {
                ids: periodic.clone(),
                pair: Some((x.id.clone(), y.id.clone())),
            });
        }
    }
    let dots: Vec<Color32> = signals
        .iter()
        .filter(|s| periodic.contains(&s.id))
        .map(|s| argb(s.c as u32))
        .collect();
    if crate::widgets::detail_row(
        ui,
        th,
        "Zeigerdiagramm",
        if single {
            "Dieses Signal als Zeiger A·e^(jφ) in der komplexen Ebene"
        } else {
            "Alle Sinus-Signale als Zeiger in der komplexen Ebene"
        },
        &dots,
        false,
        true,
    )
    .clicked()
    {
        out = Some(TransformMode::Phasors {
            ids: periodic,
            pair: None,
        });
    }
    out
}

/// "Faltung und Korrelation" in "Umwandeln ▾": the convolution and the cross-correlation of each pair of the first
/// three signals, the autocorrelation of each (of one or two signals), and with a single signal its convolution with
/// itself (a pulse with itself is a triangle). Rows whose integral does not exist are left out
/// (`convolution::exists`: a sine with a step, two steps correlated).
fn combine_rows(
    ui: &mut Ui,
    th: &Theme,
    signals: &[DocShape],
    single: bool,
    names: &[String],
    kind: Kind,
) -> Option<TransformMode> {
    use kritzel_core::convolution::{Operation, correlation_name, exists};
    let usable: Vec<(usize, &DocShape)> = signals
        .iter()
        .enumerate()
        .filter(|(_, s)| Signal::of(s).is_some())
        .take(3)
        .collect();
    let name = |i: usize| names.get(i).cloned().unwrap_or_default();
    let var = if kind == Kind::Sequence {
        "k"
    } else if kind == Kind::Function {
        "x"
    } else {
        "t"
    };
    let mut rows: Vec<(String, String, Vec<Color32>, TransformMode)> = Vec::new();
    // A periodic signal: its Fourier series (kinds with a time or x axis, not sequences).
    if kind != Kind::Sequence {
        for &(i, a) in &usable {
            if kritzel_core::fourier_series::has_series(a) {
                rows.push((
                    if single {
                        crate::i18n::t("Fourier-Reihe").to_owned()
                    } else {
                        format!("{} {}", crate::i18n::t("Fourier-Reihe"), name(i))
                    },
                    crate::i18n::t("Teilsummen S₁, S₉ und Linienspektrum").to_owned(),
                    vec![argb(a.c as u32)],
                    TransformMode::FourierSeries { id: a.id.clone() },
                ));
            }
        }
    }
    // The transform with poles and zeros: of a sequence into the z-plane, of a signal from t = 0 on into the s-plane.
    for &(i, a) in &usable {
        let big = kritzel_core::solution::capital(&name(i));
        let color = vec![argb(a.c as u32)];
        if kind == Kind::Sequence && kritzel_core::solution::z_plane(a, "x").is_some() {
            rows.push((
                format!("{} {big}(z)", crate::i18n::t("z-Transformation")),
                crate::i18n::t("Pole und Nullstellen im Einheitskreis").to_owned(),
                color,
                TransformMode::ZTransform { id: a.id.clone() },
            ));
        } else if kind == Kind::Time && kritzel_core::solution::has_laplace(a) {
            rows.push((
                format!("{} {big}(s)", crate::i18n::t("Laplace-Transformation")),
                crate::i18n::t("Pole und Nullstellen in der s-Ebene").to_owned(),
                color,
                TransformMode::Laplace { id: a.id.clone() },
            ));
        }
    }
    if kind == Kind::Sequence {
        for (n, &(i, a)) in usable.iter().enumerate() {
            for &(j, b) in &usable[n + 1..] {
                if kritzel_core::solution::system(a, b, ["x", "y"]).is_none() {
                    continue;
                }
                let big = |n: usize| kritzel_core::solution::capital(&name(n));
                rows.push((
                    format!(
                        "{} H = {}/{}",
                        crate::i18n::t("Systemfunktion"),
                        big(j),
                        big(i)
                    ),
                    crate::i18n::t("Aus Eingang und Ausgang: Pole, Nullstellen, h[k]").to_owned(),
                    vec![argb(a.c as u32), argb(b.c as u32)],
                    TransformMode::System {
                        input: a.id.clone(),
                        output: b.id.clone(),
                    },
                ));
            }
        }
    }
    let series = rows.len();
    // Sampling: x[k] = x(k·Tₛ); a sine also below twice its frequency (aliasing).
    if kind != Kind::Sequence {
        for &(i, a) in &usable {
            if !kritzel_core::sampling::can_sample(a) {
                continue;
            }
            let who = if single {
                String::new()
            } else {
                format!(" {}", name(i))
            };
            rows.push((
                format!("{}{who}", crate::i18n::t("Abtasten")),
                if kritzel_core::sampling::can_alias(a) {
                    crate::i18n::t("f_s = 10·f₀: Folge x[k], Abtasttheorem erfüllt").to_owned()
                } else {
                    crate::i18n::t("Folge x[k] = x(k·Tₛ) und die Abtastwerte im Signal").to_owned()
                },
                vec![argb(a.c as u32)],
                TransformMode::Sample {
                    id: a.id.clone(),
                    alias: false,
                },
            ));
            if kritzel_core::sampling::can_alias(a) {
                rows.push((
                    format!("{}{who}: Aliasing", crate::i18n::t("Abtasten")),
                    crate::i18n::t("f_s = 1,25·f₀ < 2·f₀: der Sinus erscheint langsamer")
                        .to_owned(),
                    vec![argb(a.c as u32)],
                    TransformMode::Sample {
                        id: a.id.clone(),
                        alias: true,
                    },
                ));
            }
        }
    }
    let sampled = rows.len();
    for (n, &(i, a)) in usable.iter().enumerate() {
        for &(j, b) in &usable[n + 1..] {
            if exists(a, b, Operation::Convolution) {
                rows.push((
                    format!("{} {} ∗ {}", crate::i18n::t("Faltung"), name(i), name(j)),
                    format!("∫ {}(τ)·{}({var} − τ) dτ", name(i), name(j)),
                    vec![argb(a.c as u32), argb(b.c as u32)],
                    TransformMode::Convolve {
                        a: a.id.clone(),
                        b: b.id.clone(),
                    },
                ));
            }
        }
    }
    for (n, &(i, a)) in usable.iter().enumerate() {
        for &(j, b) in &usable[n + 1..] {
            if exists(a, b, Operation::Correlation) {
                rows.push((
                    format!(
                        "{} {}",
                        crate::i18n::t("Kreuzkorrelation"),
                        correlation_name([&name(i), &name(j)])
                    ),
                    crate::i18n::t("Ähnlichkeit bei Verschiebung um τ").to_owned(),
                    vec![argb(a.c as u32), argb(b.c as u32)],
                    TransformMode::Correlate {
                        a: a.id.clone(),
                        b: b.id.clone(),
                    },
                ));
            }
        }
    }
    let alone = usable.len() == 1;
    if usable.len() <= 2 {
        for &(i, a) in &usable {
            if alone && exists(a, a, Operation::Convolution) {
                rows.push((
                    format!("{} {} ∗ {}", crate::i18n::t("Faltung"), name(i), name(i)),
                    crate::i18n::t("mit sich selbst (ein Puls wird ein Dreieck)").to_owned(),
                    vec![argb(a.c as u32)],
                    TransformMode::Convolve {
                        a: a.id.clone(),
                        b: a.id.clone(),
                    },
                ));
            }
            if exists(a, a, Operation::Correlation) {
                let title = if single {
                    crate::i18n::t("Autokorrelation").to_owned()
                } else {
                    let (a, phi) = (name(i), crate::i18n::t("Autokorrelation"));
                    format!("{phi} {}", correlation_name([&a, &a]))
                };
                rows.push((
                    title,
                    crate::i18n::t("Energie bei τ = 0, gerade").to_owned(),
                    vec![argb(a.c as u32)],
                    TransformMode::Correlate {
                        a: a.id.clone(),
                        b: a.id.clone(),
                    },
                ));
            }
        }
    }
    let mut out = None;
    for (n, (title, hint, dots, mode)) in rows.into_iter().enumerate() {
        if n == 0 || n == series || n == sampled {
            super::pointer::menu_separator(ui, th);
            super::pointer::menu_caption(
                ui,
                th,
                if n < series {
                    "Periodisch: Fourier-Reihe"
                } else if n < sampled {
                    "Abtasten"
                } else {
                    "Faltung und Korrelation"
                },
            );
        }
        if crate::widgets::detail_row(ui, th, &title, &hint, &dots, false, true).clicked() {
            out = Some(mode);
        }
    }
    out
}

/// The transform to make for a menu transform that needs no signal choice (pairs are made by the caller).
fn transform_mode(t: Transform) -> Option<TransformMode> {
    Some(match t {
        Transform::Spectrum => TransformMode::TimeToSpectrum,
        Transform::Inverse => TransformMode::SpectrumToTime,
        Transform::ImpulseResponse => TransformMode::ZPlaneToImpulse,
        Transform::FrequencyResponse => TransformMode::ZPlaneToFreq,
        Transform::ZBode => TransformMode::ZPlaneToBode,
        Transform::PhaseResponse => TransformMode::ZPlaneToPhase,
        Transform::SBode => TransformMode::SPlaneToBode,
        Transform::SImpulse => TransformMode::SPlaneToImpulse,
        Transform::SStep => TransformMode::SPlaneStep,
        Transform::SNyquist => TransformMode::SPlaneNyquist,
        Transform::SClosedLoop => TransformMode::SPlaneClosedLoop,
        Transform::SRootLocus => TransformMode::SPlaneRootLocus,
        Transform::TransferBode { .. } => return None,
    })
}

fn signal_name(shape: &DocShape) -> String {
    let Some(sig) = Signal::of(shape) else {
        return crate::i18n::t("Signal").to_owned();
    };
    match sig.form {
        _ if kritzel_core::impulses::is_train(shape) => crate::i18n::t("Impulse").to_owned(),
        Form::Sampled | Form::Discrete => signal::equation(shape)
            .and_then(curve_name)
            .unwrap_or_else(|| crate::i18n::tx(sig.form.label()).to_owned()),
        Form::Equation => crate::i18n::t("Gleichung").to_owned(),
        Form::Line if sig.height.abs() < 1e-9 => crate::i18n::t("Konstante").to_owned(),
        Form::Line if sig.from.is_some() || sig.to.is_some() => {
            crate::i18n::t("Strecke").to_owned()
        }
        form => crate::i18n::tx(form.label()),
    }
}

/// The short name of a computed curve from its formula (user test 2026-12-18: a phasor was called "Spektrum /
/// Kurve"): a short formula as it is; otherwise what stands before its first " = ": a capital with an index is a
/// phasor ("Zeiger X₁"), an angle difference a phase shift, a sum of phasors the sum.
fn curve_name(label: &str) -> Option<String> {
    let label = label.trim_start_matches("≈ ");
    if label.chars().count() <= 12 {
        return Some(label.to_owned());
    }
    let head = label.split(" = ").next()?.trim();
    let phasor = |t: &str| {
        let mut c = t.chars();
        c.next().is_some_and(char::is_uppercase)
            && c.clone().next().is_some()
            && c.all(|ch| ('₀'..='₉').contains(&ch))
    };
    if phasor(head) {
        return Some(format!("{} {head}", crate::i18n::t("Zeiger")));
    }
    if head.starts_with('∠') {
        return Some(crate::i18n::t("Phasenverschiebung").to_owned());
    }
    if head.split(" + ").count() > 1 && head.split(" + ").all(phasor) {
        return Some(crate::i18n::t("Summenzeiger").to_owned());
    }
    (head.chars().count() <= 14 && head != label).then(|| head.to_owned())
}

/// Remaps references from `old_id` to `new_id` inside every filled area of `chart_id` (when drawing over a curve
/// replaces it with a new shape id).
fn remap_area_curve_id(elements: &mut [Element], chart_id: &str, old_id: &str, new_id: &str) {
    for e in elements.iter_mut() {
        let Element::Shape(s) = e else {
            continue;
        };
        let Some(obj) = s
            .extra
            .get_mut("area")
            .and_then(serde_json::Value::as_object_mut)
        else {
            continue;
        };
        if obj.get("chart").and_then(serde_json::Value::as_str) != Some(chart_id) {
            continue;
        }
        for key in ["up", "lo"] {
            if obj.get(key).and_then(serde_json::Value::as_str) == Some(old_id) {
                obj.insert(key.into(), serde_json::json!(new_id));
            }
        }
        for key in ["ups", "los"] {
            if let Some(arr) = obj.get_mut(key).and_then(serde_json::Value::as_array_mut) {
                for v in arr.iter_mut() {
                    if v.as_str() == Some(old_id) {
                        *v = serde_json::json!(new_id);
                    }
                }
            }
        }
    }
}

/// How the result of a transform is found by hand, where one does it by hand (`kritzel_core::solution`). `None`: the
/// result brought its own steps along.
fn steps(
    mode: &TransformMode,
    all: &[DocShape],
    names: &[String],
    picked: &[&DocShape],
    axes: &Axes,
) -> Option<Vec<kritzel_core::solution::Step>> {
    use kritzel_core::{solution, transfer::Transfer};
    let spec = &axes.geo().spec;
    let find = |id: &String| all.iter().position(|s| &s.id == id);
    let one = |id: &String| {
        let i = find(id)?;
        Some((solution::stems(&all[i], axes)?, names[i].as_str()))
    };
    match mode {
        TransformMode::Convolve { a, b } => {
            let ((x, nx), (h, nh)) = (one(a)?, one(b)?);
            Some(solution::convolution_steps(&x, &h, [nx, nh]))
        }
        TransformMode::Correlate { a, b } => {
            let ((x, nx), (y, ny)) = (one(a)?, one(b)?);
            Some(solution::correlation_steps(&x, &y, [nx, ny]))
        }
        TransformMode::TimeToSpectrum => {
            let [shape] = picked else {
                return None;
            };
            let name = &names[find(&shape.id)?];
            Some(match solution::stems(shape, axes) {
                Some(stems) => solution::dtft_steps(&stems, name),
                None => solution::fourier_steps(shape, name),
            })
        }
        TransformMode::ZPlaneToImpulse => {
            let typed = (!spec.tf.is_empty())
                .then(|| Transfer::parse(&spec.tf, 'z').ok())
                .flatten();
            let tf = typed.or_else(|| Transfer::from_roots('z', &spec.poles, &spec.zeros))?;
            Some(solution::impulse_response_steps(&tf))
        }
        _ => None,
    }
}

/// One signal in the scope switch: its color dot and name.
/// What the curves of a chart are called in the bar: like in the formulas beside it (`x₁`, `f₂`), a computed one by
/// what it shows.
fn segment_names(c: &ChartInfo) -> Vec<String> {
    let spec = &c.axes.geo().spec;
    let plain = Kind::of(spec).takes_equation();
    let names = chart_legend::names(&c.signals, chart_legend::variable(spec));
    c.signals
        .iter()
        .zip(names)
        .map(|(s, name)| {
            let own =
                Signal::of(s).is_none_or(|g| matches!(g.form, Form::Sampled | Form::Discrete));
            if plain && !(own && signal::equation(s).is_some()) {
                name
            } else {
                signal_name(s)
            }
        })
        .collect()
}

fn signal_segment(
    ui: &mut Ui,
    lk: sel_bar::Look,
    shape: &DocShape,
    name: &str,
    on: bool,
) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(
        name.to_owned(),
        font(13.0, if on { W::Semi } else { W::Medium }),
        lk.ink,
    );
    let color = argb(shape.c as u32);
    sel_bar::button(
        ui,
        galley.size().x + 34.0,
        on,
        lk,
        "Nur dieses Signal bearbeiten",
        |p, r| {
            p.circle(
                pos2(r.left() + 13.0, r.center().y),
                5.5,
                color,
                Stroke::new(1.0, lk.line),
            );
            p.galley(
                pos2(r.left() + 25.0, r.center().y - galley.size().y / 2.0),
                galley,
                lk.ink,
            );
        },
    )
}

/// The −3 dB points of a Bode magnitude curve as rows of its formula box (`signal_transform::bode_rows`).
fn bode_marks(shape: &mut DocShape, axes: &Axes, pts: &[[f64; 2]]) {
    let spec = &axes.geo().spec;
    if Kind::of(spec) != Kind::BodeMagnitude {
        return;
    }
    let rows = signal_transform::bode_rows(pts, &spec.x_name);
    if !rows.is_empty() {
        signal::set_curve_extras(shape, signal::ArrowAt::None, &rows);
    }
}

/// Gives a filled area its look: smooth (light fill), hand-drawn hatching, cross-hatching, or a light highlighter
/// tone. The fill color keeps its hue.
fn set_area_look(shape: &mut DocShape, look: AreaLook, seed: u32) {
    use kritzel_core::sketch::{self, FillStyle};
    let rgb = shape.f.unwrap_or(shape.c) & 0x00ff_ffff;
    sketch::clear(shape);
    match look {
        AreaLook::Smooth => shape.f = Some(rgb | 0x5900_0000),
        AreaLook::Highlighter => shape.f = Some(rgb | 0x3800_0000),
        AreaLook::Hatch | AreaLook::Cross => {
            shape.f = Some(rgb | 0xB000_0000);
            let style = if look == AreaLook::Hatch {
                FillStyle::Hachure
            } else {
                FillStyle::Cross
            };
            sketch::set_fill_pattern(shape, style, seed.max(1));
        }
    }
}

/// A small rounded label with a value, above `at` (screen).
/// How the handles of a coordinate system are drawn.
#[derive(Clone, Copy, PartialEq)]
enum GripLook {
    /// In focus under the hovering pen, nothing selected: lighter, but grabbable.
    Faint,
    /// The chart is selected.
    Full,
    /// This handle is being dragged: it alone is filled.
    Dragging(ChartGrip),
}

/// The handles of a coordinate system (`kritzel_core::chart_grips`), each drawn as what it does: a four-way arrow to
/// move, a diagonal arrow to change the size, a double arrow along the axis at each axis end.
///
/// They sit on the paper, not on the app's surface: filled with the paper's color, outline and icon in an accent
/// that stands out from it. A dark app theme on light paper showed them as grey blobs (user test 2026-12-18).
fn paint_chart_grips(
    paper: Color32,
    painter: &egui::Painter,
    th: &Theme,
    to_screen: &dyn Fn([f64; 2]) -> Pos2,
    axes: &Axes,
    px: f64,
    look: GripLook,
) {
    let tablet = cfg!(target_os = "android");
    let alpha = if look == GripLook::Faint { 0.8 } else { 1.0 };
    // A chart with a ground of its own is white under its handles, whatever the page is.
    let paper = if axes.geo().spec.transparent {
        paper
    } else {
        Color32::WHITE
    };
    let accent = accent_on(th.acc, paper);
    for (grip, at) in chart_grips::grips(axes, px) {
        // While an axis end is dragged only the axis handles show.
        if matches!(look, GripLook::Dragging(ChartGrip::Axis(_)))
            && !matches!(grip, ChartGrip::Axis(_))
        {
            continue;
        }
        let c = to_screen(at);
        let (fill, ink) = if look == GripLook::Dragging(grip) {
            (accent, paper)
        } else {
            (paper.gamma_multiply(0.92), accent.gamma_multiply(alpha))
        };
        let r = if tablet { 17.0 } else { 12.5 };
        painter.extend(grip_disc(
            c,
            r,
            grip,
            fill,
            accent.gamma_multiply(alpha),
            ink,
        ));
    }
}

/// One handle: a disc with the arrows of what it does (a capsule along the axis for an axis end).
fn grip_disc(
    c: Pos2,
    r: f32,
    grip: ChartGrip,
    fill: Color32,
    edge: Color32,
    ink: Color32,
) -> Vec<Shape> {
    let mut out = Vec::new();
    let edge = Stroke::new(1.6, edge);
    let arrow = |out: &mut Vec<Shape>, from: Pos2, to: Pos2, w: f32| {
        let d = (to - from).normalized();
        let side = vec2(-d.y, d.x);
        let head = 3.6;
        let pen = Stroke::new(w, ink);
        out.push(Shape::line_segment([from, to], pen));
        for (tip, dir) in [(to, d), (from, -d)] {
            for s in [side, -side] {
                out.push(Shape::line_segment([tip, tip - dir * head + s * head], pen));
            }
        }
    };
    match grip {
        ChartGrip::Move | ChartGrip::Resize => {
            out.push(Shape::Circle(egui::epaint::CircleShape {
                center: c,
                radius: r,
                fill,
                stroke: edge,
            }));
            let a = r * 0.5;
            if grip == ChartGrip::Move {
                arrow(&mut out, c - vec2(a, 0.0), c + vec2(a, 0.0), 1.6);
                arrow(&mut out, c - vec2(0.0, a), c + vec2(0.0, a), 1.6);
            } else {
                let k = a * 0.8;
                arrow(&mut out, c - vec2(k, k), c + vec2(k, k), 1.6);
            }
        }
        ChartGrip::Axis(end) => {
            let (long, short) = (r * 1.9, r * 1.2);
            let along = if end.horizontal() {
                vec2(1.0, 0.0)
            } else {
                vec2(0.0, 1.0)
            };
            let size = along * long + vec2(along.y, along.x) * short;
            let rect = Rect::from_center_size(c, size);
            out.push(Shape::rect_filled(rect, short / 2.0, fill));
            out.push(Shape::rect_stroke(
                rect,
                short / 2.0,
                edge,
                egui::StrokeKind::Middle,
            ));
            let a = along * long * 0.28;
            arrow(&mut out, c - a, c + a, 1.5);
        }
    }
    out
}

#[cfg(test)]
use crate::render::chart::luminance;
fn accent_on(acc: Color32, paper: Color32) -> Color32 {
    crate::render::chart::readable(acc, paper, 4.5)
}

fn pill(painter: &egui::Painter, th: &Theme, at: Pos2, text: &str) {
    let galley = painter.layout_no_wrap(text.to_owned(), font(13.0, W::Semi), th.ink);
    let size = galley.size() + vec2(16.0, 8.0);
    let rect = Rect::from_center_size(at, size);
    painter.rect(
        rect,
        CornerRadius::same(10),
        th.surface,
        Stroke::new(1.0, th.acc.gamma_multiply(0.6)),
        egui::StrokeKind::Inside,
    );
    painter.galley(rect.center() - galley.size() / 2.0, galley, th.ink);
}

#[cfg(test)]
#[path = "editor_signal/interaction_tests.rs"]
mod interaction_tests;

#[cfg(test)]
mod tests {
    use super::super::test_util::editor_pages;
    use super::*;

    pub(super) fn editor_with_chart() -> (Editor, String) {
        let mut ed = editor_pages(1, Tool::Pen("BALLPOINT"));
        ed.insert_coordinate_system(Some((60.0, 80.0)));
        let id = ed.sel[0].clone();
        (ed, id)
    }

    pub(super) fn chart_axes(ed: &Editor, id: &str) -> Axes {
        ed.elements()
            .iter()
            .find_map(|e| match e {
                Element::Diagram(d) if d.id == id => Axes::of(d),
                _ => None,
            })
            .unwrap()
    }

    fn stroke_through(axes: &Axes, corners: &[[f64; 2]]) -> Element {
        let mut p = Vec::new();
        for w in corners.windows(2) {
            let (a, b) = (axes.page(w[0]), axes.page(w[1]));
            for i in 0..20 {
                let u = f64::from(i) / 20.0;
                p.extend([a[0] + u * (b[0] - a[0]), a[1] + u * (b[1] - a[1]), 0.5]);
            }
        }
        let last = axes.page(corners[corners.len() - 1]);
        p.extend([last[0], last[1], 0.5]);
        Element::Stroke(kritzel_core::model::Stroke {
            id: "ink".into(),
            pen: "BALLPOINT".into(),
            c: -16777216,
            w: 2.0,
            p,
            d: None,
            extra: Default::default(),
        })
    }

    pub(super) fn formula_input(ed: &mut Editor, text: &str) -> bool {
        ed.save_entry(&Entry {
            id: ed.sel[0].clone(),
            text: text.into(),
            kind: Field::Equation,
            focus: false,
            error: false,
            reason: None,
            panel: None,
        })
    }

    #[test]
    fn intent_constant_outside_axis_is_an_editable_level_and_one_undo() {
        let (mut ed, id) = editor_with_chart();
        let initial = ed.elements().to_vec();
        assert!(formula_input(&mut ed, "5"));
        let (shape, s, a) = ed.selected_signal().unwrap();
        assert_eq!((s.form, s.base, s.height), (Form::Line, 5., 0.));
        assert!(a.y_range().1 > 5. && shape.p.len() >= 4);
        assert!(formula_input(&mut ed, "f(t) = −7,5"));
        let (changed, s, a) = ed.selected_signal().unwrap();
        assert_eq!((changed.id, s.base), (shape.id, -7.5));
        assert!(a.y_range().0 < -7.5);
        let before = ed.elements().to_vec();
        assert!(!formula_input(&mut ed, "1/0"));
        assert_eq!(ed.elements(), before);
        ed.do_undo();
        assert!(chart_axes(&ed, &id).y_range().1 > 5.);
        ed.do_undo();
        assert_eq!(ed.elements(), initial);
    }

    #[test]
    fn intent_schematic_sketch_offers_survive_but_wires_are_not_axes() {
        let mut ed = editor_pages(1, Tool::Pen("BALLPOINT"));
        ed.zoom = 1.;
        ed.schematic_mode = true;
        let wave: Vec<_> = (0..=120)
            .map(|i| {
                [
                    60. + i as f64 * 2.,
                    150. - 38. * (std::f64::consts::TAU * i as f64 / 120.).sin(),
                ]
            })
            .collect();
        ed.append_element(ink_through("wave", &wave));
        assert!(ed.after_sketch(100));
        assert!(ed.valid_chart_offer(115));
        ed.append_element(ink_through("v", &straight([76., 315.], [80., 450.], 50)));
        ed.append_element(ink_through("h", &straight([43., 407.], [300., 400.], 60)));
        assert!(ed.after_sketch(160));
        assert!(ed.signal.offer.as_ref().unwrap().proposal.signal.is_none());
        for (i, p) in [[100., 520., 100., 660.], [55., 620., 290., 620.]]
            .into_iter()
            .enumerate()
        {
            let mut wire = kritzel_core::shapes::shape_from_drag(
                "LINE",
                (p[0], p[1]),
                (p[2], p[3]),
                &format!("wire{i}"),
                "BALLPOINT",
                -1,
                2.,
            )
            .unwrap();
            kritzel_core::schematic::mark_wire(&mut wire);
            ed.append_element(wire);
        }
        assert!(!ed.after_sketch(200));
    }

    #[test]
    fn intent_hold_offers_conversion_without_changing_ignored_lines() {
        let (mut ed, id) = editor_with_chart();
        ed.schematic_mode = true;
        ed.zoom = 2.;
        let a = chart_axes(&ed, &id);
        let [x, y] = a.page([1., 1.]);
        let [u, v] = a.page([4., 1.]);
        ed.held_shapes = vec![
            kritzel_core::shapes::shape_from_drag(
                "LINE",
                (x, y),
                (u, v),
                "held",
                "BALLPOINT",
                -1,
                2.,
            )
            .unwrap(),
        ];
        ed.commit_held_shapes(vec![x, y, 0.5, u, v, 0.5], 100);
        assert_eq!(
            ed.signal.line_offer.as_ref().unwrap().mode,
            LineMode::Drawing
        );
        assert!(ed.chart_cache()[0].signals.is_empty());
        ed.apply_line_offer(LineMode::Full, 200);
        let line = Signal::of(&ed.chart_cache()[0].signals[0]).unwrap();
        assert_eq!(
            (line.form, line.height, line.base, line.from),
            (Form::Line, 0., 1., None)
        );
    }

    #[test]
    fn intent_one_sine_lobe_keeps_its_cycle_after_period_change_and_clipping() {
        let (mut ed, id) = editor_with_chart();
        let axes = chart_axes(&ed, &id);
        let sig = Signal {
            period: Some(2.),
            ..pulse(Form::Sine, 1., 2.)
        };
        let key = put_signal(&mut ed, &axes, sig, "wave", -1);
        assert!(ed.try_signal(&zigzag(&axes, 2.25, 2.75, 0.15, 0.65)));
        ed.answer_chart(intent::Answer::Face);
        ed.sel = vec![key];
        ed.change_signal(|s, _| Signal {
            period: Some(4.),
            ..s
        });
        let area = |ed: &Editor| areas(ed)[0].extra["area"].clone();
        assert!(
            (area(&ed)["a"].as_f64().unwrap() - 4.).abs() < 1e-4,
            "{}",
            area(&ed)
        );
        ed.change_signal(|s, _| Signal { height: -1., ..s });
        assert_eq!(area(&ed)["lo"], "wave");
        assert!((area(&ed)["A"].as_f64().unwrap() - 4. / std::f64::consts::PI).abs() < 0.001);
        ed.change_signal(|s, _| Signal {
            period: Some(8.),
            ..s
        });
        assert!(area(&ed).get("A").is_none());
        ed.change_signal(|s, _| Signal {
            period: Some(2.),
            ..s
        });
        assert!((area(&ed)["a"].as_f64().unwrap() - 2.).abs() < 1e-4);
    }

    #[test]
    fn intent_one_lobe_or_all_follow_changes_deletion_and_undo() {
        for all in [false, true] {
            let (mut ed, id) = editor_with_chart();
            let axes = chart_axes(&ed, &id);
            let s = Signal {
                period: Some(4.),
                ..pulse(Form::Sine, 1., 4.)
            };
            let key = put_signal(&mut ed, &axes, s, "wave", -1);
            assert!(ed.try_signal(&zigzag(&axes, 0.65, 1.35, 0.15, 0.7)));
            assert!(ed.chart_question_open());
            ed.answer_chart(if all {
                intent::Answer::Shade(key.clone(), None)
            } else {
                intent::Answer::Face
            });
            ed.sel = vec![key.clone()];
            ed.change_signal(|s, _| Signal { height: 1.5, ..s });
            if all {
                let (shape, s, axes) = ed.selected_signal().unwrap();
                assert!(areas(&ed).is_empty());
                assert_eq!(signal::shade(&shape), Shade::Solid);
                assert!(!signal::area_polygons(&shape).is_empty());
                assert!(
                    s.integral_area(&axes, Some(&shape), None)
                        .unwrap()
                        .is_finite()
                );
            } else {
                assert!(
                    (areas(&ed)[0].extra["area"]["A"].as_f64().unwrap()
                        - 6. / std::f64::consts::PI)
                        .abs()
                        < 0.01
                );
            }
            let before = ed.elements().to_vec();
            ed.delete_sel();
            assert!(areas(&ed).is_empty());
            assert!(ed.chart_cache()[0].signals.is_empty());
            ed.do_undo();
            assert_eq!(ed.elements(), before);
        }
    }

    #[test]
    fn intent_constant_zero_erase_and_restore_do_not_leave_a_stale_integral() {
        let (mut ed, id) = editor_with_chart();
        assert!(formula_input(&mut ed, "1"));
        let a = chart_axes(&ed, &id);
        assert!(ed.try_signal(&zigzag(&a, 0.2, 0.8, 0.2, 0.7)));
        ed.answer_chart(intent::Answer::Face);
        assert!(formula_input(&mut ed, "0"));
        let zero = &areas(&ed)[0];
        assert!(zero.p.is_empty() && zero.extra["area"].get("A").is_none());
        assert!(formula_input(&mut ed, "−1"));
        assert!(!areas(&ed)[0].p.is_empty());
        ed.select_tool(Tool::Eraser);
        ed.eraser_mode = kritzel_core::eraser::EraserMode::Stroke;
        let [x, y] = a.page([2., -1.]);
        ed.erase_at(x as f32, y as f32);
        ed.finish_erase();
        assert!(areas(&ed).is_empty());
        ed.do_undo();
        assert_eq!(areas(&ed).len(), 1);
    }

    #[test]
    fn intent_switch_back_to_one_lobe_and_recolor_without_stacking() {
        let (mut ed, id) = editor_with_chart();
        let axes = chart_axes(&ed, &id);
        let key = put_signal(
            &mut ed,
            &axes,
            Signal {
                period: Some(4.),
                ..pulse(Form::Sine, 1., 4.)
            },
            "wave",
            -1,
        );
        let ink = zigzag(&axes, 0.65, 1.35, 0.15, 0.7);
        for (i, answer) in [
            intent::Answer::Shade(key, None),
            intent::Answer::Face,
            intent::Answer::Face,
        ]
        .into_iter()
        .enumerate()
        {
            assert!(ed.try_signal(&ink));
            ed.answer_chart(answer);
            assert_eq!(areas(&ed).len(), usize::from(i != 0));
            assert_eq!(
                signal::shade(&ed.chart_cache()[0].signals[0]),
                if i == 0 { Shade::Solid } else { Shade::None }
            );
        }
    }

    #[test]
    fn intent_second_sine_below_a_constant_is_not_hatching() {
        let (mut ed, id) = editor_with_chart();
        assert!(formula_input(&mut ed, "1.5"));
        let axes = chart_axes(&ed, &id);
        let pts: Vec<_> = (0..=96)
            .map(|i| {
                let x = i as f64 / 20.;
                axes.page([x, 0.7 + 0.6 * (std::f64::consts::TAU * x / 1.6).sin()])
            })
            .collect();
        assert!(ed.try_signal(&ink_through("second", &pts)));
        assert!(!ed.chart_question_open());
        assert!(
            ed.chart_cache()[0]
                .signals
                .iter()
                .any(|s| Signal::of(s).is_some_and(|sig| sig.form == Form::Sine))
        );
    }

    #[test]
    fn intent_dense_fill_crossing_a_curve_does_not_erase_it() {
        let (mut ed, id) = editor_with_chart();
        ed.scribble_erase = true;
        ed.scribble_erase_turns = 4;
        assert!(formula_input(&mut ed, "1"));
        let axes = chart_axes(&ed, &id);
        let Element::Stroke(mark) = zigzag(&axes, 0.6, 0.85, 0.1, 1.32) else {
            unreachable!()
        };
        assert!(
            !kritzel_core::scribble_erase::targets_with(&mark.p, ed.elements(), ed.erase_filter, 4)
                .is_empty()
        );
        ed.finish_live_stroke(mark.p, kritzel_core::tip_gestures::TapResult::None);
        assert!(ed.chart_question_open());
        assert_eq!(ed.chart_cache()[0].signals.len(), 1);
        ed.answer_chart(intent::Answer::Ink);
        assert!(areas(&ed).is_empty());
        assert!(matches!(ed.elements().last(), Some(Element::Stroke(_))));
    }

    #[test]
    fn intent_measurement_opens_on_the_label_without_preselection() {
        let (mut ed, id) = editor_with_chart();
        ed.change_coordinate_system(|s, _| s.study.bracket = Some([1., 3.]));
        ed.sel.clear();
        let a = chart_axes(&ed, &id);
        let [x, y] = a.page([2., a.geo().spec.bracket_handles().unwrap()[0][1]]);
        assert!(ed.open_tick_edit(x, y));
        let e = ed.signal.entry.as_mut().unwrap();
        assert!(e.kind == Field::Bracket && e.text == "2");
        e.text = "4".into();
        ed.submit_entry();
        assert_eq!(
            chart_axes(&ed, &id).geo().spec.study.bracket,
            Some([1., 5.])
        );
    }

    #[test]
    fn intent_formula_size_survives_reopen_and_recomputation() {
        let mut spec = Spec::signal();
        spec.formulas_size = Some(23.);
        let mut map = serde_json::Map::new();
        spec.write_into(&mut map);
        let restored = Spec::from_map(&map);
        assert_eq!(restored.formulas_size, spec.formulas_size);
        assert_eq!(
            kritzel_core::chart_link::follow_spec(&restored, &Spec::signal()).formulas_size,
            spec.formulas_size
        );
    }

    #[test]
    fn chart_intent_two_lines_with_a_common_intercept_are_not_corrections() {
        let (mut ed, id) = editor_with_chart();
        let axes = chart_axes(&ed, &id);
        for end in [1.5, -0.5] {
            assert!(ed.try_signal(&stroke_through(&axes, &[[0., 0.5], [5.5, end]])));
        }
        assert_eq!(ed.chart_cache()[0].signals.len(), 2);
    }

    #[test]
    fn chart_intent_palm_cannot_take_a_pen_drag_and_cancel_restores_the_fill() {
        let (mut ed, id) = editor_with_chart();
        let a = chart_axes(&ed, &id);
        ed.add_signal(signal::Preset::Constant);
        assert!(ed.try_signal(&zigzag(&a, 0.2, 0.8, 0.2, 0.7)));
        ed.sel = vec![id.clone()];
        let before = ed.elements().to_vec();
        let undo = ed.undo.len();
        let [x, y] = Editor::axis_ends(&a)[0].1;
        assert!(ed.begin_signal_drag(Source::Stift, x as f32, y as f32));
        ed.move_signal_drag(Source::Stift, (x + 100.) as f32, y as f32);
        let grown = chart_axes(&ed, &id).x_range();
        assert!(grown.1 > a.x_range().1);
        ed.finish_signal_drag(Source::Touch, 0., 0.);
        assert_eq!(chart_axes(&ed, &id).x_range(), grown);
        ed.cancel_signal_drag();
        assert_eq!(ed.elements(), before);
        assert_eq!(ed.undo.len(), undo);
    }

    #[test]
    fn chart_intent_constant_preset_and_conversion_preserve_visible_height() {
        let (mut ed, _) = editor_with_chart();
        ed.add_signal(signal::Preset::Constant);
        let (_, s, a) = ed.selected_signal().unwrap();
        assert_eq!(
            (s.form, s.height, s.base, s.from, s.to),
            (Form::Line, 0., 1., None, None)
        );
        let wave = signal::Preset::Standard(Form::Sine).apply(s, &a);
        assert_eq!((wave.base, wave.height), (0., 1.));
        assert_eq!(signal::Preset::Constant.apply(wave, &a).base, 1.);
    }

    #[test]
    fn chart_intent_lasso_and_touch_do_not_grab_hidden_handles() {
        let (mut ed, id) = editor_with_chart();
        let axes = chart_axes(&ed, &id);
        ed.sel.clear();
        let p = Editor::axis_ends(&axes)[0].1;
        for src in [Source::Touch, Source::Stift] {
            if src == Source::Stift {
                ed.tool = Tool::Lasso;
            }
            assert!(!ed.begin_signal_drag(src, p[0] as f32, p[1] as f32));
        }
    }

    #[test]
    fn chart_intent_round_lasso_takes_axes_curve_and_fill() {
        let (mut ed, id) = editor_with_chart();
        let axes = chart_axes(&ed, &id);
        let mut line = pulse(Form::Line, 0., 1.);
        line.base = 1.;
        let curve = put_signal(&mut ed, &axes, line, "constant", -1);
        assert!(ed.try_signal(&zigzag(&axes, 0.2, 0.8, 0.2, 0.7)));
        let area = areas(&ed)[0].id.clone();
        let g = axes.geo();
        let poly: Vec<_> = (0..80)
            .flat_map(|i| {
                let a = i as f64 * std::f64::consts::TAU / 80.;
                [
                    g.x + g.w * (0.5 + 0.64 * a.cos()),
                    g.y + g.h * (0.5 + 0.64 * a.sin()),
                ]
            })
            .collect();
        let mut corner = pulse(Form::Line, 0., 0.1);
        corner.base = 1.98;
        corner.t0 = 5.8;
        corner.from = Some(5.8);
        corner.to = Some(6.);
        let last = put_signal(&mut ed, &axes, corner, "corner", -1);
        let scene = kritzel_core::selection::Scene::new(ed.elements().to_vec());
        let ids = scene.lasso(&poly, Default::default());
        for expected in [&id, &curve, &area, &last] {
            assert!(
                ids.contains(&expected.as_str()),
                "{expected} missing from {ids:?}"
            );
        }
        assert!(scene.bounds(&[curve]).is_some());
        let strict = kritzel_core::selection::SelectionOptions {
            lasso: kritzel_core::selection::LassoMode::Whole,
            ..Default::default()
        };
        assert!(!scene.lasso(&poly, strict).contains(&id.as_str()));
    }

    #[test]
    fn chart_intent_pasted_area_follows_only_the_pasted_curve() {
        let (mut ed, id) = editor_with_chart();
        let axes = chart_axes(&ed, &id);
        let mut line = pulse(Form::Line, 0., 1.);
        line.base = 1.;
        put_signal(&mut ed, &axes, line, "original", -1);
        assert!(ed.try_signal(&zigzag(&axes, 0.2, 0.8, 0.2, 0.7)));
        let page = ed.page_ref().id.clone();
        let clip =
            kritzel_core::clipboard::Clipboard::capture(&ed.file, &page, std::slice::from_ref(&id))
                .unwrap();
        clip.paste(&mut ed.file, &page, (270., 580.), "copy")
            .unwrap();
        ed.invalidate_shapes();
        let fill = areas(&ed)
            .into_iter()
            .find(|a| a.id.starts_with("copy-"))
            .unwrap();
        let meta = &fill.extra["area"];
        let copied = meta["chart"].as_str().unwrap();
        assert_ne!(copied, id);
        let curve = meta["up"].as_str().unwrap();
        assert_ne!(curve, "original");
        change_source_signal(&mut ed, curve, |s| s.base = 1.5);
        ed.refit_chart_areas(copied);
        let integral = |chart: &str| {
            areas(&ed)
                .iter()
                .find(|a| a.extra["area"]["chart"] == chart)
                .unwrap()
                .extra["area"]["A"]
                .as_f64()
                .unwrap()
        };
        assert!((integral(&id) - 7.).abs() < 0.01);
        assert!((integral(copied) - 10.5).abs() < 0.01);
    }

    #[test]
    fn chart_intent_constant_fill_follows_axis_and_undo() {
        let (mut ed, id) = editor_with_chart();
        let axes = chart_axes(&ed, &id);
        assert!(ed.try_signal(&stroke_through(&axes, &[[0., 1.], [5., 1.]])));
        assert!(ed.try_signal(&zigzag(&axes, 0.2, 0.8, 0.2, 0.7)));
        let integral = |ed: &Editor| areas(ed)[0].extra["area"]["A"].as_f64().unwrap();
        let initial = integral(&ed);
        ed.sel = vec![id.clone()];
        let [x, y] = Editor::axis_ends(&axes)[0].1;
        let to = (x + 2. * axes.scale()[0]) as f32;
        assert!(ed.begin_signal_drag(Source::Stift, x as f32, y as f32));
        ed.move_signal_drag(Source::Stift, to, y as f32);
        ed.finish_signal_drag(Source::Stift, to, y as f32);
        assert!((integral(&ed) - 9.).abs() < 0.01, "{}", integral(&ed));
        ed.do_undo();
        assert_eq!(integral(&ed), initial);
    }

    #[test]
    fn inserting_a_coordinate_system_needs_no_dialog_and_no_digits() {
        let (ed, id) = editor_with_chart();
        assert!(ed.diagram.dialog.is_none() && ed.diagram.setup.is_none());
        let axes = chart_axes(&ed, &id);
        assert_eq!(axes.x_range(), (-1.0, 6.0));
        // Units are equally long on both axes.
        let [sx, sy] = axes.scale();
        assert!((sx - sy).abs() < 0.5, "{sx} {sy}");
    }

    #[test]
    fn a_drawn_pulse_becomes_a_signal_and_undo_gives_the_ink_back() {
        let (mut ed, id) = editor_with_chart();
        let axes = chart_axes(&ed, &id);
        let ink = stroke_through(&axes, &[[1.0, 0.0], [1.0, 1.0], [2.0, 1.0], [2.0, 0.0]]);
        let before = ed.elements().len();
        assert!(ed.try_signal(&ink));
        let Some(Element::Shape(s)) = ed.elements().last() else {
            panic!("a signal shape")
        };
        let sig = Signal::of(s).unwrap();
        assert_eq!(
            (sig.form, sig.t0, sig.width, sig.height),
            (Form::Rect, 1.0, 1.0, 1.0)
        );
        assert_eq!(ed.elements().len(), before + 1);
        ed.do_undo();
        assert!(
            matches!(ed.elements().last(), Some(Element::Stroke(_))),
            "the ink is back"
        );
        // A small label stays ink.
        let label = stroke_through(&axes, &[[3.0, 1.5], [3.2, 1.5]]);
        assert!(!ed.try_signal(&label));
    }

    #[test]
    fn dragging_the_width_handle_changes_the_pulse_in_one_undo_step() {
        let (mut ed, id) = editor_with_chart();
        let axes = chart_axes(&ed, &id);
        let ink = stroke_through(&axes, &[[1.0, 0.0], [1.0, 1.0], [2.0, 1.0], [2.0, 0.0]]);
        assert!(ed.try_signal(&ink));
        let sid = ed
            .elements()
            .last()
            .and_then(Element::id)
            .unwrap()
            .to_owned();
        ed.sel = vec![sid.clone()];
        let undo = ed.undo.len();
        // The falling edge at t = 2, half way up.
        let grip = axes.page([2.0, 0.5]);
        assert!(ed.begin_signal_drag(Source::Maus, grip[0] as f32, grip[1] as f32));
        let to = axes.page([3.1, 0.5]);
        assert!(ed.move_signal_drag(Source::Maus, to[0] as f32, to[1] as f32));
        assert!(ed.finish_signal_drag(Source::Maus, to[0] as f32, to[1] as f32));
        assert_eq!(ed.undo.len(), undo + 1);
        let sig = ed
            .elements()
            .iter()
            .find_map(|e| match e {
                Element::Shape(s) if s.id == sid => Signal::of(s),
                _ => None,
            })
            .unwrap();
        assert_eq!((sig.t0, sig.width), (1.0, 2.0));
        // Shift by grabbing the top of the pulse line.
        let top = axes.page([1.5, 1.0]);
        let mut ed2 = ed;
        let grab = axes.page([2.5, 1.0]);
        assert!(ed2.begin_signal_drag(Source::Maus, grab[0] as f32, grab[1] as f32));
        let to = axes.page([3.5, 1.0]);
        ed2.move_signal_drag(Source::Maus, to[0] as f32, to[1] as f32);
        ed2.finish_signal_drag(Source::Maus, to[0] as f32, to[1] as f32);
        let sig = ed2
            .elements()
            .iter()
            .find_map(|e| match e {
                Element::Shape(s) if s.id == sid => Signal::of(s),
                _ => None,
            })
            .unwrap();
        assert_eq!(sig.t0, 2.0, "{top:?}");
    }

    #[test]
    fn dragging_the_arrow_tip_lengthens_the_axis_and_keeps_the_signals_in_place() {
        let (mut ed, id) = editor_with_chart();
        let axes = chart_axes(&ed, &id);
        let ink = stroke_through(&axes, &[[1.0, 0.0], [1.0, 1.0], [2.0, 1.0], [2.0, 0.0]]);
        assert!(ed.try_signal(&ink));
        let before = ed.elements().last().cloned().unwrap();
        ed.sel = vec![id.clone()];
        let (_, tip) = Editor::axis_ends(&axes)
            .into_iter()
            .find(|(e, _)| *e == AxisEnd::XMax)
            .unwrap();
        assert!(ed.begin_signal_drag(Source::Maus, tip[0] as f32, tip[1] as f32));
        let [sx, _] = axes.scale();
        let to = [tip[0] + 2.0 * sx, tip[1]];
        ed.move_signal_drag(Source::Maus, to[0] as f32, to[1] as f32);
        ed.finish_signal_drag(Source::Maus, to[0] as f32, to[1] as f32);
        let after = chart_axes(&ed, &id);
        assert_eq!(after.x_range(), (-1.0, 8.0));
        assert!(
            (after.scale()[0] - sx).abs() < 1e-6,
            "a unit keeps its length"
        );
        let Some(Element::Shape(now)) = ed.elements().last() else {
            panic!()
        };
        let Element::Shape(old) = &before else {
            panic!()
        };
        assert_eq!(now.p, old.p, "the pulse stays where it is");
    }

    #[test]
    fn an_axis_end_in_focus_is_dragged_without_selecting_first() {
        let (mut ed, id) = editor_with_chart();
        ed.sel.clear();
        let axes = chart_axes(&ed, &id);
        let (_, tip) = Editor::axis_ends(&axes)
            .into_iter()
            .find(|(e, _)| *e == AxisEnd::YMax)
            .unwrap();
        assert!(ed.begin_signal_drag(Source::Stift, tip[0] as f32, tip[1] as f32));
        let [_, sy] = axes.scale();
        let to = [tip[0], tip[1] - 1.1 * sy];
        ed.move_signal_drag(Source::Stift, to[0] as f32, to[1] as f32);
        ed.finish_signal_drag(Source::Stift, to[0] as f32, to[1] as f32);
        assert_eq!(chart_axes(&ed, &id).y_range(), (-1.0, 3.0));
        assert!(ed.sel.is_empty(), "nothing had to be selected");
        // A press inside the chart away from handles draws (and shows the helper lines).
        let inside = axes.page([3.0, 1.0]);
        assert!(!ed.begin_signal_drag(Source::Stift, inside[0] as f32, inside[1] as f32));
        assert_eq!(ed.signal.drawing_in.as_deref(), Some(id.as_str()));
    }

    /// Page position of a chart handle (`chart_grips`) at the editor's zoom.
    fn grip_point(ed: &Editor, axes: &Axes, grip: ChartGrip) -> [f64; 2] {
        chart_grips::grips(axes, 1.0 / f64::from(ed.zoom.max(0.05)))
            .into_iter()
            .find(|(g, _)| *g == grip)
            .map(|(_, p)| p)
            .unwrap()
    }

    #[test]
    fn the_move_handle_drags_an_unselected_chart_with_its_signals() {
        let (mut ed, id) = editor_with_chart();
        let axes = chart_axes(&ed, &id);
        let ink = stroke_through(&axes, &[[1.0, 0.0], [1.0, 1.0], [2.0, 1.0], [2.0, 0.0]]);
        assert!(ed.try_signal(&ink));
        ed.sel.clear();
        let before = chart_axes(&ed, &id).geo().clone();
        let p = grip_point(&ed, &axes, ChartGrip::Move);
        assert!(ed.begin_signal_drag(Source::Stift, p[0] as f32, p[1] as f32));
        assert_eq!(
            ed.sel,
            vec![id.clone()],
            "grabbing the handle selects the chart"
        );
        assert!(ed.drag_sel.is_some(), "and moves it");
        let to = [p[0] + 40.0, p[1] + 25.0];
        ed.move_selection_drag(to[0] as f32, to[1] as f32);
        ed.finish_selection_drag(to[0] as f32, to[1] as f32);
        let after = chart_axes(&ed, &id);
        assert!(
            (after.geo().x - before.x - 40.0).abs() < 1.0,
            "{} → {}",
            before.x,
            after.geo().x
        );
        assert!((after.geo().y - before.y - 25.0).abs() < 1.0);
        // The pulse came along: still between t = 1 and 2 on the moved axes.
        let pulse = ed
            .elements()
            .iter()
            .find_map(|e| match e {
                Element::Shape(s) if s.k == signal::KIND => Signal::of(s),
                _ => None,
            })
            .unwrap();
        assert_eq!((pulse.t0, pulse.width), (1.0, 1.0));
    }

    fn signal_of(ed: &Editor, id: &str) -> Signal {
        ed.elements()
            .iter()
            .find_map(|e| match e {
                Element::Shape(s) if s.id == id => Signal::of(s),
                _ => None,
            })
            .unwrap()
    }

    /// User feedback 2026-12-18: "first the whole, then the part". A tap on a curve of a chart that is not selected
    /// picks the chart; once the chart (or one of its curves) is selected, a tap on a curve picks that curve; the axis
    /// goes back to the chart.
    #[test]
    fn a_tap_picks_the_whole_chart_first_and_the_curve_second() {
        let (mut ed, id) = editor_with_chart();
        let axes = chart_axes(&ed, &id);
        let ink = stroke_through(&axes, &[[1.0, 0.0], [1.0, 1.0], [2.0, 1.0], [2.0, 0.0]]);
        assert!(ed.try_signal(&ink));
        let sid = ed
            .elements()
            .last()
            .and_then(Element::id)
            .unwrap()
            .to_owned();
        ed.sel.clear();
        let on = axes.page([1.5, 1.0]);
        assert_eq!(
            ed.signal_tap_target(on[0], on[1]),
            Some(id.clone()),
            "first the chart"
        );
        ed.sel = vec![id.clone()];
        assert_eq!(
            ed.signal_tap_target(on[0], on[1]),
            Some(sid.clone()),
            "then the curve"
        );
        ed.sel = vec![sid.clone()];
        let axis = axes.page([4.5, 0.0]);
        assert_eq!(
            ed.signal_tap_target(axis[0], axis[1]),
            Some(id.clone()),
            "the axis: the chart again"
        );
        // Something else selected (another object): a curve tap starts with its chart again.
        ed.sel = vec!["elsewhere".into()];
        assert_eq!(ed.signal_tap_target(on[0], on[1]), Some(id));
    }

    /// Mouse (and finger with a selection): pressing on a curve that is not the selected one and dragging moves the
    /// whole chart with everything in it, never the curve alone; a tap without moving picks the curve.
    #[test]
    fn dragging_on_a_curve_that_is_not_selected_moves_the_whole_chart() {
        let (mut ed, id) = editor_with_chart();
        ed.zoom = 1.0;
        let axes = chart_axes(&ed, &id);
        let ink = stroke_through(&axes, &[[1.0, 0.0], [1.0, 1.0], [2.0, 1.0], [2.0, 0.0]]);
        assert!(ed.try_signal(&ink));
        let sid = ed
            .elements()
            .last()
            .and_then(Element::id)
            .unwrap()
            .to_owned();
        for selected in [vec![], vec![id.clone()]] {
            ed.sel.clone_from(&selected);
            let before = chart_axes(&ed, &id).geo().clone();
            let on = chart_axes(&ed, &id).page([1.5, 1.0]);
            let to = [on[0] + 40.0, on[1] + 30.0];
            let (a, b) = (
                egui::pos2(on[0] as f32, on[1] as f32),
                egui::pos2(to[0] as f32, to[1] as f32),
            );
            assert!(ed.start_object_touch(Source::Maus, a, a.x, a.y, 1.0, 0));
            assert!(ed.move_object_touch(Source::Maus, b, b.x, b.y));
            assert!(ed.finish_object_touch(Source::Maus, b, b.x, b.y));
            let after = chart_axes(&ed, &id);
            assert!(
                (after.geo().x - before.x - 40.0).abs() < 6.0
                    && (after.geo().y - before.y - 30.0).abs() < 6.0,
                "selected {selected:?}: the chart moved ({}, {}) → ({}, {})",
                before.x,
                before.y,
                after.geo().x,
                after.geo().y
            );
            let pulse = signal_of(&ed, &sid);
            assert_eq!(
                (pulse.t0, pulse.width, pulse.height),
                (1.0, 1.0, 1.0),
                "the curve kept its place"
            );
        }
        // A tap without moving on the curve of the selected chart picks the curve.
        ed.sel = vec![id.clone()];
        let on = chart_axes(&ed, &id).page([1.5, 1.0]);
        let a = egui::pos2(on[0] as f32, on[1] as f32);
        assert!(ed.start_object_touch(Source::Maus, a, a.x, a.y, 1.0, 0));
        assert!(ed.finish_object_touch(Source::Maus, a, a.x, a.y));
        assert_eq!(ed.sel, vec![sid]);
    }

    /// With a curve selected, the chart's size handle still resizes the chart even when the curve runs right past
    /// it (user feedback 2026-12-18: "I wanted to enlarge the coordinate system but dragged the function").
    #[test]
    fn with_a_curve_selected_the_size_handle_still_resizes_the_chart() {
        let (mut ed, id) = editor_with_chart();
        let axes = chart_axes(&ed, &id);
        let (_, x1) = axes.x_range();
        let (y0, _) = axes.y_range();
        // Flat along the bottom of the axes, into the bottom right corner.
        let sig = Signal {
            base: y0,
            ..pulse(Form::Step, 0.0, 1.0)
        };
        let sig = Signal {
            t0: x1 + 5.0,
            ..sig
        };
        let sid = put_signal(&mut ed, &axes, sig, "bottom", 0);
        ed.sel = vec![sid.clone()];
        let shape = ed
            .elements()
            .iter()
            .find_map(|e| match e {
                Element::Shape(s) if s.id == sid => Some(s.clone()),
                _ => None,
            })
            .unwrap();
        // Zoomed out far enough, the curve lies within the pen's reach of the size handle.
        let zoom = [1.0f32, 0.5, 0.3, 0.2, 0.15, 0.12, 0.1, 0.08]
            .into_iter()
            .find(|&z| {
                ed.zoom = z;
                let g = grip_point(&ed, &axes, ChartGrip::Resize);
                signal::hit_near(&shape, &axes, g, REACH_PEN / f64::from(z), None, 0.).is_some()
            })
            .expect("some zoom puts the curve next to the size handle");
        ed.zoom = zoom;
        let (w, h) = (axes.geo().w, axes.geo().h);
        let p = grip_point(&ed, &axes, ChartGrip::Resize);
        assert!(ed.begin_signal_drag(Source::Stift, p[0] as f32, p[1] as f32));
        assert!(ed.signal.drag.is_none(), "the curve is not dragged");
        assert_eq!(
            ed.sel,
            vec![id.clone()],
            "the chart is selected for resizing"
        );
        let to = [p[0] + w * 0.25, p[1] + h * 0.25];
        assert!(ed.move_sel_scale(to[0] as f32, to[1] as f32));
        assert!(ed.finish_sel_scale(to[0] as f32, to[1] as f32));
        let after = chart_axes(&ed, &id);
        assert!(
            after.geo().w > w * 1.15 && after.geo().h > h * 1.15,
            "{w}×{h} → {}×{}",
            after.geo().w,
            after.geo().h
        );
        assert_eq!(signal_of(&ed, &sid).base, y0, "the curve kept its values");
    }

    #[test]
    fn the_size_handle_stretches_width_and_height_on_their_own() {
        let (mut ed, id) = editor_with_chart();
        ed.sel.clear();
        let axes = chart_axes(&ed, &id);
        let (w, h) = (axes.geo().w, axes.geo().h);
        let p = grip_point(&ed, &axes, ChartGrip::Resize);
        assert!(ed.begin_signal_drag(Source::Stift, p[0] as f32, p[1] as f32));
        assert_eq!(ed.sel, vec![id.clone()]);
        let to = [p[0] + w * 0.5, p[1]];
        assert!(ed.move_sel_scale(to[0] as f32, to[1] as f32));
        assert!(ed.finish_sel_scale(to[0] as f32, to[1] as f32));
        let after = chart_axes(&ed, &id);
        assert!(
            (after.geo().w - w * 1.5).abs() < 2.0,
            "{w} → {}",
            after.geo().w
        );
        assert!(
            (after.geo().h - h).abs() < 1.0,
            "only wider: {h} → {}",
            after.geo().h
        );
        assert_eq!(
            after.x_range(),
            axes.x_range(),
            "the axes keep their ranges"
        );
        // Never smaller than the smallest chart.
        let p = grip_point(&ed, &after, ChartGrip::Resize);
        assert!(ed.begin_signal_drag(Source::Stift, p[0] as f32, p[1] as f32));
        let far = [after.geo().x - 500.0, after.geo().y - 500.0];
        ed.move_sel_scale(far[0] as f32, far[1] as f32);
        ed.finish_sel_scale(far[0] as f32, far[1] as f32);
        let small = chart_axes(&ed, &id);
        assert!(small.geo().w >= CHART_MIN_W - 1.0 && small.geo().h >= CHART_MIN_H - 1.0);
    }

    #[test]
    fn the_pen_grabs_the_arrow_short_of_its_tip_and_pulls_half_steps() {
        let (mut ed, id) = editor_with_chart();
        ed.sel.clear();
        ed.zoom = 1.0;
        let axes = chart_axes(&ed, &id);
        let (_, tip) = Editor::axis_ends(&axes)
            .into_iter()
            .find(|(e, _)| *e == AxisEnd::XMax)
            .unwrap();
        // 14 points before the tip, a little off the line: still the arrow end, not a stroke.
        let press = [tip[0] - 14.0, tip[1] + 4.0];
        assert!(ed.begin_signal_drag(Source::Stift, press[0] as f32, press[1] as f32));
        let [sx, _] = axes.scale();
        assert!(sx >= 40.0, "a step is roomy at 100 %: {sx}");
        let to = [press[0] + 0.6 * sx, press[1]];
        ed.move_signal_drag(Source::Stift, to[0] as f32, to[1] as f32);
        ed.finish_signal_drag(Source::Stift, to[0] as f32, to[1] as f32);
        assert_eq!(chart_axes(&ed, &id).x_range(), (-1.0, 6.5));
    }

    #[test]
    fn the_height_handle_of_a_signal_in_focus_is_grabbed_directly() {
        let (mut ed, id) = editor_with_chart();
        let axes = chart_axes(&ed, &id);
        let ink = stroke_through(&axes, &[[2.0, 0.0], [2.0, 1.0]]);
        assert!(ed.try_signal(&ink));
        ed.sel.clear();
        let tip = axes.page([2.0, 1.0]);
        assert!(ed.begin_signal_drag(Source::Stift, tip[0] as f32, tip[1] as f32));
        let to = axes.page([2.0, 2.0]);
        ed.move_signal_drag(Source::Stift, to[0] as f32, to[1] as f32);
        ed.finish_signal_drag(Source::Stift, to[0] as f32, to[1] as f32);
        let Some(Element::Shape(s)) = ed.elements().last() else {
            panic!()
        };
        assert_eq!(Signal::of(s).unwrap().height, 2.0);
    }

    #[test]
    fn drawing_over_a_signal_in_the_same_color_replaces_it() {
        let (mut ed, id) = editor_with_chart();
        let axes = chart_axes(&ed, &id);
        let first = stroke_through(&axes, &[[1.0, 0.0], [1.0, 1.0], [2.0, 1.0], [2.0, 0.0]]);
        assert!(ed.try_signal(&first));
        let again = stroke_through(&axes, &[[0.5, 0.0], [0.5, 1.5], [2.5, 1.5], [2.5, 0.0]]);
        assert!(ed.try_signal(&again));
        let signals: Vec<Signal> = ed
            .elements()
            .iter()
            .filter_map(|e| match e {
                Element::Shape(s) => Signal::of(s),
                _ => None,
            })
            .collect();
        assert_eq!(signals.len(), 1, "{signals:?}");
        assert_eq!(
            (signals[0].t0, signals[0].width, signals[0].height),
            (0.5, 2.0, 1.5)
        );
        // A Dirac drawn into the pulse is added, not a replacement.
        let dirac = stroke_through(&axes, &[[4.0, 0.0], [4.0, 1.0]]);
        assert!(ed.try_signal(&dirac));
        // Its head drawn again as a small stroke is taken in.
        let head = stroke_through(&axes, &[[3.92, 0.9], [4.0, 1.0], [4.08, 0.9]]);
        let before = ed.elements().len();
        assert!(ed.try_signal(&head));
        assert_eq!(ed.elements().len(), before);
    }

    #[test]
    fn typed_axes_keep_the_signal_values() {
        let (mut ed, id) = editor_with_chart();
        let axes = chart_axes(&ed, &id);
        let ink = stroke_through(&axes, &[[1.0, 0.0], [1.0, 1.0], [2.0, 1.0], [2.0, 0.0]]);
        assert!(ed.try_signal(&ink));
        let mut spec = axes.geo().spec.clone();
        spec.x.max = 10.0;
        ed.change_diagram(&id, &spec);
        let after = chart_axes(&ed, &id);
        let Some(Element::Shape(s)) = ed.elements().last() else {
            panic!()
        };
        let sig = Signal::of(s).unwrap();
        assert_eq!((sig.t0, sig.width), (1.0, 1.0));
        assert_eq!(s.p, sig.polyline(&after), "redrawn on the new axes");
    }

    #[test]
    fn a_pen_tap_on_a_signal_finds_it() {
        let (mut ed, id) = editor_with_chart();
        let axes = chart_axes(&ed, &id);
        let ink = stroke_through(&axes, &[[1.0, 0.0], [1.0, 1.0], [2.0, 1.0], [2.0, 0.0]]);
        assert!(ed.try_signal(&ink));
        let sid = ed
            .elements()
            .last()
            .and_then(Element::id)
            .unwrap()
            .to_owned();
        let on = axes.page([1.5, 1.0]);
        assert_eq!(ed.signal_tap_target(on[0], on[1]), Some(sid));
        let axis = axes.page([4.5, 0.0]);
        assert_eq!(ed.signal_tap_target(axis[0], axis[1]), Some(id));
        let away = axes.page([4.5, 1.5]);
        assert_eq!(ed.signal_tap_target(away[0], away[1]), None);
    }

    #[test]
    fn a_free_wave_moves_into_a_coordinate_system_in_place() {
        let mut ed = editor_pages(1, Tool::Pen("BALLPOINT"));
        let wave = kritzel_core::shapes::shape_from_drag(
            "SINE",
            (100.0, 200.0),
            (400.0, 260.0),
            "w",
            "BALLPOINT",
            -16777216,
            2.0,
        )
        .unwrap();
        let before = geom::element_bounds(&wave).unwrap();
        ed.elements_mut().push(wave);
        ed.sel = vec!["w".into()];
        ed.wave_to_chart(Kind::Time, signal_domain::WaveAxis::Plain);
        let charts = ed.page_charts();
        assert_eq!(charts.len(), 1);
        let Some(Element::Shape(s)) = ed.elements().iter().find(|e| e.id() == Some("w")) else {
            panic!()
        };
        let sig = Signal::of(s).unwrap();
        assert_eq!(
            (sig.form, sig.period, sig.height),
            (Form::Sine, Some(2.0), 1.0)
        );
        let after = geom::element_bounds(&Element::Shape(s.clone())).unwrap();
        // The wave stays the piece that was drawn; longer axes would show more periods.
        assert!(sig.fills_axis());
        assert!((charts[0].page([0., 0.])[0] - before.l).abs() < 2.);
        assert!(
            (after.l - before.l).abs() < 2.0
                && (after.r - before.r).abs() < 2.0
                && (after.t - before.t).abs() < 2.0,
            "{before:?} {after:?}"
        );
    }

    /// The wave's axis is asked for (user feedback 2026-12-18): over ωt the same wave is sin(ωt) with ticks in π/2,
    /// as y(x) it is a function with x in π; the curve stays where it was drawn.
    #[test]
    fn a_free_wave_becomes_a_time_signal_over_omega_t_or_a_function_of_x() {
        for (kind, axis, x_name) in [
            (Kind::Time, signal_domain::WaveAxis::Angle, "ωt"),
            (Kind::Function, signal_domain::WaveAxis::Angle, "x"),
            (Kind::Time, signal_domain::WaveAxis::Mains, "t/ms"),
        ] {
            let mut ed = editor_pages(1, Tool::Pen("BALLPOINT"));
            let wave = kritzel_core::shapes::shape_from_drag(
                "SINE",
                (100.0, 200.0),
                (400.0, 260.0),
                "w",
                "BALLPOINT",
                -16777216,
                2.0,
            )
            .unwrap();
            let before = geom::element_bounds(&wave).unwrap();
            ed.elements_mut().push(wave);
            ed.sel = vec!["w".into()];
            ed.wave_to_chart(kind, axis);
            let charts = ed.page_charts();
            assert_eq!(charts.len(), 1);
            let spec = &charts[0].geo().spec;
            assert_eq!(spec.x_name, x_name);
            assert_eq!(Kind::of(spec), kind, "{x_name}");
            let Some(Element::Shape(s)) = ed.elements().iter().find(|e| e.id() == Some("w")) else {
                panic!()
            };
            let sig = Signal::of(s).unwrap();
            let period = if axis == signal_domain::WaveAxis::Mains {
                20.0
            } else {
                std::f64::consts::TAU
            };
            assert!(
                (sig.period.unwrap() - period).abs() < 1e-5,
                "{:?}",
                sig.period
            );
            let after = geom::element_bounds(&Element::Shape(s.clone())).unwrap();
            assert!(
                (after.t - before.t).abs() < 2.0
                    && after.l < before.l + 2.0
                    && after.r > before.r - 2.0,
                "{x_name}: {before:?} {after:?}"
            );
        }
    }

    /// A hand-drawn stroke through axis points: a little wobble like a real hand.
    fn hand_stroke(axes: &Axes, corners: &[[f64; 2]], id: &str, color: i64) -> Element {
        let mut p = Vec::new();
        let mut n = 0.0f64;
        for w in corners.windows(2) {
            let (a, b) = (axes.page(w[0]), axes.page(w[1]));
            let len = (b[0] - a[0]).hypot(b[1] - a[1]);
            let steps = (len / 2.5).ceil().max(2.0) as usize;
            for i in 0..steps {
                let u = i as f64 / steps as f64;
                n += 1.0;
                let j = 1.1 * (n * 0.9).sin() + 0.6 * (n * 0.23).cos();
                p.extend([
                    a[0] + u * (b[0] - a[0]) + 0.4 * j,
                    a[1] + u * (b[1] - a[1]) + j,
                    0.5,
                ]);
            }
        }
        let last = axes.page(corners[corners.len() - 1]);
        p.extend([last[0], last[1], 0.5]);
        Element::Stroke(kritzel_core::model::Stroke {
            id: id.into(),
            pen: "BALLPOINT".into(),
            c: color,
            w: 2.2,
            p,
            d: None,
            extra: Default::default(),
        })
    }

    pub(super) fn hand_curve(
        axes: &Axes,
        f: impl Fn(f64) -> f64,
        from: f64,
        to: f64,
        id: &str,
        color: i64,
    ) -> Element {
        let corners: Vec<[f64; 2]> = (0..=120)
            .map(|i| {
                let t = from + (to - from) * f64::from(i) / 120.0;
                [t, f(t)]
            })
            .collect();
        hand_stroke(axes, &corners, id, color)
    }

    fn text(id: &str, text: &str, x: f64, y: f64, size: f64) -> Element {
        serde_json::from_value(serde_json::json!(
            {"t":"x","id":id,"text":text,"x":x,"y":y,"size":size,"c":-12303292}
        ))
        .unwrap()
    }

    #[test]
    fn the_pen_reaches_both_arrow_tips_even_when_zoomed_and_unselected() {
        let (mut ed, id) = editor_with_chart();
        ed.sel.clear();
        ed.zoom = 8.;
        for i in [0, 2] {
            let a = chart_axes(&ed, &id);
            let [x, y] = Editor::axis_ends(&a)[i].1;
            let [sx, sy] = a.scale();
            let pen = Source::Stift;
            assert!(ed.begin_signal_drag(pen, x as f32, y as f32));
            assert_eq!(ed.grip_source(), Some(pen));
            ed.move_signal_drag(Source::Touch, 0., 0.);
            let (u, v) = if i == 0 { (x + sx, y) } else { (x, y - sy) };
            ed.finish_signal_drag(pen, u as f32, v as f32);
            let next = chart_axes(&ed, &id);
            if i == 0 {
                assert_eq!(next.x_range().1, 7.);
            } else {
                assert_eq!(next.y_range().1, 3.);
            }
            assert_eq!(ed.elements().len(), 1);
        }
    }

    #[test]
    fn nearest_line_wins_under_a_selected_chart_and_blank_space_stays_writable() {
        let (mut ed, id) = editor_with_chart();
        let a = chart_axes(&ed, &id);
        let p = a.page([1., 1.]);
        assert!(!ed.start_selection_drag(Source::Stift, p[0] as f32, p[1] as f32, ed.zoom));
        for (key, base) in [("near", 0.), ("far", 0.1)] {
            let sig = Signal {
                base,
                ..Signal::new(Form::Step, 0., 1.)
            };
            ed.elements_mut().insert(
                0,
                Element::Shape(sig.shape(&a, key.into(), "BALLPOINT", 0, 2.)),
            );
        }
        ed.invalidate_shapes();
        assert_eq!(ed.signal_tap_target(p[0], p[1]).as_deref(), Some("near"));
        let free = a.page([3., 1.8]);
        assert!(ed.signal_tap_target(free[0], free[1]).is_none());
        assert!(
            ed.query_scene()
                .touch_object(free[0], free[1], 5.)
                .is_none()
        );
    }

    #[test]
    fn tapping_a_later_replica_does_not_quantize_or_shift_it() {
        let (mut ed, id) = editor_with_chart();
        let a = chart_axes(&ed, &id);
        let sig = Signal {
            height: 1.13,
            ..Signal::new(Form::Sine, 0., 1.)
        };
        let shape = sig.shape(&a, "s".into(), "BALLPOINT", 0, 2.);
        ed.elements_mut().push(Element::Shape(shape.clone()));
        ed.sel = vec![shape.id.clone()];
        ed.invalidate_shapes();
        ed.zoom = 2.;
        let p = a.page([4.5, 1.13]);
        let steps = ed.undo.len();
        assert!(ed.begin_signal_drag(Source::Stift, p[0] as f32, p[1] as f32));
        ed.finish_signal_drag(Source::Stift, p[0] as f32 + 1., p[1] as f32 + 1.);
        assert_eq!(ed.undo.len(), steps);
        assert_eq!(ed.selected_signal().unwrap().0, shape);
        assert!((ed.contact("s").unwrap() - 4.5).abs() < 0.01);
        assert!(ed.begin_signal_drag(Source::Stift, p[0] as f32, p[1] as f32));
        let target = a.page([4.5, 1.5]);
        ed.finish_signal_drag(Source::Stift, target[0] as f32, target[1] as f32);
        assert_eq!(ed.selected_signal().unwrap().1.height, 1.5);
        assert_eq!(ed.undo.len(), steps + 1);
    }

    #[test]
    fn a_held_or_inserted_sine_uses_existing_axes_even_with_suggestions_off() {
        let (mut ed, id) = editor_with_chart();
        ed.chart_suggestions = false;
        let axes = chart_axes(&ed, &id);
        let [x, y] = axes.page([0., 1.]);
        let [u, v] = axes.page([4., -1.]);
        let wave = kritzel_core::shapes::shape_from_drag(
            "SINE",
            (x, y),
            (u, v),
            "wave",
            "BALLPOINT",
            -1,
            2.,
        )
        .unwrap();
        ed.append_element(wave.clone());
        assert!(ed.after_sketch(100));
        ed.sel = vec!["wave".into()];
        let (_, s, _) = ed.selected_signal().unwrap();
        assert_eq!(s.form, Form::Sine);
        assert!(s.fills_axis());
        assert!((s.period.unwrap() - 2.).abs() < 0.01);
        assert_eq!(ed.page_charts().len(), 1);
        ed.do_undo();
        assert_eq!(ed.elements().last(), Some(&wave));
    }

    #[test]
    fn sketch_suggestions_are_timed_opt_in_edits_and_undo_restores_the_source() {
        let (chart, id) = editor_with_chart();
        let axes = chart_axes(&chart, &id);
        let mut ed = editor_pages(1, Tool::Pen("BALLPOINT"));
        ed.zoom = 1.;
        let pulse = stroke_through(
            &axes,
            &[[-1., 0.], [0., 0.], [0., 1.], [2., 1.], [2., 0.], [4., 0.]],
        );
        ed.append_element(pulse.clone());
        ed.chart_suggestions = false;
        assert!(!ed.after_sketch(100));
        ed.chart_suggestions = true;
        assert!(ed.after_sketch(100));
        assert!(ed.valid_chart_offer(100 + OFFER_MS - 1));
        ed.accept_chart_offer(
            100 + OFFER_MS,
            signal_domain::Reading::new(Kind::Time, None),
        );
        assert_eq!(ed.elements(), std::slice::from_ref(&pulse));
        assert!(ed.after_sketch(5000));
        ed.accept_chart_offer(5500, signal_domain::Reading::new(Kind::Time, None));
        assert_eq!(ed.selected_signal().unwrap().1.form, Form::Rect);
        ed.do_undo();
        assert_eq!(ed.elements(), &[pulse]);
        ed.do_undo();
        let wave = hand_curve(
            &axes,
            |x| (x * std::f64::consts::PI).sin(),
            0.,
            4.,
            "wave",
            -1,
        );
        ed.append_element(wave);
        assert!(ed.after_sketch(10000));
        ed.accept_chart_offer(10050, signal_domain::Reading::new(Kind::Time, None));
        let (_, s, axes) = ed.selected_signal().unwrap();
        assert_eq!(s.form, Form::Sine);
        assert!(s.fills_axis());
        let [x, y] = Editor::axis_ends(&axes)[0].1;
        assert!(ed.begin_signal_drag(Source::Stift, x as f32, y as f32));
        ed.finish_signal_drag(Source::Stift, (x + 2. * axes.scale()[0]) as f32, y as f32);
        let (shape, after, grown) = ed.selected_signal().unwrap();
        assert!(grown.x_range().1 > axes.x_range().1);
        assert_eq!(after.period, s.period);
        assert!(
            (grown.axis(*shape.p.last_chunk::<2>().unwrap())[0] - grown.x_range().1).abs() < 1e-6
        );
    }

    #[test]
    fn a_held_pulse_converts_as_one_and_restore_bypasses_recognition() {
        let (mut chart, id) = editor_with_chart();
        let axes = chart_axes(&chart, &id);
        let corners = [[-1., 0.], [0., 0.], [0., 1.], [2., 1.], [2., 0.], [4., 0.]];
        let Element::Stroke(ink) = stroke_through(&axes, &corners) else {
            unreachable!()
        };
        let mut ed = editor_pages(1, Tool::Pen("BALLPOINT"));
        ed.zoom = 1.;
        for ab in corners.windows(2) {
            let [x, y] = axes.page(ab[0]);
            let [u, v] = axes.page(ab[1]);
            ed.held_shapes.push(
                kritzel_core::shapes::shape_from_drag(
                    "LINE",
                    (x, y),
                    (u, v),
                    "",
                    "BALLPOINT",
                    -1,
                    2.,
                )
                .unwrap(),
            );
        }
        ed.commit_held_shapes(ink.p.clone(), 100);
        assert_eq!(ed.elements().len(), 5);
        assert!(ed.after_sketch(100));
        ed.accept_chart_offer(300, signal_domain::Reading::new(Kind::Time, None));
        assert_eq!(ed.elements().len(), 2);
        assert_eq!(ed.selected_signal().unwrap().1.form, Form::Rect);
        ed.do_undo();
        assert_eq!(ed.elements().len(), 5);
        chart.append_element(ed.elements()[0].clone());
        chart.offer_ink(ink.p);
        chart.restore_ink();
        assert!(matches!(
            chart.elements(),
            [Element::Diagram(_), Element::Stroke(_)]
        ));
    }

    #[test]
    fn two_crossing_lines_create_one_reversible_system() {
        let mut ed = editor_pages(1, Tool::Pen("BALLPOINT"));
        ed.zoom = 1.;
        for (id, a, b) in [
            ("h", (50., 140.), (300., 140.)),
            ("v", (140., 60.), (140., 260.)),
        ] {
            ed.append_element(
                kritzel_core::shapes::shape_from_drag("LINE", a, b, id, "BALLPOINT", -1, 2.)
                    .unwrap(),
            );
        }
        assert!(ed.after_sketch(100));
        ed.accept_chart_offer(300, signal_domain::Reading::new(Kind::Time, None));
        assert!(matches!(ed.elements(), [Element::Diagram(_)]));
        ed.do_undo();
        assert_eq!(ed.elements().len(), 2);
    }

    pub(super) fn ink_through(id: &str, pts: &[[f64; 2]]) -> Element {
        Element::Stroke(kritzel_core::model::Stroke {
            id: id.into(),
            pen: "BALLPOINT".into(),
            c: -16777216,
            w: 2.0,
            p: pts.iter().flat_map(|q| [q[0], q[1], 0.5]).collect(),
            d: None,
            extra: Default::default(),
        })
    }

    fn straight(a: [f64; 2], b: [f64; 2], n: usize) -> Vec<[f64; 2]> {
        (0..=n)
            .map(|i| {
                let u = i as f64 / n as f64;
                [a[0] + u * (b[0] - a[0]), a[1] + u * (b[1] - a[1])]
            })
            .collect()
    }

    /// User test 2026-12-19, "always what the user means": a word written into a chart, and the textbook lines from
    /// the axes to a curve, stay handwriting; they do not become signals.
    #[test]
    fn words_and_helper_lines_in_a_chart_stay_handwriting() {
        let (mut ed, id) = editor_with_chart();
        ed.zoom = 1.0;
        let axes = chart_axes(&ed, &id);
        let sine = hand_curve(
            &axes,
            |t| (std::f64::consts::PI * t / 2.0).sin(),
            0.0,
            6.0,
            "sine",
            -16777216,
        );
        assert!(ed.try_signal(&sine), "the sine is a signal");
        let o = axes.page([1.0, 0.6]);
        let word: Vec<[f64; 2]> = (0..=200)
            .map(|i| {
                let u = f64::from(i) / 200.0;
                [
                    o[0] + 110.0 * u,
                    o[1] - 9.0 * (u * 7.0 * std::f64::consts::TAU).sin().abs(),
                ]
            })
            .collect();
        assert!(!ed.try_signal(&ink_through("word", &word)), "a word");
        let (foot, peak, side) = (
            axes.page([1.0, 0.0]),
            axes.page([1.0, 1.0]),
            axes.page([0.0, 1.0]),
        );
        assert!(
            !ed.try_signal(&ink_through("v", &straight(foot, peak, 30))),
            "to t₁"
        );
        assert!(
            !ed.try_signal(&ink_through("h", &straight(side, peak, 30))),
            "to the amplitude"
        );
        // An impulse drawn beside the curve is still one.
        let (a, b) = (axes.page([5.0, 0.0]), axes.page([5.0, 1.5]));
        assert!(
            ed.try_signal(&ink_through("d", &straight(a, b, 30))),
            "an impulse"
        );
    }

    /// User test 2026-12-19: a curve drawn on past the arrow tip stayed ink. Now the axis grows as if its tip had been
    /// dragged, in one undo step that gives the ink back.
    #[test]
    fn a_curve_drawn_past_the_arrow_grows_the_axis() {
        let (mut ed, id) = editor_with_chart();
        ed.zoom = 1.0;
        let axes = chart_axes(&ed, &id);
        let long = hand_curve(
            &axes,
            |t| 0.5 * (std::f64::consts::PI * t).sin(),
            0.0,
            8.0,
            "long",
            -65536,
        );
        assert!(ed.try_signal(&long));
        let after = chart_axes(&ed, &id);
        assert_eq!(after.x_range(), (-1.0, 8.0));
        assert!(
            (after.scale()[0] - axes.scale()[0]).abs() < 1e-6,
            "a unit keeps its length"
        );
        assert_eq!(
            after.page([0.0, 0.0]),
            axes.page([0.0, 0.0]),
            "the axes stay in place"
        );
        let Some(Element::Shape(sine)) = ed.elements().last() else {
            panic!("a signal")
        };
        assert_eq!(Signal::of(sine).map(|s| s.form), Some(Form::Sine));
        ed.do_undo();
        assert_eq!(chart_axes(&ed, &id).x_range(), (-1.0, 6.0));
        assert!(
            matches!(ed.elements().last(), Some(Element::Stroke(_))),
            "the ink is back"
        );
        // An arrow drawn into the chart from outside is a note: no growing, no signal.
        ed.do_undo();
        let tip = axes.page([3.0, 1.0]);
        let arrow = ink_through("note", &straight([tip[0] + 260.0, tip[1] - 30.0], tip, 40));
        assert!(!ed.try_signal(&arrow));
        assert_eq!(chart_axes(&ed, &id).x_range(), (-1.0, 6.0));
    }

    /// User test 2026-12-19: an axis name written by hand at the arrow tip stayed behind when the axis was made
    /// longer, and was left out when the chart was moved.
    #[test]
    fn axis_names_written_at_the_tips_go_with_the_tips() {
        let (mut ed, id) = editor_with_chart();
        ed.zoom = 1.0;
        let axes = chart_axes(&ed, &id);
        let (_, tip) = Editor::axis_ends(&axes)
            .into_iter()
            .find(|(e, _)| *e == AxisEnd::XMax)
            .unwrap();
        // "t" just past the frame, right of the arrow tip.
        let t = [tip[0] + 18.0, tip[1] - 10.0];
        ed.append_element(ink_through(
            "name",
            &[
                t,
                [t[0] + 8.0, t[1]],
                [t[0] + 4.0, t[1] - 6.0],
                [t[0] + 4.0, t[1] + 9.0],
            ],
        ));
        let bounds = |ed: &Editor| {
            let e = ed
                .elements()
                .iter()
                .find(|e| e.id() == Some("name"))
                .unwrap();
            geom::element_bounds(e).unwrap()
        };
        let before = bounds(&ed);
        assert!(ed.begin_signal_drag(Source::Stift, tip[0] as f32, tip[1] as f32));
        let [sx, _] = axes.scale();
        let to = [tip[0] + 2.0 * sx, tip[1]];
        ed.move_signal_drag(Source::Stift, to[0] as f32, to[1] as f32);
        ed.finish_signal_drag(Source::Stift, to[0] as f32, to[1] as f32);
        assert_eq!(chart_axes(&ed, &id).x_range(), (-1.0, 8.0));
        let after = bounds(&ed);
        assert!(
            (after.l - before.l - 2.0 * sx).abs() < 0.5,
            "{} → {}",
            before.l,
            after.l
        );
        assert!((after.t - before.t).abs() < 0.5);
        // Moving and deleting the chart takes it along.
        ed.sel = vec![id.clone()];
        assert!(ed.sel_targets().contains("name"));
        ed.do_undo();
        assert!((bounds(&ed).l - before.l).abs() < 0.5, "undo puts it back");
    }

    /// User test 2026-12-19: hand-drawn axes with arrowheads, ticks and names as strokes of their own, then a wave:
    /// the offer stays through every stroke; accepting it takes the heads and ticks in, keeps the names as written
    /// (the chart leaves out its own) and makes the wave a signal, in one undo step.
    #[test]
    fn hand_drawn_axes_with_heads_ticks_and_names_become_one_chart() {
        let mut ed = editor_pages(1, Tool::Pen("BALLPOINT"));
        ed.zoom = 1.0;
        let tick = |id: &str, x: f64| ink_through(id, &[[x, 294.0], [x + 0.5, 300.0], [x, 306.0]]);
        let sine: Vec<[f64; 2]> = (0..=150)
            .map(|i| {
                let u = f64::from(i) / 150.0;
                [
                    160.0 + 250.0 * u,
                    300.0 - 45.0 * (u * 2.0 * std::f64::consts::TAU).sin(),
                ]
            })
            .collect();
        let drawn = [
            ink_through("h", &straight([120.0, 300.0], [430.0, 300.0], 60)),
            ink_through("hx", &[[418.0, 292.0], [430.0, 300.0], [418.0, 308.0]]),
            ink_through("v", &straight([150.0, 420.0], [150.0, 180.0], 60)),
            ink_through("hy", &[[142.0, 192.0], [150.0, 180.0], [158.0, 192.0]]),
            tick("t1", 200.0),
            tick("t2", 250.0),
            ink_through(
                "t",
                &[
                    [436.0, 312.0],
                    [444.0, 312.0],
                    [440.0, 306.0],
                    [440.0, 322.0],
                ],
            ),
            ink_through("wave", &sine),
        ];
        for (i, stroke) in drawn.iter().enumerate() {
            ed.append_element(stroke.clone());
            let offered = ed.after_sketch(100 + 300 * i as u64);
            // Nothing for the first axis and its head alone; from the second axis on the offer stays.
            assert_eq!(offered, i >= 2, "stroke {i}");
        }
        ed.accept_chart_offer(2500, signal_domain::Reading::new(Kind::Function, None));
        let [
            Element::Diagram(chart),
            Element::Shape(wave),
            Element::Stroke(name),
        ] = ed.elements()
        else {
            panic!("chart, signal, name: {} elements", ed.elements().len());
        };
        assert_eq!((wave.id.as_str(), name.id.as_str()), ("wave", "t"));
        let spec = Spec::from_map(&chart.s);
        assert!(
            spec.hide_x_name && !spec.hide_y_name,
            "the written t names the x axis"
        );
        assert!(
            (Axes::of(chart).unwrap().scale()[0] - 50.0).abs() < 0.5,
            "a tick is a step"
        );
        ed.do_undo();
        assert_eq!(ed.elements(), &drawn, "one undo gives back every stroke");
    }

    /// User test 2026-12-19: on a page full of writing a new coordinate system went far away. It goes beside the
    /// place asked for, without covering writing.
    #[test]
    fn a_new_coordinate_system_goes_beside_the_writing_not_on_it() {
        let mut ed = editor_pages(1, Tool::Pen("BALLPOINT"));
        ed.append_element(ink_through(
            "note",
            &straight([60.0, 120.0], [420.0, 150.0], 40),
        ));
        ed.insert_coordinate_system(Some((60.0, 80.0)));
        let Some(Element::Diagram(d)) = ed.elements().last() else {
            panic!("a chart")
        };
        let note = geom::element_bounds(&ed.elements()[0]).unwrap();
        let overlaps = note.l < d.x + d.w && note.r > d.x && note.t < d.y + d.h && note.b > d.y;
        assert!(!overlaps, "not on the writing");
        assert!(
            (d.x - 60.0).hypot(d.y - 80.0) < 520.0,
            "near: {} {}",
            d.x,
            d.y
        );
    }

    /// A complex plane keeps one scale on both axes when a number is typed over: both axes are relabeled, and the
    /// field follows its number when the chart is moved.
    #[test]
    fn a_relabeled_plane_keeps_one_scale() {
        let (mut ed, id) = editor_with_chart();
        ed.zoom = 1.0;
        ed.change_coordinate_system(|s, d| {
            let mut plane = Spec::gauss_plane();
            let axis = diagram::Axis {
                min: -2.0,
                max: 2.0,
                step: 1.0,
            };
            (plane.x, plane.y) = (axis, axis);
            *s = plane;
            d.h = diagram::equal_scale_height(s, d.w).unwrap();
        });
        let axes = chart_axes(&ed, &id);
        assert!((axes.scale()[0] - axes.scale()[1]).abs() < 1e-6);
        let size = diagram::eff_size(axes.geo());
        let one = axes.page([1.0, 0.0]);
        assert!(
            ed.open_tick_edit(one[0], one[1] + size * 0.9),
            "the 1 on Re"
        );
        let edit = ed.signal.tick_edit.take().unwrap();
        ed.apply_tick_edit(&TickEdit {
            text: "5".into(),
            ..edit
        });
        let after = chart_axes(&ed, &id);
        assert_eq!((after.step_x(), after.step_y()), (5.0, 5.0));
        assert_eq!(
            (after.x_range(), after.y_range()),
            ((-10.0, 10.0), (-10.0, 10.0))
        );
        let s = after.scale();
        assert!((s[0] - s[1]).abs() < 1e-6, "one scale");
    }

    /// User finding 2026-12-19: a signal erased in the middle only looked cut. After the eraser stroke it is two
    /// signals with their own ranges; one undo gives back the whole signal.
    #[test]
    fn erasing_the_middle_of_a_signal_splits_it_in_one_undo_step() {
        let (mut ed, id) = editor_with_chart();
        ed.zoom = 1.0;
        let axes = chart_axes(&ed, &id);
        let ink = stroke_through(&axes, &[[0.0, 0.0], [2.0, 1.0], [4.0, 0.0]]);
        assert!(ed.try_signal(&ink));
        let before = ed.elements().to_vec();
        let count = |ed: &Editor| {
            ed.elements()
                .iter()
                .filter(|e| matches!(e, Element::Shape(s) if s.k == signal::KIND))
                .count()
        };
        assert_eq!(count(&ed), 1);
        ed.select_tool(Tool::Eraser);
        ed.eraser_mode = kritzel_core::eraser::EraserMode::Pixel;
        let top = axes.page([2.0, 1.4]);
        let bottom = axes.page([2.0, -0.4]);
        for i in 0..=12 {
            let u = i as f64 / 12.0;
            ed.erase_at(top[0] as f32, (top[1] + u * (bottom[1] - top[1])) as f32);
        }
        ed.finish_erase();
        assert_eq!(count(&ed), 2, "two signals");
        let ranges: Vec<(Option<f64>, Option<f64>)> = ed
            .elements()
            .iter()
            .filter_map(|e| match e {
                Element::Shape(s) => Signal::of(s).map(|g| (g.from, g.to)),
                _ => None,
            })
            .collect();
        assert!(ranges[0].1.is_some_and(|t| t < 2.0) && ranges[1].0.is_some_and(|t| t > 2.0));
        assert!(ed.elements().iter().all(
            |e| !matches!(e, Element::Shape(s) if s.extra.contains_key(kritzel_core::geom::CUT_KEY))
        ));
        ed.do_undo();
        assert_eq!(ed.elements(), &before[..], "one undo step");
    }

    /// User principle 2026-12-18, "no pop-ups": a tapped number of the selected chart becomes a field; typing 20
    /// over the 2 relabels the axis (−10 … 60 in steps of 10) and the pulse keeps its place on the page, now from
    /// t = 10 to 20. One undo step; zero cannot be relabeled.
    #[test]
    fn a_tapped_tick_number_is_typed_over_and_the_axis_follows() {
        let (mut ed, id) = editor_with_chart();
        ed.zoom = 1.0;
        let axes = chart_axes(&ed, &id);
        let ink = stroke_through(&axes, &[[1.0, 0.0], [1.0, 1.0], [2.0, 1.0], [2.0, 0.0]]);
        assert!(ed.try_signal(&ink));
        let Some(Element::Shape(before)) = ed.elements().last().cloned() else {
            panic!("a pulse")
        };
        ed.sel = vec![id.clone()];
        let size = diagram::eff_size(axes.geo());
        let two = axes.page([2.0, 0.0]);
        assert!(
            ed.open_tick_edit(two[0], two[1] + size * 0.9),
            "the 2 under the axis"
        );
        let edit = ed.signal.tick_edit.take().unwrap();
        assert_eq!((edit.x, edit.value, edit.text.as_str()), (true, 2.0, "2"));
        let undo = ed.undo.len();
        ed.apply_tick_edit(&TickEdit {
            text: "20".into(),
            ..edit
        });
        assert_eq!(ed.undo.len(), undo + 1);
        let after = chart_axes(&ed, &id);
        assert_eq!((after.x_range(), after.step_x()), ((-10.0, 60.0), 10.0));
        let Element::Shape(now) = ed.elements().last().unwrap() else {
            panic!()
        };
        let sig = Signal::of(now).unwrap();
        assert_eq!((sig.t0, sig.width, sig.height), (10.0, 10.0, 1.0));
        let same = now
            .p
            .iter()
            .zip(&before.p)
            .all(|(a, b)| (a - b).abs() < 1e-6);
        assert!(same, "the pulse stays where it is drawn");
        // The 1 left of the y axis, and zero, which stays zero.
        let one = after.page([0.0, 1.0]);
        assert!(ed.open_tick_edit(one[0] - size * 1.5, one[1]));
        assert!(!ed.signal.tick_edit.as_ref().unwrap().x);
        let zero = after.page([0.0, 0.0]);
        ed.signal.tick_edit = None;
        assert!(!ed.open_tick_edit(zero[0] + 2.0, zero[1] + size * 0.9));
        ed.do_undo();
        assert_eq!(chart_axes(&ed, &id).x_range(), (-1.0, 6.0));
    }

    #[test]
    fn axis_fields_take_numbers_and_say_why_not() {
        let spec = Spec::signal();
        let set = |s: &Spec, f: AxisField, t: &str| with_axis_field(s, f, t);
        assert_eq!(set(&spec, AxisField::XMax, "8").unwrap().x.max, 8.0);
        assert_eq!(set(&spec, AxisField::XMax, "7,5").unwrap().x.max, 7.5);
        assert_eq!(set(&spec, AxisField::YMin, "−3").unwrap().y.min, -3.0);
        assert_eq!(set(&spec, AxisField::XName, " ωt ").unwrap().x_name, "ωt");
        let mut pi = spec.clone();
        pi.x_pi = true;
        let two_pi = set(&pi, AxisField::XMax, "2π").unwrap();
        assert!((two_pi.x.max - std::f64::consts::TAU).abs() < 1e-9);
        assert_eq!(
            set(&spec, AxisField::XMax, "abc"),
            Err("Das ist keine Zahl")
        );
        assert_eq!(
            set(&spec, AxisField::XMin, "99"),
            Err("„von“ muss kleiner als „bis“ sein")
        );
        assert_eq!(
            set(&spec, AxisField::XStep, "0"),
            Err("Der Schritt muss grösser als 0 sein")
        );
        assert_eq!(
            set(&spec, AxisField::XStep, "0,0001"),
            Err("So viele Schritte passen nicht auf die Achse")
        );
        let mut log = spec.clone();
        log.y_log = true;
        assert_eq!(
            set(&log, AxisField::YMin, "0"),
            Err("Eine logarithmische Achse braucht Zahlen über 0")
        );
        let tenth = set(&log, AxisField::YMin, "0.1").unwrap();
        assert!((tenth.y.min + 1.0).abs() < 1e-9);
        // What a field shows is what it takes back.
        for field in [
            AxisField::XMin,
            AxisField::XMax,
            AxisField::YMin,
            AxisField::YStep,
        ] {
            let text = axis_field_text(&tenth, field);
            assert_eq!(set(&tenth, field, &text).unwrap(), tenth, "{text}");
        }
    }

    #[test]
    fn chart_grips_stand_out_on_every_paper() {
        let contrast = |a: Color32, b: Color32| {
            let (a, b) = (luminance(a), luminance(b));
            (a.max(b) + 0.05) / (a.min(b) + 0.05)
        };
        let light_accent = Color32::from_rgb(0x9C, 0xC4, 0xFF);
        let dark_accent = Color32::from_rgb(0x1A, 0x4F, 0xA8);
        for paper in [
            Color32::WHITE,
            Color32::from_rgb(0xFB, 0xF4, 0xE2),
            Color32::from_rgb(0xE8, 0xF0, 0xFB),
            Color32::from_gray(0x1E),
        ] {
            for acc in [light_accent, dark_accent] {
                let c = accent_on(acc, paper);
                assert!(contrast(c, paper) >= 3.0, "{acc:?} on {paper:?}: {c:?}");
            }
        }
        // An accent that already stands out stays as it is.
        assert_eq!(accent_on(dark_accent, Color32::WHITE), dark_accent);
    }

    #[test]
    fn two_ink_sines_and_an_ink_axis_cross_become_one_chart_in_one_step() {
        let ink = |id: &str, pts: Vec<[f64; 2]>| {
            Element::Stroke(kritzel_core::model::Stroke {
                id: id.into(),
                pen: "BALLPOINT".into(),
                c: -16777216,
                w: 2.0,
                p: pts.iter().flat_map(|q| [q[0], q[1], 0.5]).collect(),
                d: None,
                extra: Default::default(),
            })
        };
        let sine = |id: &str, amp: f64, periods: f64| {
            ink(
                id,
                (0..=120)
                    .map(|i| {
                        let u = f64::from(i) / 120.0;
                        let wobble = 1.5 * (u * 37.0).sin();
                        let y = 300.0 - amp * (u * periods * std::f64::consts::TAU).sin();
                        [160.0 + 240.0 * u, y + wobble]
                    })
                    .collect(),
            )
        };
        let line = |id: &str, a: [f64; 2], b: [f64; 2]| {
            ink(
                id,
                (0..=40)
                    .map(|i| {
                        let u = f64::from(i) / 40.0;
                        [a[0] + u * (b[0] - a[0]), a[1] + u * (b[1] - a[1])]
                    })
                    .collect(),
            )
        };
        let mut ed = editor_pages(1, Tool::Pen("BALLPOINT"));
        ed.zoom = 1.;
        let drawn = [
            sine("s1", 50.0, 2.0),
            sine("s2", 30.0, 3.0),
            line("h", [130.0, 300.0], [430.0, 300.0]),
            line("v", [150.0, 400.0], [150.0, 190.0]),
        ];
        for (i, stroke) in drawn.iter().enumerate() {
            ed.append_element(stroke.clone());
            // Each sine alone gets the offer, the first axis nothing, the second the axes with both sines.
            assert_eq!(ed.after_sketch(100 + 1000 * i as u64), i != 2, "stroke {i}");
        }
        ed.accept_chart_offer(3500, signal_domain::Reading::new(Kind::Time, None));
        let [
            Element::Diagram(chart),
            Element::Shape(a),
            Element::Shape(b),
        ] = ed.elements()
        else {
            panic!("one chart with two signals: {:?}", ed.elements().len());
        };
        assert_eq!((a.id.as_str(), b.id.as_str()), ("s1", "s2"));
        assert_eq!(ed.sel, vec![chart.id.clone()]);
        let axes = Axes::of(chart).unwrap();
        let origin = axes.page([0.0, 0.0]);
        assert!((origin[0] - 150.0).abs() < 8.0 && (origin[1] - 300.0).abs() < 8.0);
        ed.do_undo();
        assert_eq!(ed.elements(), &drawn);
    }

    #[test]
    fn equation_and_period_edits_keep_color_dash_and_anchor() {
        use kritzel_core::selection::Command;
        let (mut ed, id) = editor_with_chart();
        let entry = |id: String, kind, text: &str| Entry {
            id,
            kind,
            text: text.to_owned(),
            focus: false,
            error: false,
            reason: None,
            panel: None,
        };
        assert!(ed.save_entry(&entry(id.clone(), Field::Equation, "sin(pi*t)")));
        assert!(!ed.save_entry(&entry(ed.sel[0].clone(), Field::Equation, "1/0")));
        // A sine is a sine, typed or drawn; its text stays as typed.
        let (typed, sig, _) = ed.selected_signal().unwrap();
        assert_eq!((sig.form, sig.period), (Form::Sine, Some(2.0)));
        assert_eq!(kritzel_core::typed_signal::text(&typed), Some("sin(pi*t)"));
        ed.sel = vec![id];
        ed.add_signal(signal::Preset::Standard(Form::Sine));
        let key = ed.sel[0].clone();
        assert!(ed.save_entry(&entry(key.clone(), Field::Anchor, "1,5")));
        ed.apply_touch_command(Command::Recolor { color: -7654321 });
        for kind in 0..=3 {
            ed.apply_touch_command(Command::Dash { kind });
            assert!(ed.save_entry(&entry(key.clone(), Field::Period, &(kind + 3).to_string())));
            let (shape, sig, _) = ed.selected_signal().unwrap();
            assert_eq!(
                (shape.c, shape.d, signal::pin(&shape)),
                (-7654321, Some(kind), Some(1.5))
            );
            assert_eq!(sig.period, Some((kind + 3) as f64));
        }
    }

    /// Visual check of coordinate systems and signals.
    /// `cargo test -p kritzel-desktop --lib signal_snapshots -- --ignored --test-threads=1`, images
    /// `target/onenote-qa/signale-*.png`.
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme; benötigt lokalen wgpu-Adapter"]
    fn signal_snapshots() {
        use crate::qa_render;
        const BLUE: i64 = 0xFF1F5FBF_u32 as i32 as i64;
        const RED: i64 = 0xFFC62828_u32 as i32 as i64;
        const BLACK: i64 = 0xFF1A1A1A_u32 as i32 as i64;
        let render = |ed: &mut Editor, name: &str, before: &dyn Fn(&mut Editor)| {
            let height = if name.ends_with("-sinus")
                || name.ends_with("-ausschnitt")
                || name.ends_with("-zeitachse")
            {
                520.
            } else {
                1600.
            };
            let ctx = egui::Context::default();
            crate::theme::install_fonts(&ctx);
            Theme::LIGHT.apply(&ctx);
            let mut icons = crate::icons::Icons::default();
            // Each capture has a fresh egui context and its own texture IDs.
            ed.text_icons = crate::icons::Icons::default();
            let mut output: Option<egui::FullOutput> = None;
            for i in 0..6 {
                if let Some(out) = output.as_mut() {
                    qa_render::upload(out);
                }
                if i == 3 {
                    before(ed);
                }
                output = Some(ctx.run_ui(qa_render::input(1216.0, height, i), |ui| {
                    ed.editor_ui(
                        ui,
                        &Theme::LIGHT,
                        &mut icons,
                        &PenFrame {
                            samples: vec![],
                            near: false,
                        },
                        false,
                    );
                }));
            }
            qa_render::save(&ctx, output.unwrap(), 1216.0, height, name);
        };
        // Page 1: left what the hand drew, right what Kritzel made of it.
        let meta: kritzel_core::DocMeta = serde_json::from_value(serde_json::json!({
            "id": "signale", "title": "Signale", "folder": "",
            "pages": [{"id": "p1", "w": 595, "h": 842, "tpl": "GRID"}]
        }))
        .unwrap();
        let mut ed = Editor::new(KritzelFile::new(meta), None);
        ed.tool = Tool::Pen("BALLPOINT");
        ed.zoom = 1.0;
        ed.elements_mut()
            .push(text("t1", "Gezeichnet", 40.0, 22.0, 14.0));
        ed.elements_mut()
            .push(text("t2", "Übernommen", 330.0, 22.0, 14.0));
        let rows: Vec<(Vec<[f64; 2]>, i64, bool)> = vec![
            // Rectangle pulse with lead-ins, a Dirac with a head, a square wave, a step, a triangle, a sawtooth.
            (
                vec![
                    [-0.8, 0.0],
                    [0.95, 0.05],
                    [1.05, 1.05],
                    [2.1, 0.95],
                    [2.0, 0.0],
                    [3.5, 0.05],
                ],
                BLUE,
                false,
            ),
            (
                vec![
                    [2.05, 0.05],
                    [1.95, 1.45],
                    [1.8, 1.2],
                    [1.97, 1.47],
                    [2.15, 1.22],
                ],
                RED,
                false,
            ),
            (
                vec![
                    [-1.0, 0.0],
                    [0.0, 0.0],
                    [0.05, 1.0],
                    [1.0, 1.0],
                    [1.0, 0.0],
                    [2.0, 0.05],
                    [2.0, 1.0],
                    [3.05, 1.0],
                    [3.0, 0.0],
                    [4.0, 0.0],
                    [4.05, 1.0],
                    [5.0, 1.0],
                    [5.0, 0.0],
                    [6.0, 0.0],
                ],
                BLACK,
                false,
            ),
            (
                vec![[-1.0, 0.0], [1.0, 0.05], [1.05, 1.5], [5.8, 1.45]],
                BLUE,
                false,
            ),
            (
                vec![[-0.5, 0.0], [1.0, 0.0], [2.0, 1.4], [3.0, 0.05], [4.5, 0.0]],
                RED,
                false,
            ),
            (
                vec![
                    [0.0, 0.0],
                    [2.0, 1.5],
                    [2.0, 0.0],
                    [4.0, 1.5],
                    [4.05, 0.0],
                    [6.0, 1.5],
                ],
                BLACK,
                false,
            ),
        ];
        let mut y = 50.0;
        for (i, (corners, color, _)) in rows.iter().enumerate() {
            for (x, convert) in [(20.0, false), (310.0, true)] {
                ed.insert_coordinate_system(Some((x, y)));
                // Narrower than the default.
                let id = ed.sel[0].clone();
                if let Some(Element::Diagram(d)) = ed
                    .elements_mut()
                    .iter_mut()
                    .find(|e| e.id() == Some(id.as_str()))
                {
                    d.w = 270.0;
                    d.h = diagram::natural_height(&Spec::from_map(&d.s), 270.0);
                }
                ed.invalidate_shapes();
                let axes = chart_axes(&ed, &id);
                let ink = hand_stroke(&axes, corners, &format!("ink{i}-{x}"), *color);
                if !convert || !ed.try_signal(&ink) {
                    ed.elements_mut().push(ink);
                }
            }
            y += 128.0;
        }
        ed.sel.clear();
        ed.invalidate_shapes();
        render(&mut ed, "signale-1-gezeichnet-und-uebernommen", &|_| {});

        // Page 2: sine and decay, a hand-drawn coordinate system, a selected pulse with its handles and a drag.
        let meta: kritzel_core::DocMeta = serde_json::from_value(serde_json::json!({
            "id": "signale2", "title": "Signale 2", "folder": "",
            "pages": [{"id": "p1", "w": 595, "h": 842}]
        }))
        .unwrap();
        let mut ed = Editor::new(KritzelFile::new(meta), None);
        ed.tool = Tool::Pen("BALLPOINT");
        ed.zoom = 1.0;
        ed.shape_sketch = 1;
        ed.insert_coordinate_system(Some((40.0, 40.0)));
        let hand = ed.sel[0].clone();
        let axes = chart_axes(&ed, &hand);
        let sine = hand_curve(
            &axes,
            |t| (std::f64::consts::PI * t).sin(),
            -1.0,
            6.0,
            "s",
            BLUE,
        );
        assert!(ed.try_signal(&sine));
        let key = ed.elements().last().unwrap().id().unwrap().to_owned();
        ed.sel = vec![key.clone()];
        ed.signal.contact = Some((key, 4.5));
        render(&mut ed, "signale-7-sinus", &|_| {});
        // The clipped case deliberately tests a shared endpoint and crest.
        ed.change_signal(|mut s, _| {
            s.to = Some(4.5);
            s
        });
        render(&mut ed, "signale-8-ausschnitt", &|_| {});
        ed.change_signal(|s, a| s.repeat_on_axis(true, a));
        let [x, y] = Editor::axis_ends(&axes)[0].1;
        assert!(ed.begin_signal_drag(Source::Stift, x as f32, y as f32));
        ed.finish_signal_drag(Source::Stift, (x + 2. * axes.scale()[0]) as f32, y as f32);
        render(&mut ed, "signale-9-zeitachse", &|_| {});
        ed.do_undo();
        ed.sel.clear();
        let pulse = hand_stroke(
            &axes,
            &[[1.0, 0.0], [1.0, -1.0], [1.5, -1.0], [1.5, 0.0]],
            "p",
            RED,
        );
        let _ = ed.try_signal(&pulse);
        ed.shape_sketch = 0;
        ed.insert_coordinate_system(Some((40.0, 290.0)));
        let smooth = ed.sel[0].clone();
        let axes2 = chart_axes(&ed, &smooth);
        let mut decay = vec![[-1.0, 0.0], [0.0, 0.0], [0.0, 1.8]];
        decay.extend((1..=60).map(|i| {
            let t = 5.5 * f64::from(i) / 60.0;
            [t, 1.8 * (-t / 1.0).exp()]
        }));
        assert!(ed.try_signal(&hand_stroke(&axes2, &decay, "e", BLUE)));
        ed.insert_coordinate_system(Some((40.0, 530.0)));
        let third = ed.sel[0].clone();
        let axes3 = chart_axes(&ed, &third);
        assert!(ed.try_signal(&hand_stroke(
            &axes3,
            &[[1.0, 0.0], [1.0, 1.0], [2.0, 1.0], [2.0, 0.0]],
            "r",
            RED
        )));
        let rect_id = ed
            .elements()
            .last()
            .and_then(Element::id)
            .unwrap()
            .to_owned();
        ed.sel = vec![rect_id.clone()];
        render(&mut ed, "signale-2-griffe", &|_| {});
        // Dragging the "+T" ghost: the pulse becomes periodic, the value shows while dragging.
        let ghost = axes3.page([3.0, 0.5]);
        let to = axes3.page([3.5, 0.5]);
        let rect = rect_id.clone();
        render(&mut ed, "signale-3-periode-ziehen", &move |ed| {
            ed.sel = vec![rect.clone()];
            assert!(ed.begin_signal_drag(Source::Maus, ghost[0] as f32, ghost[1] as f32));
            ed.move_signal_drag(Source::Maus, to[0] as f32, to[1] as f32);
        });
        ed.finish_signal_drag(Source::Maus, to[0] as f32, to[1] as f32);
        // Nothing selected, the pen hovers over the decay: faint handles to grab right away.
        let near = axes2.page([0.3, 1.6]);
        render(&mut ed, "signale-5-fokus-ohne-auswahl", &move |ed| {
            ed.sel.clear();
            // What hovering there does (the test has no pen hover events).
            ed.focus_at(near);
        });
        // Drawing into a coordinate system without a grid: the helper lines show.
        let third2 = third.clone();
        let mut partial: Vec<f64> = Vec::new();
        for w in [[3.0, 0.0], [3.0, 1.5], [3.6, 1.5]].windows(2) {
            for i in 0..20 {
                let u = f64::from(i) / 20.0;
                let p = axes3.page([
                    w[0][0] + u * (w[1][0] - w[0][0]),
                    w[0][1] + u * (w[1][1] - w[0][1]),
                ]);
                partial.extend([p[0], p[1], 0.5]);
            }
        }
        render(&mut ed, "signale-6-zeichnen-mit-hilfslinien", &move |ed| {
            ed.sel.clear();
            ed.live = Some(partial.clone());
            ed.signal.drawing_in = Some(third2.clone());
        });
        ed.live = None;
        ed.signal.drawing_in = None;
        // The coordinate system selected: axis end handles and its menu in the selection bar.
        let tip = Editor::axis_ends(&axes2)
            .into_iter()
            .find(|(e, _)| *e == AxisEnd::XMax)
            .unwrap()
            .1;
        let smooth2 = smooth.clone();
        let [sx, _] = axes2.scale();
        render(&mut ed, "signale-4-achse-verlaengern", &move |ed| {
            ed.sel = vec![smooth2.clone()];
            assert!(ed.begin_signal_drag(Source::Maus, tip[0] as f32, tip[1] as f32));
            ed.move_signal_drag(Source::Maus, (tip[0] + 1.6 * sx) as f32, tip[1] as f32);
        });
    }

    fn put_signal(ed: &mut Editor, axes: &Axes, sig: Signal, id: &str, color: i64) -> String {
        let shape = sig.shape(axes, id.into(), "BALLPOINT", color, 2.0);
        ed.elements_mut().push(Element::Shape(shape));
        ed.invalidate_shapes();
        id.to_owned()
    }

    fn pulse(form: Form, height: f64, width: f64) -> Signal {
        Signal {
            form,
            t0: 0.0,
            width,
            height,
            base: 0.0,
            period: None,
            from: None,
            to: None,
        }
    }

    /// A spectrum made from one signal keeps showing all of it when erasing splits that signal in two: both pieces
    /// are in its link and in the recomputed spectrum.
    #[test]
    fn a_spectrum_of_an_erased_apart_signal_sees_both_pieces() {
        let (mut ed, chart) = editor_with_chart();
        ed.zoom = 1.0;
        let axes = chart_axes(&ed, &chart);
        let id = put_signal(&mut ed, &axes, pulse(Form::Rect, 1.0, 4.0), "r", -16776961);
        ed.transform_chart(&chart, TransformMode::TimeToSpectrum, Some(id.clone()));
        let peak = |ed: &mut Editor| -> (Vec<String>, f64) {
            let derived = ed
                .chart_cache()
                .iter()
                .find(|c| c.axes.geo().spec.link.is_some())
                .cloned()
                .expect("the spectrum");
            let ids = derived.axes.geo().spec.link.clone().unwrap().ids;
            let top = derived
                .signals
                .iter()
                .flat_map(signal::sampled_points)
                .map(|[_, y]| y)
                .fold(0.0_f64, f64::max);
            (ids, top)
        };
        let (ids, whole) = peak(&mut ed);
        assert_eq!(ids, vec![id.clone()]);
        assert!((whole - 4.0).abs() < 0.2, "|X(0)| = area {whole}");
        ed.select_tool(Tool::Eraser);
        ed.eraser_mode = kritzel_core::eraser::EraserMode::Pixel;
        let (top, bottom) = (axes.page([2.0, 1.4]), axes.page([2.0, 0.4]));
        for i in 0..=12 {
            let u = f64::from(i) / 12.0;
            ed.erase_at(top[0] as f32, (top[1] + u * (bottom[1] - top[1])) as f32);
        }
        ed.finish_erase();
        ed.follow_links(&egui::Context::default());
        let (ids, split) = peak(&mut ed);
        assert_eq!(ids.len(), 2, "both pieces in the link: {ids:?}");
        assert_eq!(ids[0], id);
        assert!(split > 3.0 && split < whole, "both pieces count: {split}");
    }

    /// The two pieces of a sine erased apart are one phasor; dragging its tip steers both pieces, each keeps its range.
    #[test]
    fn the_pieces_of_an_erased_apart_sine_follow_their_phasor_together() {
        let (mut ed, chart) = editor_with_chart();
        ed.zoom = 1.0;
        let axes = chart_axes(&ed, &chart);
        let mut sine = pulse(Form::Sine, 1.0, 2.0);
        sine.period = Some(2.0);
        let left = put_signal(
            &mut ed,
            &axes,
            Signal {
                to: Some(1.5),
                ..sine
            },
            "a",
            -16776961,
        );
        let right = put_signal(
            &mut ed,
            &axes,
            Signal {
                from: Some(2.5),
                ..sine
            },
            "b",
            -16776961,
        );
        ed.transform_chart(
            &chart,
            TransformMode::Phasors {
                ids: Vec::new(),
                pair: None,
            },
            None,
        );
        let plane = ed.sel[0].clone();
        ed.chart_cache();
        let tips = ed.steerable_tips(&plane);
        assert_eq!(tips.len(), 1, "one phasor for both pieces");
        let (of, tip) = tips[0].clone();
        assert_eq!(of, left);
        let plane_axes = chart_axes(&ed, &plane);
        let to = plane_axes.page(plane_axes.axis(tip).map(|v| v / 2.0));
        assert!(ed.begin_signal_drag(Source::Maus, tip[0] as f32, tip[1] as f32));
        assert!(ed.move_signal_drag(Source::Maus, to[0] as f32, to[1] as f32));
        assert!(ed.finish_signal_drag(Source::Maus, to[0] as f32, to[1] as f32));
        for (id, from, to) in [(&left, None, Some(1.5)), (&right, Some(2.5), None)] {
            let Some(Element::Shape(piece)) =
                ed.elements().iter().find(|e| e.id() == Some(id.as_str()))
            else {
                panic!("piece {id}")
            };
            let sig = Signal::of(piece).unwrap();
            assert!((sig.height - 0.5).abs() < 0.05, "{id}: {}", sig.height);
            assert_eq!((sig.from, sig.to), (from, to), "{id} keeps its range");
        }
    }

    /// User test 2026-12-19: a name written at the arrow tip of an inserted chart replaces the chart's own name, in
    /// the stroke's undo step; erasing the handwriting brings the name back. A number under the last tick does not.
    #[test]
    fn a_name_written_at_the_arrow_tip_replaces_the_charts_own_name() {
        let (mut ed, chart) = editor_with_chart();
        ed.zoom = 1.0;
        let axes = chart_axes(&ed, &chart);
        let spec = |ed: &Editor| {
            Spec::from_map(&match ed
                .elements()
                .iter()
                .find(|e| e.id() == Some(chart.as_str()))
            {
                Some(Element::Diagram(d)) => d.s.clone(),
                _ => panic!("chart"),
            })
        };
        assert!(!spec(&ed).x_name.is_empty() && !spec(&ed).hide_x_name);
        let size = diagram::eff_size(axes.geo());
        let tip = chart_grips::axis_ends(&axes)[0].1;
        let ink = |cx: f64, cy: f64| {
            Element::Stroke(kritzel_core::model::Stroke {
                id: format!("n{cx}"),
                pen: "BALLPOINT".into(),
                c: -16777216,
                w: 2.0,
                p: vec![
                    cx - 3.0,
                    cy - 5.0,
                    0.5,
                    cx,
                    cy,
                    0.5,
                    cx + 3.0,
                    cy + 5.0,
                    0.5,
                ],
                d: None,
                extra: Default::default(),
            })
        };
        // A number under the last tick: no name.
        assert!(!ed.try_tip_name(&ink(tip[0] - 0.8 * size, tip[1] + size)));
        let before = ed.elements().to_vec();
        let name = ink(tip[0] + 0.6 * size, tip[1] + size);
        assert!(ed.try_tip_name(&name));
        assert!(spec(&ed).hide_x_name);
        assert!(ed.elements().iter().any(|e| e.id() == name.id()));
        ed.do_undo();
        assert_eq!(ed.elements(), &before[..], "stroke and name in one step");
        assert!(!spec(&ed).hide_x_name);
        // Written again, then erased: the chart's name comes back.
        assert!(ed.try_tip_name(&name));
        ed.select_tool(Tool::Eraser);
        ed.eraser_mode = kritzel_core::eraser::EraserMode::Stroke;
        ed.erase_at((tip[0] + 0.6 * size) as f32, (tip[1] + size) as f32);
        ed.finish_erase();
        assert!(!ed.elements().iter().any(|e| e.id() == name.id()), "erased");
        assert!(!spec(&ed).hide_x_name, "the name is back");
    }

    /// A "t" written at the x arrow tip with its stem on the axis is the axis' name, not an impulse.
    #[test]
    fn a_letter_at_the_arrow_tip_is_no_impulse() {
        let (mut ed, chart) = editor_with_chart();
        ed.zoom = 1.0;
        let axes = chart_axes(&ed, &chart);
        let size = diagram::eff_size(axes.geo());
        let tip = chart_grips::axis_ends(&axes)[0].1;
        let x = tip[0] + 0.5 * size;
        let stem: Vec<f64> = (0..=10)
            .flat_map(|i| [x, tip[1] + 1.2 * size * f64::from(i) / 10.0, 0.5])
            .collect();
        let t = Element::Stroke(kritzel_core::model::Stroke {
            id: "t".into(),
            pen: "BALLPOINT".into(),
            c: -16777216,
            w: 2.0,
            p: stem,
            d: None,
            extra: Default::default(),
        });
        assert!(!ed.try_signal(&t));
        assert!(ed.try_tip_name(&t));
    }

    /// User wish 2026-12-18, "propose without selecting": a sine drawn beside another of its frequency gets a short
    /// offer of H(jω) and the phasor diagram; taking it makes the phasor plane.
    #[test]
    fn a_second_sine_of_one_frequency_offers_h_and_the_phasors() {
        let (mut ed, chart) = editor_with_chart();
        ed.zoom = 1.0;
        let axes = chart_axes(&ed, &chart);
        let mut first = pulse(Form::Sine, 1.0, 2.0);
        first.period = Some(2.0);
        put_signal(&mut ed, &axes, first, "x1", -16776961);
        let wave: Vec<[f64; 2]> = (0..=48)
            .map(|i| {
                let t = f64::from(i) / 8.0;
                [t, 0.5 * (std::f64::consts::PI * (t - 0.5)).sin()]
            })
            .collect();
        assert!(ed.try_signal(&stroke_through(&axes, &wave)));
        let offer = ed.signal.pair_offer.as_ref().expect("an offer");
        let labels: Vec<&str> = offer.choices.iter().map(|(l, _, _)| l.as_str()).collect();
        assert_eq!(offer.choices.len(), 2, "{labels:?}");
        assert!(labels.iter().any(|l| l.starts_with("H(jω)")), "{labels:?}");
        let mode = offer.choices[1].2.clone();
        let charts = ed.page_charts().len();
        ed.signal.pair_offer = None;
        ed.transform_chart(&chart, mode, None);
        assert_eq!(ed.page_charts().len(), charts + 1);
        // With the phasor plane following the chart, the next sine offers nothing more.
        let third: Vec<[f64; 2]> = wave.iter().map(|[t, v]| [*t, -v]).collect();
        assert!(ed.try_signal(&stroke_through(&axes, &third)));
        assert!(ed.signal.pair_offer.is_none());
    }

    /// User wish 2026-12-18, "drag a phasor, the sine follows": the tip of a phasor in a linked phasor plane steers its
    /// sine (amplitude and phase), the plane follows its source, one undo step takes back both.
    #[test]
    fn dragging_a_phasor_tip_steers_its_sine() {
        let (mut ed, chart) = editor_with_chart();
        ed.zoom = 1.0;
        let axes = chart_axes(&ed, &chart);
        let mut sg = pulse(Form::Sine, 1.0, 2.0);
        sg.period = Some(2.0);
        let id = put_signal(&mut ed, &axes, sg, "sin", 0xFF1F5FBF_u32 as i32 as i64);
        ed.transform_chart(
            &chart,
            TransformMode::Phasors {
                ids: vec![id.clone()],
                pair: None,
            },
            None,
        );
        let plane = ed.sel[0].clone();
        ed.chart_cache();
        let tips = ed.steerable_tips(&plane);
        assert_eq!(tips.len(), 1, "one phasor that steers");
        let (of, tip) = tips[0].clone();
        assert_eq!(of, id);
        let before = ed.elements().to_vec();
        let undo = ed.undo.len();
        // Halfway to the origin: half the amplitude, the same phase.
        let plane_axes = chart_axes(&ed, &plane);
        let half = plane_axes.axis(tip).map(|v| v / 2.0);
        let to = plane_axes.page(half);
        assert!(ed.begin_signal_drag(Source::Maus, tip[0] as f32, tip[1] as f32));
        assert!(ed.move_signal_drag(Source::Maus, to[0] as f32, to[1] as f32));
        assert!(ed.finish_signal_drag(Source::Maus, to[0] as f32, to[1] as f32));
        assert_eq!(ed.undo.len(), undo + 1, "one undo step");
        let Some(Element::Shape(sine)) = ed.elements().iter().find(|e| e.id() == Some(id.as_str()))
        else {
            panic!("the sine")
        };
        let p = kritzel_core::phasor::Phasor::of(sine).unwrap();
        assert!((p.amp - 0.5).abs() < 0.05, "amplitude {}", p.amp);
        assert!(p.phase.abs() < 1e-6, "phase {}", p.phase);
        // The plane follows its source (its arrow ends at the new phasor).
        ed.chart_cache();
        let fp = ed
            .cached_chart(&plane)
            .and_then(|c| c.axes.geo().spec.link.clone())
            .and_then(|l| ed.link_fingerprint(&l));
        assert!(fp.is_some());
        ed.do_undo();
        assert_eq!(ed.elements(), &before[..]);
    }

    #[test]
    fn two_signals_give_a_bode_pair_beside_the_chart_in_one_undo_step() {
        let (mut ed, chart) = editor_with_chart();
        let axes = chart_axes(&ed, &chart);
        let x = put_signal(&mut ed, &axes, pulse(Form::Dirac, 1.0, 1.0), "x", -16776961);
        let y = put_signal(&mut ed, &axes, pulse(Form::Exp, 1.0, 1.0), "y", -65536);
        let before = ed.elements().len();
        ed.transform_chart(
            &chart,
            TransformMode::TransferBode {
                input: x,
                output: y,
            },
            None,
        );
        let charts: Vec<Spec> = ed.elements()[before..]
            .iter()
            .filter_map(|e| match e {
                Element::Diagram(d) => Some(Spec::from_map(&d.s)),
                _ => None,
            })
            .collect();
        assert_eq!(charts.len(), 2);
        assert_eq!(Kind::of(&charts[0]), Kind::BodeMagnitude);
        assert_eq!(Kind::of(&charts[1]), Kind::BodePhase);
        // The Bode charts are coordinate systems with their curves in them.
        assert_eq!(ed.page_charts().len(), 3);
        ed.do_undo();
        assert_eq!(ed.elements().len(), before);
    }

    #[test]
    fn two_sines_give_phasors_and_h_beside_the_chart() {
        let (mut ed, chart) = editor_with_chart();
        let axes = chart_axes(&ed, &chart);
        let mut x = pulse(Form::Sine, 1.0, 1.0);
        x.period = Some(2.0);
        let mut y = x;
        (y.height, y.t0) = (0.5, 0.25);
        let x = put_signal(&mut ed, &axes, x, "x", -16776961);
        let y = put_signal(&mut ed, &axes, y, "y", -65536);
        // The menu offers the pair (and no Bode plot that would only know one frequency).
        let signals = ed
            .chart_cache()
            .iter()
            .find(|c| c.axes.id() == chart)
            .unwrap()
            .signals
            .clone();
        let refs: Vec<&DocShape> = signals.iter().collect();
        assert_eq!(kritzel_core::phasor::pairs(&refs), vec![(0, 1), (1, 0)]);
        let before = ed.elements().len();
        ed.transform_chart(
            &chart,
            TransformMode::Phasors {
                ids: vec![x.clone(), y.clone()],
                pair: Some((x, y)),
            },
            None,
        );
        let new: Vec<&Element> = ed.elements()[before..].iter().collect();
        let Element::Diagram(plane) = new[0] else {
            panic!("a chart first")
        };
        let spec = Spec::from_map(&plane.s);
        assert_eq!(Kind::of(&spec), Kind::Phasor);
        assert!(spec.transparent, "one look for every chart");
        // Equal scales: angles stay true.
        let a = Axes::of(plane).unwrap();
        let [sx, sy] = a.scale();
        assert!((sx - sy).abs() / sx < 0.03, "{sx} {sy}");
        let curves: Vec<&DocShape> = new
            .iter()
            .filter_map(|e| match e {
                Element::Shape(s) => Some(s),
                _ => None,
            })
            .collect();
        // X₁, X₂ in their signals' colors, H dashed, Δφ as an arc.
        assert_eq!(curves.len(), 4);
        assert_eq!((curves[2].c, curves[3].c), (-16776961, -65536));
        assert!(curves.iter().all(|c| signal::has_arrow(c)));
        assert_eq!(curves[0].d, Some(1));
        let h = signal::equation(curves[0]).unwrap();
        assert!(h.starts_with("H(jπ) = X₂/X₁"), "{h}");
        let rows = signal::extra_rows(curves[0]);
        assert!(
            rows.iter()
                .any(|(w, f)| w == "Ausgang eilt nach" && f.starts_with("Δt"))
        );
        assert!(
            signal::paths(curves[2]).unwrap().len() == 2,
            "line and arrow head"
        );
        ed.do_undo();
        assert_eq!(ed.elements().len(), before);
    }

    /// The formulas of the curves in a chart, in order.
    fn chart_formulas(ed: &mut Editor, chart: &str) -> Vec<(String, String, i64)> {
        ed.chart_cache()
            .iter()
            .find(|c| c.axes.id() == chart)
            .map(|c| {
                // As the formula box lists them: helper lines without a name of their own are left out.
                c.signals
                    .iter()
                    .filter(|s| !signal::quiet(s))
                    .map(|s| {
                        (
                            s.id.clone(),
                            signal::equation(s).unwrap_or_default().to_owned(),
                            s.c,
                        )
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    fn change_source_signal(ed: &mut Editor, id: &str, edit: impl FnOnce(&mut Signal)) {
        let chart = ed.owning_chart(id).unwrap();
        let axes = chart_axes(ed, &chart);
        ed.snapshot();
        if let Some(Element::Shape(shape)) =
            ed.elements_mut().iter_mut().find(|e| e.id() == Some(id))
        {
            let mut sig = Signal::of(shape).unwrap();
            edit(&mut sig);
            sig.apply(shape, &axes);
        }
        ed.invalidate_shapes();
    }

    #[test]
    fn a_phasor_plane_follows_its_sines_and_undo_brings_both_back() {
        let (mut ed, chart) = editor_with_chart();
        let axes = chart_axes(&ed, &chart);
        let mut x = pulse(Form::Sine, 1.0, 1.0);
        x.period = Some(2.0);
        let mut y = x;
        (y.height, y.t0) = (0.5, 0.25);
        let x = put_signal(&mut ed, &axes, x, "x", -16776961);
        let y = put_signal(&mut ed, &axes, y, "y", -65536);
        ed.transform_chart(
            &chart,
            TransformMode::Phasors {
                ids: vec![x.clone(), y],
                pair: None,
            },
            None,
        );
        let plane = ed.sel[0].clone();
        let spec = chart_axes(&ed, &plane).geo().spec.clone();
        assert_eq!(Kind::of(&spec), Kind::Phasor);
        let link = spec.link.clone().expect("the plane remembers its source");
        assert_eq!(link.src, chart);
        assert!(link.ids.is_empty(), "every sine of the chart");
        let ctx = egui::Context::default();
        ed.follow_links(&ctx);
        let before = chart_formulas(&mut ed, &plane);
        assert!(
            before.iter().any(|(_, f, _)| f.starts_with("X₁ = 1∠")),
            "{before:?}"
        );
        // The user recolors the first phasor in the plane.
        let x1 = before
            .iter()
            .find(|(_, f, _)| f.starts_with("X₁"))
            .unwrap()
            .0
            .clone();
        if let Some(Element::Shape(s)) = ed
            .elements_mut()
            .iter_mut()
            .find(|e| e.id() == Some(x1.as_str()))
        {
            s.c = 0x11223344;
        }
        ed.invalidate_shapes();
        let undo_depth = ed.undo.len();

        // The source sine gets twice the amplitude: the phasor follows, keeps its id and the user's color.
        change_source_signal(&mut ed, &x, |s| s.height = 2.0);
        ed.follow_links(&ctx);
        let after = chart_formulas(&mut ed, &plane);
        let moved = after
            .iter()
            .find(|(id, _, _)| *id == x1)
            .expect("same curve");
        assert!(moved.1.starts_with("X₁ = 2∠"), "{after:?}");
        assert_eq!(moved.2, 0x11223344);
        assert_eq!(ed.undo.len(), undo_depth + 1, "one step with its source");
        // Nothing changes on a second look.
        let again = chart_formulas(&mut ed, &plane);
        ed.follow_links(&ctx);
        assert_eq!(chart_formulas(&mut ed, &plane), again);

        // A third sine of the same frequency joins the plane.
        let mut z = pulse(Form::Sine, 1.0, 1.0);
        (z.period, z.t0) = (Some(2.0), 0.5);
        ed.snapshot();
        put_signal(&mut ed, &axes, z, "z", -16711936);
        ed.follow_links(&ctx);
        assert!(
            chart_formulas(&mut ed, &plane)
                .iter()
                .any(|(_, f, _)| f.starts_with("X₃")),
            "a sine drawn later is taken in"
        );

        // Undo brings source and phasors back together.
        ed.do_undo();
        ed.do_undo();
        ed.follow_links(&ctx);
        let back = chart_formulas(&mut ed, &plane);
        assert!(
            back.iter()
                .any(|(id, f, _)| *id == x1 && f.starts_with("X₁ = 1∠")),
            "{back:?}"
        );

        // Frozen ("Verbindung lösen"): the plane keeps what it shows.
        ed.sel = vec![plane.clone()];
        ed.change_coordinate_system(|s, _| s.link = None);
        change_source_signal(&mut ed, &x, |s| s.height = 3.0);
        ed.follow_links(&ctx);
        assert_eq!(chart_formulas(&mut ed, &plane), back);
    }

    #[test]
    fn a_spectrum_follows_a_wider_pulse_and_stays_when_the_source_is_gone() {
        let (mut ed, chart) = editor_with_chart();
        let axes = chart_axes(&ed, &chart);
        let x = put_signal(&mut ed, &axes, pulse(Form::Rect, 1.0, 1.0), "x", -16776961);
        ed.transform_chart(&chart, TransformMode::TimeToSpectrum, None);
        let spectrum = ed.sel[0].clone();
        let ctx = egui::Context::default();
        ed.follow_links(&ctx);
        let before = chart_formulas(&mut ed, &spectrum);
        let points = |ed: &Editor, id: &str| {
            ed.elements()
                .iter()
                .find_map(|e| match e {
                    Element::Shape(s) if s.id == id => Some(s.p.clone()),
                    _ => None,
                })
                .unwrap()
        };
        let curve = before[0].0.clone();
        let old = points(&ed, &curve);
        change_source_signal(&mut ed, &x, |s| s.width = 2.0);
        ed.follow_links(&ctx);
        assert_ne!(
            points(&ed, &curve),
            old,
            "the spectrum of a wider pulse is narrower"
        );
        // The source is deleted: the result stays as it is.
        let kept = points(&ed, &curve);
        ed.snapshot();
        ed.elements_mut()
            .retain(|e| e.id() != Some(chart.as_str()) && e.id() != Some(x.as_str()));
        ed.invalidate_shapes();
        ed.follow_links(&ctx);
        assert_eq!(points(&ed, &curve), kept);
    }

    /// Two pulses: "Faltung" puts their trapezoid beside the chart, linked: a wider pulse widens it; the
    /// correlation names the delay, and a sine with a step offers no convolution (it does not exist).
    #[test]
    fn two_pulses_convolve_beside_the_chart_and_follow_their_source() {
        let (mut ed, chart) = editor_with_chart();
        let axes = chart_axes(&ed, &chart);
        let a = put_signal(&mut ed, &axes, pulse(Form::Rect, 1.0, 1.0), "a", -16776961);
        let mut later = pulse(Form::Rect, 1.0, 2.0);
        later.t0 = 1.0;
        let b = put_signal(&mut ed, &axes, later, "b", -65536);
        let before = ed.elements().len();
        ed.transform_chart(
            &chart,
            TransformMode::Convolve {
                a: a.clone(),
                b: b.clone(),
            },
            None,
        );
        let result = ed.sel[0].clone();
        let spec = chart_axes(&ed, &result).geo().spec.clone();
        assert_eq!(spec.link.as_ref().unwrap().mode, "convolve");
        assert_eq!(spec.y_name, "y(t)");
        let formulas = chart_formulas(&mut ed, &result);
        assert_eq!(formulas[0].1, "y(t) = (x₁ ∗ x₂)(t)");
        assert_eq!(formulas[0].2, -16776961, "the color of x₁");
        let rows = |ed: &mut Editor| {
            let id = chart_formulas(ed, &result)[0].0.clone();
            let shape = ed
                .elements()
                .iter()
                .find_map(|e| match e {
                    Element::Shape(s) if s.id == id => Some(s.clone()),
                    _ => None,
                })
                .unwrap();
            signal::extra_rows(&shape)
        };
        assert!(
            rows(&mut ed).iter().any(|(_, f)| f == "t = 1 … 4"),
            "{:?}",
            rows(&mut ed)
        );
        let ctx = egui::Context::default();
        change_source_signal(&mut ed, &a, |s| s.width = 2.0);
        ed.follow_links(&ctx);
        assert!(
            rows(&mut ed).iter().any(|(_, f)| f == "t = 1 … 5"),
            "follows: {:?}",
            rows(&mut ed)
        );
        // One undo takes the change and what followed it back; one more the result.
        ed.do_undo();
        ed.do_undo();
        assert_eq!(ed.elements().len(), before);
        ed.transform_chart(
            &chart,
            TransformMode::Correlate {
                a: a.clone(),
                b: b.clone(),
            },
            None,
        );
        let phi = ed.sel[0].clone();
        assert_eq!(chart_axes(&ed, &phi).geo().spec.x_name, "τ");
        let id = chart_formulas(&mut ed, &phi)[0].0.clone();
        let shape = ed
            .elements()
            .iter()
            .find_map(|e| match e {
                Element::Shape(s) if s.id == id => Some(s.clone()),
                _ => None,
            })
            .unwrap();
        assert!(
            signal::extra_rows(&shape)
                .iter()
                .any(|(w, _)| w == "Größte Ähnlichkeit")
        );
        // A sine and a step: no convolution in the menu.
        let mut sine = pulse(Form::Sine, 1.0, 2.0);
        sine.period = Some(2.0);
        let wave = sine.shape(&axes, "w".into(), "BALLPOINT", 0, 2.0);
        let step = Signal::new(Form::Step, 0.0, 1.0).shape(&axes, "s".into(), "BALLPOINT", 0, 2.0);
        assert!(!kritzel_core::convolution::exists(
            &wave,
            &step,
            kritzel_core::convolution::Operation::Convolution
        ));
    }

    /// A square wave: its Fourier series beside it (partial sums over the wave, line spectrum below), linked: a
    /// longer period follows in the formula box.
    #[test]
    fn a_square_wave_gets_its_fourier_series_with_partial_sums_and_lines() {
        let (mut ed, chart) = editor_with_chart();
        let axes = chart_axes(&ed, &chart);
        let mut square = pulse(Form::Rect, 1.0, 1.0);
        square.period = Some(2.0);
        let id = put_signal(&mut ed, &axes, square, "q", -16776961);
        let before = ed.elements().len();
        ed.transform_chart(
            &chart,
            TransformMode::FourierSeries { id: id.clone() },
            None,
        );
        let charts: Vec<(String, Spec)> = ed.elements()[before..]
            .iter()
            .filter_map(|e| match e {
                Element::Diagram(d) => Some((d.id.clone(), Spec::from_map(&d.s))),
                _ => None,
            })
            .collect();
        assert_eq!(charts.len(), 2, "partial sums and line spectrum");
        assert_eq!(charts[0].1.link.as_ref().unwrap().mode, "fourier");
        assert_eq!(charts[1].1.link.as_ref().unwrap().part, 1);
        assert_eq!(Kind::of(&charts[1].1), Kind::Sequence);
        let sums = chart_formulas(&mut ed, &charts[0].0);
        let names: Vec<&str> = sums.iter().map(|f| f.1.as_str()).collect();
        assert_eq!(names, vec!["S₉(t)", "S₁(t)", "x(t)"]);
        ed.sel = vec![charts[1].0.clone()];
        for (n, valid) in [("2.5", false), ("33", false), ("5", true)] {
            ed.enter_value(&charts[1].0, Field::Order, n.into());
            let entry = ed.signal.entry.take().unwrap();
            assert_eq!(ed.save_entry(&entry), valid);
        }
        assert_eq!(chart_formulas(&mut ed, &charts[0].0)[0].1, "S₅(t)");
        for (chart, _) in &charts {
            assert_eq!(
                chart_axes(&ed, chart)
                    .geo()
                    .spec
                    .link
                    .as_ref()
                    .unwrap()
                    .parameter
                    .as_ref()
                    .unwrap()
                    .as_f64(),
                Some(5.)
            );
        }
        let row = |ed: &mut Editor| {
            let first = chart_formulas(ed, &charts[0].0)[0].0.clone();
            let shape = ed
                .elements()
                .iter()
                .find_map(|e| match e {
                    Element::Shape(s) if s.id == first => Some(s.clone()),
                    _ => None,
                })
                .unwrap();
            signal::extra_rows(&shape)
                .into_iter()
                .find(|(w, _)| w == "Grundfrequenz")
                .unwrap()
                .1
        };
        assert!(
            row(&mut ed).starts_with("f₀ = 1/T = 0,5"),
            "{}",
            row(&mut ed)
        );
        change_source_signal(&mut ed, &id, |s| s.period = Some(4.0));
        ed.follow_links(&egui::Context::default());
        assert!(
            row(&mut ed).starts_with("f₀ = 1/T = 0,25"),
            "{}",
            row(&mut ed)
        );
    }

    /// A sine sampled below twice its frequency: the samples over the sine, the slower alias through them and the
    /// sequence x[k]; a shorter period keeps the same story (the rate follows the sine).
    #[test]
    fn a_sine_sampled_too_slowly_shows_its_alias() {
        let (mut ed, chart) = editor_with_chart();
        let axes = chart_axes(&ed, &chart);
        let mut sine = pulse(Form::Sine, 1.0, 2.0);
        sine.period = Some(2.0);
        let id = put_signal(&mut ed, &axes, sine, "s", -16776961);
        let before = ed.elements().len();
        ed.transform_chart(
            &chart,
            TransformMode::Sample {
                id: id.clone(),
                alias: true,
            },
            None,
        );
        let charts: Vec<(String, Spec)> = ed.elements()[before..]
            .iter()
            .filter_map(|e| match e {
                Element::Diagram(d) => Some((d.id.clone(), Spec::from_map(&d.s))),
                _ => None,
            })
            .collect();
        assert_eq!(charts.len(), 2);
        assert_eq!(charts[0].1.link.as_ref().unwrap().mode, "sample-alias");
        assert_eq!(charts[1].1.y_name, "x[k]");
        let names = |ed: &mut Editor| -> Vec<String> {
            chart_formulas(ed, &charts[0].0)
                .into_iter()
                .map(|f| f.1)
                .collect()
        };
        assert_eq!(names(&mut ed), vec!["x(k·T_s)", "Alias: f = 0,125", "x(t)"]);
        change_source_signal(&mut ed, &id, |s| s.period = Some(4.0));
        ed.follow_links(&egui::Context::default());
        assert_eq!(names(&mut ed)[1], "Alias: f = 0,0625");
        ed.sel = vec![charts[0].0.clone()];
        for (ts, valid) in [("0", false), ("0,0001", false), ("1/2", true)] {
            ed.enter_value(&charts[0].0, Field::Interval, ts.into());
            let entry = ed.signal.entry.take().unwrap();
            assert_eq!(ed.save_entry(&entry), valid);
        }
        assert_eq!(names(&mut ed), vec!["x(k·T_s)", "x(t)"]);
        for (chart, _) in &charts {
            assert_eq!(
                chart_axes(&ed, chart)
                    .geo()
                    .spec
                    .link
                    .as_ref()
                    .unwrap()
                    .parameter
                    .as_ref()
                    .unwrap()
                    .as_f64(),
                Some(0.5)
            );
        }
        ed.do_undo();
        assert_eq!(names(&mut ed)[1], "Alias: f = 0,0625");
    }

    #[test]
    fn a_typed_h_of_s_gives_nyquist_step_and_closed_loop() {
        let (mut ed, chart) = editor_with_chart();
        ed.change_coordinate_system(|s, _| *s = Kind::Complex.spec());
        assert!(ed.save_transfer("2/(s+1)^3"));
        let spec = chart_axes(&ed, &chart).geo().spec.clone();
        let options = signal_domain::transforms(&spec, 0, false);
        assert!(options.contains(&Transform::SNyquist) && options.contains(&Transform::SStep));
        assert!(options.contains(&Transform::SRootLocus));
        for (mode, kind) in [
            (TransformMode::SPlaneNyquist, Kind::Complex),
            (TransformMode::SPlaneStep, Kind::Time),
            (TransformMode::SPlaneRootLocus, Kind::Complex),
            (TransformMode::SPlaneClosedLoop, Kind::Complex),
        ] {
            let before = ed.elements().len();
            ed.transform_chart(&chart, mode, None);
            let Some(Element::Diagram(d)) = ed.elements().get(before) else {
                panic!("a new chart")
            };
            assert_eq!(Kind::of(&Spec::from_map(&d.s)), kind);
        }
        // The closed loop is a new s-plane with its own formula and poles.
        let last = ed
            .elements()
            .iter()
            .rev()
            .find_map(|e| match e {
                Element::Diagram(d) => Some(Spec::from_map(&d.s)),
                _ => None,
            })
            .unwrap();
        assert!(last.tf.starts_with("T(s) = 2/("), "{}", last.tf);
        assert_eq!(last.poles.len(), 3);
    }

    #[test]
    fn a_bode_chart_keeps_drawn_asymptotes_as_ink() {
        let (mut ed, chart) = editor_with_chart();
        ed.change_coordinate_system(|s, _| *s = Kind::BodeMagnitude.spec());
        let axes = chart_axes(&ed, &chart);
        let line = stroke_through(&axes, &[[-1.0, 0.0], [0.0, 0.0], [2.0, -40.0]]);
        assert!(!ed.try_signal(&line));
    }

    #[test]
    fn the_offer_builds_the_kind_that_was_tapped() {
        let chart = editor_with_chart().0;
        let id = chart.sel[0].clone();
        let axes = chart_axes(&chart, &id);
        let draw = |kind: Kind| {
            let mut ed = editor_pages(1, Tool::Pen("BALLPOINT"));
            ed.zoom = 1.;
            let wave = hand_curve(&axes, |x| (x * std::f64::consts::PI).sin(), 0., 4., "w", -1);
            ed.append_element(wave);
            assert!(ed.after_sketch(100));
            ed.accept_chart_offer(200, signal_domain::Reading::new(kind, None));
            ed
        };
        let ed = draw(Kind::SpectrumNorm);
        let (_, sig, axes) = ed.selected_signal().unwrap();
        assert!(axes.geo().spec.x_pi);
        assert_eq!(Kind::of(&axes.geo().spec), Kind::SpectrumNorm);
        // One drawn unit is π/2: a period of 2 units becomes π.
        assert!((sig.period.unwrap() - std::f64::consts::PI).abs() < 1e-5);
        let ed = draw(Kind::Sequence);
        let (shape, sig, axes) = ed.selected_signal().unwrap();
        assert_eq!(sig.form, Form::Discrete);
        assert_eq!(Kind::of(&axes.geo().spec), Kind::Sequence);
        assert!(signal::discrete_stems(&shape).len() >= 4);
        let ed = draw(Kind::Spectrum);
        let (_, _, axes) = ed.selected_signal().unwrap();
        assert_eq!(axes.geo().spec.x_name, "f");
    }

    /// User feedback 2026-12-18: a drawn wave asks what it is and on which axis. Over ωt it becomes sin(ωt + φ) with
    /// the phase on 15°, as y(x) with x in π a function.
    #[test]
    fn the_offer_asks_for_the_axis_of_a_drawn_wave() {
        let chart = editor_with_chart().0;
        let id = chart.sel[0].clone();
        let axes = chart_axes(&chart, &id);
        for (kind, axis, name) in [
            (Kind::Time, signal_domain::WaveAxis::Angle, "ωt"),
            (Kind::Function, signal_domain::WaveAxis::Angle, "x"),
            (Kind::Time, signal_domain::WaveAxis::Seconds, "t/s"),
        ] {
            let mut ed = editor_pages(1, Tool::Pen("BALLPOINT"));
            ed.zoom = 1.;
            let wave = hand_curve(&axes, |x| (x * std::f64::consts::PI).sin(), 0., 4., "w", -1);
            ed.append_element(wave);
            assert!(ed.after_sketch(100));
            assert!(
                ed.signal
                    .offer
                    .as_ref()
                    .is_some_and(|o| o.proposal.signal.is_some_and(|s| s.period.is_some())),
                "a wave: the offer will ask for the axis"
            );
            ed.accept_chart_offer(200, signal_domain::Reading::new(kind, Some(axis)));
            let (_, sig, axes) = ed.selected_signal().unwrap();
            let spec = &axes.geo().spec;
            assert_eq!((spec.x_name.as_str(), Kind::of(spec)), (name, kind));
            let period = if axis == signal_domain::WaveAxis::Seconds {
                1.0
            } else {
                std::f64::consts::TAU
            };
            assert!(
                (sig.period.unwrap() - period).abs() < 1e-5,
                "{name}: {:?}",
                sig.period
            );
            if axis == signal_domain::WaveAxis::Angle {
                let steps = sig.t0 / (std::f64::consts::TAU / 24.0);
                assert!(
                    (steps - steps.round()).abs() < 1e-6,
                    "phase on 15°: {}",
                    sig.t0
                );
            }
        }
    }

    /// Three sines of one frequency: the bar proposes their phasor diagram, which shows all three with the phase
    /// shifts against the first one; two sines: H(jω) first.
    #[test]
    fn three_sines_are_proposed_as_a_phasor_diagram_with_their_phase_shifts() {
        let (mut ed, chart) = editor_with_chart();
        let axes = chart_axes(&ed, &chart);
        let mut ids = Vec::new();
        for (k, (t0, color)) in [
            (0.0, -16776961),
            (2.0 / 3.0, -65536),
            (4.0 / 3.0, -16744448),
        ]
        .into_iter()
        .enumerate()
        {
            let mut x = pulse(Form::Sine, 1.0, 1.0);
            (x.period, x.t0) = (Some(2.0), t0);
            ids.push(put_signal(&mut ed, &axes, x, &format!("s{k}"), color));
            if k == 1 {
                assert_eq!(
                    ed.chart_suggestions(&chart)[0],
                    signal_domain::Suggestion::PhasorTransfer(0, 1),
                    "two sines: H(jω) first"
                );
            }
        }
        let list = ed.chart_suggestions(&chart);
        assert_eq!(list[0], signal_domain::Suggestion::Phasors(vec![0, 1, 2]));
        let before = ed.elements().len();
        ed.transform_chart(
            &chart,
            TransformMode::Phasors {
                ids: ids.clone(),
                pair: None,
            },
            None,
        );
        let curves: Vec<&DocShape> = ed.elements()[before..]
            .iter()
            .filter_map(|e| match e {
                Element::Shape(s) => Some(s),
                _ => None,
            })
            .collect();
        let labels: Vec<String> = curves
            .iter()
            .map(|c| signal::equation(c).unwrap_or_default().to_owned())
            .collect();
        // Three phasors, two arcs, and the three line-to-line phasors of the balanced system.
        assert_eq!(curves.len(), 8, "{labels:?}");
        assert!(
            labels[5].starts_with("X₁₂ = X₁ − X₂ = 1,732∠30°"),
            "{labels:?}"
        );
        assert!(labels[3].starts_with("∠X₂ − ∠X₁ = −120°"), "{labels:?}");
        assert!(labels[4].starts_with("∠X₃ − ∠X₁ = 120°"), "{labels:?}");
        // The arcs take the color of the phasor they lead to.
        assert_eq!((curves[3].c, curves[4].c), (-65536, -16744448));
        assert!(
            signal::extra_rows(curves[0])
                .iter()
                .any(|(w, _)| w == "Symmetrisches Drehstromsystem")
        );
    }

    #[test]
    fn keypad_numbers_take_pi_fractions_and_commas() {
        assert_eq!(number_value("1,5"), Some(1.5));
        assert_eq!(number_value("-2"), Some(-2.0));
        assert_eq!(number_value("−2"), Some(-2.0));
        assert!((number_value("2π").unwrap() - std::f64::consts::TAU).abs() < 1e-12);
        assert!((number_value("π/2").unwrap() - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
        assert_eq!(number_value("1/4"), Some(0.25));
        assert_eq!(number_value("t"), None);
        assert_eq!(number_value(""), None);
    }

    #[test]
    fn the_keypad_types_into_the_entry_and_takes_it() {
        let (mut ed, chart) = editor_with_chart();
        let axes = chart_axes(&ed, &chart);
        let mut sine = pulse(Form::Sine, 1.0, 2.0);
        sine.period = Some(2.0);
        let id = put_signal(&mut ed, &axes, sine, "s", -16776961);
        ed.sel = vec![id];
        ed.enter_value("s", Field::Period, String::new());
        let e = ed.signal.entry.as_mut().unwrap();
        e.text = "3".into();
        let entry = ed.signal.entry.take().unwrap();
        assert!(ed.save_entry(&entry));
        assert_eq!(ed.selected_signal().unwrap().1.period, Some(3.0));
    }

    fn chart_of_kind(kind: Kind) -> (Editor, String) {
        let (mut ed, chart) = editor_with_chart();
        ed.change_coordinate_system(|s, d| {
            *s = kind.spec();
            if let Some(h) = diagram::equal_scale_height(s, d.w) {
                d.h = h;
            }
        });
        ed.sel = vec![chart.clone()];
        (ed, chart)
    }

    fn type_transfer(ed: &mut Editor, chart: &str, text: &str) -> bool {
        ed.enter_value(chart, Field::Transfer, String::new());
        let mut e = ed.signal.entry.take().unwrap();
        e.text = text.into();
        ed.save_entry(&e)
    }

    #[test]
    fn a_typed_h_of_s_places_poles_and_grows_the_s_plane() {
        let (mut ed, chart) = chart_of_kind(Kind::Complex);
        assert!(!type_transfer(&mut ed, &chart, "1/(s+"));
        assert!(ed.signal.reason.is_some());
        assert!(type_transfer(
            &mut ed,
            &chart,
            "1/(10^-7 s^2 + 2·10^-4 s + 1)"
        ));
        let spec = chart_axes(&ed, &chart).geo().spec.clone();
        assert_eq!(spec.poles.len(), 2);
        assert!(spec.x.max >= 3000.0 && spec.y.max >= 3000.0, "{:?}", spec.x);
        assert!(spec.tf.contains("10^-7"));
        let options = signal_domain::transforms(&spec, 0, false);
        assert!(options.contains(&Transform::SBode));
        // Bode beside it, in Hz.
        let before = ed.elements().len();
        ed.transform_chart(&chart, TransformMode::SPlaneToBode, None);
        let bode: Vec<Spec> = ed.elements()[before..]
            .iter()
            .filter_map(|e| match e {
                Element::Diagram(d) => Some(Spec::from_map(&d.s)),
                _ => None,
            })
            .collect();
        assert_eq!(bode.len(), 2);
        assert_eq!(bode[0].x_name, "f");
        ed.do_undo();
        // Moving a pole by hand drops the formula.
        let axes = chart_axes(&ed, &chart);
        let p = axes.page(axes.geo().spec.poles[0]);
        assert!(ed.begin_signal_drag(Source::Maus, p[0] as f32, p[1] as f32));
        ed.finish_signal_drag(Source::Maus, p[0] as f32 - 30.0, p[1] as f32);
        assert!(chart_axes(&ed, &chart).geo().spec.tf.is_empty());
    }

    #[test]
    fn a_typed_h_of_s_in_a_bode_chart_draws_its_curve() {
        let (mut ed, chart) = chart_of_kind(Kind::BodeMagnitude);
        assert!(type_transfer(&mut ed, &chart, "10^3·s/(s^2+100s+10^6)"));
        let spec = chart_axes(&ed, &chart).geo().spec.clone();
        assert_eq!(Kind::of(&spec), Kind::BodeMagnitude);
        assert_eq!(spec.x_name, "f");
        assert_eq!(ed.page_charts().len(), 1);
        assert_eq!(ed.chart_cache()[0].signals.len(), 1);
        // Typed again: the curve is replaced, not added.
        assert!(type_transfer(&mut ed, &chart, "1/(s+1)"));
        assert_eq!(ed.chart_cache()[0].signals.len(), 1);
    }

    #[test]
    fn a_typed_h_of_z_sets_the_unit_circle_and_its_transforms_keep_the_gain() {
        let (mut ed, chart) = chart_of_kind(Kind::ZPlane);
        assert!(type_transfer(&mut ed, &chart, "0.1z/(z-0.9)"));
        let spec = chart_axes(&ed, &chart).geo().spec.clone();
        assert_eq!(spec.poles, vec![[0.9, 0.0]]);
        assert_eq!(spec.zeros, vec![[0.0, 0.0]]);
        assert!(signal_domain::transforms(&spec, 0, false).contains(&Transform::PhaseResponse));
        let before = ed.elements().len();
        ed.transform_chart(&chart, TransformMode::ZPlaneToImpulse, None);
        let stems = ed.elements()[before..]
            .iter()
            .find_map(|e| match e {
                Element::Shape(s) => Some(signal::discrete_stems(s)),
                _ => None,
            })
            .unwrap();
        assert!((stems[0][1] - 0.1).abs() < 1e-6);
    }

    #[test]
    fn poles_drawn_into_the_s_plane_are_taken_and_other_strokes_stay_ink() {
        let (mut ed, chart) = chart_of_kind(Kind::Complex);
        let axes = chart_axes(&ed, &chart);
        let wave = hand_curve(&axes, |x| x.sin(), -4., 4., "w", -1);
        assert!(!ed.try_signal(&wave));
        let x1 = stroke_through(&axes, &[[-2.3, 0.3], [-1.7, -0.3]]);
        let x2 = stroke_through(&axes, &[[-2.3, -0.3], [-1.7, 0.3]]);
        ed.append_element(x1);
        assert!(ed.try_signal(&x2) || !chart_axes(&ed, &chart).geo().spec.poles.is_empty());
        let poles = chart_axes(&ed, &chart).geo().spec.poles.clone();
        assert_eq!(poles.len(), 1);
        assert!((poles[0][0] + 2.0).abs() < 0.3);
    }

    pub(super) fn zigzag(axes: &Axes, t0: f64, t1: f64, y0: f64, y1: f64) -> Element {
        let corners: Vec<[f64; 2]> = (0..=10)
            .map(|i| {
                let t = t0 + (t1 - t0) * f64::from(i) / 10.0;
                [t, if i % 2 == 0 { y0 } else { y1 }]
            })
            .collect();
        stroke_through(axes, &corners)
    }

    pub(super) fn areas(ed: &Editor) -> Vec<DocShape> {
        ed.elements()
            .iter()
            .filter_map(|e| match e {
                Element::Shape(s) if s.extra.contains_key("area") => Some(s.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_scribble_between_a_sine_and_a_line_fills_that_area_with_its_integral() {
        let (mut ed, chart) = editor_with_chart();
        let axes = chart_axes(&ed, &chart);
        let mut sine = pulse(Form::Sine, 1.5, 4.0);
        sine.period = Some(4.0);
        let s_id = put_signal(&mut ed, &axes, sine, "sin", -16776961);
        let mut line = Signal::new(Form::Equation, 0.0, 1.0).shape(
            &axes,
            "line".into(),
            "BALLPOINT",
            -32768,
            2.0,
        );
        assert!(Signal::set_equation(&mut line, &axes, "0.2*t + 0.3"));
        ed.elements_mut().push(Element::Shape(line));
        ed.invalidate_shapes();
        let before = ed.undo.len();
        assert!(ed.try_signal(&zigzag(&axes, 0.6, 1.4, 0.7, 1.2)));
        let found = areas(&ed);
        assert_eq!(found.len(), 1);
        let info = &found[0].extra["area"];
        assert_eq!(info["up"], s_id.as_str());
        assert_eq!(info["lo"], "line");
        // The ends are where the sine meets the line.
        let a = info["a"].as_f64().unwrap();
        let b = info["b"].as_f64().unwrap();
        let f = |t: f64| 1.5 * (std::f64::consts::TAU * t / 4.0).sin() - (0.2 * t + 0.3);
        assert!(f(a).abs() < 1e-4 && f(b).abs() < 1e-4, "{a} {b}");
        assert!(kritzel_core::region_fill::is_region(&found[0]));
        assert!(chart_axes(&ed, &chart).geo().spec.formulas);
        assert_eq!(ed.page_charts().len(), 1);
        assert_eq!(ed.chart_cache()[0].areas.len(), 1);
        // Two undo steps: the ink comes back, then nothing.
        assert_eq!(ed.undo.len(), before + 2);
        ed.do_undo();
        assert!(areas(&ed).is_empty());
    }

    #[test]
    fn drawn_vertical_lines_close_the_area_and_the_setting_keeps_formulas_away() {
        let (mut ed, chart) = editor_with_chart();
        ed.chart_formulas = false;
        let axes = chart_axes(&ed, &chart);
        let mut sine = pulse(Form::Sine, 1.5, 4.0);
        sine.period = Some(4.0);
        put_signal(&mut ed, &axes, sine, "sin", -16776961);
        for (i, t) in [0.5, 1.52].into_iter().enumerate() {
            let mut l = stroke_through(&axes, &[[t, -0.3], [t, 1.8]]);
            if let Element::Stroke(s) = &mut l {
                s.id = format!("v{i}");
            }
            ed.elements_mut().push(l);
        }
        ed.invalidate_shapes();
        assert!(ed.try_signal(&zigzag(&axes, 0.8, 1.2, 0.2, 1.0)));
        let found = areas(&ed);
        let info = &found[0].extra["area"];
        assert!((info["a"].as_f64().unwrap() - 0.5).abs() < 1e-9);
        assert!(
            (info["b"].as_f64().unwrap() - 1.5).abs() < 1e-9,
            "{}",
            info["b"]
        );
        assert_eq!(info["lo"], "");
        assert!(!chart_axes(&ed, &chart).geo().spec.formulas);
    }

    #[test]
    fn the_look_of_a_filled_area_can_be_switched() {
        let mut shape = DocShape {
            id: "a".into(),
            k: "POLY".into(),
            pen: "BALLPOINT".into(),
            c: 0x123456,
            w: 1.5,
            p: vec![0., 0., 10., 0., 10., 10.],
            d: None,
            f: Some(0x5912_3456),
            extra: Default::default(),
        };
        shape
            .extra
            .insert(kritzel_core::region_fill::REGION_KEY.into(), true.into());
        set_area_look(&mut shape, AreaLook::Hatch, 3);
        assert!(kritzel_core::sketch::pattern_fill(&shape).is_some());
        set_area_look(&mut shape, AreaLook::Highlighter, 3);
        assert!(kritzel_core::sketch::pattern_fill(&shape).is_none());
        assert_eq!(shape.f, Some(0x3812_3456));
    }

    #[test]
    fn filled_areas_refit_live_when_the_curve_changes() {
        let (mut ed, chart) = editor_with_chart();
        let axes = chart_axes(&ed, &chart);
        let mut sine = pulse(Form::Sine, 1.0, 2.0);
        sine.period = Some(2.0);
        let s_id = put_signal(&mut ed, &axes, sine, "sin", -16776961);
        assert!(ed.try_signal(&zigzag(&axes, 0.2, 0.8, 0.2, 0.7)));
        let orig_area = areas(&ed)[0].extra["area"]["A"].as_f64().unwrap();
        // ∫₀¹ sin(πt) dt = 2/π ≈ 0.6366
        assert!(
            (orig_area - 2.0 / std::f64::consts::PI).abs() < 1e-2,
            "{orig_area}"
        );

        // Doubling the amplitude updates the filled area polygon and integral immediately.
        ed.sel = vec![s_id.clone()];
        ed.change_signal(|s, _| Signal { height: 2.0, ..s });
        let grown_area = areas(&ed)[0].extra["area"]["A"].as_f64().unwrap();
        assert!(
            (grown_area - 4.0 / std::f64::consts::PI).abs() < 1e-2,
            "{grown_area}"
        );

        // Editing the equation directly also refits the filled area and its integral.
        ed.enter_value(&s_id, Field::Equation, "0.5*sin(pi*t)".into());
        let entry = ed.signal.entry.take().unwrap();
        assert!(ed.save_entry(&entry));
        let shrunk_area = areas(&ed)[0].extra["area"]["A"].as_f64().unwrap();
        assert!(
            (shrunk_area - 1.0 / std::f64::consts::PI).abs() < 1e-2,
            "{shrunk_area}"
        );
    }

    #[test]
    fn a_filled_area_keeps_its_curves_when_another_is_drawn_through_it() {
        let (mut ed, chart) = editor_with_chart();
        let axes = chart_axes(&ed, &chart);
        let mut sine = pulse(Form::Sine, 1.0, 2.0);
        sine.period = Some(2.0);
        let s_id = put_signal(&mut ed, &axes, sine, "sin", -16776961);
        assert!(ed.try_signal(&zigzag(&axes, 0.2, 0.8, 0.2, 0.7)));
        let before = areas(&ed)[0].clone();
        // A constant at 0.3 runs right through the filled area.
        let mut line = pulse(Form::Line, 0.0, 1.0);
        line.base = 0.3;
        put_signal(&mut ed, &axes, line, "c", -65536);
        ed.refit_chart_areas(&chart);
        let after = areas(&ed)[0].clone();
        assert_eq!(
            after.extra["area"], before.extra["area"],
            "same curves, same integral"
        );
        assert_eq!(after.p, before.p);
        // Its own curve still moves it.
        ed.sel = vec![s_id];
        ed.change_signal(|s, _| Signal { height: 2.0, ..s });
        let grown = areas(&ed)[0].extra["area"]["A"].as_f64().unwrap();
        assert!((grown - 4.0 / std::f64::consts::PI).abs() < 1e-2, "{grown}");
    }

    #[test]
    fn drawn_straight_line_and_constant_offer_segment_or_full_line() {
        let (mut ed, chart) = editor_with_chart();
        let axes = chart_axes(&ed, &chart);
        // A short straight slanted line starts as a finite segment and opens the six-second choice.
        let slanted = stroke_through(&axes, &[[0.0, 0.5], [2.0, 1.5]]);
        assert!(ed.try_signal(&slanted));
        let offer = ed.signal.line_offer.as_ref().expect("line offer");
        assert_eq!(offer.mode, LineMode::Segment);
        let id = offer.id.clone();
        let read_sig = |ed: &Editor| -> Signal {
            ed.elements()
                .iter()
                .find_map(|e| match e {
                    Element::Shape(s) if s.id == id => Signal::of(s),
                    _ => None,
                })
                .unwrap()
        };
        let sig = read_sig(&ed);
        assert_eq!(
            (sig.form, sig.from, sig.to),
            (Form::Line, Some(0.0), Some(2.0))
        );

        // Switching to "Durchgehende Gerade" extends across the entire axis.
        ed.apply_line_offer(LineMode::Full, 1000);
        let sig = read_sig(&ed);
        assert_eq!((sig.form, sig.from, sig.to), (Form::Line, None, None));

        // Switching back to "Strecke" restores the exact point-to-point endpoints.
        ed.apply_line_offer(LineMode::Segment, 1200);
        let sig = read_sig(&ed);
        assert_eq!(
            (sig.form, sig.from, sig.to),
            (Form::Line, Some(0.0), Some(2.0))
        );

        // A horizontal constant is also recognized cleanly and offers the same toggle.
        let constant = stroke_through(&axes, &[[1.0, 1.5], [3.0, 1.5]]);
        assert!(ed.try_signal(&constant));
        let c_id = ed
            .signal
            .line_offer
            .as_ref()
            .expect("constant offer")
            .id
            .clone();
        let c_sig = ed
            .elements()
            .iter()
            .find_map(|e| match e {
                Element::Shape(s) if s.id == c_id => Signal::of(s),
                _ => None,
            })
            .unwrap();
        assert_eq!(
            (c_sig.form, c_sig.height, c_sig.base),
            (Form::Line, 0.0, 1.5)
        );
    }

    /// `cargo test -p kritzel-desktop --lib signal_ux_snapshots -- --ignored`: the bar of a whole chart and of one
    /// signal, the keypad, the Bode pair and the offer after a sketch, under `target/onenote-qa/`.
    #[test]
    #[ignore = "writes PNGs to target/onenote-qa"]
    fn signal_ux_snapshots() {
        use crate::qa_render;
        const BLUE: i64 = 0xFF1F5FBF_u32 as i32 as i64;
        const RED: i64 = 0xFFC62828_u32 as i32 as i64;
        let render = |ed: &mut Editor, name: &str, height: f32| {
            let ctx = egui::Context::default();
            crate::theme::install_fonts(&ctx);
            Theme::LIGHT.apply(&ctx);
            let mut icons = crate::icons::Icons::default();
            ed.text_icons = crate::icons::Icons::default();
            let mut output: Option<egui::FullOutput> = None;
            for i in 0..6 {
                if let Some(out) = output.as_mut() {
                    qa_render::upload(out);
                }
                output = Some(ctx.run_ui(qa_render::input(1216.0, height, i), |ui| {
                    ed.editor_ui(
                        ui,
                        &Theme::LIGHT,
                        &mut icons,
                        &PenFrame {
                            samples: vec![],
                            near: false,
                        },
                        false,
                    );
                }));
            }
            qa_render::save(&ctx, output.unwrap(), 1216.0, height, name);
        };
        let meta: kritzel_core::DocMeta = serde_json::from_value(serde_json::json!({
            "id": "ux", "title": "UX", "folder": "",
            "pages": [{"id": "p1", "w": 1100, "h": 842, "tpl": "GRID"}]
        }))
        .unwrap();
        let mut ed = Editor::new(KritzelFile::new(meta), None);
        ed.tool = Tool::Pen("BALLPOINT");
        ed.zoom = 1.0;
        ed.insert_coordinate_system(Some((40.0, 140.0)));
        let chart = ed.sel[0].clone();
        let axes = chart_axes(&ed, &chart);
        let x = put_signal(&mut ed, &axes, pulse(Form::Dirac, 1.0, 1.0), "x", BLUE);
        let y = put_signal(&mut ed, &axes, pulse(Form::Exp, 1.5, 1.0), "y", RED);
        // The compact bar at the selection ("Auswahlleiste oben in der Mitte" off), as most users have it.
        ed.selection_bar_top = false;
        ed.sel = vec![chart.clone()];
        render(&mut ed, "signal-ux-0a-kompakt-diagramm", 560.);
        ed.sel = vec![y.clone()];
        render(&mut ed, "signal-ux-0b-kompakt-signal", 560.);
        ed.enter_value(&y, Field::Height, "1,5".into());
        render(&mut ed, "signal-ux-0c-kompakt-tastenfeld", 620.);
        ed.signal.entry = None;
        ed.selection_bar_top = true;
        ed.sel = vec![chart.clone()];
        render(&mut ed, "signal-ux-1-ganzes-diagramm", 560.);
        ed.sel = vec![y.clone()];
        render(&mut ed, "signal-ux-2-ein-signal", 560.);
        ed.enter_value(&y, Field::Height, "1,5".into());
        render(&mut ed, "signal-ux-3-tastenfeld", 620.);
        ed.signal.entry = None;
        ed.transform_chart(
            &chart,
            TransformMode::TransferBode {
                input: x.clone(),
                output: y.clone(),
            },
            None,
        );
        render(&mut ed, "signal-ux-4-bode-aus-zwei-signalen", 760.);
        // The offer after a free sketch asks for the kind.
        let mut ed = editor_pages(1, Tool::Pen("BALLPOINT"));
        ed.zoom = 1.;
        let wave = hand_curve(&axes, |t| (t * std::f64::consts::PI).sin(), 0., 4., "w", -1);
        ed.append_element(wave);
        assert!(ed.after_sketch(0));
        render(&mut ed, "signal-ux-5-angebot-mit-art", 560.);
        // One tap makes the chart; the other tiles stay for a moment.
        ed.accept_chart_offer(100, signal_domain::Reading::WAVE[0]);
        render(&mut ed, "signal-ux-5b-angebot-achse", 560.);
        // A typed H(s): the s-plane with its poles and zero, the keypad, and the Bode plot in Hz beside it.
        let meta: kritzel_core::DocMeta = serde_json::from_value(serde_json::json!({
            "id": "ux2", "title": "UX 2", "folder": "",
            "pages": [{"id": "p1", "w": 1100, "h": 842, "tpl": "GRID"}]
        }))
        .unwrap();
        let mut ed = Editor::new(KritzelFile::new(meta), None);
        ed.tool = Tool::Pen("BALLPOINT");
        ed.zoom = 1.0;
        ed.insert_coordinate_system(Some((40.0, 140.0)));
        let s_plane = ed.sel[0].clone();
        ed.change_coordinate_system(|s, d| {
            *s = Kind::Complex.spec();
            d.w = 320.0;
            if let Some(h) = diagram::equal_scale_height(s, d.w) {
                d.h = h;
            }
        });
        ed.enter_value(&s_plane, Field::Transfer, "10^3·s/(s^2+100s+10^6".into());
        render(&mut ed, "signal-ux-6-h-von-s-tastenfeld", 760.);
        let entry = ed.signal.entry.take().unwrap();
        assert!(ed.save_transfer(&format!("{})", entry.text)));
        ed.transform_chart(&s_plane, TransformMode::SPlaneToBode, None);
        ed.sel = vec![s_plane.clone()];
        render(&mut ed, "signal-ux-7-s-ebene-und-bode-in-hz", 760.);
        // Control engineering on a typed loop: Nyquist curve with its margins, step response, closed loop.
        let meta: kritzel_core::DocMeta = serde_json::from_value(serde_json::json!({
            "id": "ux4", "title": "UX 4", "folder": "",
            "pages": [{"id": "p1", "w": 1100, "h": 1100, "tpl": "GRID"}]
        }))
        .unwrap();
        let mut ed = Editor::new(KritzelFile::new(meta), None);
        ed.tool = Tool::Pen("BALLPOINT");
        ed.zoom = 0.8;
        ed.insert_coordinate_system(Some((40.0, 140.0)));
        let loop_plane = ed.sel[0].clone();
        ed.change_coordinate_system(|s, d| {
            *s = Kind::Complex.spec();
            d.w = 260.0;
            if let Some(h) = diagram::equal_scale_height(s, d.w) {
                d.h = h;
            }
        });
        assert!(ed.save_transfer("2/(s+1)^3"));
        ed.transform_chart(&loop_plane, TransformMode::SPlaneNyquist, None);
        let nyquist = ed.sel[0].clone();
        ed.set_formula_panel(&nyquist, true);
        ed.transform_chart(&loop_plane, TransformMode::SPlaneStep, None);
        let step = ed.sel[0].clone();
        ed.set_formula_panel(&step, true);
        ed.sel.clear();
        render(&mut ed, "signal-ux-8-ortskurve-und-sprungantwort", 900.);
        // Two sines: phasors and H(jω) in every form.
        let meta: kritzel_core::DocMeta = serde_json::from_value(serde_json::json!({
            "id": "ux5", "title": "UX 5", "folder": "",
            "pages": [{"id": "p1", "w": 1100, "h": 842, "tpl": "GRID"}]
        }))
        .unwrap();
        let mut ed = Editor::new(KritzelFile::new(meta), None);
        ed.tool = Tool::Pen("BALLPOINT");
        ed.zoom = 0.9;
        ed.insert_coordinate_system(Some((40.0, 140.0)));
        let chart = ed.sel[0].clone();
        let axes = chart_axes(&ed, &chart);
        let mut sx = pulse(Form::Sine, 1.5, 1.0);
        sx.period = Some(2.0);
        let mut sy = sx;
        (sy.height, sy.t0) = (0.9, 0.25);
        let xi = put_signal(&mut ed, &axes, sx, "x", BLUE);
        let yi = put_signal(&mut ed, &axes, sy, "y", RED);
        ed.transform_chart(
            &chart,
            TransformMode::Phasors {
                ids: vec![xi.clone(), yi.clone()],
                pair: Some((xi, yi)),
            },
            None,
        );
        let plane = ed.sel[0].clone();
        ed.set_formula_panel(&plane, true);
        ed.sel = vec![chart.clone()];
        render(&mut ed, "signal-ux-9-zeiger-und-h-von-j-omega", 760.);
        // Three sines 120° apart over ωt: the bar proposes the phasor diagram; it shows the shifts and the zero sum.
        let meta: kritzel_core::DocMeta = serde_json::from_value(serde_json::json!({
            "id": "ux6", "title": "UX 6", "folder": "",
            "pages": [{"id": "p1", "w": 1100, "h": 842, "tpl": "GRID"}]
        }))
        .unwrap();
        let mut ed = Editor::new(KritzelFile::new(meta), None);
        ed.tool = Tool::Pen("BALLPOINT");
        ed.zoom = 0.9;
        ed.insert_coordinate_system(Some((40.0, 140.0)));
        let chart = ed.sel[0].clone();
        ed.change_coordinate_system(|s, _| {
            s.x = diagram::Axis {
                min: 0.0,
                max: 4.0 * std::f64::consts::PI,
                step: std::f64::consts::FRAC_PI_2,
            };
            s.y = diagram::Axis {
                min: -1.5,
                max: 1.5,
                step: 0.5,
            };
            s.x_pi = true;
            s.x_name = "ωt".into();
        });
        let axes = chart_axes(&ed, &chart);
        assert_eq!(Kind::of(&axes.geo().spec), Kind::Time);
        let tau = std::f64::consts::TAU;
        let mut ids = Vec::new();
        for (k, color) in [BLUE, RED, 0xFF2E7D32_u32 as i32 as i64]
            .into_iter()
            .enumerate()
        {
            let mut sg = pulse(Form::Sine, 1.0, tau);
            (sg.period, sg.t0) = (Some(tau), k as f64 * tau / 3.0);
            ids.push(put_signal(&mut ed, &axes, sg, &format!("L{k}"), color));
        }
        ed.sel = vec![chart.clone()];
        render(&mut ed, "signal-ux-12-drei-sinus-vorschlag", 560.);
        ed.transform_chart(&chart, TransformMode::Phasors { ids, pair: None }, None);
        let plane = ed.sel[0].clone();
        ed.set_formula_panel(&plane, true);
        ed.sel.clear();
        render(&mut ed, "signal-ux-13-drehstrom-zeiger", 760.);
        // The formula box: a sine with a shaded range (its integral as a row) and a pulse, worked on and as a legend.
        let meta: kritzel_core::DocMeta = serde_json::from_value(serde_json::json!({
            "id": "ux3", "title": "UX 3", "folder": "",
            "pages": [{"id": "p1", "w": 1100, "h": 842, "tpl": "GRID"}]
        }))
        .unwrap();
        let mut ed = Editor::new(KritzelFile::new(meta), None);
        ed.tool = Tool::Pen("BALLPOINT");
        ed.zoom = 1.0;
        ed.selection_bar_top = false;
        ed.insert_coordinate_system(Some((40.0, 160.0)));
        let chart = ed.sel[0].clone();
        let axes = chart_axes(&ed, &chart);
        let mut sine = pulse(Form::Sine, 1.5, 2.0);
        sine.period = Some(2.0);
        let s_id = put_signal(&mut ed, &axes, sine, "sin", BLUE);
        let r_id = put_signal(&mut ed, &axes, pulse(Form::Rect, 1.0, 1.0), "rect", RED);
        if let Some(Element::Shape(sh)) =
            ed.elements_mut().iter_mut().find(|e| e.id() == Some("sin"))
        {
            signal::set_shade(sh, &axes, Shade::Hatch, Some((0.0, 1.0)));
        }
        ed.set_formula_panel(&chart, true);
        ed.invalidate_shapes();
        ed.sel = vec![chart.clone()];
        render(&mut ed, "signal-ux-8-formelbox-bearbeiten", 620.);
        ed.edit_chart(&chart, false, |s| s.formulas_hidden = vec![r_id.clone()]);
        ed.sel.clear();
        ed.signal.focus = None;
        render(&mut ed, "signal-ux-9-formelbox-legende", 620.);
        ed.sel = vec![s_id.clone()];
        ed.enter_value(&s_id, Field::Equation, "1.5*sin(pi*t)".into());
        if let Some(e) = ed.signal.entry.as_mut() {
            e.panel = Some(chart.clone());
        }
        render(&mut ed, "signal-ux-10-formelbox-tastenfeld", 760.);
        // Smart fill: a scribble between a sine and a line becomes that area, with ∫ (x₁ − x₂) dt in the box.
        ed.signal.entry = None;
        let mut line = Signal::new(Form::Equation, 0.0, 1.0).shape(
            &axes,
            "line".into(),
            "BALLPOINT",
            0xFFEF6C00_u32 as i32 as i64,
            2.0,
        );
        assert!(Signal::set_equation(&mut line, &axes, "0.25*t + 0.2"));
        ed.elements_mut().push(Element::Shape(line));
        ed.invalidate_shapes();
        let mut scribble = zigzag(&axes, 2.3, 2.7, 1.0, 1.25);
        if let Element::Stroke(st) = &mut scribble {
            st.c = 0xFF8E24AA_u32 as i32 as i64;
        }
        ed.sel.clear();
        assert!(ed.try_signal(&scribble));
        ed.sel = vec![chart.clone()];
        render(&mut ed, "signal-ux-11-flaeche-ausmalen", 620.);
    }

    #[test]
    fn study_linked_operations_and_separate_bode_sources() {
        let (mut ed, chart) = editor_with_chart();
        let axes = chart_axes(&ed, &chart);
        let a = put_signal(&mut ed, &axes, pulse(Form::Rect, 1., 1.), "a", -65536);
        let b = put_signal(&mut ed, &axes, pulse(Form::Rect, 2., 1.), "b", -65536);
        for slide in [false, true] {
            let mode = TransformMode::Overlay {
                a: a.clone(),
                b: b.clone(),
                slide,
            };
            let link = ed.new_link(&chart, &mode, None).unwrap();
            let read = TransformMode::from_link(&link).unwrap();
            let result = ed.compute_transform(&chart, &read, &[], Some(1.)).unwrap();
            let TransformedContent::Curves(curves) = &result.results[0].content else {
                panic!()
            };
            assert_eq!(curves.len(), if slide { 3 } else { 1 });
            assert!(
                curves
                    .last()
                    .unwrap()
                    .pts
                    .iter()
                    .any(|p| p[1] == if slide { 2. } else { 3. })
            );
        }
        ed.insert_coordinate_system(Some((0., 500.)));
        let other = ed.sel[0].clone();
        let ax = chart_axes(&ed, &other);
        let y = put_signal(&mut ed, &ax, pulse(Form::Exp, 1., 1.), "out", -65536);
        let mode = TransformMode::TransferBode {
            input: a,
            output: y,
        };
        let link = ed.new_link(&chart, &mode, None).unwrap();
        assert_eq!(
            ed.compute_transform(&chart, &mode, &[], None)
                .unwrap()
                .results
                .len(),
            2
        );
        change_source_signal(&mut ed, "out", |s| s.height = 2.);
        assert_ne!(ed.link_fingerprint(&link), Some(link.fp));
    }

    #[test]
    fn study_time_bracket_moves_one_end_in_axis_units() {
        let (mut ed, id) = editor_with_chart();
        ed.change_coordinate_system(|s, _| s.study.bracket = Some([1., 3.]));
        let a = chart_axes(&ed, &id);
        let pt = a.geo().spec.bracket_handles().unwrap()[1];
        let [x, y] = a.page(pt);
        let end = a.page([4., pt[1]]);
        assert!(ed.begin_signal_drag(Source::Maus, x as f32, y as f32));
        ed.finish_signal_drag(Source::Maus, end[0] as f32, y as f32);
        let [a, b] = chart_axes(&ed, &id).geo().spec.study.bracket.unwrap();
        assert!((a - 1.).abs() < 1e-5 && (b - 4.).abs() < 1e-5);
        ed.do_undo();
        assert_eq!(
            chart_axes(&ed, &id).geo().spec.study.bracket,
            Some([1., 3.])
        );
    }

    #[test]
    fn study_control_and_points_are_independent() {
        let (mut ed, id) = chart_of_kind(Kind::Complex);
        assert!(ed.study_input(StudyInput::Point, "0,5; 1/4"));
        assert!(ed.study_input(StudyInput::Pid, "1;2;0"));
        let a = chart_axes(&ed, &id);
        assert_eq!(a.geo().spec.study.points, vec![[0.5, 0.25]]);
        assert_eq!(a.geo().spec.poles.len(), 1);
        assert!(ed.study_input(StudyInput::State, "0;1;-2;-3;0;1;1;0;0"));
        assert_eq!(chart_axes(&ed, &id).geo().spec.poles.len(), 2);
        assert!(!ed.study_input(StudyInput::Series, "-1;2;0;50"));
    }

    #[test]
    fn study_bode_pair_measures_both_parts_atomically_and_follows() {
        let (mut ed, chart) = editor_with_chart();
        let axes = chart_axes(&ed, &chart);
        let input = put_signal(&mut ed, &axes, pulse(Form::Dirac, 1., 1.), "x", -16776961);
        let output = put_signal(&mut ed, &axes, pulse(Form::Exp, 1., 1.), "y", -65536);
        ed.transform_chart(&chart, TransformMode::TransferBode { input, output }, None);
        let parts = |ed: &Editor| {
            ed.elements()
                .iter()
                .filter_map(|e| match e {
                    Element::Diagram(d) if d.id != chart => {
                        Some((d.id.clone(), Spec::from_map(&d.s)))
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let both = parts(&ed);
        let mag = &both[0].1;
        let phase = &both[1].1;
        ed.sel = vec![both[1].0.clone()];
        let before = ed.undo.len();
        assert!(!ed.study_input(StudyInput::Pair, "0;-1;30"));
        let m = (mag.y.min + mag.y.max) / 2.;
        let a = (phase.y.min + phase.y.max) / 2.;
        let f = 10_f64.powf((mag.x.min + mag.x.max) / 2.);
        assert!(
            ed.study_input(StudyInput::Pair, &format!("{f};{m};{a}")),
            "{:?}",
            ed.signal.reason
        );
        assert_eq!(ed.undo.len(), before + 1);
        change_source_signal(&mut ed, "y", |s| s.height *= 1.1);
        ed.follow_links(&egui::Context::default());
        let after = parts(&ed);
        for (i, v) in [m, a].into_iter().enumerate() {
            let pt = after[i].1.study.points[0];
            assert!((pt[0] - f).abs() < 1e-6 && (pt[1] - v).abs() < 1e-6);
        }
    }

    #[test]
    fn region_stylus_draws_once_and_cancel_preserves_the_previous_plot() {
        let (mut ed, id) = editor_with_chart();
        let p = Plot::default();
        ed.write_plot(&id, p);
        assert!(ed.save_surface("x² + y²"));
        let (d, _) = ed.selected_integral().unwrap();
        let x = (d.x + d.w / 2.) as f32;
        let y = (d.y + d.h / 2.) as f32;
        let undo = ed.undo.len();
        ed.signal.domain = Some(domain::Pad::new(&d, p));
        assert!(!ed.begin_signal_drag(Source::Touch, x, y));
        assert!(ed.begin_signal_drag(Source::Stift, x - 30., y - 30.));
        ed.move_signal_drag(Source::Stift, x + 30., y - 30.);
        ed.cancel_signal_drag();
        assert_eq!(ed.undo.len(), undo);
        for close in [false, true] {
            assert!(ed.begin_signal_drag(Source::Stift, x - 30., y - 30.));
            ed.move_signal_drag(Source::Stift, x + 30., y - 30.);
            ed.move_signal_drag(Source::Touch, x - 40., y + 50.);
            ed.move_signal_drag(Source::Stift, x + 30., y + 30.);
            ed.move_signal_drag(Source::Stift, x - 30., y + 30.);
            ed.finish_signal_drag(
                Source::Stift,
                x - 30.,
                if close { y - 30. } else { y + 30. },
            );
            assert_eq!(ed.undo.len(), undo + usize::from(close));
        }
        let (next, _) = ed.selected_integral().unwrap();
        assert_eq!(domain::region(&next).contours[0].len(), 4);
        assert!(!ed.editing_domain(&id));
        assert!(!ed.save_surface("sqrt(-1)"));
        assert_eq!(ed.selected_integral().unwrap().0, next);
        ed.do_undo();
        ed.sel = vec![id];
        assert_eq!(ed.selected_integral().unwrap().0, d);
    }

    #[test]
    fn region_complex_resize_has_no_stationary_chart_overlay() {
        for kind in [Kind::Complex, Kind::ZPlane] {
            let (mut ed, id) = chart_of_kind(kind);
            let axes = chart_axes(&ed, &id);
            let p = grip_point(&ed, &axes, ChartGrip::Resize);
            assert!(ed.begin_signal_drag(Source::Stift, p[0] as f32, p[1] as f32));
            let (x, y) = (p[0] as f32 + 80., p[1] as f32 + 80.);
            assert!(ed.move_sel_scale(x, y));
            let ctx = egui::Context::default();
            let rect = Rect::from_min_size(Pos2::ZERO, vec2(1100., 920.));
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(rect),
                    ..Default::default()
                },
                |ui| {
                    let painter = ui.ctx().layer_painter(egui::LayerId::new(
                        egui::Order::Foreground,
                        egui::Id::unique("chart"),
                    ));
                    ed.paint_signal_ui(&painter, &Theme::LIGHT, ed.view(rect));
                },
            );
            output.textures_delta.clear();
            assert!(
                !output
                    .shapes
                    .iter()
                    .any(|s| matches!(s.shape, Shape::Circle(_) | Shape::Rect(_)))
            );
            assert!(ed.finish_sel_scale(x, y));
            let now = chart_axes(&ed, &id);
            assert!(now.geo().w > axes.geo().w);
            assert!((now.geo().w / axes.geo().w - now.geo().h / axes.geo().h).abs() < 0.001);
        }
    }

    #[test]
    fn chart_connector_is_safe_at_large_distances_and_coincident_centers() {
        let a = Rect::from_center_size(pos2(32., 32.), vec2(64., 64.));
        let b = a.translate(vec2(1247.4261, 0.));
        assert_eq!(
            chart_connector(a, b),
            Some([a.right_center(), b.left_center()])
        );
        assert_eq!(chart_connector(a, a), None);
        assert_eq!(chart_connector(a, a.translate(vec2(3., 4.))), None);
    }

    #[test]
    fn integral_interaction_is_owned_reversible_and_has_a_dead_zone() {
        let (mut ed, id) = editor_with_chart();
        ed.write_plot(&id, Plot::default());
        let undo = ed.undo.len();
        let (d, p) = ed.selected_integral().unwrap();
        let (x, y) = ((d.x + d.w / 2.) as f32, (d.y + d.h / 2.) as f32);
        assert!(ed.selected_coordinate_system().is_none());
        assert_eq!(ed.signal_tap_target(x.into(), y.into()), Some(id.clone()));
        assert!(!ed.begin_signal_drag(Source::Touch, x, y));
        assert!(!ed.begin_signal_drag(Source::Stift, d.x as f32, y));
        assert!(ed.begin_signal_drag(Source::Stift, x, y));
        ed.move_signal_drag(Source::Touch, x + 80., y);
        ed.move_signal_drag(Source::Stift, x + 0.1, y);
        assert_eq!(ed.undo.len(), undo);
        ed.move_signal_drag(Source::Stift, x + 54., y + 40.);
        assert_ne!(ed.selected_integral().unwrap().1, p);
        ed.cancel_signal_drag();
        ed.sel = vec![d.id.clone()];
        assert_eq!(ed.selected_integral().unwrap().1, p);
        assert_eq!(ed.undo.len(), undo);
        ed.signal.integral_tool = Some((id, Adjust::Sweep));
        assert!(ed.begin_signal_drag(Source::Maus, x, y));
        ed.move_signal_drag(Source::Maus, x - 100., y);
        ed.finish_signal_drag(Source::Maus, x - 200., y);
        assert_eq!(ed.undo.len(), undo + 1);
        assert!(ed.selected_integral().unwrap().1.value() < p.value());
        ed.do_undo();
        ed.sel = vec![d.id.clone()];
        assert_eq!(ed.selected_integral().unwrap().1, p);
    }

    #[test]
    #[ignore = "regenerates the example notebook"]
    fn example_notebook_integrals() {
        use diagram::integral::Integral;
        let meta = serde_json::from_value(serde_json::json!({
            "id":"example-integrals","title":"Integrale in 3D","folder":"",
            "pages":[{"id":"p1","w":595,"h":842},{"id":"p2","w":595,"h":842},{"id":"p3","w":595,"h":842}]
        }))
        .unwrap();
        let mut ed = Editor::new(KritzelFile::new(meta), None);
        ed.elements_mut()
            .push(text("title", "Integrale in 3D", 34., 28., 21.));
        ed.elements_mut().push(text("help","Bild antippen und drehen. φ, R, h oder θ wählen und im Bild ziehen.\nVergleiche Volumen und Oberfläche bei gleichem Radius und gleicher Höhe.",34.,62.,11.));
        for (i, (kind, title, hint)) in [
            (
                Integral::Double,
                "01   Doppelintegral",
                "Höhe über der Grundfläche\nV = 3π bei R = h = 2 und φ = 270°",
            ),
            (
                Integral::Surface,
                "02   Oberflächenintegral",
                "Orange zeigt ein Flächenstück\nmit seiner Normalen.",
            ),
            (
                Integral::Sphere,
                "03   Kugelintegral",
                "θ vom Nordpol aus vergrössern.\nFür die ganze Kugel gilt A = 4πR².",
            ),
            (
                Integral::Boundary,
                "04   Randintegral",
                "Umlaufsinn umkehren. Was passiert\nmit dem Vorzeichen des Integrals?",
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let x = 30. + (i % 2) as f64 * 274.;
            let y = 120. + (i / 2) as f64 * 337.;
            let chart = format!("plot{i}");
            let mut s = serde_json::Map::new();
            Spec {
                kind: 1,
                integral: Some(Plot {
                    kind,
                    ..Default::default()
                }),
                ..Default::default()
            }
            .write_into(&mut s);
            ed.elements_mut()
                .push(text(&format!("title{i}"), title, x, y, 13.));
            ed.elements_mut().push(Element::Diagram(Diagram {
                id: chart,
                x,
                y: y + 29.,
                w: 252.,
                h: 221.,
                rot: None,
                s,
                extra: Default::default(),
            }));
            ed.elements_mut()
                .push(text(&format!("hint{i}"), hint, x, y + 259., 10.));
        }
        ed.go(1);
        ed.elements_mut()
            .push(text("title2", "Messen und rechnen", 34., 28., 21.));
        ed.elements_mut().push(text(
            "time",
            "Δt messen · Diagramm wählen und die Enden der Klammer ziehen.",
            34.,
            78.,
            12.,
        ));
        let mut time = Spec::signal();
        time.study.bracket = Some([1., 3.]);
        let mut a = Spec::phasor_plane();
        a.study.points = StudyInput::ThreePhase.points(&[4., 15.]).unwrap();
        a.study.connection = Some(diagram::study::Connection::Star);
        let mut b = a.clone();
        b.study.connection = Some(diagram::study::Connection::Delta);
        ed.elements_mut().push(text(
            "power",
            "Zeiger rechnen · Stern und Dreieck bei gleichen Phasenspannungen",
            34.,
            376.,
            12.,
        ));
        ed.elements_mut().push(text("control","Im Menü „Zeiger rechnen“ kannst du auch Impedanzen berechnen.\nFür PID und Zustandsraum wähle die komplexe Ebene und gib die Koeffizienten ein.",34.,716.,11.));
        for (id, spec, x, y, w, h) in [
            ("time-chart", time, 90., 120., 415., 210.),
            ("star", a, 28., 410., 255., 255.),
            ("delta", b, 308., 410., 255., 255.),
        ] {
            let mut s = serde_json::Map::new();
            spec.write_into(&mut s);
            ed.elements_mut().push(Element::Diagram(Diagram {
                id: id.into(),
                x,
                y,
                w,
                h,
                rot: None,
                s,
                extra: Default::default(),
            }));
        }
        let axes = chart_axes(&ed, "time-chart");
        let sig = signal::Preset::Standard(Form::Sine).inserted(&axes);
        put_signal(&mut ed, &axes, sig, "wave", -16776961);
        ed.go(2);
        ed.elements_mut().push(text(
            "custom-title",
            "Eigene Funktionen und Gebiete",
            32.,
            24.,
            20.,
        ));
        ed.elements_mut().push(text("custom-help","Grafik antippen und mit „Gebiet zeichnen“ einen neuen Rand ziehen.\nMit „Loch oder Insel“ kannst du einen zweiten Umriss ergänzen.",32.,62.,11.));
        let mut saddle = diagram::region::Region::default()
            .with_loop(vec![[-2., -2.], [2., -2.], [2., 2.], [-2., 2.]], false)
            .unwrap();
        saddle.formula = "(x²-y²)/2".into();
        let mut bell = saddle
            .with_loop(
                vec![
                    [-2., -2.],
                    [2., -2.],
                    [2., 0.],
                    [1., 0.],
                    [1., 2.],
                    [-2., 2.],
                ],
                false,
            )
            .unwrap()
            .with_loop(
                vec![[-1.4, -0.9], [-0.5, -0.9], [-0.5, 0.], [-1.4, 0.]],
                true,
            )
            .unwrap();
        bell.formula = "2exp(-x²-y²)".into();
        for (i, (region, kind, title)) in [
            (
                saddle,
                Integral::Surface,
                "Sattelfläche   ·   z = (x² − y²) / 2",
            ),
            (
                bell.clone(),
                Integral::Double,
                "Glocke   ·   z = 2 exp(−x² − y²)",
            ),
            (
                bell,
                Integral::Boundary,
                "Rand mit Loch   ·   Umlaufsinn umkehren",
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 108. + i as f64 * 236.;
            let mut s = serde_json::Map::new();
            let p = Plot {
                kind,
                elevation: 36.,
                ..Default::default()
            };
            assert!(region.value(p).is_some());
            Spec {
                kind: 1,
                integral: Some(p),
                region,
                transparent: true,
                ..Default::default()
            }
            .write_into(&mut s);
            ed.elements_mut()
                .push(text(&format!("custom-label{i}"), title, 32., y, 12.));
            ed.elements_mut().push(Element::Diagram(Diagram {
                id: format!("free{i}"),
                x: 100.,
                y: y + 16.,
                w: 390.,
                h: 212.,
                rot: None,
                s,
                extra: Default::default(),
            }));
        }
        ed.go(0);
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../claude/beispiele/signale/Integrale in 3D.kritzel");
        crate::host::save_notebook(&ed.file, &path).unwrap();
        let mut ed = Editor::new(crate::host::read_notebook(&path).unwrap(), None);
        ed.sel = vec!["plot2".into()];
        assert_eq!(ed.selected_integral().unwrap().1.kind, Integral::Sphere);
    }

    /// Pictures of the signal example notebook's pages as the app shows them (charts, curves and formula boxes):
    /// `cargo test -p kritzel-desktop --lib example_signals_snapshot -- --ignored --test-threads=1`, written to
    /// `target/onenote-qa/signale-<page>.png`. `KRITZEL_PAGES=11,12` picks pages (1-based), default: all.
    #[test]
    #[ignore = "renders on the GPU"]
    fn example_signals_snapshot() {
        use crate::qa_render;
        let name = if std::env::var_os("KRITZEL_INTEGRALS").is_some() {
            "Integrale in 3D"
        } else {
            "Beispiel Signale"
        };
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!("../claude/beispiele/signale/{name}.kritzel"));
        let file = crate::host::read_notebook(&path).unwrap();
        let pages: Vec<usize> = std::env::var("KRITZEL_PAGES")
            .ok()
            .map(|v| v.split(',').filter_map(|p| p.trim().parse().ok()).collect())
            .unwrap_or_else(|| (1..=file.meta.pages.len()).collect());
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        // Reproduce a white sheet ending halfway through a transparent chart.
        let edge = std::env::var_os("KRITZEL_TEST_PAGE_EDGE").is_some();
        let theme = if edge { &Theme::DARK } else { &Theme::LIGHT };
        theme.apply(&ctx);
        let mut ed = Editor::new(file, Some(path));
        let (w, h) = (1024.0, 1088.0);
        for page in pages {
            ed.go(page - 1);
            if edge {
                ed.file.meta.pages[page - 1].w = 260.;
                ed.elements_mut().retain(|e| !matches!(e, Element::Text(_)));
                for e in ed.elements_mut() {
                    if let Element::Diagram(d) = e {
                        let mut spec = Spec::from_map(&d.s);
                        spec.transparent = true;
                        spec.formulas = false;
                        spec.write_into(&mut d.s);
                    }
                }
                ed.invalidate_shapes();
            }
            if let Ok(id) = std::env::var("KRITZEL_SELECTED_CHART") {
                ed.sel = vec![id];
                if std::env::var_os("KRITZEL_SHOW_DOMAIN").is_some()
                    && let Some((d, p)) = ed.selected_integral()
                {
                    ed.signal.domain = Some(domain::Pad::new(&d, p));
                }
            }
            let mut output = None;
            for frame in 0..6 {
                ed.zoom = 1.22;
                ed.offset = vec2(8.0, 8.0);
                if let Some(out) = output.as_mut() {
                    qa_render::upload(out);
                }
                output = Some(ctx.run_ui(qa_render::input(w, h, frame), |ui| {
                    ui.painter().rect_filled(ui.max_rect(), 0., theme.bg);
                    ed.canvas(
                        ui,
                        theme,
                        &crate::pen::PenFrame {
                            samples: vec![],
                            near: false,
                        },
                        false,
                        true,
                    );
                    ed.selection_bar_ui(ui, theme);
                }));
            }
            qa_render::save(&ctx, output.unwrap(), w, h, &format!("signale-{page}"));
        }
    }

    /// `cargo test -p kritzel-desktop --lib example_notebook_signals -- --ignored`, stored under
    /// `claude/beispiele/signale/`.
    #[test]
    #[ignore = "writes the example notebook"]
    fn example_notebook_signals() {
        let meta: kritzel_core::DocMeta = serde_json::from_value(serde_json::json!({
            "id": "beispiel-signale", "title": "Beispiel Signale", "folder": "",
            "pages": [{"id": "p1", "w": 595, "h": 842}, {"id": "p2", "w": 595, "h": 842}, {"id":"p3","w":595,"h":842}, {"id":"p4","w":595,"h":842}, {"id":"p5","w":595,"h":842}, {"id":"p6","w":595,"h":842}, {"id":"p7","w":595,"h":842}, {"id":"p8","w":595,"h":842}, {"id":"p9","w":595,"h":842}, {"id":"p10","w":595,"h":842}, {"id":"p11","w":595,"h":842}, {"id":"p12","w":595,"h":842}, {"id":"p13","w":595,"h":842}, {"id":"p14","w":595,"h":842}, {"id":"p15","w":595,"h":842},{"id":"p16","w":595,"h":842},{"id":"p17","w":595,"h":842},{"id":"p18","w":595,"h":842},{"id":"p19","w":595,"h":842},{"id":"p20","w":595,"h":842}]
        }))
        .unwrap();
        let mut ed = Editor::new(KritzelFile::new(meta), None);
        let blue = 0xFF1F5FBF_u32 as i32 as i64;
        let red = 0xFFC62828_u32 as i32 as i64;
        ed.elements_mut().push(text(
            "titel",
            "Koordinatensystem: einfach hineinzeichnen",
            40.0,
            28.0,
            18.0,
        ));
        ed.elements_mut().push(text(
            "hinweis",
            "Einfügen › Koordinatensystem (oder Rechtsklick › Tabellen und Diagramme). Mit dem Stift hineinzeichnen:\n\
             Rechteck, Dirac, Sprung, Dreieck, Sägezahn, Rampe, Exponential und Sinus werden übernommen.\n\
             Erster Tipp wählt das ganze Koordinatensystem (Achsenenden ziehen, Leiste mit Vorschlägen),\n\
             zweiter Tipp auf eine Kurve nur sie: Griffe ziehen (Höhe, Breite, Periode, „+“ macht periodisch).",
            40.0,
            52.0,
            10.0,
        ));
        let add = |ed: &mut Editor, at: (f64, f64), sketch: bool, signals: &[(Signal, i64)]| {
            ed.shape_sketch = u8::from(sketch);
            ed.insert_coordinate_system(Some(at));
            let id = ed.sel[0].clone();
            // Fixed look for the example (no time-based seed).
            if let Some(Element::Diagram(d)) = ed
                .elements_mut()
                .iter_mut()
                .find(|e| e.id() == Some(id.as_str()))
            {
                let mut spec = Spec::from_map(&d.s);
                spec.sketch = sketch.then_some((7, kritzel_core::sketch::HAND));
                spec.write_into(&mut d.s);
                d.id = format!("ks-{}", at.1 as i64);
            }
            ed.invalidate_shapes();
            let chart_id = format!("ks-{}", at.1 as i64);
            let axes = chart_axes(ed, &chart_id);
            for (n, (sig, color)) in signals.iter().enumerate() {
                let mut shape =
                    sig.shape(&axes, format!("{chart_id}-s{n}"), "BALLPOINT", *color, 2.2);
                if sketch {
                    kritzel_core::sketch::Sketch::new(11 + n as u32, kritzel_core::sketch::HAND)
                        .store(&mut shape);
                }
                ed.elements_mut().push(Element::Shape(shape));
            }
        };
        let pulse = Signal {
            form: Form::Rect,
            t0: 1.0,
            width: 1.5,
            height: 1.5,
            base: 0.0,
            period: None,
            from: Some(1.0),
            to: Some(2.5),
        };
        let comb = Signal {
            form: Form::Dirac,
            t0: 0.0,
            width: 1.0,
            height: 1.0,
            base: 0.0,
            period: Some(2.0),
            from: None,
            to: None,
        };
        add(&mut ed, (40.0, 120.0), false, &[(pulse, blue), (comb, red)]);
        let sine = Signal::new(Form::Sine, 0.0, 1.0);
        let decay = Signal {
            form: Form::Exp,
            t0: 1.0,
            width: 1.0,
            height: 1.5,
            base: 0.0,
            period: None,
            from: None,
            to: None,
        };
        add(&mut ed, (40.0, 330.0), true, &[(sine, blue), (decay, red)]);
        add(&mut ed, (40.0, 540.0), false, &[]);
        ed.elements_mut()
            .push(text("leer", "Hier hineinzeichnen:", 40.0, 512.0, 11.0));
        ed.sel.clear();
        ed.go(1);
        ed.elements_mut().push(text(
            "titel2",
            "Rechteckfolge, Dreieck, Sägezahn",
            40.0,
            28.0,
            18.0,
        ));
        let square = Signal {
            form: Form::Rect,
            t0: 0.0,
            width: 1.0,
            height: 1.0,
            base: 0.0,
            period: Some(2.0),
            from: None,
            to: None,
        };
        let triangle = Signal {
            form: Form::Triangle,
            t0: 1.0,
            width: 2.0,
            height: 1.5,
            base: 0.0,
            period: None,
            from: Some(0.0),
            to: Some(4.0),
        };
        let saw = Signal::new(Form::Saw, 0.0, 1.0);
        add(&mut ed, (40.0, 70.0), false, &[(square, blue)]);
        add(&mut ed, (40.0, 290.0), true, &[(triangle, red)]);
        add(&mut ed, (40.0, 510.0), false, &[(saw, blue)]);
        ed.go(2);
        ed.elements_mut()
            .push(text("title3", "Sinus und Funktionen", 40., 28., 18.));
        ed.elements_mut().push(text("hint3","Tippe eine Welle an. Ziehe A oder T oder gib den Wert in der Leiste ein.\nDer Anker hält die Phase an der gewählten Stelle fest. Die offenen Griffe begrenzen den Ausschnitt.",40.,56.,10.));
        add(&mut ed, (40., 110.), false, &[(sine, blue)]);
        if let Some(Element::Shape(s)) = ed.elements_mut().last_mut() {
            signal::set_pin(s, Some(0.5));
        }
        ed.elements_mut().push(text("hint4","Gleichung • f(x) = 0,5 cos(πx) + 0,5   und   Rampe • Ziehe die Pfeilspitzen der Achsen.",40.,325.,10.));
        add(
            &mut ed,
            (40., 350.),
            false,
            &[(
                Signal {
                    height: 0.5,
                    ..Signal::new(Form::Ramp, 0., 1.)
                },
                red,
            )],
        );
        let axes = chart_axes(&ed, "ks-350");
        let mut eq = sine.shape(&axes, "equation".into(), "BALLPOINT", blue, 1.8);
        assert!(Signal::set_equation(
            &mut eq,
            &axes,
            "f(x) = 0.5*cos(pi*x)+0.5"
        ));
        eq.d = Some(1);
        ed.elements_mut().push(Element::Shape(eq));
        ed.elements_mut().push(text(
            "hint5",
            "Strichart und Farbe • Tippe die Linie an und wähle die Vorschau oder den Farbpunkt.",
            40.,
            570.,
            10.,
        ));
        add(&mut ed, (40., 595.), false, &[(square, blue), (comb, red)]);
        for el in ed.elements_mut().iter_mut().rev().take(2) {
            if let Element::Shape(s) = el {
                s.d = Some(if s.c == blue { 3 } else { 2 });
            }
        }
        ed.sel.clear();
        // Page 4 (2026-12-17): one chart, two signals, and their transfer function as a Bode plot.
        ed.go(3);
        ed.elements_mut().push(text(
            "title4",
            "Übertragungsfunktion und Bode",
            40.,
            28.,
            18.,
        ));
        ed.elements_mut().push(text(
            "hint6",
            "Tippe das Koordinatensystem an: Oben links steht, was ausgewählt ist (Diagramm oder ein Signal).\n\
             Umwandeln › Bode: Dirac-Impuls → Exponential gibt H(jω) = 1/(1 + jω), Betrag in dB und Phase.\n\
             Zahlen wie A oder T tippst du mit dem Tastenfeld unter der Leiste ein, auch 2π oder π/2.",
            40.,
            56.,
            10.,
        ));
        add(
            &mut ed,
            (40., 120.),
            false,
            &[
                (
                    Signal {
                        form: Form::Dirac,
                        t0: 0.,
                        width: 1.,
                        height: 1.,
                        base: 0.,
                        period: None,
                        from: None,
                        to: None,
                    },
                    blue,
                ),
                (
                    Signal {
                        t0: 0.,
                        height: 1.,
                        ..decay
                    },
                    red,
                ),
            ],
        );
        ed.transform_chart(
            "ks-120",
            TransformMode::TransferBode {
                input: "ks-120-s0".into(),
                output: "ks-120-s1".into(),
            },
            None,
        );
        ed.sel.clear();
        // Page 5 (2026-12-18): two sines of one frequency, their phasors and H(jω) in every form.
        ed.go(4);
        ed.elements_mut().push(text(
            "title5",
            "Zeiger und H(jω) aus zwei Sinus-Signalen",
            40.,
            28.,
            18.,
        ));
        ed.elements_mut().push(text(
            "hint7",
            "Eingang x₁ (blau) und Ausgang x₂ (rot) haben dieselbe Frequenz.\n\
             Umwandeln › H(jω) = Y/X: x₁ → x₂ setzt das Zeigerdiagramm darunter: X₁, X₂ als Pfeile,\n\
             H gestrichelt, Δφ als Bogen. Daneben steht H polar, exponentiell, kartesisch, in dB und Δt.",
            40.,
            56.,
            10.,
        ));
        let sine_in = Signal {
            form: Form::Sine,
            t0: 0.,
            width: 1.,
            height: 1.5,
            base: 0.,
            period: Some(2.),
            from: None,
            to: None,
        };
        add(
            &mut ed,
            (40., 110.),
            false,
            &[
                (sine_in, blue),
                (
                    Signal {
                        height: 0.9,
                        t0: 0.25,
                        ..sine_in
                    },
                    red,
                ),
            ],
        );
        ed.transform_chart(
            "ks-110",
            TransformMode::Phasors {
                ids: vec!["ks-110-s0".into(), "ks-110-s1".into()],
                pair: Some(("ks-110-s0".into(), "ks-110-s1".into())),
            },
            None,
        );
        let plane = ed.sel[0].clone();
        ed.set_formula_panel(&plane, true);
        ed.sel.clear();
        // Page 6 (2026-12-18): control engineering on a typed open loop L(s) = 2/(s+1)^3.
        ed.go(5);
        ed.elements_mut().push(text(
            "title6",
            "Regelungstechnik: Ortskurve, Sprungantwort, Regelkreis",
            40.,
            28.,
            18.,
        ));
        ed.elements_mut().push(text(
            "hint8",
            "s-Ebene mit H(s) = 2/(s+1)^3. Umwandeln bietet Bode, Ortskurve (Nyquist), h(t), Sprungantwort\n\
             und den geschlossenen Regelkreis T = H/(1 + H). Daneben stehen Phasen- und Amplitudenreserve,\n\
             ob der Kreis stabil ist, Endwert, Anstiegs- und Einschwingzeit.",
            40.,
            56.,
            10.,
        ));
        add(&mut ed, (40., 110.), false, &[]);
        ed.sel = vec!["ks-110".into()];
        ed.change_coordinate_system(|s, d| {
            *s = Kind::Complex.spec();
            d.w = 220.0;
            if let Some(h) = diagram::equal_scale_height(s, d.w) {
                d.h = h;
            }
        });
        assert!(ed.save_transfer("2/(s+1)^3"));
        for mode in [TransformMode::SPlaneNyquist, TransformMode::SPlaneStep] {
            ed.transform_chart("ks-110", mode, None);
            let made = ed.sel[0].clone();
            ed.set_formula_panel(&made, true);
        }
        ed.sel.clear();
        // Page 7 (2026-12-18): three sines over ωt, 120° apart, and their phasor diagram (three-phase system).
        ed.go(6);
        ed.elements_mut().push(text(
            "title7",
            "Drei Sinus über ωt: Phasenverschiebung und Drehstrom",
            40.,
            28.,
            18.,
        ));
        ed.elements_mut().push(text(
            "hint9",
            "Eine Welle auf leerem Papier bietet sechs Bilder an: Sekunden, Winkel in π, Netz 50 Hz, f(x), Folge.\n\
             Bei drei Sinus gleicher Frequenz bietet die Leiste das Zeigerdiagramm an: alle Zeiger, ihre\n\
             Verschiebungen als Bögen, die Summe (hier 0) und die Leiterspannungen von Spitze zu Spitze.",
            40.,
            56.,
            10.,
        ));
        add(&mut ed, (40., 110.), false, &[]);
        ed.sel = vec!["ks-110".into()];
        let tau = std::f64::consts::TAU;
        ed.change_coordinate_system(|s, _| {
            s.x = diagram::Axis {
                min: 0.0,
                max: 2.0 * tau,
                step: std::f64::consts::FRAC_PI_2,
            };
            s.y = diagram::Axis {
                min: -1.5,
                max: 1.5,
                step: 0.5,
            };
            s.x_pi = true;
            s.x_name = "ωt".into();
            s.y_name = "u(t)".into();
        });
        let axes = chart_axes(&ed, "ks-110");
        let green = 0xFF2E7D32_u32 as i32 as i64;
        let mut ids = Vec::new();
        for (n, color) in [blue, red, green].into_iter().enumerate() {
            let sig = Signal {
                form: Form::Sine,
                t0: n as f64 * tau / 3.0,
                width: tau,
                height: 1.0,
                base: 0.,
                period: Some(tau),
                from: None,
                to: None,
            };
            let id = format!("ks-110-s{n}");
            ed.elements_mut().push(Element::Shape(sig.shape(
                &axes,
                id.clone(),
                "BALLPOINT",
                color,
                2.2,
            )));
            ids.push(id);
        }
        ed.invalidate_shapes();
        ed.transform_chart("ks-110", TransformMode::Phasors { ids, pair: None }, None);
        let plane = ed.sel[0].clone();
        ed.set_formula_panel(&plane, true);
        ed.sel.clear();
        // Page 8 (2026-12-19): a spectrum that follows its pulse, and charts from plain ink.
        ed.go(7);
        ed.elements_mut().push(text(
            "title8",
            "Verknüpft: das Spektrum folgt seinem Puls",
            40.,
            28.,
            18.,
        ));
        ed.elements_mut().push(text(
            "hint10",
            "Umwandeln › Spektrum hat das Spektrum daneben gesetzt. Zieh am Puls (Breite, Höhe): es zieht mit, im\n\
             selben Rückgängig-Schritt. „↔ x(t) ▾“ in der Leiste zeigt die Quelle oder löst die Verbindung.\n\
             Auch die Zeiger auf Seite 5 und 7 folgen ihrem Sinus, und er folgt ihnen: zieh an einer Zeigerspitze.",
            40.,
            56.,
            10.,
        ));
        add(
            &mut ed,
            (40., 110.),
            false,
            &[(
                Signal {
                    t0: 0.0,
                    width: 1.0,
                    from: None,
                    to: None,
                    ..pulse
                },
                blue,
            )],
        );
        ed.transform_chart("ks-110", TransformMode::TimeToSpectrum, None);
        ed.sel.clear();
        ed.elements_mut().push(text(
            "hint11",
            "Ohne Menü: zeichne mit Tinte ein Achsenkreuz (auch als ⊢ oder L, Pfeilspitzen dürfen dran) und eine\n\
             Welle hinein, oder erst die Welle und dann die Achsen. Kritzel bietet ein Koordinatensystem an; die\n\
             Welle wird sein Signal. Ignorieren behält die Tinte.",
            40.,
            560.,
            10.,
        ));
        // Page 9 (2026-12-19, second round): axes drawn by hand with separate heads, ticks and a name, taken as one
        // chart that keeps the written name; what a tap on a number and drawing past the arrow do.
        ed.go(8);
        ed.elements_mut().push(text(
            "title9",
            "Von Hand gezeichnet: Kritzel macht, was gemeint ist",
            40.,
            28.,
            18.,
        ));
        ed.zoom = 1.0;
        let tick = |id: &str, x: f64| ink_through(id, &[[x, 294.0], [x + 0.5, 300.0], [x, 306.0]]);
        let sine: Vec<[f64; 2]> = (0..=150)
            .map(|i| {
                let u = f64::from(i) / 150.0;
                [
                    160.0 + 250.0 * u,
                    300.0 - 45.0 * (u * 2.0 * std::f64::consts::TAU).sin(),
                ]
            })
            .collect();
        let drawn = [
            ink_through("h9", &straight([120.0, 300.0], [430.0, 300.0], 60)),
            ink_through("hx9", &[[418.0, 292.0], [430.0, 300.0], [418.0, 308.0]]),
            ink_through("v9", &straight([150.0, 420.0], [150.0, 180.0], 60)),
            ink_through("hy9", &[[142.0, 192.0], [150.0, 180.0], [158.0, 192.0]]),
            tick("tick9a", 200.0),
            tick("tick9b", 250.0),
            ink_through(
                "name9",
                &[
                    [436.0, 312.0],
                    [444.0, 312.0],
                    [440.0, 306.0],
                    [440.0, 322.0],
                ],
            ),
            ink_through("wave9", &sine),
        ];
        for (i, stroke) in drawn.into_iter().enumerate() {
            ed.append_element(stroke);
            ed.after_sketch(100 + 300 * i as u64);
        }
        ed.accept_chart_offer(2500, signal_domain::Reading::new(Kind::Function, None));
        ed.sel.clear();
        ed.elements_mut().push(text(
            "hint12",
            "Oben: Achsen, Pfeilspitzen, zwei Striche als Teilung, ein „t“ und eine Welle, alles mit Tinte. Daraus wurde\n\
             ein Koordinatensystem: die Teilung gibt die Einheit, dein „t“ bleibt und ersetzt den eigenen Namen.\n\
             Probier: Achse antippen, dann eine Zahl antippen und eine andere eintippen (2 → 20): die Achse wird\n\
             neu beschriftet, die Zeichnung bleibt. Zeichne eine Kurve über die Pfeilspitze hinaus: die Achse wächst mit.\n\
             Wörter, Zahlen und gestrichelte Hilfslinien zur Kurve bleiben Handschrift. Namen an den Pfeilspitzen\n\
             wandern mit, wenn du das Achsenende ziehst. Radierst du ein Stück der Welle weg, wird sie kürzer\n\
             oder zu zwei Signalen, die Formeln und das Spektrum sehen nur noch, was da ist.",
            40.,
            480.,
            10.,
        ));
        // Page 10 (2026-12-19, fourth round): units through the transforms, the table pair of each signal in the
        // formula box, and a name written at the arrow tip of an inserted chart.
        ed.go(9);
        ed.elements_mut().push(text(
            "title10",
            "Einheiten, Korrespondenzen und eigene Achsennamen",
            40.,
            28.,
            18.,
        ));
        ed.elements_mut().push(text(
            "hint13",
            "Die Zeitachse ist in ms, darum steht das Spektrum in kHz (f/kHz). Neben jedem Signal steht sein Paar aus\n\
             der Tabelle: Laplace für Sprung, Rampe und e-Funktion, Fourier für Puls, Dreieck und Sinus.",
            40.,
            56.,
            10.,
        ));
        add(
            &mut ed,
            (40., 110.),
            false,
            &[
                (
                    Signal {
                        form: Form::Exp,
                        t0: 0.0,
                        width: 1.0,
                        height: 1.5,
                        base: 0.0,
                        period: None,
                        from: None,
                        to: None,
                    },
                    blue,
                ),
                (
                    Signal {
                        t0: 1.0,
                        width: 1.5,
                        from: None,
                        to: None,
                        ..pulse
                    },
                    red,
                ),
            ],
        );
        ed.sel = vec!["ks-110".into()];
        ed.change_coordinate_system(|s, _| {
            s.x_name = "t/ms".into();
            s.y_name = "u(t)".into();
            s.formula_pairs = true;
        });
        ed.set_formula_panel("ks-110", true);
        // "u" written by hand at the tip of the y axis: the chart's own "u(t)" steps aside.
        let y_tip = chart_grips::axis_ends(&chart_axes(&ed, "ks-110"))[2].1;
        let (ux, uy) = (y_tip[0] + 14.0, y_tip[1] - 2.0);
        let u = ink_through(
            "name10",
            &[
                [ux - 4.0, uy - 5.0],
                [ux - 4.0, uy + 2.0],
                [ux, uy + 5.0],
                [ux + 4.0, uy + 2.0],
                [ux + 4.0, uy - 5.0],
                [ux + 4.5, uy + 5.0],
            ],
        );
        assert!(ed.try_tip_name(&u), "the name at the tip");
        ed.transform_chart(
            "ks-110",
            TransformMode::TimeToSpectrum,
            Some("ks-110-s1".into()),
        );
        ed.sel.clear();
        ed.elements_mut().push(text(
            "hint14",
            "Oben links steht ein „u“ von Hand an der Spitze der y-Achse: der eigene Name „u(t)“ ist zurückgetreten.\n\
             Radierst du dein „u“ weg, kommt er wieder. Zeichnest du einen zweiten Sinus gleicher Frequenz in\n\
             ein Koordinatensystem, bietet Kritzel gleich H(jω) und das Zeigerdiagramm an, ohne Auswahl.",
            40.,
            700.,
            10.,
        ));
        // Pages 11 and 12 (2026-12-19, fifth round): the open loop of page 6 again, its Bode pair with the margins
        // drawn in, and its root locus.
        let open_loop = |ed: &mut Editor| {
            add(ed, (40., 116.), false, &[]);
            ed.sel = vec!["ks-116".into()];
            ed.change_coordinate_system(|s, d| {
                *s = Kind::Complex.spec();
                d.w = 200.0;
                if let Some(h) = diagram::equal_scale_height(s, d.w) {
                    d.h = h;
                }
            });
            assert!(ed.save_transfer("2/(s+1)^3"));
        };
        ed.go(10);
        ed.elements_mut().push(text(
            "title11",
            "Regelkreis: Reserven im Bode-Diagramm",
            40.,
            28.,
            18.,
        ));
        ed.elements_mut().push(text(
            "hint15",
            "s-Ebene mit L(s) = 2/(s+1)^3, Umwandeln › Bode-Diagramm. Eingezeichnet: die Durchtrittsfrequenz f_D\n\
             (|L| = 0 dB), die Amplitudenreserve AR als Pfeil bis 0 dB und die Phasenreserve φR als Pfeil über der\n\
             −180°-Linie. Daneben stehen beide mit f und ω, die −3-dB-Frequenz und ob der Kreis stabil ist.",
            40.,
            56.,
            10.,
        ));
        open_loop(&mut ed);
        ed.transform_chart("ks-116", TransformMode::SPlaneToBode, None);
        let made = ed.sel[0].clone();
        ed.set_formula_panel(&made, true);
        ed.sel.clear();
        ed.go(11);
        ed.elements_mut().push(text(
            "title12",
            "Regelkreis: Wurzelortskurve",
            40.,
            28.,
            18.,
        ));
        ed.elements_mut().push(text(
            "hint16",
            "Umwandeln › Wurzelortskurve: die Pole von 1 + K·L(s) = 0 für K = 0 … ∞, mit Pfeilen in Richtung\n\
             wachsender Verstärkung. Gestrichelt die Asymptoten (Schwerpunkt σ_a, Winkel), als Quadrate die Pole\n\
             für K = 1, wie eingegeben. Daneben steht die Stabilitätsgrenze K_krit = 4 bei s = ±j1,73.",
            40.,
            56.,
            10.,
        ));
        open_loop(&mut ed);
        ed.transform_chart("ks-116", TransformMode::SPlaneRootLocus, None);
        let made = ed.sel[0].clone();
        ed.set_formula_panel(&made, true);
        ed.sel.clear();
        // Page 13 (2026-12-19, fifth round): two pulses, their convolution and their cross-correlation.
        ed.go(12);
        ed.elements_mut()
            .push(text("title13", "Faltung und Korrelation", 40., 28., 18.));
        ed.elements_mut().push(text(
            "hint17",
            "Umwandeln › Faltung: x₁ ∗ x₂ daneben, ein Trapez. Daneben steht, wo es nicht null ist (die Längen\n\
             addieren sich), seine Fläche (das Produkt der Flächen) und sein Maximum. Die Kreuzkorrelation φ₁₂(τ)\n\
             findet die Verschiebung, bei der sich beide am ähnlichsten sind. Beide folgen ihren Pulsen.",
            40.,
            56.,
            10.,
        ));
        add(
            &mut ed,
            (40., 110.),
            false,
            &[
                (
                    Signal {
                        t0: 0.0,
                        width: 1.0,
                        height: 1.0,
                        from: None,
                        to: None,
                        ..pulse
                    },
                    blue,
                ),
                (
                    Signal {
                        t0: 2.0,
                        width: 2.0,
                        height: 1.0,
                        from: None,
                        to: None,
                        ..pulse
                    },
                    red,
                ),
            ],
        );
        for mode in [
            TransformMode::Convolve {
                a: "ks-110-s0".into(),
                b: "ks-110-s1".into(),
            },
            TransformMode::Correlate {
                a: "ks-110-s0".into(),
                b: "ks-110-s1".into(),
            },
        ] {
            ed.transform_chart("ks-110", mode, None);
            let made = ed.sel[0].clone();
            ed.set_formula_panel(&made, true);
        }
        ed.sel.clear();
        // Page 14 (2026-12-19, fifth round): a square wave and its Fourier series.
        ed.go(13);
        ed.elements_mut()
            .push(text("title14", "Fourier-Reihe", 40., 28., 18.));
        ed.elements_mut().push(text(
            "hint18",
            "Umwandeln › Fourier-Reihe: die Teilsummen S₁ und S₉ über dem Rechtecksignal (an den Sprüngen bleibt\n\
             das Überschwingen von Gibbs), die Koeffizienten als Brüche von π (2/(nπ), nur ungerade n) und\n\
             darunter das Linienspektrum. Ändere die Periode des Signals: die Reihe zieht mit.",
            40.,
            56.,
            10.,
        ));
        let mut square = Signal {
            t0: 0.0,
            width: 1.0,
            height: 1.0,
            from: None,
            to: None,
            ..pulse
        };
        square.period = Some(2.0);
        add(&mut ed, (40., 110.), false, &[(square, blue)]);
        ed.transform_chart(
            "ks-110",
            TransformMode::FourierSeries {
                id: "ks-110-s0".into(),
            },
            None,
        );
        let made = ed.sel[0].clone();
        ed.set_formula_panel(&made, true);
        ed.sel.clear();
        // Page 15 (2026-12-19, fifth round): a sine sampled too slowly.
        ed.go(14);
        ed.elements_mut()
            .push(text("title15", "Abtasten und Aliasing", 40., 28., 18.));
        ed.elements_mut().push(text(
            "hint19",
            "Umwandeln › Abtasten: Aliasing tastet den Sinus mit f_s = 1,25·f₀ ab, unter 2·f₀. Die Abtastwerte liegen\n\
             auf einem langsameren Sinus (rot gestrichelt, f = |f₀ − f_s|), darunter die Folge x[k] = x(k·Tₛ).\n\
             „Abtasten“ ohne Aliasing nimmt zehn Werte pro Periode: das Abtasttheorem ist erfüllt.",
            40.,
            56.,
            10.,
        ));
        let wave = Signal {
            form: Form::Sine,
            t0: 0.0,
            width: 2.0,
            height: 1.0,
            base: 0.0,
            period: Some(2.0),
            from: None,
            to: None,
        };
        add(&mut ed, (40., 110.), false, &[(wave, red)]);
        ed.transform_chart(
            "ks-110",
            TransformMode::Sample {
                id: "ks-110-s0".into(),
                alias: true,
            },
            None,
        );
        let made = ed.sel[0].clone();
        ed.set_formula_panel(&made, true);
        ed.sel.clear();
        ed.go(15);
        ed.elements_mut().push(text(
            "title16",
            "Fläche unter einer Konstanten",
            40.,
            28.,
            18.,
        ));
        ed.elements_mut().push(text("hint20","Ziehe die rechte Pfeilspitze weiter. Die Fläche wächst mit und das Integral ändert sich.\nTippe zweimal auf die Gerade und schalte „Durchgehend“ aus. Die Fläche endet jetzt bei 5.\nUmrunde die Grafik mit dem Lasso, um sie als Ganzes zu verschieben.",40.,56.,10.));
        let level = Signal {
            form: Form::Line,
            base: 1.5,
            height: 0.,
            t0: 0.,
            width: 5.,
            period: None,
            from: None,
            to: None,
        };
        add(&mut ed, (40., 140.), false, &[(level, blue)]);
        ed.invalidate_shapes();
        let axes = chart_axes(&ed, "ks-140");
        let mut fill = zigzag(&axes, 0.3, 0.9, 0.2, 0.7);
        if let Element::Stroke(stroke) = &mut fill {
            stroke.c = blue;
        }
        assert!(ed.try_signal(&fill));
        ed.answer_chart(intent::Answer::Face);
        ed.set_formula_panel("ks-140", true);
        ed.sel.clear();
        ed.go(16);
        ed.elements_mut().push(text(
            "title17",
            "Sinus, Fläche und Zeitintervall",
            40.,
            28.,
            18.,
        ));
        ed.elements_mut().push(text("hint17a","Markiere einen Wellenberg mit dem Stift. Wähle nur diesen Bereich oder alle Flächen.\nOder schraffiere mit ein paar schrägen Strichen. Tippe auf die blaue Klammer für Δt.",40.,62.,10.));
        add(&mut ed, (40., 116.), false, &[(wave, blue)]);
        ed.edit_chart("ks-116", false, |s| {
            s.study.bracket = Some([1., 3.]);
            s.formulas = true;
        });
        ed.elements_mut().push(text(
            "hint17b",
            "Tippe auf das Diagramm und schreibe mit\ndem Stift 2t in die leere Zeile neben\nihm. „Aa“ wechselt die Schrift.\n\nUnten folgt die Füllung allen Halbwellen.\nDas Integral berücksichtigt die Vorzeichen.",
            332., 335., 10.,
        ));
        add(&mut ed, (40., 490.), false, &[(wave, red)]);
        ed.invalidate_shapes();
        let axes = chart_axes(&ed, "ks-490");
        let mut mark = zigzag(&axes, 0.28, 0.72, 0.1, 0.55);
        if let Element::Stroke(s) = &mut mark {
            s.c = red;
        }
        assert!(ed.try_signal(&mark));
        ed.answer_chart(intent::Answer::Shade("ks-490-s0".into(), None));
        ed.edit_chart("ks-490", false, |s| s.formulas = true);
        ed.sel.clear();
        // Pages 18–20 (2026-12-23): the steps of a solution beside its chart, and statistics by pen.
        let typed = |ed: &mut Editor, chart: &str, color: i64, formula: &str| {
            ed.sel = vec![chart.to_owned()];
            ed.pen_color = color as u32;
            assert!(ed.save_entry(&Entry {
                id: chart.to_owned(),
                kind: Field::Equation,
                text: formula.to_owned(),
                focus: false,
                error: false,
                reason: None,
                panel: None,
            }));
            ed.sel[0].clone()
        };
        let sequence = |ed: &mut Editor| {
            ed.sel = vec!["ks-116".into()];
            ed.change_coordinate_system(|s, _| {
                *s = signal_domain::Kind::Sequence.spec();
                (s.x.min, s.x.max) = (-1., 5.);
                (s.y.min, s.y.max) = (-2., 3.);
                s.formulas = true;
            });
        };
        ed.go(17);
        ed.elements_mut().push(text(
            "title18",
            "Impulse, z-Ebene und Rechenweg",
            40.,
            28.,
            18.,
        ));
        ed.elements_mut().push(text(
            "hint18",
            "Zeichne Impulse in die Folge: Gleiche Farbe ergibt eine Gleichung, eine andere Farbe die nächste.\n\
             Nach „Umwandeln › z-Ebene“ fragt der Streifen unten kurz: „Rechenweg dazu schreiben“.\n\
             Später geht es mit „Rechenweg“ in der Leiste. Änderst du die Impulse, rechnet er neu.",
            40.,
            56.,
            10.,
        ));
        add(&mut ed, (40., 116.), false, &[]);
        sequence(&mut ed);
        let x = typed(&mut ed, "ks-116", blue, "2δ[k] + 3δ[k−1] − δ[k−2]");
        ed.transform_chart("ks-116", TransformMode::ZTransform { id: x }, None);
        let made = ed.sel[0].clone();
        ed.write_way(&made, true);
        ed.sel.clear();
        ed.go(18);
        ed.elements_mut().push(text(
            "title19",
            "Unbekanntes System: H(z) = Y/X",
            40.,
            28.,
            18.,
        ));
        ed.elements_mut().push(text(
            "hint19",
            "Eingang blau, Ausgang rot: „Umwandeln › Systemfunktion H = Y/X“ kürzt den Bruch und zeigt Pole,\n\
             Nullstellen, h[k] und ob das System stabil ist.",
            40.,
            56.,
            10.,
        ));
        add(&mut ed, (40., 116.), false, &[]);
        sequence(&mut ed);
        let input = typed(&mut ed, "ks-116", blue, "δ[k] − δ[k−1]");
        let output = typed(&mut ed, "ks-116", red, "δ[k] + δ[k−1] − 2δ[k−2]");
        ed.transform_chart("ks-116", TransformMode::System { input, output }, None);
        let made = ed.sel[0].clone();
        ed.write_way(&made, true);
        ed.sel.clear();
        ed.go(19);
        ed.elements_mut().push(text(
            "title20",
            "Normalverteilung und Ausgleichsgerade",
            40.,
            28.,
            18.,
        ));
        ed.elements_mut().push(text(
            "hint20",
            "„Einfügen › Normalverteilung N(μ; σ)“, dann einen Teil schraffieren: Die Fläche ist die\n\
             Wahrscheinlichkeit. Tippe auf ihre Formel, um Grenzen wie 1,96 einzugeben.\n\
             Setze Punkte mit dem Stift und wähle „Einfügen › Ausgleichsgerade“.",
            40.,
            56.,
            10.,
        ));
        for top in [116., 400.] {
            add(&mut ed, (40., top), false, &[]);
            ed.sel = vec![format!("ks-{top}")];
            ed.change_coordinate_system(|s, _| {
                *s = signal_domain::Kind::Function.spec();
                s.formulas = true;
                if top > 200. {
                    (s.x.min, s.x.max, s.x.step) = (0., 6., 1.);
                    (s.y.min, s.y.max, s.y.step) = (0., 4., 1.);
                }
            });
        }
        ed.pen_color = blue as u32;
        ed.sel = vec!["ks-116".into()];
        ed.insert_normal("ks-116");
        let bell = ed.sel[0].clone();
        ed.invalidate_shapes();
        let axes = chart_axes(&ed, "ks-116");
        let mut tail = zigzag(&axes, 1.55, 2.9, 0.005, 0.09);
        if let Element::Stroke(s) = &mut tail {
            s.c = red;
        }
        assert!(ed.try_signal(&tail), "{bell}");
        let axes = chart_axes(&ed, "ks-400");
        for (i, p) in [[0.5, 0.7], [1.5, 1.1], [2.5, 1.9], [3.5, 2.2], [4.5, 3.1]]
            .iter()
            .enumerate()
        {
            let [x, y] = axes.page(*p);
            let ring = [[x - 1.2, y], [x, y + 1.2], [x + 1.2, y], [x, y - 1.2]];
            let mut dot = ink_through(&format!("dot{i}"), &ring);
            if let Element::Stroke(s) = &mut dot {
                s.w = 3.;
            }
            ed.elements_mut().push(dot);
        }
        ed.invalidate_shapes();
        ed.sel = vec!["ks-400".into()];
        ed.pen_color = red as u32;
        ed.insert_regression("ks-400");
        ed.write_way("ks-400", true);
        ed.sel.clear();
        // The formulas as the app would have written them when it showed the page.
        kritzel_core::chart_legend::refresh_notebook(&mut ed.file, &Default::default(), &|w| {
            w.to_owned()
        });
        ed.go(0);
        let dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../claude/beispiele/signale");
        std::fs::create_dir_all(&dir).unwrap();
        crate::host::save_notebook(&ed.file, &dir.join("Beispiel Signale.kritzel")).unwrap();
    }
}
