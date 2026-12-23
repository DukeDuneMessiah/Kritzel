//! Recognition for the optional chart action. Candidates are the newest elements only: one wave or pulse, two
//! strokes that cross like axes, or such an axis cross with the plain ink waves drawn just before or after it.
//! A bounding-box and direction check precedes any fit, once at lift-off.
use crate::diagram::{self, Spec};
use crate::model::{Diagram, Element, Shape};
use crate::signal::{Axes, Form, Signal};
use crate::wave::Wave;

#[derive(Debug)]
pub struct Proposal {
    pub chart: Diagram,
    /// The newest element as the chart's one signal (a drawn wave or pulse).
    pub signal: Option<Signal>,
    /// Plain ink drawn between hand-drawn axes, by element id, that becomes signals of the chart.
    pub inside: Vec<(String, Signal)>,
    /// Handwriting among the newest elements that stays as it is: labels written at hand-drawn axes. The rest of
    /// them (axes, arrowheads, ticks, waves) the chart replaces.
    pub keep: Vec<String>,
    /// How many of the newest elements the offer covers.
    pub count: usize,
}

/// How many of the newest elements `propose_recent` looks at: axes, their arrowheads and ticks, labels and waves.
pub const RECENT: usize = 12;

/// A straight piece of a stroke from its start to its tip (page points).
type Leg = ([f64; 2], [f64; 2]);

/// What a small stroke or text drawn at hand-drawn axes is (user test 2026-12-19: labels, separate arrowheads and
/// ticks made the offer go away).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Mark {
    /// An arrowhead at an axis end: the chart draws its own.
    Head,
    /// A tick across the x axis (`true`) or the y axis, this far from the origin (page points, signed: right, up).
    Tick(bool, f64),
    /// A label beside the axes: `Some(true)` at the x arrow tip, `Some(false)` at the y arrow tip.
    Label(Option<bool>),
}

fn frame(spec: Spec, x: f64, y: f64, w: f64, h: f64) -> Option<Diagram> {
    let (x, y, w, h) = diagram::frame_around(&spec, x, y, w, h)?;
    let mut s = serde_json::Map::new();
    spec.write_into(&mut s);
    Some(Diagram {
        id: String::new(),
        x,
        y,
        w,
        h,
        s,
        rot: None,
        extra: Default::default(),
    })
}

/// Reuse axes under an existing free wave, including shapes from older notebooks.
pub fn wave_signal(wave: Wave, axes: &Axes) -> Option<Signal> {
    let wave = wave.left_to_right();
    if wave.slope.abs() > 0.2 || axes.geo().rot != 0. || wave.period <= 0. || wave.amplitude <= 0. {
        return None;
    }
    let mid = wave.middle + wave.slope * (wave.end - wave.start) * 0.5;
    let [sx, sy] = axes.scale();
    let [start, base] = axes.axis([wave.start, mid]);
    let end = axes.axis([wave.end, mid])[0];
    let (x0, x1) = axes.x_range();
    let (y0, y1) = axes.y_range();
    let height = wave.amplitude / sy;
    if (end.min(x1) - start.max(x0)) < (end - start) * 0.8
        || base < y0
        || base > y1
        || height > y1 - y0
    {
        return None;
    }
    let period = wave.period / sx;
    let t0 = start - (wave.phase + std::f64::consts::PI) / std::f64::consts::TAU * period;
    Some(
        Signal {
            form: Form::Sine,
            t0: t0.rem_euclid(period),
            height,
            width: period,
            base,
            period: Some(period),
            from: None,
            to: None,
        }
        .fit_range(axes),
    )
}

fn ink_points(element: &Element) -> Option<Vec<[f64; 2]>> {
    let (p, stride) = ink_raw(element)?;
    Some(p.chunks_exact(stride).map(|q| [q[0], q[1]]).collect())
}

fn ink_raw(element: &Element) -> Option<(&[f64], usize)> {
    match element {
        Element::Stroke(s) if s.pen != "HIGHLIGHTER" => Some((&s.p, 3)),
        Element::Shape(s) if s.k == "LINE" => Some((&s.p, 2)),
        _ => None,
    }
}

/// Whether ink this small (on screen) can hold no axis: every leg is at least 60 screen points long. Lets the lift-off
/// of ordinary handwriting skip the axis search without collecting its points.
fn too_small_for_a_leg(element: &Element, zoom: f64) -> bool {
    let Some((p, stride)) = ink_raw(element) else {
        return true;
    };
    let (mut l, mut t, mut r, mut b) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for q in p.chunks_exact(stride) {
        (l, t, r, b) = (l.min(q[0]), t.min(q[1]), r.max(q[0]), b.max(q[1]));
    }
    (r - l).hypot(b - t) * zoom < 60.
}

