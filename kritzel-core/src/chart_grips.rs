//! Handles of a coordinate system for the pen (user feedback 2026-12-18: "with the pen I cannot reliably make the
//! coordinate system longer, resize it or drag it"). Before, the only handles were 12-point circles at the arrow
//! tips, moving needed a tap on the 6-point wide axis line first and then a press on the dashed frame, and the
//! frame's eight scale handles sat right beside the axis ends. Now every chart has three kinds of handles, the same
//! whether it is selected or only under the hovering pen:
//!
//! - **Move** (✥, top left corner of the frame): drag moves the chart with everything in it, a tap selects it.
//! - **Size** (◢, bottom right corner): drag stretches the chart; the axes keep their ranges, a unit gets longer.
//!   Charts that must stay round (s- and z-plane) keep their proportions.
//! - **Axis ends** (arrow tips and the opposite ends): drag lengthens or shortens that axis, a unit keeps its length.
//!   The hit zone is a capsule along the last bit of the axis, not a dot at the tip.
//!
//! Positions are in page points; sizes on screen are given as `px`, the page points of one screen point (1 / zoom),
//! so the handles keep their size on screen at every zoom. Nothing here runs while writing: only on hover (one
//! chart from the editor's cache) and on press.

use crate::diagram;
use crate::signal::Axes;
use crate::signal_domain::Kind;

type Point = [f64; 2];

/// An end of an axis: the arrow tips make the axis longer, the other ends reach into negative values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AxisEnd {
    XMax,
    XMin,
    YMax,
    YMin,
}

impl AxisEnd {
    pub const ALL: [AxisEnd; 4] = [AxisEnd::XMax, AxisEnd::XMin, AxisEnd::YMax, AxisEnd::YMin];

    /// Along the x axis (sideways) or the y axis.
    pub fn horizontal(self) -> bool {
        matches!(self, AxisEnd::XMax | AxisEnd::XMin)
    }
}

/// A handle of a coordinate system.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChartGrip {
    Move,
    Resize,
    Axis(AxisEnd),
}

/// How far (screen points) the move and size handles sit outside the chart's corners: on the corners of the dashed
/// selection frame, which the editor draws 6 points outside the chart.
pub const CORNER_OUT: f64 = 6.0;
/// Length (screen points) of the part of an axis next to its end that grabs the end, besides the end itself.
pub const AXIS_GRAB_LEN: f64 = 22.0;

/// Where the four axis ends are (page points): the arrow tips stick out 0.8 digit heights beyond the last value.
pub fn axis_ends(axes: &Axes) -> [(AxisEnd, Point); 4] {
    let (x0, x1) = axes.x_range();
    let (y0, y1) = axes.y_range();
    let [zx, zy] = axes.origin();
    let ext = diagram::eff_size(axes.geo()) * 0.8;
    let [sx, sy] = axes.scale();
    [
        (AxisEnd::XMax, axes.page([x1 + ext / sx, zy])),
        (AxisEnd::XMin, axes.page([x0, zy])),
        (AxisEnd::YMax, axes.page([zx, y1 + ext / sy])),
        (AxisEnd::YMin, axes.page([zx, y0])),
    ]
}

/// How far (screen points) the handle of an axis end sits beyond it, clear of the arrow tip, the number and the name.
pub const AXIS_OUT: f64 = 15.0;

/// [`AXIS_OUT`], and more at the ends without an arrow where the last number stands right at the end.
fn distance(axes: &Axes, end: AxisEnd, px: f64) -> f64 {
    let spec = &axes.geo().spec;
    let size = diagram::eff_size(axes.geo()) / px.max(1e-9);
    let (x0, _) = axes.x_range();
    AXIS_OUT
        + match end {
            _ if spec.grid == 3 => 0.0,
            // The number is centered below the end; the one of the other axis' crossing stands left of it.
            AxisEnd::XMin if spec.hide_x_nums => 0.0,
            AxisEnd::XMin if (axes.origin()[0] - x0).abs() < 1e-9 => size * 0.6,
            AxisEnd::XMin => size * 0.3 * format!("{x0}").chars().take(6).count() as f64,
            AxisEnd::YMin if !spec.hide_y_nums => 10.0,
            _ => 0.0,
        }
}

