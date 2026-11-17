//! Curve dragging, ported from the legacy Android `InkPageView` (`nearestCurvePoint`, `beginWarp`, `moveWarp`): a drawn
//! curve is grabbed at a point and deformed with a bell-shaped weighting along the arc length.
//! Straight lines instead move the nearer end point; in a chart it snaps to grid values.
//! Drawing the preview and committing (one undo step) stay with the host.

use crate::diagram::{snap_point, Geo};
use crate::model::{Element, Stroke};

/// Distance between two points above which [`densify`] inserts intermediate points.
const STEP: f64 = 6.0;
const MAX_POINTS: usize = 4000;

fn pts(s: &Stroke) -> impl Iterator<Item = (f64, f64, f64)> + '_ {
    s.p.as_chunks::<3>().0.iter().map(|p| (p[0], p[1], p[2]))
}

/// Is the stroke (roughly) a straight line?
pub fn is_straight(s: &Stroke) -> bool {
    let n = s.p.len() / 3;
    if n < 2 {
        return false;
    }
    let (x1, y1) = (s.p[0], s.p[1]);
    let (x2, y2) = (s.p[(n - 1) * 3], s.p[(n - 1) * 3 + 1]);
    let len = (x2 - x1).hypot(y2 - y1);
    if len < 8.0 {
        return false;
    }
    let dev = pts(s)
        .map(|(x, y, _)| ((x2 - x1) * (y1 - y) - (x1 - x) * (y2 - y1)).abs() / len)
        .fold(0.0, f64::max);
    dev <= 3f64.max(0.04 * len)
}

/// Inserts intermediate points (at most ~6 points apart) so straight lines and coarse curves can be deformed too.
pub fn densify(s: &Stroke) -> Stroke {
    let n = s.p.len() / 3;
    if n < 2 {
        return s.clone();
    }
    let segs = |i: usize| {
        ((s.p[i * 3] - s.p[i * 3 - 3]).hypot(s.p[i * 3 + 1] - s.p[i * 3 - 2]) / STEP)
            .ceil()
            .max(1.0) as usize
    };
    let total: usize = (1..n).map(segs).sum();
    if total + 1 == n || total > MAX_POINTS {
        return s.clone();
    }
    let mut out = Vec::with_capacity((total + 1) * 3);
    out.extend_from_slice(&s.p[0..3]);
    for i in 1..n {
        let k = segs(i);
        let (a, b) = (&s.p[(i - 1) * 3..i * 3], &s.p[i * 3..i * 3 + 3]);
        for j in 1..=k {
            let t = j as f64 / k as f64;
            out.extend([
                a[0] + (b[0] - a[0]) * t,
                a[1] + (b[1] - a[1]) * t,
                a[2] + (b[2] - a[2]) * t,
            ]);
        }
    }
    Stroke {
        p: out,
        ..s.clone()
    }
}

/// Hit curve: index of the element in the list, the densified version, point index and distance.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub element: usize,
    pub stroke: Stroke,
    pub index: usize,
    pub distance: f64,
}

/// Nearest point of a drawn curve within reach `reach` around (x, y). For straight lines the nearer end is always
/// grabbed (it snaps to grid points while dragging).
pub fn nearest_point(elements: &[Element], x: f64, y: f64, reach: f64) -> Option<Hit> {
    let mut best: Option<Hit> = None;
    for (i, el) in elements.iter().enumerate() {
        let Element::Stroke(st) = el else { continue };
        if st.p.len() / 3 < 2 {
            continue;
        }
        // Frame around the stroke, so densifying is only paid for where it can be grabbed.
        let (mut l, mut t, mut r, mut b) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for (px, py, _) in pts(st) {
            l = l.min(px);
            r = r.max(px);
            t = t.min(py);
            b = b.max(py);
        }
        if !(x >= l - reach && x <= r + reach && y >= t - reach && y <= b + reach) {
            continue;
        }
        let ds = densify(st);
        for (k, (px, py, _)) in pts(&ds).enumerate() {
            let d = (px - x).hypot(py - y);
            if best.as_ref().is_none_or(|h| d < h.distance) {
                best = Some(Hit {
                    element: i,
                    stroke: ds.clone(),
                    index: k,
                    distance: d,
                });
            }
        }
    }
    let mut hit = best?;
    if hit.distance > reach {
        return None;
    }
    if is_straight(&hit.stroke) {
        let n = hit.stroke.p.len() / 3;
        hit.index = if hit.index < n / 2 { 0 } else { n - 1 };
    }
    Some(hit)
}

/// Ongoing deformation of a grabbed curve.
#[derive(Clone, Debug)]
pub struct Warp {
    orig: Stroke,
    index: usize,
    straight: bool,
    arc: Vec<f64>,
    sigma: f64,
    grab: (f64, f64),
    diagram: Option<Geo>,
}