/// A straight stroke from its first point to its tip, the point farthest from the start: an arrowhead drawn in the
/// same stroke turns back from there.
fn straight(pts: &[[f64; 2]], zoom: f64) -> Option<Leg> {
    let a = *pts.first()?;
    let dist = |q: [f64; 2], r: [f64; 2]| (q[0] - r[0]).hypot(q[1] - r[1]);
    let (tip, b) = pts
        .iter()
        .enumerate()
        .max_by(|x, y| dist(a, *x.1).total_cmp(&dist(a, *y.1)))
        .map(|(i, q)| (i, *q))?;
    let len = dist(a, b);
    let tol = (len * 0.055).max(3. / zoom);
    if len * zoom < 60.
        || pts[..=tip]
            .iter()
            .any(|q| crate::geom::seg_dist(q[0], q[1], a[0], a[1], b[0], b[1]) > tol)
        || pts[tip..].iter().any(|q| dist(*q, b) > len * 0.25)
    {
        return None;
    }
    Some((a, b))
}

fn line(element: &Element, zoom: f64) -> Option<Leg> {
    straight(&ink_points(element)?, zoom)
}

/// Both axes in one stroke (user test 2026-12-19): two straight legs around one corner, an L drawn without lifting
/// the pen, each from the corner out to its tip.
fn corner(pts: &[[f64; 2]], zoom: f64) -> Option<(Leg, Leg)> {
    if pts.len() < 6 {
        return None;
    }
    let (a, b) = (pts[0], pts[pts.len() - 1]);
    let off = |q: [f64; 2]| crate::geom::seg_dist(q[0], q[1], a[0], a[1], b[0], b[1]);
    let k = (1..pts.len() - 1).max_by(|&i, &j| off(pts[i]).total_cmp(&off(pts[j])))?;
    let first: Vec<[f64; 2]> = pts[..=k].iter().rev().copied().collect();
    let (one, two) = (straight(&first, zoom)?, straight(&pts[k..], zoom)?);
    let (u, v) = (
        [one.1[0] - one.0[0], one.1[1] - one.0[1]],
        [two.1[0] - two.0[0], two.1[1] - two.0[1]],
    );
    let cos = (u[0] * v[0] + u[1] * v[1]) / (u[0].hypot(u[1]) * v[0].hypot(v[1]));
    (cos.abs() < 0.5).then_some((one, two))
}

/// The straight legs of an element: one for a straight stroke or line, two for an L in one stroke, else none.
fn legs(element: &Element, zoom: f64) -> Vec<Leg> {
    if element.locked() || too_small_for_a_leg(element, zoom) {
        return Vec::new();
    }
    let Some(pts) = ink_points(element) else {
        return Vec::new();
    };
    match straight(&pts, zoom) {
        Some(leg) => vec![leg],
        None => corner(&pts, zoom).map_or_else(Vec::new, |(a, b)| vec![a, b]),
    }
}

/// Two legs that meet like axes, one level and one upright, anywhere along both: a cross, a T or an L (a time axis
/// starts at the y axis). Returns (level, upright).
fn axes_pair(a: Leg, b: Leg) -> Option<(Leg, Leg)> {
    let (mut h, mut v) = (a, b);
    if (h.0[0] - h.1[0]).abs() < (h.0[1] - h.1[1]).abs() {
        std::mem::swap(&mut h, &mut v);
    }
    let (w, t) = ((h.0[0] - h.1[0]).abs(), (v.0[1] - v.1[1]).abs());
    if w <= 0.
        || t <= 0.
        || (h.0[1] - h.1[1]).abs() > 0.15 * w
        || (v.0[0] - v.1[0]).abs() > 0.15 * t
    {
        return None;
    }
    let (l, top) = (h.0[0].min(h.1[0]), v.0[1].min(v.1[1]));
    let (cx, cy) = ((v.0[0] + v.1[0]) * 0.5, (h.0[1] + h.1[1]) * 0.5);
    let (fx, fy) = ((cx - l) / w, (cy - top) / t);
    [fx, fy]
        .iter()
        .all(|f| (-0.06..=1.06).contains(f))
        .then_some((h, v))
}

/// What was written by hand at hand-drawn axes, for the chart built on them.
#[derive(Clone, Copy, Default)]
struct ByHand {
    /// Page points per step on x and y, from drawn ticks; without ticks a step is chosen from the axes' lengths.
    unit: [Option<f64>; 2],
    /// An axis name at the x and y arrow tip: the chart does not draw its own there.
    named: [bool; 2],
    /// Numbers at the ticks of x and y: the chart draws its ticks but no numbers of its own there.
    numbered: [bool; 2],
}