/// Where the handle of an axis end is: beyond the end, in the direction of the axis.
fn beyond(axes: &Axes, end: AxisEnd, at: Point, px: f64) -> Point {
    let ends = axis_ends(axes);
    let other = match end {
        AxisEnd::XMax => ends[1].1,
        AxisEnd::XMin => ends[0].1,
        AxisEnd::YMax => ends[3].1,
        AxisEnd::YMin => ends[2].1,
    };
    let (dx, dy) = (at[0] - other[0], at[1] - other[1]);
    let k = distance(axes, end, px) * px / dx.hypot(dy).max(1e-9);
    [at[0] + dx * k, at[1] + dy * k]
}

/// Every handle with its page position. `px`: page points per screen point.
pub fn grips(axes: &Axes, px: f64) -> Vec<(ChartGrip, Point)> {
    let g = axes.geo();
    let out = CORNER_OUT * px;
    let mut list = vec![
        (ChartGrip::Move, [g.x - out, g.y - out]),
        (ChartGrip::Resize, [g.x + g.w + out, g.y + g.h + out]),
    ];
    list.extend(axis_ends(axes).map(|(end, p)| (ChartGrip::Axis(end), beyond(axes, end, p, px))));
    list
}

/// The handle at page point `p` within `reach` screen points (the nearest wins). An axis end is hit anywhere on the
/// last `AXIS_GRAB_LEN` points of its axis line, so a pen that lands a little short of the arrow tip still grabs it;
/// the move and size handles are a little larger than the reach because they are drawn larger.
pub fn grip_at(axes: &Axes, p: Point, px: f64, reach: f64) -> Option<ChartGrip> {
    let px = px.max(1e-9);
    let origin = axes.page(axes.origin());
    // From an end toward the origin along the axis: at most AXIS_GRAB_LEN screen points, never past the middle.
    let inward = |end: AxisEnd, at: Point| -> Point {
        let (dx, dy) = (origin[0] - at[0], origin[1] - at[1]);
        let len = dx.hypot(dy);
        if len < 1e-9 {
            return at;
        }
        let take = ((distance(axes, end, px) + AXIS_GRAB_LEN) * px).min(len * 0.5);
        [at[0] + dx / len * take, at[1] + dy / len * take]
    };
    grips(axes, px)
        .into_iter()
        .filter_map(|(grip, at)| {
            let d = match grip {
                ChartGrip::Axis(end) => {
                    let inner = inward(end, at);
                    crate::geom::seg_dist(p[0], p[1], at[0], at[1], inner[0], inner[1]) / px
                }
                _ => (p[0] - at[0]).hypot(p[1] - at[1]) / px,
            };
            let room = match grip {
                ChartGrip::Axis(_) => reach,
                _ => reach * 1.25,
            };
            (d <= room).then_some((grip, d))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(grip, _)| grip)
}

/// The axis after dragging its `end` by `delta` axis units. The ends with arrows move in half steps when a step is
/// roomy on screen (`step_px`, the screen length of one step), otherwise in whole steps; the start of an axis always
/// moves in whole steps, because the ticks count from there. Roomy: a half step is at least 20 screen points. At least one step stays.
pub fn dragged_axis(axis: diagram::Axis, end: AxisEnd, delta: f64, step_px: f64) -> diagram::Axis {
    let step = if axis.step > 0.0 && axis.step.is_finite() {
        axis.step
    } else {
        1.0
    };
    let max_end = matches!(end, AxisEnd::XMax | AxisEnd::YMax);
    let snap = if max_end && step_px >= 40.0 {
        step / 2.0
    } else {
        step
    };
    let round = |v: f64| (v / snap).round() * snap;
    let mut next = axis;
    if max_end {
        next.max = round(axis.max + delta).max(axis.min + step);
    } else {
        next.min = (((axis.min + delta) / step).round() * step).min(axis.max - step);
    }
    next
}

/// The chart grown so that the page points `pts` fit on its axes (user test 2026-12-19: a curve drawn past the
/// arrow tip stayed ink). Each axis end that the points pass by more than a quarter step moves out to the whole step
/// where they end (the arrow tip sticks out beyond it), and the frame grows with it, so a unit keeps its length and everything drawn stays where it is,
/// as when the arrow tip is dragged. `None` when everything fits, the chart is turned, or an axis would get more than
/// twice as long or more than 40 steps.
pub fn grown_to_fit(chart: &crate::model::Diagram, pts: &[Point]) -> Option<crate::model::Diagram> {
    if chart.rot.is_some_and(|r| r != 0.0) || pts.is_empty() {
        return None;
    }
    let axes = Axes::of(chart)?;
    let [sx, sy] = axes.scale();
    let mut spec = diagram::Spec::from_map(&chart.s);
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for p in pts {
        let a = axes.axis(*p);
        for i in 0..2 {
            lo[i] = lo[i].min(a[i]);
            hi[i] = hi[i].max(a[i]);
        }
    }
    let grow = |axis: diagram::Axis, lo: f64, hi: f64| {
        let step = if axis.step > 0.0 && axis.step.is_finite() {
            axis.step
        } else {
            1.0
        };
        let mut next = axis;
        if hi > axis.max + 0.25 * step {
            next.max = ((hi - 0.05 * step) / step).ceil() * step;
        }
        if lo < axis.min - 0.25 * step {
            next.min = ((lo + 0.05 * step) / step).floor() * step;
        }
        let span = next.max - next.min;
        (span <= 2.0 * (axis.max - axis.min) + 1e-9 && span / step <= 40.0 + 1e-9).then_some(next)
    };
    let (x, y) = (grow(spec.x, lo[0], hi[0])?, grow(spec.y, lo[1], hi[1])?);
    if x == spec.x && y == spec.y {
        return None;
    }
    let mut grown = chart.clone();
    let (left, right) = ((spec.x.min - x.min) * sx, (x.max - spec.x.max) * sx);
    let (top, bottom) = ((y.max - spec.y.max) * sy, (spec.y.min - y.min) * sy);
    grown.x -= left;
    grown.w += left + right;
    grown.y -= top;
    grown.h += top + bottom;
    spec.x = x;
    spec.y = y;
    spec.write_into(&mut grown.s);
    Some(grown)
}

/// Small handwriting at an arrow tip, such as an axis name written by hand ("t", "x(t)"): it belongs to that tip
/// (user test 2026-12-19). It moves along when the axis gets longer or shorter and when the chart is moved, copied
/// or deleted, even where it sticks out of the chart's frame. Strokes (not highlighter) and texts whose middle lies
/// within three digit heights of the x or y arrow tip and that are at most five digit heights big; with the index of
/// each in `elements`.
pub fn tip_riders(axes: &Axes, elements: &[crate::model::Element]) -> Vec<(AxisEnd, usize)> {
    let tips = name_tips(axes);
    elements
        .iter()
        .enumerate()
        .filter_map(|(i, e)| Some((rides_on(&tips, e)?, i)))
        .collect()
}

/// The arrow tip handwriting `e` belongs to (see [`tip_riders`]), if any: a stroke written there is the name of that
/// axis, so the chart's own name can step aside.
pub fn rider_end(axes: &Axes, e: &crate::model::Element) -> Option<AxisEnd> {
    rides_on(&name_tips(axes), e)
}

/// Handwriting that names an axis (user test 2026-12-19, also for an inserted chart): a [`rider_end`] at or beyond
/// the arrowhead, not under the last tick where a number of the axis would stand.
pub fn names_axis(axes: &Axes, e: &crate::model::Element) -> Option<AxisEnd> {
    let end = rider_end(axes, e)?;
    let size = diagram::eff_size(axes.geo());
    let tip = axis_ends(axes).into_iter().find(|(x, _)| *x == end)?.1;
    let (cx, cy) = crate::geom::element_bounds(e)?.center();
    let beyond = match end {
        AxisEnd::XMax => cx >= tip[0] - 0.5 * size,
        _ => cy <= tip[1] + 0.5 * size,
    };
    beyond.then_some(end)
}

/// The x and y arrow tips with the reach and the biggest size of a name there.
fn name_tips(axes: &Axes) -> (Vec<(AxisEnd, Point)>, f64, f64) {
    let size = diagram::eff_size(axes.geo());
    let tips = axis_ends(axes)
        .into_iter()
        .filter(|(end, _)| matches!(end, AxisEnd::XMax | AxisEnd::YMax))
        .collect();
    (tips, (3.0 * size).max(24.0), (5.0 * size).max(36.0))
}

fn rides_on(
    (tips, reach, big): &(Vec<(AxisEnd, Point)>, f64, f64),
    e: &crate::model::Element,
) -> Option<AxisEnd> {
    use crate::model::Element;
    let ink = match e {
        Element::Stroke(s) => s.pen != "HIGHLIGHTER",
        Element::Text(_) => true,
        _ => false,
    };
    if !ink || e.locked() {
        return None;
    }
    let b = crate::geom::element_bounds(e)?;
    if (b.r - b.l).max(b.b - b.t) > *big {
        return None;
    }
    let (cx, cy) = b.center();
    tips.iter()
        .map(|(end, t)| (*end, (t[0] - cx).hypot(t[1] - cy)))
        .filter(|(_, d)| d <= reach)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(end, _)| end)
}

