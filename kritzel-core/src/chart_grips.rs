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

/// Every handle with its page position. `px`: page points per screen point.
pub fn grips(axes: &Axes, px: f64) -> Vec<(ChartGrip, Point)> {
    let g = axes.geo();
    let out = CORNER_OUT * px;
    let mut list = vec![
        (ChartGrip::Move, [g.x - out, g.y - out]),
        (ChartGrip::Resize, [g.x + g.w + out, g.y + g.h + out]),
    ];
    list.extend(axis_ends(axes).map(|(end, p)| (ChartGrip::Axis(end), p)));
    list
}

/// The handle at page point `p` within `reach` screen points (the nearest wins). An axis end is hit anywhere on the
/// last `AXIS_GRAB_LEN` points of its axis line, so a pen that lands a little short of the arrow tip still grabs it;
/// the move and size handles are a little larger than the reach because they are drawn larger.
pub fn grip_at(axes: &Axes, p: Point, px: f64, reach: f64) -> Option<ChartGrip> {
    let px = px.max(1e-9);
    let origin = axes.page(axes.origin());
    // From an end toward the origin along the axis: at most AXIS_GRAB_LEN screen points, never past the middle.
    let inward = |at: Point| -> Point {
        let (dx, dy) = (origin[0] - at[0], origin[1] - at[1]);
        let len = dx.hypot(dy);
        if len < 1e-9 {
            return at;
        }
        let take = (AXIS_GRAB_LEN * px).min(len * 0.5);
        [at[0] + dx / len * take, at[1] + dy / len * take]
    };
    grips(axes, px)
        .into_iter()
        .filter_map(|(grip, at)| {
            let d = match grip {
                ChartGrip::Axis(_) => {
                    let inner = inward(at);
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

/// Whether the size handle keeps the chart's proportions: planes where a circle must stay a circle.
pub fn keeps_proportions(axes: &Axes) -> bool {
    matches!(Kind::of(&axes.geo().spec), Kind::ZPlane | Kind::Complex)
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