/// The coordinate system on hand-drawn axes, with what was written at them by hand (`ByHand`).
fn axes_chart(h: Leg, v: Leg, by_hand: ByHand) -> Option<Diagram> {
    let ByHand {
        unit,
        named,
        numbered,
    } = by_hand;
    let (w, t) = ((h.0[0] - h.1[0]).abs(), (v.0[1] - v.1[1]).abs());
    let (l, top) = (h.0[0].min(h.1[0]), v.0[1].min(v.1[1]));
    let (cx, cy) = ((v.0[0] + v.1[0]) * 0.5, (h.0[1] + h.1[1]) * 0.5);
    let mut spec = Spec::function();
    spec.grid = 0;
    spec.transparent = true;
    spec.hide_x_name = named[0];
    spec.hide_y_name = named[1];
    spec.hide_x_nums = numbered[0];
    spec.hide_y_nums = numbered[1];
    let auto = (w.max(t) / 8.).min(w.min(t) / 3.).max(8.);
    let ux = unit[0].or(unit[1]).unwrap_or(auto);
    let uy = unit[1].or(unit[0]).unwrap_or(auto);
    spec.x.min = -((cx - l) / ux).round().clamp(1., 30.);
    spec.x.max = ((l + w - cx) / ux).round().clamp(1., 30.);
    spec.y.max = ((cy - top) / uy).round().clamp(1., 30.);
    spec.y.min = -((top + t - cy) / uy).round().clamp(1., 30.);
    frame(
        spec.clone(),
        cx + spec.x.min * ux,
        cy - spec.y.max * uy,
        (spec.x.max - spec.x.min) * ux,
        (spec.y.max - spec.y.min) * uy,
    )
}

fn cross(a: &Element, b: &Element, zoom: f64) -> Option<Diagram> {
    if a.locked() || b.locked() {
        return None;
    }
    let (h, v) = axes_pair(line(a, zoom)?, line(b, zoom)?)?;
    axes_chart(h, v, ByHand::default())
}

/// What a small stroke or text at the hand-drawn axes `h` (level) and `v` (upright) is, or `None` when it is too big
/// or too far away to belong to them.
fn mark(element: &Element, h: Leg, v: Leg, zoom: f64) -> Option<Mark> {
    if element.locked() {
        return None;
    }
    let px = 1. / zoom;
    let b = crate::geom::element_bounds(element)?;
    let ext = (b.r - b.l).max(b.b - b.t);
    let len = |leg: Leg| (leg.1[0] - leg.0[0]).hypot(leg.1[1] - leg.0[1]);
    let longest = len(h).max(len(v));
    if ext * zoom > 70. || ext > 0.5 * longest {
        return None;
    }
    let (cx, cy) = ((v.0[0] + v.1[0]) * 0.5, (h.0[1] + h.1[1]) * 0.5);
    let (l, r) = (h.0[0].min(h.1[0]), h.0[0].max(h.1[0]));
    let (top, bottom) = (v.0[1].min(v.1[1]), v.0[1].max(v.1[1]));
    let pad = (40. * px).max(0.12 * longest);
    let (mx, my) = b.center();
    if mx < l - pad || mx > r + pad || my < top - pad || my > bottom + pad {
        return None;
    }
    match element {
        Element::Stroke(s) if s.pen != "HIGHLIGHTER" => {
            let pts: Vec<[f64; 2]> =
                s.p.as_chunks::<3>()
                    .0
                    .iter()
                    .map(|q| [q[0], q[1]])
                    .collect();
            // An arrowhead: its point at an axis end, its wings on both sides of the axis.
            if ext * zoom <= 45. {
                for (end, other) in [(h.0, h.1), (h.1, h.0), (v.0, v.1), (v.1, v.0)] {
                    let (dx, dy) = (end[0] - other[0], end[1] - other[1]);
                    let n = dx.hypot(dy).max(1e-9);
                    let dir = [dx / n, dy / n];
                    let (mut along, mut across) = ((f64::MAX, f64::MIN), (f64::MAX, f64::MIN));
                    for q in &pts {
                        let (ox, oy) = (q[0] - end[0], q[1] - end[1]);
                        let (a, c) = (ox * dir[0] + oy * dir[1], dir[0] * oy - dir[1] * ox);
                        along = (along.0.min(a), along.1.max(a));
                        across = (across.0.min(c), across.1.max(c));
                    }
                    if along.1 <= 14. * px
                        && along.0 >= -45. * px
                        && across.0 < -3. * px
                        && across.1 > 3. * px
                    {
                        return Some(Mark::Head);
                    }
                }
            }
            // A tick: short and across an axis, away from the origin.
            if ext * zoom <= 30. {
                let (bw, bh) = (b.r - b.l, b.b - b.t);
                if bh >= 2. * bw
                    && b.t < cy
                    && b.b > cy
                    && (l - 4. * px..=r + 4. * px).contains(&mx)
                    && (mx - cx).abs() > 6. * px
                {
                    return Some(Mark::Tick(true, mx - cx));
                }
                if bw >= 2. * bh
                    && b.l < cx
                    && b.r > cx
                    && (top - 4. * px..=bottom + 4. * px).contains(&my)
                    && (my - cy).abs() > 6. * px
                {
                    return Some(Mark::Tick(false, cy - my));
                }
            }
        }
        Element::Text(_) => {}
        _ => return None,
    }
    // The arrow tips: the right end of the level axis, the top end of the upright one.
    let x_tip = if h.0[0] > h.1[0] { h.0 } else { h.1 };
    let y_tip = if v.0[1] < v.1[1] { v.0 } else { v.1 };
    let reach = (45. * px).max(0.15 * longest);
    let near = |p: [f64; 2]| (p[0] - mx).hypot(p[1] - my) <= reach;
    Some(Mark::Label(if near(x_tip) {
        Some(true)
    } else if near(y_tip) {
        Some(false)
    } else {
        None
    }))
}

