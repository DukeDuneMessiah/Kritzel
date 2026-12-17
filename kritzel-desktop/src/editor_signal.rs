//! Coordinate systems and the signals in them (user wish 2026-12-14, `docs/COORDINATE_SYSTEMS.md`): insert a
//! coordinate system with one tap, draw into it and the stroke becomes a signal, tap a signal and drag its handles
//! (height, width, period, shift, range) with the values shown while dragging, drag the axis ends to make the axes
//! longer. No dialogs; the computation is in the core (`kritzel_core::signal`, `kritzel_core::signal_recognition`).
use super::*;
use kritzel_core::diagram::{self, ChartRole, Spec};
use kritzel_core::model::{Diagram, Shape as DocShape};
use kritzel_core::signal::{self, Axes, Form, Role, Shade, Signal};
use kritzel_core::signal_transform::{self, TransformedContent};

/// Reach of a handle, in screen points: pen and mouse are precise, a finger gets more (48 dp targets on the tablet).
const REACH_PEN: f64 = 12.0;
const REACH_FINGER: f64 = 24.0;
/// Values snap to steps at least this far apart on screen while dragging.
const DRAG_SNAP_PX: f64 = 12.0;

#[derive(Default)]
pub(super) struct SignalState {
    /// The x/y coordinate systems of the open page with their signals: page id, change generation, charts.
    charts: Option<(String, u64, Vec<ChartInfo>)>,
    drag: Option<Drag>,
    /// Last signal contact in axis units. Hover never moves an already selected set of handles.
    contact: Option<(String, f64)>,
    hover_t: Option<f64>,
    pub(super) offer: Option<ChartOffer>,
    pub(super) picker: Option<crate::color_picker::ColorPicker>,
    entry: Option<Entry>,

    /// What holds the handle (pen, mouse or finger); other sources do not move it.
    source: Option<Source>,
    /// The coordinate system the pen or mouse is over, or was last pressed in (touch has no hover): its axis ends
    /// and the handles of the signal near the pointer show faintly and can be grabbed without selecting first.
    focus: Option<String>,
    /// The signal near the pointer in the focused coordinate system.
    near: Option<String>,
    /// A pen stroke runs in this coordinate system: its helper lines show while drawing.
    drawing_in: Option<String>,
}

#[derive(Clone, Copy, PartialEq)]
enum Field {
    Equation,
    Period,
    Height,
    Anchor,
}

struct Entry {
    id: String,
    text: String,
    kind: Field,
    focus: bool,
    error: bool,
}

pub(super) struct ChartOffer {
    proposal: kritzel_core::chart_proposal::Proposal,
    page: String,
    ids: Vec<String>,
    undo: usize,
    until: u64,
    at: [f64; 2],
}

/// A coordinate system of the open page and the signals in it (cached per change).
#[derive(Clone)]
struct ChartInfo {
    axes: Axes,
    signals: Vec<DocShape>,
}

/// A handle being dragged.
enum Drag {
    Signal(Box<SignalDrag>),
    Axis(Box<AxisDrag>),
    PoleZero(Box<PoleZeroDrag>),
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum TransformMode {
    ZPlaneToImpulse,
    ZPlaneToFreq,
    TimeToSpectrum,
    SpectrumToTime,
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
    /// The signal as it is now.
    current: Signal,
    /// An undo step was made (on the first real change).
    stepped: bool,
}

/// An end of an axis: the arrow tips make the axis longer, the other ends reach into negative values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AxisEnd {
    XMax,
    XMin,
    YMax,
    YMin,
}