/// The tick whose number is at page point `p` (user principle 2026-12-18, "no pop-ups": a tapped number becomes a
/// field): below the x axis or left of the y axis, the nearest tick, `(true, value)` on x. Not zero (it stays zero),
/// not on logarithmic axes or where numbers are hidden. `px`: page points per screen point.
pub fn tick_at(axes: &Axes, p: Point, px: f64) -> Option<(bool, f64)> {
    let spec = &axes.geo().spec;
    if spec.grid == 3 {
        return None;
    }
    let size = diagram::eff_size(axes.geo());
    let [zx, zy] = axes.origin();
    let o = axes.page([zx, zy]);
    let [sx, sy] = axes.scale();
    let at = axes.axis(p);
    let nearest = |v: f64, step: f64, (lo, hi): (f64, f64)| {
        let t = (v / step).round() * step;
        (t >= lo - 1e-9 && t <= hi + 1e-9 && t.abs() > 1e-9 * step).then_some(t)
    };
    if !spec.x_log && !spec.hide_x_nums {
        let below = p[1] - o[1];
        let reach = (1.4 * size + 8.0 * px).min(0.5 * axes.step_x() * sx);
        if (0.2 * size..=2.4 * size + 6.0 * px).contains(&below) {
            if let Some(t) = nearest(at[0], axes.step_x(), axes.x_range())
                .filter(|t| (axes.page([*t, zy])[0] - p[0]).abs() <= reach)
            {
                return Some((true, t));
            }
        }
    }
    if !spec.y_log && !spec.hide_y_nums {
        let left = o[0] - p[0];
        let reach = (0.9 * size + 8.0 * px).min(0.5 * axes.step_y() * sy);
        if (0.1 * size..=4.5 * size + 6.0 * px).contains(&left) {
            if let Some(v) = nearest(at[1], axes.step_y(), axes.y_range())
                .filter(|v| (axes.page([zx, *v])[1] - p[1]).abs() <= reach)
            {
                return Some((false, v));
            }
        }
    }
    None
}