/// Page points per step from drawn ticks (signed distances from the origin): the distance of the nearest tick, or the
/// smallest gap between two ticks, when every tick sits on a whole multiple of it. `None` without ticks or when they
/// are uneven.
fn tick_unit(ticks: &[f64], zoom: f64) -> Option<f64> {
    let nearest = ticks.iter().map(|t| t.abs()).min_by(f64::total_cmp)?;
    let mut sorted = ticks.to_vec();
    sorted.sort_by(f64::total_cmp);
    let gap = sorted
        .windows(2)
        .map(|w| w[1] - w[0])
        .filter(|g| *g * zoom >= 8.)
        .min_by(f64::total_cmp);
    [Some(nearest), gap]
        .into_iter()
        .flatten()
        .filter(|u| *u * zoom >= 8.)
        .find(|u| {
            ticks.iter().all(|t| {
                let r = t.abs() / u;
                r.round() >= 1. && (r - r.round()).abs() <= 0.2
            })
        })
}

pub fn propose(last: &Element, previous: Option<&Element>, zoom: f64) -> Option<Proposal> {
    if last.locked() {
        return None;
    }
    let zoom = zoom.max(0.05);
    let b = crate::geom::element_bounds(last)?;
    let (w, h) = (b.r - b.l, b.b - b.t);
    if w.max(h) * zoom < 60. {
        return None;
    }
    if w.min(h) < w.max(h) * 0.2 {
        if let Some(chart) = previous.and_then(|p| cross(p, last, zoom)) {
            return Some(Proposal {
                chart,
                signal: None,
                inside: Vec::new(),
                keep: Vec::new(),
                count: 2,
            });
        }
    }
    if w * zoom < 84. || h * zoom < 18. || h > w || w < 20. {
        return None;
    }
    let mut spec = Spec::signal();
    spec.x.min = -1.;
    spec.x.max = 5.;
    spec.y.min = -2.;
    spec.y.max = 2.;
    let unit = w / 4.;
    let vertical = h.max(w / 10.);
    let chart = frame(
        spec,
        b.l - unit,
        (b.t + b.b) / 2. - 2. * vertical,
        6. * unit,
        4. * vertical,
    )?;
    let axes = Axes::of(&chart)?;
    let mut signal = match last {
        Element::Stroke(s) if s.pen != "HIGHLIGHTER" && s.p.len() >= 18 => {
            crate::signal_recognition::recognize(&s.p, &axes, zoom)?
        }
        Element::Shape(s) if s.k == "CURVE" => wave_signal(Wave::from_curve(&s.p)?, &axes)?,
        _ => return None,
    };
    if !matches!(signal.form, Form::Sine | Form::Rect) {
        return None;
    }
    // Align zero to the baseline and make the amplitude one without changing the drawing's position.
    let mut spec = axes.geo().spec.clone();
    let mid = axes.page([0., signal.base])[1];
    let sy = (vertical * signal.height.abs()).max(6.);
    let sx = if signal.form == Form::Sine {
        unit * signal.period? / 2.
    } else {
        unit
    };
    if !(0.25..=24.).contains(&(w / sx)) {
        return None;
    }
    let scale = unit / sx;
    if signal.period.is_some() {
        // A wave keeps the piece that was drawn, to a quarter period: it starts at the y axis.
        spec.x.min = 0.;
        spec.x.max = ((w / sx * 2.).round() / 2.).max(0.5);
    } else {
        spec.x.max = (w / sx + 0.5).ceil().max(2.);
    }
    let left = b.l + spec.x.min * sx;
    let pw = (spec.x.max - spec.x.min) * sx;
    let chart = frame(spec, left, mid - 2. * sy, pw, 4. * sy)?;
    signal.base = 0.;
    signal.height = signal.height.signum();
    signal.t0 *= scale;
    signal.width *= scale;
    signal.period = signal.period.map(|p| p * scale);
    // Only an isolated pulse has a finite extent. Periodic signals follow both axis ends.
    if signal.period.is_none() {
        signal.from = Some(0.);
        signal.to = Some(w / sx);
    }
    Some(Proposal {
        chart,
        signal: Some(signal),
        inside: Vec::new(),
        keep: Vec::new(),
        count: 1,
    })
}