impl Warp {
    /// `diagram`: for a straight line, the chart it lies in (the end point snaps to grid values).
    pub fn begin(hit: &Hit, grab_x: f64, grab_y: f64, diagram: Option<Geo>) -> Warp {
        let st = &hit.stroke;
        let straight = is_straight(st);
        let n = st.p.len() / 3;
        let mut arc = vec![0.0; n];
        for i in 1..n {
            arc[i] = arc[i - 1]
                + (st.p[i * 3] - st.p[i * 3 - 3]).hypot(st.p[i * 3 + 1] - st.p[i * 3 - 2]);
        }
        let sigma = (arc[n - 1] * 0.085).max(14.0);
        Warp {
            orig: st.clone(),
            index: hit.index,
            straight,
            arc,
            sigma,
            grab: (grab_x, grab_y),
            diagram: diagram.filter(|_| straight),
        }
    }

    /// Point that is currently grabbed (starting position), for the blue marker.
    pub fn anchor(&self) -> (f64, f64) {
        (self.orig.p[self.index * 3], self.orig.p[self.index * 3 + 1])
    }

    /// New point list (x, y, pressure) when the pen is at (x, y), and the position of the grip.
    pub fn move_to(&self, x: f64, y: f64) -> (Vec<f64>, (f64, f64)) {
        let (dx, dy) = (x - self.grab.0, y - self.grab.1);
        let n = self.orig.p.len() / 3;
        let o = &self.orig.p;
        if self.straight {
            let fixed = if self.index == 0 { n - 1 } else { 0 };
            let (mut tx, mut ty) = (o[self.index * 3] + dx, o[self.index * 3 + 1] + dy);
            if let Some(d) = &self.diagram {
                (tx, ty) = snap_point(d, tx, ty);
            }
            let moved = [tx, ty, 0.5];
            let stay = [o[fixed * 3], o[fixed * 3 + 1], 0.5];
            let both = if self.index == 0 {
                [moved, stay]
            } else {
                [stay, moved]
            };
            return (both.concat(), (tx, ty));
        }
        let s0 = self.arc[self.index];
        let mut out = Vec::with_capacity(n * 3);
        for i in 0..n {
            let u = (self.arc[i] - s0) / self.sigma;
            let f = (-(u * u)).exp();
            out.extend([o[i * 3] + dx * f, o[i * 3 + 1] + dy * f, o[i * 3 + 2]]);
        }
        (out, (o[self.index * 3] + dx, o[self.index * 3 + 1] + dy))
    }