struct AxisDrag {
    id: String,
    end: AxisEnd,
    /// Page point where it was grabbed.
    grab: [f64; 2],
    /// The chart and its signals when grabbed.
    chart: Diagram,
    signals: Vec<DocShape>,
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
            let elements = self.elements();
            let mut charts: Vec<ChartInfo> = elements
                .iter()
                .filter_map(|e| match e {
                    Element::Diagram(d) if !e.locked() => Axes::of(d).map(|axes| ChartInfo {
                        axes,
                        signals: Vec::new(),
                    }),
                    _ => None,
                })
                .collect();
            if !charts.is_empty() {
                for e in elements {
                    if let Element::Shape(shape) = e
                        && shape.k == signal::KIND
                        && !e.locked()
                        && let Some(b) = geom::element_bounds(e)
                    {
                        let middle = [(b.l + b.r) / 2.0, (b.t + b.b) / 2.0];
                        if let Some(c) = charts
                            .iter_mut()
                            .rev()
                            .find(|c| c.axes.contains(middle, 6.0))
                        {
                            c.signals.push(shape.clone());
                        }
                    }
                }
            }
            self.signal.charts = Some((page, self.shapes_gen, charts));
        }
        self.signal
            .charts
            .as_ref()
            .map_or(&[], |(_, _, c)| c.as_slice())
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
        let found = self
            .chart_cache()
            .iter()
            .rev()
            .find(|c| {
                c.axes
                    .contains(p, pad + diagram::eff_size(c.axes.geo()) * 0.8)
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
        // Keep paths in the cache even when there are many dense graphs on this page.
        let axes = chart.axes.clone();
        let signals_snapshot = chart.signals.clone();
        // A small head drawn at the tip of an impulse: the impulse already has one.
        if (b.r - b.l).max(b.b - b.t) * zoom < 30.0 {
            let tip_near = signals_snapshot.iter().any(|s| {
                Signal::of(s).is_some_and(|sig| sig.form == Form::Dirac)
                    && s.p.as_chunks::<6>().0.iter().any(|t| {
                        let (tx, ty) = (t[2], t[3]);
                        (middle[0] - tx).hypot(middle[1] - ty) * zoom < 18.0
                    })
            });
            if tip_near {
                return true;
            }
        }
        self.signal.focus = Some(axes.id().to_owned());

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
                sp.write_into(&mut d.s);
            }
            self.sel = vec![chart_id];
            self.selection_scene = None;
            self.invalidate_shapes();
            return true;
        }

        // 2. Diagonal hatching strokes (`///`) or zig-zag scribble underneath an existing signal curve.
        let sig_refs: Vec<&DocShape> = signals_snapshot.iter().collect();
        if !sig_refs.is_empty()
            && let Some(hatch) = signal_transform::recognize_hatch(&recent, &sig_refs, &axes)
        {
            self.append_element(element.clone());
            self.snapshot();
            let remove_ids = hatch.stroke_ids;
            let target_id = hatch.signal_id;
            let els = self.elements_mut();
            els.retain(|e| !e.id().is_some_and(|id| remove_ids.iter().any(|r| r == id)));
            if let Some(Element::Shape(sh)) =
                els.iter_mut().find(|e| e.id() == Some(target_id.as_str()))
            {
                signal::set_shade(sh, &axes, Shade::Hatch, hatch.span);
            }
            self.selection_scene = None;
            self.invalidate_shapes();
            return true;
        }

        // 3. Short vertical tick mark crossing the x-axis when x-numbers are hidden.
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

        let Some(found) = kritzel_core::signal_recognition::recognize(&stroke.p, &axes, zoom)
        else {
            return false;
        };
        let axes = &axes;
        self.next_id += 1;
        let id = format!("sg{}-{}", now_ms(), self.next_id);
        let mut shape = found.shape(axes, id.clone(), &stroke.pen, stroke.c, stroke.w);
        shape.d = stroke.d;
        if let Some((seed, rough)) = axes.geo().spec.sketch {
            let seed = kritzel_core::sketch::seed(i64::from(seed), self.next_id);
            kritzel_core::sketch::Sketch::new(seed, rough).store(&mut shape);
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
        self.append_element(element.clone());
        if replaced.is_empty() {
            self.undo.push(
                kritzel_core::history::ElementEdit::SwapLast(Box::new(element.clone())).into(),
            );
        } else {
            self.snapshot();
        }
        let els = self.elements_mut();
        if let Some(last) = els.last_mut() {
            *last = Element::Shape(shape);
        }
        if !replaced.is_empty() {
            els.retain(|e| !e.id().is_some_and(|i| replaced.iter().any(|r| r == i)));
        }
        self.sel.retain(|s| !replaced.contains(s));
        self.selection_scene = None;
        self.invalidate_shapes();
        true
    }

    /// Closest visible path wins before either axis, independent of the order in the file.
    pub(super) fn signal_tap_target(&mut self, x: f64, y: f64) -> Option<String> {
        self.chart_target([x, y], 10.)
    }

    pub(super) fn chart_target(&mut self, p: [f64; 2], pixels: f64) -> Option<String> {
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
            self.signal.contact = Some((id.clone(), c.axes.axis(p)[0]));
            return Some(id);
        }
        charts
            .iter()
            .rev()
            .find(|c| c.axes.axis_hit(p, reach * 0.65))
            .map(|c| c.axes.id().to_owned())
    }

    pub(super) fn chart_selection(&self) -> bool {
        let [id] = self.sel.as_slice() else {
            return false;
        };
        self.elements().iter().any(|e| match e {
            Element::Shape(s) => s.id == *id && s.k == signal::KIND,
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
    fn selected_signal(&self) -> Option<(DocShape, Signal, Axes)> {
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

    /// Where the axis end handles of a chart sit (page points).
    fn axis_ends(axes: &Axes) -> Vec<(AxisEnd, [f64; 2])> {
        let (x0, x1) = axes.x_range();
        let (y0, y1) = axes.y_range();
        let (zx, zy) = (0f64.clamp(x0, x1), 0f64.clamp(y0, y1));
        let geo = axes.geo();
        let size = diagram::eff_size(geo);
        let [sx, sy] = axes.scale();
        // The arrow tips stick out 0.8 digit heights beyond the last value.
        let ext = size * 0.8;
        vec![
            (AxisEnd::XMax, axes.page([x1 + ext / sx, zy])),
            (AxisEnd::XMin, axes.page([x0, zy])),
            (AxisEnd::YMax, axes.page([zx, y1 + ext / sy])),
            (AxisEnd::YMin, axes.page([zx, y0])),
        ]
    }

    fn reach(&self, src: Source) -> f64 {
        let screen = if src == Source::Touch {
            REACH_FINGER
        } else {
            REACH_PEN
        };
        screen / f64::from(self.zoom.max(0.05))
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
        self.signal.source = Some(src);
        let (x, y) = (f64::from(x), f64::from(y));
        let reach = self.reach(src);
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
                    && self.chart_target([x, y], 10.).as_ref() == Some(&shape.id)))
        {
            // At low zoom the last value and the arrow tip may be closer than one pen target.
            if matches!(role, Role::End | Role::Start | Role::Shift)
                && let Some(end) = Self::axis_end_at(&axes, x, y, reach)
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
            if let Some((is_pole, index)) = Self::pole_zero_at(&axes, x, y, reach) {
                self.start_pole_zero_grab(chart, axes, is_pole, index, [x, y]);
                return true;
            }
            if let Some(end) = Self::axis_end_at(&axes, x, y, reach) {
                self.start_axis_grab(chart, end, [x, y]);
                return true;
            }
        }
        // Not selected: what is in focus where the press lands (a press focuses too, touch has no hover).
        self.focus_at([x, y]);
        let focus = self.signal.focus.clone();
        if let Some(chart_id) = &focus {
            // Smaller reach than for a selected object, so strokes that start near a handle still draw.
            let grip_reach = reach * 0.75;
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
                if let Some(end) = Self::axis_end_at(&axes, x, y, reach)
                    && let Some(Element::Diagram(chart)) = self
                        .elements()
                        .iter()
                        .find(|e| e.id() == Some(chart_id.as_str()))
                        .cloned()
                {
                    self.start_axis_grab(chart, end, [x, y]);
                    return true;
                }
            }
            let near = self.signal.near.clone().and_then(|id| {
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

    fn axis_end_at(axes: &Axes, x: f64, y: f64, reach: f64) -> Option<AxisEnd> {
        Self::axis_ends(axes)
            .into_iter()
            .map(|(end, p)| (end, (p[0] - x).hypot(p[1] - y)))
            .filter(|(_, d)| *d <= reach)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(end, _)| end)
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
            original_shape: shape,
            current: sig,
            stepped: false,
        })));
    }

    fn start_axis_grab(&mut self, chart: Diagram, end: AxisEnd, press: [f64; 2]) {
        let signals = self
            .chart_cache()
            .iter()
            .find(|c| c.axes.id() == chart.id)
            .map(|c| c.signals.clone())
            .unwrap_or_default();
        self.signal.focus = Some(chart.id.clone());
        self.signal.drag = Some(Drag::Axis(Box::new(AxisDrag {
            id: chart.id.clone(),
            end,
            grab: press,
            chart,
            signals,
            stepped: false,
        })));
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
            Drag::Signal(d) => (d.axes.page(d.grab), d.stepped),
            Drag::Axis(d) => (d.grab, d.stepped),
            Drag::PoleZero(d) => (d.grab, d.stepped),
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
                    self.selection_scene = None;
                    self.invalidate_shapes();
                }
                Drag::Signal(d)
            }
            Drag::Axis(mut d) => {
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
                    let axes = Axes::of(&chart);
                    let originals = &d.signals;
                    for e in self.elements_mut().iter_mut() {
                        match e {
                            Element::Diagram(c) if c.id == d.id => *c = chart.clone(),
                            Element::Shape(s) if s.k == signal::KIND => {
                                if let (Some(axes), Some(old)) =
                                    (&axes, originals.iter().find(|o| o.id == s.id))
                                    && let Some(sig) = Signal::of(old)
                                {
                                    sig.apply(s, axes);
                                }
                            }
                            _ => {}
                        }
                    }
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
                        sp.write_into(&mut c.s);
                    }
                    self.selection_scene = None;
                    self.invalidate_shapes();
                }
                Drag::PoleZero(d)
            }
        };
        self.signal.drag = Some(drag);
        true
    }

    /// The chart after dragging an axis end to page point (x, y): the range changes by whole steps and the frame grows
    /// or shrinks with it, so a unit keeps its length on the page and the signals stay where they are.
    fn dragged_chart(&self, d: &AxisDrag, x: f64, y: f64) -> Option<Diagram> {
        let axes = Axes::of(&d.chart)?;
        let [sx, sy] = axes.scale();
        let mut spec = Spec::from_map(&d.chart.s);
        let (dx, dy) = ((x - d.grab[0]) / sx, (d.grab[1] - y) / sy);
        let snap = |v: f64, step: f64| (v / step).round() * step;
        let mut chart = d.chart.clone();
        match d.end {
            AxisEnd::XMax => {
                let max = snap(spec.x.max + dx, spec.x.step).max(spec.x.min + spec.x.step);
                chart.w += (max - spec.x.max) * sx;
                spec.x.max = max;
            }
            AxisEnd::XMin => {
                let min = snap(spec.x.min + dx, spec.x.step).min(spec.x.max - spec.x.step);
                let grow = (spec.x.min - min) * sx;
                chart.x -= grow;
                chart.w += grow;
                spec.x.min = min;
            }
            AxisEnd::YMax => {
                let max = snap(spec.y.max + dy, spec.y.step).max(spec.y.min + spec.y.step);
                let grow = (max - spec.y.max) * sy;
                chart.y -= grow;
                chart.h += grow;
                spec.y.max = max;
            }
            AxisEnd::YMin => {
                let min = snap(spec.y.min + dy, spec.y.step).min(spec.y.max - spec.y.step);
                chart.h += (spec.y.min - min) * sy;
                spec.y.min = min;
            }
        }
        if chart.w < 60.0 || chart.h < 50.0 {
            return None;
        }
        spec.write_into(&mut chart.s);
        Some(chart)
    }

    /// Lifted after dragging a handle: one undo step (made on the first change), the handles settle in view.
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
        if let Drag::Axis(d) = &drag
            && !d.stepped
        {
            self.sel = vec![d.id.clone()];
            self.sel_bar = None;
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
            Some(Drag::Signal(d)) => (d.stepped, vec![Element::Shape(d.original_shape)]),
            Some(Drag::Axis(d)) => (
                d.stepped,
                std::iter::once(Element::Diagram(d.chart))
                    .chain(d.signals.into_iter().map(Element::Shape))
                    .collect(),
            ),
            Some(Drag::PoleZero(d)) => (d.stepped, vec![Element::Diagram(d.chart)]),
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
            Some(Drag::PoleZero(_)) => return Some(C::Grabbing),
            None => None,
        };
        let role = match role {
            Some(role) => role,
            None => {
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
                    let (_, axes) = self.selected_coordinate_system()?;
                    let end = Self::axis_ends(&axes)
                        .into_iter()
                        .find(|(_, p)| (p[0] - x).hypot(p[1] - y) <= reach)?
                        .0;
                    return Some(match end {
                        AxisEnd::XMax | AxisEnd::XMin => C::ResizeHorizontal,
                        _ => C::ResizeVertical,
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
        let to_screen = |p: [f64; 2]| view.to_screen(p[0] as f32, p[1] as f32);
        let dragging = self.signal.drag.as_ref();
        // Helper lines while drawing into a coordinate system or dragging one of its handles (user wish 2026-12-14).
        let busy = match dragging {
            Some(Drag::Signal(d)) => Some(d.axes.id().to_owned()),
            Some(Drag::Axis(d)) => Some(d.id.clone()),
            Some(Drag::PoleZero(d)) => Some(d.chart_id.clone()),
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
            for (end, p) in Self::axis_ends(&axes) {
                handle(to_screen(p), end == d.end, true, false);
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
            paint_grips(&sig, &axes, active, false, self.contact(&shape.id));
            if let Some(Drag::Signal(d)) = dragging
                && d.id == shape.id
            {
                self.paint_signal_readout(painter, th, view, d);
            }
            return;
        }
        if let Some((_, axes)) = self.selected_coordinate_system() {
            for (_, p) in Self::axis_ends(&axes) {
                handle(to_screen(p), false, true, false);
            }
            let sp = &axes.geo().spec;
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
        for (_, p) in Self::axis_ends(&chart.axes) {
            handle(to_screen(p), false, true, true);
        }
        if let Some(shape) = self
            .signal
            .near
            .as_deref()
            .and_then(|id| chart.signals.iter().find(|s| s.id == id))
            && let Some(sig) = Signal::of(shape)
        {
            paint_grips(&sig, &chart.axes, None, true, self.signal.hover_t);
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
        let line = Stroke::new(1.0, th.acc.gamma_multiply(0.22));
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
                line,
            );
        }
        for v in ticks(y0, y1, fine(axes.step_y(), sy)) {
            painter.line_segment(
                [to_screen(axes.page([x0, v])), to_screen(axes.page([x1, v]))],
                line,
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
        let (x0, x1) = d.axes.x_range();
        let (y0, y1) = d.axes.y_range();
        let (zx, zy) = (0f64.clamp(x0, x1), 0f64.clamp(y0, y1));
        let guide = Stroke::new(1.2, th.acc.gamma_multiply(0.7));
        let at = match d.role {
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
        if d.role != Role::Height || sig.form == Form::Ramp {
            let foot = to_screen(d.axes.page([at[0], zy]));
            painter.extend(Shape::dashed_line(&[point, foot], guide, 4.0, 3.0));
        }
        if matches!(d.role, Role::Height | Role::Shift) {
            let side = to_screen(d.axes.page([zx, at[1]]));
            painter.extend(Shape::dashed_line(&[point, side], guide, 4.0, 3.0));
        }
        let text = sig
            .readout(d.role)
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
        if let Some(rough) = self.sketch_roughness() {
            self.next_id += 1;
            spec.sketch = Some((kritzel_core::sketch::seed(now_ms(), self.next_id), rough));
        }
        let page = self.page_ref();
        let (pw, ph) = (page.w, page.h);
        let w = 380.0;
        let h = diagram::natural_height(&spec, w);
        let (x, y) = at.unwrap_or_else(|| {
            let (cx, cy) = self.canvas_rect.map_or((pw / 2.0, ph / 3.0), |rect| {
                let (x, y) = self.view(rect).to_page(rect.center());
                (f64::from(x), f64::from(y))
            });
            (cx - w / 2.0, cy - h / 2.0)
        });
        let others: Vec<geom::Bounds> = self
            .elements()
            .iter()
            .filter_map(geom::element_bounds)
            .collect();
        let (x, y) = diagram::free_spot((x.max(0.0), y.max(0.0)), (w, h), (pw, ph), &others);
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
        self.selection_scene = None;
        self.invalidate_shapes();
    }

    /// A signal of `form` inserted into the selected coordinate system, without drawing.
    fn add_signal(&mut self, form: Form) {
        let Some((_, axes)) = self.selected_coordinate_system() else {
            return;
        };
        let step = axes.step_x();
        let (x0, x1) = axes.x_range();
        let t0 = (x0 + (x1 - x0) / 4.0 / step).round() * step;
        let mut sig = Signal::new(form, t0.max(x0), step);
        sig.height = axes.step_y();
        if form == Form::Rect || form == Form::Triangle {
            sig.from = Some(x0.max(t0 - step));
            sig.to = Some((t0 + sig.width + step).min(x1));
        }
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

    fn enter_value(&mut self, id: &str, kind: Field, text: String) {
        self.signal.entry = Some(Entry {
            id: id.to_owned(),
            kind,
            text,
            focus: true,
            error: false,
        });
    }

    fn save_entry(&mut self, entry: &Entry) -> bool {
        if self.read_only || self.sel.as_slice() != [entry.id.as_str()] {
            return false;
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
            if !Signal::set_equation(&mut shape, &axes, &entry.text) {
                return false;
            }
            if insert {
                self.sel = vec![shape.id.clone()];
                self.append_element(Element::Shape(shape));
            } else {
                self.replace_signal(shape);
            }
            self.selection_scene = None;
            self.invalidate_shapes();
            return true;
        }
        let Ok(v) = entry
            .text
            .trim()
            .replace(',', ".")
            .replace('−', "-")
            .parse::<f64>()
        else {
            return false;
        };
        if !v.is_finite() {
            return false;
        }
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
                if v.abs() < 1e-6 || v.abs() > 1e9 {
                    return false;
                }
                self.change_signal(|s, _| Signal { height: v, ..s });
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

    fn replace_signal(&mut self, shape: DocShape) {
        if let Some(i) = self
            .elements()
            .iter()
            .position(|e| e.id() == Some(&shape.id) && !e.locked())
            && !matches!(&self.elements()[i],Element::Shape(s) if *s==shape)
        {
            self.snapshot();
            self.elements_mut()[i] = Element::Shape(shape);
            self.selection_scene = None;
            self.invalidate_shapes();
        }
    }

    /// The entry replaces the parameter chips within the bar. Outside presses discard incomplete input.
    fn entry_ui(&mut self, ui: &mut Ui, lk: sel_bar::Look, th: &Theme) -> bool {
        let Some(mut e) = self.signal.entry.take() else {
            return false;
        };
        if self.sel.as_slice() != [e.id.as_str()] {
            return false;
        }
        let equation = e.kind == Field::Equation;
        let name = match e.kind {
            Field::Equation => "f(x)",
            Field::Period => "T",
            Field::Height => "A",
            Field::Anchor => "t",
        };
        ui.label(
            egui::RichText::new(name)
                .font(font(13., W::Semi))
                .color(lk.ink),
        );
        let edit = crate::widgets::text_field(
            ui,
            th,
            &mut e.text,
            if equation { "2·sin(π·t)" } else { "1" },
            if equation { 210. } else { 90. },
        );
        if e.focus {
            edit.request_focus();
            e.focus = false;
        }
        if edit.changed() {
            e.error = false;
        }
        let submit = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let ok = sel_bar::text_button(ui, 0., egui::RichText::new("✓"), true, lk, "Übernehmen")
            .clicked()
            || submit;
        let close = sel_bar::text_button(ui, 0., egui::RichText::new("×"), false, lk, "Abbrechen")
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
            e.focus = true;
        } else if ok || close {
            return true;
        }
        if e.error {
            let msg = match e.kind {
                Field::Equation => "Formel prüfen – kein sichtbarer Graph",
                Field::Period => "T muss positiv sein und zum Puls passen",
                Field::Height => "Amplitude ungleich null eingeben",
                Field::Anchor => "Wert auf der Zeitachse wählen",
            };
            ui.label(egui::RichText::new(crate::i18n::tx(msg)).color(lk.ink));
        }
        self.signal.entry = Some(e);
        true
    }

    /// A deterministic way to reach coincident signals and curves clipped completely out of view.
    fn cycle_signal(
        &mut self,
        ui: &mut Ui,
        lk: sel_bar::Look,
        chart: &str,
        current: Option<&str>,
    ) -> bool {
        if self.signal.drag.is_some() {
            return false;
        }
        let Some(c) = self.chart_cache().iter().find(|c| c.axes.id() == chart) else {
            return false;
        };
        let n = c.signals.len();
        if n == 0 || (n == 1 && current.is_some()) {
            return false;
        }
        let index = c
            .signals
            .iter()
            .position(|s| Some(s.id.as_str()) == current);
        let label = match index {
            Some(i) => format!("{}/{} →", i + 1, n),
            None => format!("{} ({n})", crate::i18n::t("Signale")),
        };
        if sel_bar::text_button(
            ui,
            0.,
            egui::RichText::new(label),
            false,
            lk,
            "Nächstes Signal auswählen",
        )
        .clicked()
        {
            let next = &c.signals[index.map_or(0, |i| (i + 1) % n)];
            self.sel = vec![next.id.clone()];
            self.sel_bar = None;
            true
        } else {
            false
        }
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
        sel_bar::menu(&resp, |ui| {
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

    /// Selection bar: adaptive controls for a selected signal (formula, form, area shading, domain transform)
    /// or a selected coordinate system (type presets, z-plane poles/zeros, domain transforms, clean toggle).
    pub(super) fn signal_buttons(&mut self, ui: &mut Ui, lk: sel_bar::Look, th: &Theme) {
        if self.entry_ui(ui, lk, th) {
            return;
        }
        let action = |ui: &mut Ui, label: &str, on: bool, tip: &str| {
            sel_bar::text_button(ui, 0., egui::RichText::new(label), on, lk, tip).clicked()
        };
        if let Some((shape, sig, axes)) = self.selected_signal() {
            if self.cycle_signal(ui, lk, axes.id(), Some(&shape.id)) {
                return;
            }
            sel_bar::separator(ui, lk);
            self.signal_style(ui, lk, th, &shape);

            let var = axes.geo().spec.x_name.as_str();
            let chart_role = axes.geo().spec.role();

            // Live mathematical formula pill: clicking edits as a live equation!
            if let Some(formula) = signal::formula_of(&shape, var) {
                let shown = if formula.chars().count() > 24 {
                    format!("{}…", formula.chars().take(23).collect::<String>())
                } else {
                    formula.clone()
                };
                if sig.form == Form::Equation {
                    let src = signal::equation(&shape).unwrap_or_default().to_owned();
                    if action(ui, &shown, false, "Gleichung bearbeiten") {
                        self.enter_value(&shape.id, Field::Equation, src);
                    }
                } else if matches!(sig.form, Form::Discrete | Form::Sampled) {
                    action(ui, &shown, false, "Berechnetes Signal");
                } else if let Some(edit_src) = sig.editable_expr(var) {
                    if action(ui, &shown, false, "Als mathematische Formel bearbeiten") {
                        self.enter_value(&shape.id, Field::Equation, edit_src);
                    }
                }
            }

            if !matches!(sig.form, Form::Equation | Form::Discrete | Form::Sampled) {
                let label = format!("{} ▾", crate::i18n::tx(sig.form.label()));
                let resp = sel_bar::text_button(
                    ui,
                    0.0,
                    egui::RichText::new(label),
                    false,
                    lk,
                    "Art des Signals und periodisch",
                );
                let mut pick: Option<Form> = None;
                let full = sig.fills_axis();
                sel_bar::menu(&resp, |ui| {
                    ui.set_width(330.0);
                    super::pointer::menu_caption(ui, th, "Signal");
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                        ui.add_space(4.0);
                        for form in Form::ALL {
                            if crate::widgets::chip(ui, th, form == sig.form, form.label())
                                .clicked()
                            {
                                pick = Some(form);
                            }
                        }
                    });
                });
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
                        let t = signal::format_value(t);
                        if action(ui, &format!("T = {t}"), false, "Periode eingeben") {
                            self.enter_value(&shape.id, Field::Period, t);
                        }
                        let a = signal::format_value(sig.height);
                        if action(ui, &format!("A = {a}"), false, "Amplitude eingeben") {
                            self.enter_value(&shape.id, Field::Height, a);
                        }
                        let pin = signal::pin(&shape);
                        let label = crate::i18n::t("Anker");
                        let label = pin.map_or_else(
                            || label.to_owned(),
                            |a| format!("{label} {}", signal::format_value(a)),
                        );
                        if action(ui, &label, pin.is_some(), "Phase an dieser Stelle fixieren") {
                            let v = self.contact(&shape.id).or(pin).unwrap_or(sig.t0);
                            self.enter_value(&shape.id, Field::Anchor, signal::format_value(v));
                        }
                    }
                } else if matches!(sig.form, Form::Ramp | Form::Step | Form::Exp)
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
                if let Some(form) = pick {
                    self.change_signal(|s, _| s.with_form(form));
                }
            }

            // Area shading / hatching toggle with live integral value when active.
            if !matches!(sig.form, Form::Dirac | Form::Discrete) {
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

            // Quick 1-click domain transformation right from the selected signal.
            let chart_id = axes.id().to_owned();
            if chart_role == ChartRole::Spectrum {
                if action(
                    ui,
                    crate::i18n::t("→ Zeitbereich"),
                    false,
                    "Spektrum in den Zeitbereich transformieren (daneben einfügen)",
                ) {
                    self.transform_chart(&chart_id, TransformMode::SpectrumToTime);
                }
            } else if action(
                ui,
                crate::i18n::t("→ Spektrum"),
                false,
                "Signal in den Frequenzbereich transformieren (daneben einfügen)",
            ) {
                self.transform_chart(&chart_id, TransformMode::TimeToSpectrum);
            }
            return;
        }
        let Some((chart, _)) = self.selected_coordinate_system() else {
            return;
        };
        let spec = Spec::from_map(&chart.s);
        let role = spec.role();
        let has_signals = self
            .chart_cache()
            .iter()
            .find(|c| c.axes.id() == chart.id)
            .is_some_and(|c| !c.signals.is_empty());
        if self.cycle_signal(ui, lk, &chart.id, None) {
            return;
        }
        sel_bar::separator(ui, lk);

        let role_label = match role {
            ChartRole::UnitCircle => "Einheitskreis ▾",
            ChartRole::Spectrum if spec.x_pi => "Spektrum (−π…π) ▾",
            ChartRole::Spectrum => "Spektrum ▾",
            ChartRole::Discrete => "Diskret x[k] ▾",
            ChartRole::Bode => "Bode ▾",
            ChartRole::Signal => "Signal ▾",
            ChartRole::Function => "Funktion ▾",
        };
        let resp = sel_bar::text_button(
            ui,
            0.0,
            egui::RichText::new(crate::i18n::tx(role_label)),
            false,
            lk,
            "Vorlage, Darstellung und Signale",
        );
        enum Pick {
            Preset(Box<Spec>),
            Grid(i64),
            ToggleHideX,
            ToggleHideY,
            TogglePi,
            ToggleSketch,
            Add(Form),
            AddConjPolePair,
            ClearPolesZeros,
        }
        let mut pick: Option<Pick> = None;
        sel_bar::menu(&resp, |ui| {
            ui.set_width(370.0);
            let row = |ui: &mut Ui, add: &mut dyn FnMut(&mut Ui)| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    ui.add_space(4.0);
                    add(ui);
                });
            };
            super::pointer::menu_caption(ui, th, "Vorlage");
            row(ui, &mut |ui| {
                for (label, preset) in [
                    ("Signal x(t)", Spec::signal()),
                    ("Diskret x[k]", Spec::discrete()),
                    ("Spektrum (−π…π)", Spec::spectrum_pi()),
                    ("Spektrum (frei)", Spec::spectrum_symbolic()),
                    ("Einheitskreis (z)", Spec::unit_circle()),
                    ("Funktion x/y", Spec::function()),
                    ("Gauß-Ebene", Spec::gauss_plane()),
                    ("Bode Betrag", Spec::bode_magnitude()),
                    ("Bode Phase", Spec::bode_phase()),
                ] {
                    let on = preset.unit_circle == spec.unit_circle
                        && preset.x_pi == spec.x_pi
                        && preset.bode == spec.bode
                        && preset.hide_x_nums == spec.hide_x_nums
                        && preset.x_name == spec.x_name
                        && preset.y_imag == spec.y_imag;
                    if crate::widgets::chip(ui, th, on, label).clicked() {
                        pick = Some(Pick::Preset(Box::new(preset)));
                    }
                }
            });
            super::pointer::menu_caption(ui, th, "Ansicht & Achsen");
            row(ui, &mut |ui| {
                for (value, label) in [
                    (0, "Kein Gitter"),
                    (1, "Grob"),
                    (2, "Fein"),
                    (3, "Nur Achsen"),
                ] {
                    if crate::widgets::chip(ui, th, spec.grid == value, label).clicked() {
                        pick = Some(Pick::Grid(value));
                    }
                }
                if crate::widgets::chip(ui, th, !spec.hide_x_nums, "Zahlen X").clicked() {
                    pick = Some(Pick::ToggleHideX);
                }
                if crate::widgets::chip(ui, th, !spec.hide_y_nums, "Zahlen Y").clicked() {
                    pick = Some(Pick::ToggleHideY);
                }
                if spec.kind == 0 && crate::widgets::chip(ui, th, spec.x_pi, "π-Skala").clicked() {
                    pick = Some(Pick::TogglePi);
                }
                if crate::widgets::chip(ui, th, spec.sketch.is_some(), "Handgezeichnet").clicked() {
                    pick = Some(Pick::ToggleSketch);
                }
            });
            if spec.unit_circle {
                super::pointer::menu_caption(ui, th, "z-Ebene (× / ○ zeichnen oder ziehen)");
                row(ui, &mut |ui| {
                    if crate::widgets::chip(ui, th, false, "+ Konjugiertes Polpaar").clicked() {
                        pick = Some(Pick::AddConjPolePair);
                    }
                    if (!spec.poles.is_empty() || !spec.zeros.is_empty())
                        && crate::widgets::chip(ui, th, false, "Pole & Nullstellen leeren")
                            .clicked()
                    {
                        pick = Some(Pick::ClearPolesZeros);
                    }
                });
            } else if spec.kind == 0 && !spec.x_log && !spec.y_log && spec.bode == 0 {
                super::pointer::menu_caption(
                    ui,
                    th,
                    "Signal einfügen (oder einfach hineinzeichnen)",
                );
                row(ui, &mut |ui| {
                    for form in Form::ALL {
                        if crate::widgets::chip(ui, th, false, form.label()).clicked() {
                            pick = Some(Pick::Add(form));
                        }
                    }
                });
            }
        });

        // Adaptive primary actions for the current chart type (clean, concise, zero clutter).
        if spec.unit_circle {
            if action(
                ui,
                crate::i18n::t("+ Pol ×"),
                false,
                "Polstelle im Einheitskreis einfügen",
            ) {
                self.change_coordinate_system(|s, _| {
                    let offset = (s.poles.len() as f64) * 0.2;
                    let re = (0.5 - offset).clamp(-0.9, 0.9);
                    s.poles.push([re, 0.0]);
                });
            }
            if action(
                ui,
                crate::i18n::t("+ Nullstelle ○"),
                false,
                "Nullstelle im Einheitskreis einfügen",
            ) {
                self.change_coordinate_system(|s, _| {
                    let offset = (s.zeros.len() as f64) * 0.2;
                    let re = (-0.5 + offset).clamp(-0.9, 0.9);
                    s.zeros.push([re, 0.0]);
                });
            }
            if action(
                ui,
                crate::i18n::t("→ h[k]"),
                false,
                "In Zeitbereich umwandeln: LTI-Impulsantwort h[k] daneben erzeugen",
            ) {
                self.transform_chart(&chart.id, TransformMode::ZPlaneToImpulse);
            }
            if action(
                ui,
                crate::i18n::t("→ |H(Ω)|"),
                false,
                "Frequenzgang |H(e^jΩ)| auf −π…π daneben erzeugen",
            ) {
                self.transform_chart(&chart.id, TransformMode::ZPlaneToFreq);
            }
            if !spec.poles.is_empty() {
                let stable = spec.is_stable();
                let badge = if stable {
                    crate::i18n::t("Stabil")
                } else {
                    crate::i18n::t("Instabil")
                };
                action(
                    ui,
                    badge,
                    stable,
                    if stable {
                        "Alle Pole liegen im Einheitskreis (|z| < 1)"
                    } else {
                        "Mindestens ein Pol liegt ausserhalb oder auf dem Einheitskreis (|z| ≥ 1)"
                    },
                );
            }
        } else {
            if spec.bode == 0 && action(ui, "f(x)", false, "Mathematische Gleichung einfügen") {
                self.enter_value(&chart.id, Field::Equation, String::new());
            }
            if has_signals {
                if role == ChartRole::Spectrum {
                    if action(
                        ui,
                        crate::i18n::t("→ Zeitbereich"),
                        false,
                        "In Zeitbereich umwandeln und daneben einfügen",
                    ) {
                        self.transform_chart(&chart.id, TransformMode::SpectrumToTime);
                    }
                } else if spec.bode == 0
                    && action(
                        ui,
                        crate::i18n::t("→ Spektrum"),
                        false,
                        "In Frequenzbereich umwandeln und daneben einfügen",
                    )
                {
                    self.transform_chart(&chart.id, TransformMode::TimeToSpectrum);
                }
            }
            // One-tap toggle for numeric x-axis labels (hide numbers cleanly for symbolic sketches).
            if action(
                ui,
                crate::i18n::t("Zahlen"),
                !spec.hide_x_nums,
                "Zahlen auf der x-Achse ein- oder ausblenden",
            ) {
                self.change_coordinate_system(|s, _| s.hide_x_nums = !s.hide_x_nums);
            }
        }

        match pick {
            Some(Pick::Preset(preset)) => self.change_coordinate_system(|s, d| {
                let keep = (s.sketch, s.color);
                *s = *preset;
                (s.sketch, s.color) = keep;
                if let Some(h) = diagram::equal_scale_height(s, d.w)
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
            Some(Pick::TogglePi) => self.change_coordinate_system(|s, _| {
                s.x_pi = !s.x_pi;
                if s.x_pi {
                    s.x = diagram::Axis {
                        min: -std::f64::consts::PI,
                        max: std::f64::consts::PI,
                        step: std::f64::consts::FRAC_PI_2,
                    };
                    s.x_log = false;
                    s.hide_x_nums = false;
                    if s.x_name.is_empty() || s.x_name == "t" {
                        s.x_name = "Ω".into();
                    }
                }
            }),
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
            Some(Pick::AddConjPolePair) => self.change_coordinate_system(|s, _| {
                s.poles.push([0.5, 0.5]);
                s.poles.push([0.5, -0.5]);
            }),
            Some(Pick::ClearPolesZeros) => self.change_coordinate_system(|s, _| {
                s.poles.clear();
                s.zeros.clear();
            }),
            None => {}
        }
    }

    /// Creates a companion coordinate system beside `chart_id` containing the transformed signal(s)
    /// (z-plane → h[k] or |H(e^jΩ)|, time ↔ frequency spectrum) in one undo step.
    fn transform_chart(&mut self, chart_id: &str, mode: TransformMode) {
        let Some(Element::Diagram(source_chart)) = self
            .elements()
            .iter()
            .find(|e| e.id() == Some(chart_id))
            .cloned()
        else {
            return;
        };
        let Some(source_axes) = Axes::of(&source_chart) else {
            return;
        };
        let sp = &source_axes.geo().spec;
        let signals: Vec<DocShape> = self
            .chart_cache()
            .iter()
            .find(|c| c.axes.id() == chart_id)
            .map(|c| c.signals.clone())
            .unwrap_or_default();
        let sig_refs: Vec<&DocShape> = signals.iter().collect();

        let result = match mode {
            TransformMode::ZPlaneToImpulse => Some(signal_transform::zplane_to_impulse_response(
                &sp.poles, &sp.zeros, 12,
            )),
            TransformMode::ZPlaneToFreq => Some(signal_transform::zplane_to_freq_response(
                &sp.poles, &sp.zeros,
            )),
            TransformMode::TimeToSpectrum => {
                signal_transform::time_to_spectrum(&sig_refs, &source_axes)
            }
            TransformMode::SpectrumToTime => {
                signal_transform::spectrum_to_time(&sig_refs, &source_axes)
            }
        };
        let Some(res) = result else {
            self.pending_toast = Some("Zeichne zuerst ein Signal in das Koordinatensystem.".into());
            return;
        };

        let mut new_spec = res.spec;
        new_spec.sketch = sp.sketch;
        new_spec.color = sp.color;
        let page = self.page_ref();
        let (pw, ph) = (page.w, page.h);
        let w = source_chart.w.clamp(320.0, 440.0);
        let h = diagram::natural_height(&new_spec, w).clamp(180.0, 320.0);
        // Prefer directly to the right of the source chart (classic side-by-side time ↔ frequency view).
        let want = (source_chart.x + source_chart.w + 36.0, source_chart.y);
        let others: Vec<geom::Bounds> = self
            .elements()
            .iter()
            .filter_map(geom::element_bounds)
            .collect();
        let (x, y) = if want.0 + w <= pw || self.is_endless_page() {
            let busy = others
                .iter()
                .any(|o| o.l < want.0 + w && o.r > want.0 && o.t < want.1 + h && o.b > want.1);
            if !busy {
                want
            } else {
                diagram::free_spot(
                    want,
                    (w, h),
                    (pw.max(want.0 + w + 40.0), ph.max(want.1 + h + 40.0)),
                    &others,
                )
            }
        } else {
            diagram::free_spot(
                (source_chart.x, source_chart.y + source_chart.h + 32.0),
                (w, h),
                (pw, ph),
                &others,
            )
        };

        let mut s_map = serde_json::Map::new();
        new_spec.write_into(&mut s_map);
        self.next_id += 1;
        let new_chart_id = format!("dg{}-{}", now_ms(), self.next_id);
        let new_diagram = Diagram {
            id: new_chart_id.clone(),
            x,
            y,
            w,
            h,
            rot: None,
            s: s_map,
            extra: Default::default(),
        };
        let Some(new_axes) = Axes::of(&new_diagram) else {
            return;
        };

        let color = signals
            .first()
            .map(|sh| sh.c)
            .unwrap_or(0xFF1769AAu32 as i32 as i64);
        let mut created: Vec<Element> = vec![Element::Diagram(new_diagram)];
        match res.content {
            TransformedContent::Discrete { stems, label } => {
                self.next_id += 1;
                let mut sh = Signal::new(Form::Discrete, 0.0, 1.0).shape(
                    &new_axes,
                    format!("sg{}-{}", now_ms(), self.next_id),
                    "BALLPOINT",
                    color,
                    2.0,
                );
                Signal::set_discrete(&mut sh, &new_axes, &stems, Some(&label));
                created.push(Element::Shape(sh));
            }
            TransformedContent::Sampled { pts, label } => {
                self.next_id += 1;
                let mut sh = Signal::new(Form::Sampled, 0.0, 1.0).shape(
                    &new_axes,
                    format!("sg{}-{}", now_ms(), self.next_id),
                    "BALLPOINT",
                    color,
                    2.0,
                );
                Signal::set_sampled(&mut sh, &new_axes, &pts, Some(&label));
                created.push(Element::Shape(sh));
            }
            TransformedContent::Signals(list) => {
                for sig in list {
                    self.next_id += 1;
                    let sh = sig.shape(
                        &new_axes,
                        format!("sg{}-{}", now_ms(), self.next_id),
                        "BALLPOINT",
                        color,
                        2.0,
                    );
                    created.push(Element::Shape(sh));
                }
            }
        }
        self.snapshot();
        self.elements_mut().extend(created);
        self.sel = vec![new_chart_id];
        self.selection_scene = None;
        self.dirty = true;
        self.invalidate_shapes();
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
            || self.schematic_mode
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
                until: now + 2000,
                at: [b.center().0, b.t],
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
        if self.read_only || self.schematic_mode || self.hl() || self.no_wire {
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
        if !curve && (b.r - b.l).max(b.b - b.t) * f64::from(self.zoom) < 60. {
            return false;
        }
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
        let Some(proposal) =
            chart_proposal::propose(last, self.elements().iter().rev().nth(1), self.zoom.into())
        else {
            return false;
        };
        let count = if proposal.signal.is_some() { 1 } else { 2 };
        let ids = self
            .elements()
            .iter()
            .rev()
            .take(count)
            .filter_map(Element::id)
            .map(str::to_owned)
            .collect();
        self.signal.offer = Some(ChartOffer {
            proposal,
            page: self.page_ref().id.clone(),
            ids,
            undo: self.undo.len(),
            until: now + 2000,
            at: [x, b.t],
        });
        true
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

    pub(super) fn show_chart_offer(&mut self, ui: &Ui, th: &Theme, cx: &CanvasFrame) {
        if self.signal.offer.is_none() {
            return;
        }
        if !cx.allow_start
            || self.input_blocked
            || !ui.is_enabled()
            || !self.valid_chart_offer(cx.tip_time)
        {
            self.signal.offer = None;
            return;
        }
        if let Some(o) = &self.signal.offer
            && self.sketch_action(ui, th, cx, o.at, o.until, "In Koordinatensystem umwandeln?")
        {
            self.accept_chart_offer(cx.tip_time);
        }
    }

    fn accept_chart_offer(&mut self, now: u64) {
        if !self.valid_chart_offer(now) {
            return;
        }
        let Some(o) = self.signal.offer.take() else {
            return;
        };
        let mut chart = o.proposal.chart;
        self.next_id += 1;
        chart.id = format!("dg{}-{}", now_ms(), self.next_id);
        let Some(axes) = Axes::of(&chart) else {
            return;
        };
        let mut selected = chart.id.clone();
        let mut result = vec![Element::Diagram(chart)];
        if let Some(sig) = o.proposal.signal {
            let Some(shape) = self
                .elements()
                .last()
                .and_then(|s| kritzel_core::chart_proposal::as_signal(s, sig, &axes))
            else {
                return;
            };
            selected = shape.id.clone();
            result.push(Element::Shape(shape));
        }
        self.snapshot();
        let elements = self.elements_mut();
        elements.truncate(elements.len() - o.ids.len());
        elements.extend(result);
        self.sel = vec![selected];
        self.keep_ink = None;
        self.selection_scene = None;
        self.invalidate_shapes();
    }

    /// "In Koordinatensystem" for a selected free wave: a coordinate system is built around it and the wave becomes a
    /// sine signal with round values (period 2, amplitude 1), in place.
    pub(super) fn wave_to_chart(&mut self) {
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
        let x_max = (length + 0.5).ceil().max(2.0);
        let mut spec = Spec::signal();
        spec.x.min = -1.0;
        spec.x.max = x_max;
        spec.y.min = -2.0;
        spec.y.max = 2.0;
        spec.sketch = kritzel_core::sketch::Sketch::of(&shape).map(|k| (k.seed, k.roughness));
        let middle = wave.middle + wave.slope * (wave.end - wave.start) / 2.0;
        let (pw, ph) = ((x_max + 1.0) * ux, 4.0 * uy);
        let Some(chart) = diagram::frame_around(&spec, wave.start - ux, middle - 2.0 * uy, pw, ph)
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
        let Some(axes) = Axes::of(&chart) else {
            return;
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
        }
        .fit_range(&axes);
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

/// A small rounded label with a value, above `at` (screen).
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
mod tests {
    use super::super::test_util::editor_pages;
    use super::*;

    fn editor_with_chart() -> (Editor, String) {
        let mut ed = editor_pages(1, Tool::Pen("BALLPOINT"));
        ed.insert_coordinate_system(Some((60.0, 80.0)));
        let id = ed.sel[0].clone();
        (ed, id)
    }

    fn chart_axes(ed: &Editor, id: &str) -> Axes {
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
        ed.wave_to_chart();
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
        // The original wave stays aligned, with additional cycles on both sides.
        assert!(sig.fills_axis());
        assert!((charts[0].page([0., 0.])[0] - before.l).abs() < 2.);
        assert!(
            after.l < before.l && after.r > before.r && (after.t - before.t).abs() < 2.0,
            "{before:?} {after:?}"
        );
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

    fn hand_curve(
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
        assert!(ed.valid_chart_offer(2099));
        ed.accept_chart_offer(2100);
        assert_eq!(ed.elements(), std::slice::from_ref(&pulse));
        assert!(ed.after_sketch(3000));
        ed.accept_chart_offer(3500);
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
        assert!(ed.after_sketch(4000));
        ed.accept_chart_offer(4050);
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
        ed.accept_chart_offer(300);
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
        ed.accept_chart_offer(300);
        assert!(matches!(ed.elements(), [Element::Diagram(_)]));
        ed.do_undo();
        assert_eq!(ed.elements().len(), 2);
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
        };
        assert!(ed.save_entry(&entry(id.clone(), Field::Equation, "sin(pi*t)")));
        assert!(!ed.save_entry(&entry(ed.sel[0].clone(), Field::Equation, "1/0")));
        assert_eq!(
            signal::equation(&ed.selected_signal().unwrap().0),
            Some("sin(pi*t)")
        );
        ed.sel = vec![id];
        ed.add_signal(Form::Sine);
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

    /// `cargo test -p kritzel-desktop --lib example_notebook_signals -- --ignored`, stored under
    /// `claude/beispiele/signale/`.
    #[test]
    #[ignore = "writes the example notebook"]
    fn example_notebook_signals() {
        let meta: kritzel_core::DocMeta = serde_json::from_value(serde_json::json!({
            "id": "beispiel-signale", "title": "Beispiel Signale", "folder": "",
            "pages": [{"id": "p1", "w": 595, "h": 842}, {"id": "p2", "w": 595, "h": 842}, {"id":"p3","w":595,"h":842}]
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
             Signal antippen: Griffe ziehen (Höhe, Breite, Periode, „+“ macht periodisch), die Linie verschiebt.\n\
             Koordinatensystem antippen: die Achsenenden ziehen, Hilfslinien und Handgezeichnet in der Leiste.",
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
            .push(text("leer", "Hier hineinzeichnen:", 40.0, 530.0, 11.0));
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
        ed.go(0);
        let dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../claude/beispiele/signale");
        std::fs::create_dir_all(&dir).unwrap();
        crate::host::save_notebook(&ed.file, &dir.join("Beispiel Signale.kritzel")).unwrap();
    }
}