/// A plain ink stroke or a snapped curve drawn between the axes, read as a signal on them.
fn inside_signal(element: &Element, axes: &Axes, zoom: f64) -> Option<(String, Signal)> {
    if element.locked() {
        return None;
    }
    let signal = match element {
        Element::Stroke(s) if s.pen != "HIGHLIGHTER" && s.p.len() >= 18 => {
            crate::signal_recognition::recognize(&s.p, axes, zoom)?
        }
        Element::Shape(s) if s.k == "CURVE" => wave_signal(Wave::from_curve(&s.p)?, axes)?,
        _ => return None,
    };
    Some((element.id()?.to_owned(), signal))
}

/// An axis cross among the newest elements, two straight strokes or an L in one stroke, with what was drawn at it
/// (user tests 2026-12-18 and 2026-12-19): the waves between its axes, drawn just before or after it, become its
/// signals; arrowheads and ticks are taken in (ticks set the unit); labels stay, and one at an arrow tip names that
/// axis instead of the chart's own name. Anything else drawn after the first axis means the cross is stale.
fn axes_with_ink(recent: &[&Element], zoom: f64) -> Option<Proposal> {
    let legs: Vec<Vec<Leg>> = recent.iter().map(|e| legs(e, zoom)).collect();
    (0..recent.len())
        .rev()
        .filter(|&j| !legs[j].is_empty())
        .find_map(|j| {
            let (first, (h, v)) = if legs[j].len() == 2 {
                (j, axes_pair(legs[j][0], legs[j][1])?)
            } else {
                (0..j).rev().find_map(|i| {
                    let pair = (legs[i].len() == 1)
                        .then(|| axes_pair(legs[i][0], legs[j][0]))
                        .flatten()?;
                    Some((i, pair))
                })?
            };
            drawn_at(recent, first, j, h, v, zoom)
        })
}

/// The proposal for the axes `h` and `v` drawn as `recent[first]` and `recent[last]` (the same for an L): every other
/// element from `first` on must be a wave between them or a mark at them.
fn drawn_at(
    recent: &[&Element],
    first: usize,
    last: usize,
    h: Leg,
    v: Leg,
    zoom: f64,
) -> Option<Proposal> {
    let draft = Axes::of(&axes_chart(h, v, ByHand::default())?)?;
    let rest: Vec<usize> = (first + 1..recent.len()).filter(|&k| k != last).collect();
    let mut waves = Vec::new();
    let mut marks = Vec::new();
    for &k in &rest {
        if inside_signal(recent[k], &draft, zoom).is_some() {
            waves.push(k);
        } else {
            marks.push((k, mark(recent[k], h, v, zoom)?));
        }
    }
    let ticks = |x: bool| -> Vec<f64> {
        marks
            .iter()
            .filter_map(|(_, m)| match m {
                Mark::Tick(on_x, at) if *on_x == x => Some(*at),
                _ => None,
            })
            .collect()
    };
    let (x_ticks, y_ticks) = (ticks(true), ticks(false));
    let unit = [tick_unit(&x_ticks, zoom), tick_unit(&y_ticks, zoom)];
    let label_at = |x: bool| marks.iter().any(|(_, m)| *m == Mark::Label(Some(x)));
    // Numbers written at the ticks: below the x axis near an x tick, left of the y axis near a y tick.
    let (cx, cy) = ((v.0[0] + v.1[0]) * 0.5, (h.0[1] + h.1[1]) * 0.5);
    let numbered = |x: bool| {
        let (Some(u), ticks) = (if x {
            (unit[0], &x_ticks)
        } else {
            (unit[1], &y_ticks)
        }) else {
            return false;
        };
        let room = (0.8 * u).max(36. / zoom);
        marks.iter().any(|(k, m)| {
            *m == Mark::Label(None)
                && crate::geom::element_bounds(recent[*k]).is_some_and(|b| {
                    let (mx, my) = b.center();
                    if x {
                        my > cy
                            && my - cy <= room
                            && ticks.iter().any(|t| (cx + t - mx).abs() <= 0.35 * u)
                    } else {
                        mx < cx
                            && cx - mx <= room
                            && ticks.iter().any(|t| (cy - t - my).abs() <= 0.35 * u)
                    }
                })
        })
    };
    let by_hand = ByHand {
        unit,
        named: [label_at(true), label_at(false)],
        numbered: [numbered(true), numbered(false)],
    };
    let chart = axes_chart(h, v, by_hand)?;
    let axes = Axes::of(&chart)?;
    let mut keep = Vec::new();
    for (k, m) in &marks {
        // Uneven ticks are kept as they were drawn.
        let uneven = match m {
            Mark::Tick(true, _) => unit[0].is_none(),
            Mark::Tick(false, _) => unit[1].is_none(),
            _ => false,
        };
        if matches!(m, Mark::Label(_)) || uneven {
            keep.push(recent[*k].id()?.to_owned());
        }
    }
    let mut inside = waves
        .iter()
        .map(|&k| inside_signal(recent[k], &axes, zoom))
        .collect::<Option<Vec<_>>>()?;
    let mut start = first;
    while start > 0 {
        let Some(signal) = inside_signal(recent[start - 1], &axes, zoom) else {
            break;
        };
        inside.push(signal);
        start -= 1;
    }
    Some(Proposal {
        chart,
        signal: None,
        inside,
        keep,
        count: recent.len() - start,
    })
}