    /// The stroke after deformation under the ID `new_id` (for committing; replaces the original stroke).
    pub fn result(&self, x: f64, y: f64, new_id: &str) -> Stroke {
        Stroke {
            id: new_id.into(),
            p: self.move_to(x, y).0,
            ..self.orig.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagram::Spec;

    fn stroke(id: &str, pts: &[(f64, f64)]) -> Element {
        Element::Stroke(Stroke {
            id: id.into(),
            pen: "BALLPOINT".into(),
            c: -16777216,
            w: 1.5,
            p: pts.iter().flat_map(|(x, y)| [*x, *y, 0.5]).collect(),
            d: Some(0),
            extra: Default::default(),
        })
    }

    fn arc_stroke() -> Element {
        let pts: Vec<(f64, f64)> = (0..=40)
            .map(|i| {
                (
                    100.0 + i as f64 * 5.0,
                    100.0 - ((i as f64 - 20.0) / 20.0).powi(2) * -40.0 + 40.0,
                )
            })
            .collect();
        stroke("k", &pts)
    }

    #[test]
    fn straightness_and_densify() {
        let Element::Stroke(line) = stroke("l", &[(0.0, 0.0), (100.0, 1.0)]) else {
            panic!()
        };
        assert!(is_straight(&line));
        let dense = densify(&line);
        assert!(dense.p.len() / 3 >= 17, "alle ~6 Punkte ein Zwischenpunkt");
        assert_eq!(&dense.p[..3], &line.p[..3]);
        assert_eq!(&dense.p[dense.p.len() - 3..], &line.p[3..6]);
        let Element::Stroke(bent) = stroke("b", &[(0.0, 0.0), (50.0, 30.0), (100.0, 0.0)]) else {
            panic!()
        };
        assert!(!is_straight(&bent));
        let Element::Stroke(short) = stroke("s", &[(0.0, 0.0), (3.0, 0.0)]) else {
            panic!()
        };
        assert!(!is_straight(&short));
        assert_eq!(
            densify(&short).p.len(),
            6,
            "kurze Linie hat schon alle Punkte"
        );
    }

    #[test]
    fn the_nearest_point_is_found_within_reach_only() {
        let els = vec![arc_stroke(), stroke("g", &[(300.0, 300.0), (400.0, 300.0)])];
        let Element::Stroke(arc) = &els[0] else {
            panic!()
        };
        let (mx, my) = (arc.p[20 * 3], arc.p[20 * 3 + 1]);
        let hit = nearest_point(&els, mx + 2.0, my - 3.0, 26.0).unwrap();
        assert_eq!(hit.element, 0);
        assert!(hit.distance < 5.0);
        assert!(nearest_point(&els, mx, my - 200.0, 26.0).is_none());
        // Straight line: the nearer end is grabbed even when grabbing in the middle.
        let mid = nearest_point(&els, 340.0, 301.0, 26.0).unwrap();
        assert_eq!(mid.element, 1);
        assert_eq!(mid.index, 0);
        let right = nearest_point(&els, 390.0, 300.0, 26.0).unwrap();
        assert_eq!(right.index, right.stroke.p.len() / 3 - 1);
    }

    #[test]
    fn dragging_a_curve_bends_it_smoothly_around_the_grip() {
        let els = vec![arc_stroke()];
        let Element::Stroke(arc) = &els[0] else {
            panic!()
        };
        let (gx, gy) = (arc.p[20 * 3], arc.p[20 * 3 + 1]);
        let hit = nearest_point(&els, gx, gy, 26.0).unwrap();
        let warp = Warp::begin(&hit, gx, gy, None);
        let (pts, grip) = warp.move_to(gx + 10.0, gy - 30.0);
        assert_eq!(pts.len(), hit.stroke.p.len());
        assert!((grip.0 - (gx + 10.0)).abs() < 1e-9 && (grip.1 - (gy - 30.0)).abs() < 1e-9);
        let gi = hit.index;
        assert!(
            (pts[gi * 3] - (hit.stroke.p[gi * 3] + 10.0)).abs() < 1e-9,
            "am Griff volle Verschiebung"
        );
        let n = pts.len() / 3;
        assert!(
            (pts[0] - hit.stroke.p[0]).abs() < 0.5
                && (pts[(n - 1) * 3 + 1] - hit.stroke.p[(n - 1) * 3 + 1]).abs() < 0.5,
            "Enden bleiben"
        );
        let shifts: Vec<f64> = (0..n)
            .map(|i| (pts[i * 3 + 1] - hit.stroke.p[i * 3 + 1]).abs())
            .collect();
        assert!(
            shifts[gi] > shifts[gi / 2] && shifts[gi / 2] > shifts[1] - 1e-9,
            "Wirkung nimmt zu den Enden ab"
        );
        assert_eq!(
            warp.anchor(),
            (hit.stroke.p[gi * 3], hit.stroke.p[gi * 3 + 1])
        );
        let result = warp.result(gx, gy, "neu");
        assert_eq!(result.id, "neu");
        assert!(
            (result.p[gi * 3 + 1] - hit.stroke.p[gi * 3 + 1]).abs() < 1e-9,
            "ohne Bewegung bleibt alles"
        );
    }

    #[test]
    fn dragging_a_line_end_inside_a_diagram_snaps_to_the_grid() {
        let dg = Geo {
            id: "d".into(),
            x: 0.0,
            y: 0.0,
            w: 300.0,
            h: 200.0,
            rot: 0.0,
            spec: Spec::default(),
        };
        let p = crate::diagram::plot_of(&dg).unwrap();
        let (a, b) = (
            (p.px + 20.0, p.py + p.ph - 20.0),
            (p.px + 100.0, p.py + p.ph - 60.0),
        );
        let els = vec![stroke("l", &[a, b])];
        let hit = nearest_point(&els, b.0 + 1.0, b.1, 26.0).unwrap();
        assert_eq!(hit.index, hit.stroke.p.len() / 3 - 1);
        let warp = Warp::begin(&hit, b.0, b.1, Some(dg.clone()));
        let (pts, grip) = warp.move_to(b.0 + 13.3, b.1 - 7.7);
        assert_eq!(pts.len(), 6, "Gerade bleibt eine Gerade aus zwei Punkten");
        assert_eq!((pts[0], pts[1]), (a.0, a.1), "fester Endpunkt bleibt");
        let (vx, vy) = crate::diagram::value_at(&dg, grip.0, grip.1).unwrap();
        assert!(
            ((vx * 10.0).round() / 10.0 - vx).abs() < 1e-6
                || ((vx * 5.0).round() / 5.0 - vx).abs() < 1e-6,
            "{vx}"
        );
        let _ = vy;
        // No snapping without a chart.
        let free = Warp::begin(&hit, b.0, b.1, None)
            .move_to(b.0 + 13.3, b.1 - 7.7)
            .1;
        assert!((free.0 - (hit.stroke.p[(hit.stroke.p.len() / 3 - 1) * 3] + 13.3)).abs() < 1e-9);
    }
}