/// Whether the size handle keeps the chart's proportions: planes where a circle must stay a circle.
pub fn keeps_proportions(axes: &Axes) -> bool {
    matches!(
        Kind::of(&axes.geo().spec),
        Kind::ZPlane | Kind::Complex | Kind::Phasor
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagram::Spec;
    use crate::model::Diagram;

    fn chart() -> Axes {
        let mut s = serde_json::Map::new();
        Spec::signal().write_into(&mut s);
        Axes::of(&Diagram {
            id: "c".into(),
            x: 100.0,
            y: 100.0,
            w: 400.0,
            h: 200.0,
            rot: None,
            s,
            extra: Default::default(),
        })
        .expect("chart")
    }

    fn stroke(cx: f64, cy: f64) -> crate::model::Element {
        crate::model::Element::Stroke(crate::model::Stroke {
            id: "n".into(),
            pen: "BALLPOINT".into(),
            c: 1,
            w: 2.0,
            p: vec![cx - 4.0, cy - 6.0, 0.5, cx + 4.0, cy + 6.0, 0.5],
            d: None,
            extra: Default::default(),
        })
    }

    #[test]
    fn a_name_at_the_arrowhead_names_the_axis_a_number_under_the_last_tick_does_not() {
        let axes = chart();
        let size = diagram::eff_size(axes.geo());
        let [x_tip, y_tip] = [axis_ends(&axes)[0].1, axis_ends(&axes)[2].1];
        // "t" written below and right of the x arrowhead, "y" beside the y arrowhead.
        let t = stroke(x_tip[0] + 0.6 * size, x_tip[1] + size);
        assert_eq!(names_axis(&axes, &t), Some(AxisEnd::XMax));
        let y = stroke(y_tip[0] + size, y_tip[1] - 0.3 * size);
        assert_eq!(names_axis(&axes, &y), Some(AxisEnd::YMax));
        // A number written under the last tick rides with the tip but names nothing.
        let four = stroke(x_tip[0] - 0.8 * size, x_tip[1] + size);
        assert_eq!(rider_end(&axes, &four), Some(AxisEnd::XMax));
        assert_eq!(names_axis(&axes, &four), None);
        // Far from both tips: nothing.
        assert_eq!(names_axis(&axes, &stroke(300.0, 200.0)), None);
    }

    #[test]
    fn move_and_size_sit_on_the_corners_of_the_selection_frame() {
        let axes = chart();
        let list = grips(&axes, 1.0);
        let at = |g| list.iter().find(|(k, _)| *k == g).map(|(_, p)| *p).unwrap();
        assert_eq!(at(ChartGrip::Move), [94.0, 94.0]);
        assert_eq!(at(ChartGrip::Resize), [506.0, 306.0]);
        // At 200 % the same screen distance is half the page distance.
        let zoomed = grips(&axes, 0.5);
        assert_eq!(zoomed[0].1, [97.0, 97.0]);
    }

    #[test]
    fn the_pen_grabs_an_axis_end_short_of_the_arrow_tip() {
        let axes = chart();
        let tip = axis_ends(&axes)[0].1;
        // Right on the tip and 15 points before it on the axis line: the arrow end.
        assert_eq!(
            grip_at(&axes, tip, 1.0, 12.0),
            Some(ChartGrip::Axis(AxisEnd::XMax))
        );
        let before = [tip[0] - 15.0, tip[1] + 3.0];
        assert_eq!(
            grip_at(&axes, before, 1.0, 12.0),
            Some(ChartGrip::Axis(AxisEnd::XMax))
        );
        // Far inside the axis it stays paper (signals start on the axis).
        let inside = [tip[0] - 120.0, tip[1]];
        assert_eq!(grip_at(&axes, inside, 1.0, 12.0), None);
        // Zoomed out to 50 %: the zone is as large on screen, twice as large on the page.
        let before = [tip[0] - 30.0, tip[1] + 6.0];
        assert_eq!(
            grip_at(&axes, before, 2.0, 12.0),
            Some(ChartGrip::Axis(AxisEnd::XMax))
        );
    }

    #[test]
    fn corner_handles_win_where_they_are_drawn() {
        let axes = chart();
        assert_eq!(
            grip_at(&axes, [96.0, 92.0], 1.0, 12.0),
            Some(ChartGrip::Move)
        );
        assert_eq!(
            grip_at(&axes, [510.0, 310.0], 1.0, 12.0),
            Some(ChartGrip::Resize)
        );
        assert_eq!(grip_at(&axes, [300.0, 200.0], 1.0, 12.0), None);
    }

    #[test]
    fn arrow_ends_move_in_half_steps_when_roomy_and_starts_in_whole_steps() {
        let a = diagram::Axis {
            min: -1.0,
            max: 6.0,
            step: 1.0,
        };
        assert_eq!(dragged_axis(a, AxisEnd::XMax, 0.6, 80.0).max, 6.5);
        assert_eq!(dragged_axis(a, AxisEnd::XMax, 0.6, 30.0).max, 7.0);
        assert_eq!(dragged_axis(a, AxisEnd::XMax, 0.2, 80.0).max, 6.0);
        assert_eq!(dragged_axis(a, AxisEnd::XMin, -0.6, 80.0).min, -2.0);
        // Never shorter than one step.
        assert_eq!(dragged_axis(a, AxisEnd::XMax, -20.0, 80.0).max, 0.0);
        assert_eq!(dragged_axis(a, AxisEnd::XMin, 20.0, 80.0).min, 5.0);
    }

    #[test]
    fn planes_keep_their_proportions() {
        let axes = chart();
        assert!(!keeps_proportions(&axes));
        let mut s = serde_json::Map::new();
        Spec::gauss_plane().write_into(&mut s);
        let plane = Axes::of(&Diagram {
            id: "p".into(),
            x: 0.0,
            y: 0.0,
            w: 300.0,
            h: 300.0,
            rot: None,
            s,
            extra: Default::default(),
        })
        .unwrap();
        assert!(keeps_proportions(&plane));
    }
}