/// The offer after a stroke, from the newest elements (oldest first, at most `RECENT`): an axis cross with the
/// plain ink waves drawn between its axes (user test 2026-12-18: two sines and an axis cross drawn as ink), else
/// the newest element alone or with the one before it (`propose`).
/// Only hand-drawn axes (with what is drawn at them) among the newest elements: what a small stroke can still complete
/// (an arrowhead, a tick, a name). Cheaper than [`propose_recent`] for handwriting.
pub fn axes_recent(recent: &[&Element], zoom: f64) -> Option<Proposal> {
    if recent.last()?.locked() {
        return None;
    }
    let start = recent.len().saturating_sub(RECENT);
    axes_with_ink(&recent[start..], zoom.max(0.05))
}

pub fn propose_recent(recent: &[&Element], zoom: f64) -> Option<Proposal> {
    let (&last, older) = recent.split_last()?;
    if last.locked() {
        return None;
    }
    let zoom = zoom.max(0.05);
    let start = recent.len().saturating_sub(RECENT);
    axes_with_ink(&recent[start..], zoom)
        .or_else(|| propose(last, older.last().copied(), zoom).filter(|p| p.signal.is_some()))
}

pub fn as_signal(source: &Element, sig: Signal, axes: &Axes) -> Option<Shape> {
    let mut shape = match source {
        Element::Stroke(s) => sig.shape(axes, s.id.clone(), &s.pen, s.c, s.w),
        Element::Shape(s) => sig.shape(axes, s.id.clone(), &s.pen, s.c, s.w),
        _ => return None,
    };
    match source {
        Element::Stroke(s) => shape.d = s.d,
        Element::Shape(s) => {
            shape.d = s.d;
            if let Some(sketch) = crate::sketch::Sketch::of(s) {
                sketch.store(&mut shape);
            }
        }
        _ => {}
    }
    Some(shape)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Stroke;

    /// A small, repeatable jitter in −0.5…0.5.
    fn jitter(seed: &mut u64) -> f64 {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        (*seed % 10_000) as f64 / 10_000.0 - 0.5
    }

    fn ink(id: &str, pts: impl IntoIterator<Item = [f64; 2]>) -> Element {
        Element::Stroke(Stroke {
            id: id.into(),
            pen: "BALLPOINT".into(),
            c: -16777216,
            w: 2.0,
            p: pts.into_iter().flat_map(|q| [q[0], q[1], 0.5]).collect(),
            d: None,
            extra: Default::default(),
        })
    }

    /// A hand-drawn sine: uneven speed and amplitude, a drifting baseline and a shaky hand.
    fn hand_sine(id: &str, x0: f64, y0: f64, width: f64, amp: f64, periods: f64) -> Element {
        let mut seed = 0x9e37_79b9_7f4a_7c15 ^ width.to_bits();
        let mut drift = 0.0;
        let n = (width / 2.0) as usize;
        ink(
            id,
            (0..=n)
                .map(|i| {
                    let u = i as f64 / n as f64;
                    let warp = u + 0.04 * (u * 7.0).sin();
                    drift += jitter(&mut seed) * 0.3;
                    let a = amp * (1.0 + 0.15 * (u * 3.0).cos());
                    let y = y0 - a * (warp * periods * std::f64::consts::TAU).sin();
                    [
                        x0 + u * width + jitter(&mut seed) * 3.0,
                        y + jitter(&mut seed) * 3.0 + drift,
                    ]
                })
                .collect::<Vec<_>>(),
        )
    }

    /// A hand-drawn axis: slightly bowed, optionally with an arrowhead drawn in the same stroke.
    fn hand_axis(id: &str, a: [f64; 2], b: [f64; 2], head: bool) -> Element {
        let mut seed = 0x2545_f491_4f6c_dd1d ^ a[0].to_bits();
        let len = (b[0] - a[0]).hypot(b[1] - a[1]);
        let (dx, dy) = ((b[0] - a[0]) / len, (b[1] - a[1]) / len);
        let mut pts: Vec<[f64; 2]> = (0..=60)
            .map(|i| {
                let u = f64::from(i) / 60.0;
                let off = 4.0 * (u * std::f64::consts::PI).sin() + jitter(&mut seed) * 2.0;
                [
                    a[0] + u * (b[0] - a[0]) - dy * off,
                    a[1] + u * (b[1] - a[1]) + dx * off,
                ]
            })
            .collect();
        if head {
            // Back along one barb, across to the other and into the tip again.
            let barb = |side: f64| {
                [
                    b[0] - 12.0 * dx - 7.0 * side * dy,
                    b[1] - 12.0 * dy + 7.0 * side * dx,
                ]
            };
            pts.extend([barb(1.0), barb(-1.0), b]);
        }
        ink(id, pts)
    }

    #[test]
    fn a_shaky_hand_drawn_sine_gets_the_offer_at_every_zoom() {
        for zoom in [0.6, 1.0, 1.5] {
            for (width, amp, periods) in
                [(240.0, 40.0, 2.0), (160.0, 50.0, 1.0), (360.0, 40.0, 4.0)]
            {
                let wave = hand_sine("w", 100.0, 300.0, width, amp, periods);
                let p = propose_recent(&[&wave], zoom).expect("an offer");
                assert_eq!(p.signal.map(|s| s.form), Some(Form::Sine), "{zoom} {width}");
                assert_eq!(p.count, 1);
            }
        }
    }

    #[test]
    fn an_axis_cross_may_meet_at_an_end_and_carry_drawn_arrowheads() {
        // ⊢ shape: the time axis starts at the y axis, both drawn with their arrowheads.
        let t = hand_axis("t", [140.0, 300.0], [420.0, 300.0], true);
        let y = hand_axis("y", [150.0, 420.0], [150.0, 170.0], true);
        let p = propose_recent(&[&t, &y], 1.0).expect("a coordinate system");
        assert!(p.signal.is_none() && p.inside.is_empty());
        assert_eq!(p.count, 2);
        let axes = Axes::of(&p.chart).unwrap();
        let origin = axes.page([0.0, 0.0]);
        assert!((origin[0] - 150.0).abs() < 8.0 && (origin[1] - 300.0).abs() < 8.0);
        // Two strokes that do not meet are no axes.
        let apart = hand_axis("y", [460.0, 420.0], [460.0, 170.0], false);
        assert!(propose_recent(&[&t, &apart], 1.0).is_none());
    }

    #[test]
    fn waves_drawn_before_or_after_an_axis_cross_become_its_signals() {
        let s1 = hand_sine("s1", 160.0, 300.0, 240.0, 50.0, 2.0);
        let s2 = hand_sine("s2", 160.0, 300.0, 240.0, 30.0, 3.0);
        let h = hand_axis("h", [130.0, 300.0], [430.0, 302.0], true);
        let v = hand_axis("v", [150.0, 400.0], [148.0, 190.0], true);
        // Sines first, then the axes.
        let p = propose_recent(&[&s1, &s2, &h, &v], 1.0).expect("one chart for all four strokes");
        assert_eq!(p.count, 4);
        let ids: Vec<&str> = p.inside.iter().map(|(id, _)| id.as_str()).collect();
        assert_eq!(ids, ["s2", "s1"]);
        assert!(p.inside.iter().all(|(_, s)| s.form == Form::Sine));
        let (a, b) = (p.inside[0].1.period.unwrap(), p.inside[1].1.period.unwrap());
        assert!((a / b - 2.0 / 3.0).abs() < 0.12, "{a} {b}");
        // Axes first, then the sines, with something older before them.
        let note = ink("note", (0..20).map(|i| [20.0 + f64::from(i), 40.0]));
        let p = propose_recent(&[&note, &h, &v, &s1, &s2], 1.0).expect("the chart");
        assert_eq!(p.count, 4);
        assert_eq!(p.inside.len(), 2);
        // A stroke far away after the cross: the cross is stale, the stroke stands alone.
        let away = hand_sine("away", 600.0, 700.0, 200.0, 30.0, 2.0);
        let p = propose_recent(&[&h, &v, &away], 1.0).expect("the wave alone");
        assert_eq!(p.count, 1);
        assert!(p.inside.is_empty() && p.signal.is_some());
    }

    fn propose_all(drawn: &[Element]) -> Option<Proposal> {
        let recent: Vec<&Element> = drawn.iter().collect();
        propose_recent(&recent, 1.0)
    }

    fn spec_of(p: &Proposal) -> Spec {
        Spec::from_map(&p.chart.s)
    }

    /// User test 2026-12-19: an L drawn without lifting the pen is an axis cross too.
    #[test]
    fn an_l_drawn_in_one_stroke_is_an_axis_cross() {
        let mut pts: Vec<[f64; 2]> = (0..=40)
            .map(|i| [150.0, 190.0 + 5.25 * f64::from(i)])
            .collect();
        pts.extend((1..=40).map(|i| [150.0 + 7.0 * f64::from(i), 400.0]));
        let p = propose_all(&[ink("L", pts)]).expect("an axis cross");
        assert_eq!((p.count, p.signal.is_none(), p.inside.len()), (1, true, 0));
        let axes = Axes::of(&p.chart).unwrap();
        let origin = axes.page([0.0, 0.0]);
        assert!(
            (origin[0] - 150.0).abs() < 2.0 && (origin[1] - 400.0).abs() < 2.0,
            "{origin:?}"
        );
        // A check mark is no L: its legs are not level and upright.
        let check: Vec<[f64; 2]> = (0..=30)
            .map(|i| [100.0 + 2.0 * f64::from(i), 100.0 + 2.0 * f64::from(i)])
            .chain((1..=50).map(|i| [160.0 + 2.0 * f64::from(i), 160.0 - 2.4 * f64::from(i)]))
            .collect();
        assert!(propose_all(&[ink("check", check)]).is_none());
    }

    /// User test 2026-12-19: arrowheads drawn as strokes of their own, ticks on the axes and handwritten axis names
    /// made the offer go away. Heads and ticks are taken in (the ticks set the unit), the names stay as written and
    /// the chart leaves out its own names there.
    #[test]
    fn heads_ticks_and_names_drawn_at_the_axes_keep_the_offer() {
        let h = hand_axis("h", [120.0, 300.0], [430.0, 300.0], false);
        let v = hand_axis("v", [150.0, 420.0], [150.0, 180.0], false);
        let head_x = ink("hx", [[418.0, 292.0], [430.0, 300.0], [418.0, 308.0]]);
        let head_y = ink("hy", [[142.0, 192.0], [150.0, 180.0], [158.0, 192.0]]);
        let tick = |id: &str, x: f64| ink(id, [[x, 294.0], [x + 0.5, 300.0], [x, 306.0]]);
        let name_x = ink(
            "t",
            [
                [436.0, 312.0],
                [444.0, 312.0],
                [440.0, 306.0],
                [440.0, 322.0],
            ],
        );
        let name_y = ink(
            "y",
            [
                [160.0, 170.0],
                [166.0, 178.0],
                [172.0, 170.0],
                [163.0, 186.0],
            ],
        );
        let drawn = [
            h,
            head_x,
            v,
            head_y,
            tick("t1", 200.0),
            tick("t2", 250.0),
            tick("t3", 300.0),
            name_x,
            name_y,
        ];
        let p = propose_all(&drawn).expect("the offer stays");
        assert_eq!(p.count, drawn.len());
        assert_eq!(p.keep, vec!["t".to_owned(), "y".to_owned()]);
        let spec = spec_of(&p);
        assert!(
            spec.hide_x_name && spec.hide_y_name,
            "the written names stand for the axes"
        );
        let axes = Axes::of(&p.chart).unwrap();
        assert!(
            (axes.scale()[0] - 50.0).abs() < 0.5,
            "a tick every 50 points is one step"
        );
        assert!((axes.scale()[1] - 50.0).abs() < 0.5, "the same unit upward");
        let one = axes.page([1.0, 0.0]);
        assert!(
            (one[0] - 200.0).abs() < 2.0,
            "the first tick is at 1: {one:?}"
        );
        // A wave drawn after all that still joins.
        let mut more = drawn.to_vec();
        more.push(hand_sine("s", 160.0, 300.0, 250.0, 40.0, 2.0));
        let p = propose_all(&more).expect("with the wave");
        assert_eq!(p.inside.len(), 1);
        assert_eq!(p.count, more.len());
        // Numbers written under the ticks: the chart keeps them and draws none of its own on x.
        let mut numbered = drawn.to_vec();
        numbered.push(ink("n1", [[198.0, 312.0], [200.0, 304.0], [200.0, 322.0]]));
        numbered.push(ink(
            "n2",
            [
                [246.0, 308.0],
                [254.0, 308.0],
                [246.0, 322.0],
                [255.0, 322.0],
            ],
        ));
        let p = propose_all(&numbered).expect("with numbers");
        let spec = spec_of(&p);
        assert!(spec.hide_x_nums && !spec.hide_y_nums, "x numbered by hand");
        assert!(p.keep.contains(&"n1".to_owned()) && p.keep.contains(&"n2".to_owned()));
        // A note written far away from the axes ends it.
        let mut far = drawn.to_vec();
        far.push(ink(
            "note",
            [[700.0, 700.0], [712.0, 690.0], [724.0, 700.0]],
        ));
        assert!(propose_all(&far).is_none());
    }
}
