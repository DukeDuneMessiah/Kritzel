//! Editing the lines drawn into a chart, ported from the legacy Android `EditorController`
//! (`snapDiagramLines`, `smoothDiagramCurves`, `remapContent`): set lines exactly onto grid values, fit curves to
//! line/parabola/cubic/sine and carry them along when the chart is redrawn.
//! Each function returns only the change (IDs to remove, new elements); undo and saving
//! stay with the host.

use crate::diagram::{plot_of, snap_point, Geo};
use crate::model::{Element, Shape, Stroke};

/// Result of an edit.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Edit {
    pub removed: Vec<String>,
    pub added: Vec<Element>,
}

impl Edit {
    pub fn is_empty(&self) -> bool {
        self.added.is_empty()
    }
}

#[derive(Clone, Copy)]
struct Rect {
    l: f64,
    t: f64,
    r: f64,
    b: f64,
}

impl Rect {
    fn of_diagram(d: &Geo) -> Rect {
        Rect {
            l: d.x,
            t: d.y,
            r: d.x + d.w,
            b: d.y + d.h,
        }
    }
    fn contains(&self, o: &Rect) -> bool {
        self.l <= o.l && self.t <= o.t && self.r >= o.r && self.b >= o.b
    }
}

fn stroke_rect(s: &Stroke) -> Option<Rect> {
    let mut r = Rect {
        l: f64::MAX,
        t: f64::MAX,
        r: f64::MIN,
        b: f64::MIN,
    };
    for p in s.p.as_chunks::<3>().0 {
        r.l = r.l.min(p[0]);
        r.r = r.r.max(p[0]);
        r.t = r.t.min(p[1]);
        r.b = r.b.max(p[1]);
    }
    (r.l <= r.r).then_some(r)
}

fn shape_rect(s: &Shape) -> Option<Rect> {
    let mut r = Rect {
        l: f64::MAX,
        t: f64::MAX,
        r: f64::MIN,
        b: f64::MIN,
    };
    for p in s.p.as_chunks::<2>().0 {
        r.l = r.l.min(p[0]);
        r.r = r.r.max(p[0]);
        r.t = r.t.min(p[1]);
        r.b = r.b.max(p[1]);
    }
    (r.l <= r.r).then_some(r)
}

fn replacement(old: &Stroke, id: String, p: Vec<f64>, width: f64) -> Stroke {
    Stroke {
        id,
        p,
        w: width,
        ..old.clone()
    }
}

/// Makes roughly straight lines drawn in the chart exactly straight, with end points on grid values.
/// Error: the chart is rotated or has no plot area with numbers.
pub fn snap_lines(
    dg: &Geo,
    elements: &[Element],
    mut new_id: impl FnMut() -> String,
) -> Result<Edit, String> {
    if dg.rot != 0.0 {
        return Err("Bitte das Diagramm zuerst gerade drehen (0°), dann geht dies.".into());
    }
    if plot_of(dg).is_none() {
        return Err("Einrasten geht nur bei x/y-Diagrammen mit Zahlen.".into());
    }
    let area = Rect::of_diagram(dg);
    let mut edit = Edit::default();
    for el in elements {
        let Element::Stroke(st) = el else { continue };
        let n = st.p.len() / 3;
        if n < 2 || !stroke_rect(st).is_some_and(|r| area.contains(&r)) {
            continue;
        }
        let (x1, y1) = (st.p[0], st.p[1]);
        let (x2, y2) = (st.p[(n - 1) * 3], st.p[(n - 1) * 3 + 1]);
        let len = (x2 - x1).hypot(y2 - y1);
        if len < 8.0 {
            continue;
        }
        let dev =
            st.p.as_chunks::<3>()
                .0
                .iter()
                .map(|p| ((x2 - x1) * (y1 - p[1]) - (x1 - p[0]) * (y2 - y1)).abs() / len)
                .fold(0.0, f64::max);
        if dev > 3f64.max(0.06 * len) {
            continue;
        }
        let a = snap_point(dg, x1, y1);
        let b = snap_point(dg, x2, y2);
        if (b.0 - a.0).hypot(b.1 - a.1) < 2.0 {
            continue;
        }
        edit.removed.push(st.id.clone());
        edit.added.push(Element::Stroke(replacement(
            st,
            new_id(),
            vec![a.0, a.1, 0.5, b.0, b.1, 0.5],
            st.w,
        )));
    }
    Ok(edit)
}

/// Least squares: coefficients `c` with `Σ c[i] * rows[k][i] ≈ ys[k]`; `None` on numerical problems.
pub(crate) fn lsq<const N: usize>(
    rows: impl Iterator<Item = [f64; N]>,
    ys: &[f64],
) -> Option<[f64; N]> {
    let mut m = [[0.0; N]; N];
    let mut rhs = [0.0; N];
    for (r, y) in rows.zip(ys) {
        for i in 0..N {
            for j in 0..N {
                m[i][j] += r[i] * r[j];
            }
            rhs[i] += r[i] * y;
        }
    }
    for c in 0..N {
        let piv = (c..N).fold(c, |p, r| if m[r][c].abs() > m[p][c].abs() { r } else { p });
        if m[piv][c].abs() < 1e-9 {
            return None;
        }
        m.swap(c, piv);
        rhs.swap(c, piv);
        for r in 0..N {
            if r == c {
                continue;
            }
            let f = m[r][c] / m[c][c];
            let pivot_row = m[c];
            for (cell, pv) in m[r][c..].iter_mut().zip(&pivot_row[c..]) {
                *cell -= f * pv;
            }
            rhs[r] -= f * rhs[c];
        }
    }
    Some(std::array::from_fn(|i| rhs[i] / m[i][i]))
}

struct CurveFit {
    rms: f64,
    eval: Box<dyn Fn(f64) -> f64>,
}

fn rms_of(ts: &[f64], ys: &[f64], f: &dyn Fn(f64) -> f64) -> f64 {
    let sum: f64 = ts.iter().zip(ys).map(|(t, y)| (f(*t) - y).powi(2)).sum();
    (sum / ts.len() as f64).sqrt()
}

fn fit_poly<const N: usize>(ts: &[f64], ys: &[f64]) -> Option<CurveFit> {
    let rows = ts.iter().map(|t| std::array::from_fn(|i| t.powi(i as i32)));
    let c = lsq::<N>(rows, ys)?;
    let f = move |t: f64| c.iter().rev().fold(0.0, |v, ci| v * t + ci);
    Some(CurveFit {
        rms: rms_of(ts, ys, &f),
        eval: Box::new(f),
    })
}

/// A sinusoid with arbitrary phase and vertical offset, at one fixed angular frequency.
pub(crate) struct SineFit {
    pub(crate) rms: f64,
    omega: f64,
    coefficients: [f64; 3],
}

impl SineFit {
    /// The fitted wave in page terms when `t` runs from -1 at `start` to 1 at `end`; `base` is added to its middle.
    pub(crate) fn wave(&self, start: f64, end: f64, base: f64) -> crate::wave::Wave {
        let [a, b, c] = self.coefficients;
        crate::wave::Wave {
            start,
            end,
            middle: base + c,
            slope: 0.0,
            amplitude: a.hypot(b),
            // t covers two units, so one period of `omega` in t is half as long along the span.
            period: (end - start).abs() * std::f64::consts::PI / self.omega,
            phase: (b.atan2(a) - self.omega).rem_euclid(std::f64::consts::TAU),
        }
    }

    pub(crate) fn eval(&self, t: f64) -> f64 {
        let [a, b, c] = self.coefficients;
        let (sin, cos) = (self.omega * t).sin_cos();
        a * sin + b * cos + c
    }

    pub(crate) fn amplitude(&self) -> f64 {
        self.coefficients[0].hypot(self.coefficients[1])
    }
}

/// Shared least-squares sine fit for chart smoothing and held ink. Each sweep uses a fixed 3 × 3 matrix.
pub(crate) fn fit_sine_at(ts: &[f64], ys: &[f64], omega: f64) -> Option<SineFit> {
    let rows = ts.iter().map(|t| {
        let (sin, cos) = (omega * t).sin_cos();
        [sin, cos, 1.0]
    });
    let coefficients = lsq(rows, ys)?;
    let mut fit = SineFit {
        rms: 0.0,
        omega,
        coefficients,
    };
    fit.rms = rms_of(ts, ys, &|t| fit.eval(t));
    Some(fit)
}

/// Sine `y = a sin(wt) + b cos(wt) + c`; `w` is searched over 0.5 to 6 half periods.
fn fit_sine(ts: &[f64], ys: &[f64]) -> Option<CurveFit> {
    let mut best: Option<SineFit> = None;
    let mut step = 0;
    loop {
        let p = 0.5 + step as f64 * 0.05;
        if p > 6.0 + 1e-9 {
            break;
        }
        step += 1;
        let w = std::f64::consts::PI * p;
        if let Some(fit) = fit_sine_at(ts, ys, w) {
            if best.as_ref().is_none_or(|b| fit.rms < b.rms) {
                best = Some(fit);
            }
        }
    }
    best.map(|fit| CurveFit {
        rms: fit.rms,
        eval: Box::new(move |t| fit.eval(t)),
    })
}

/// Smooths drawn curves in the chart: line, parabola, cubic curve or sine, whichever fits best.
/// If nothing fits, the curve is only smoothed (the shape stays). Error: the chart is rotated.
pub fn smooth_curves(
    dg: &Geo,
    elements: &[Element],
    mut new_id: impl FnMut() -> String,
) -> Result<Edit, String> {
    if dg.rot != 0.0 {
        return Err("Bitte das Diagramm zuerst gerade drehen (0°), dann geht dies.".into());
    }
    let area = Rect::of_diagram(dg);
    let mut edit = Edit::default();
    for el in elements {
        let Element::Stroke(st) = el else { continue };
        let n = st.p.len() / 3;
        let Some(r) = stroke_rect(st) else { continue };
        if n < 8 || !area.contains(&r) {
            continue;
        }
        let (dx, dy) = (r.r - r.l, r.b - r.t);
        if dx < 24.0 && dy < 24.0 {
            continue;
        }
        let mut out: Option<Vec<f64>> = None;
        if dx >= 24.0 {
            let ts: Vec<f64> =
                st.p.as_chunks::<3>()
                    .0
                    .iter()
                    .map(|p| (p[0] - r.l) / dx * 2.0 - 1.0)
                    .collect();
            let ys: Vec<f64> = st.p.as_chunks::<3>().0.iter().map(|p| p[1]).collect();
            let tol = 0.03 * dx.max(dy);
            let mut fit = fit_poly::<2>(&ts, &ys)
                .filter(|f| f.rms <= tol)
                .or_else(|| fit_poly::<3>(&ts, &ys).filter(|f| f.rms <= tol));
            if fit.is_none() {
                let cubic = fit_poly::<4>(&ts, &ys);
                let sine = fit_sine(&ts, &ys).map(|s| CurveFit {
                    rms: s.rms * 1.15,
                    eval: s.eval,
                });
                let best = [cubic, sine]
                    .into_iter()
                    .flatten()
                    .min_by(|a, b| a.rms.total_cmp(&b.rms));
                fit = best.filter(|b| b.rms <= tol * 2.2);
            }
            if let Some(fit) = fit {
                let steps = 90;
                out = Some(
                    (0..=steps)
                        .flat_map(|k| {
                            let t = -1.0 + 2.0 * k as f64 / steps as f64;
                            [
                                r.l + (t + 1.0) / 2.0 * dx,
                                (fit.eval)(t).clamp(area.t, area.b),
                                0.5,
                            ]
                        })
                        .collect(),
                );
            }
        }
        let out = out.unwrap_or_else(|| {
            // No matching formula: moving average, start and end stay.
            let mut px: Vec<f64> = st.p.as_chunks::<3>().0.iter().map(|p| p[0]).collect();
            let mut py: Vec<f64> = st.p.as_chunks::<3>().0.iter().map(|p| p[1]).collect();
            for _ in 0..4 {
                let (ox, oy) = (px.clone(), py.clone());
                for i in 2..n.saturating_sub(2) {
                    px[i] = ox[i - 2..=i + 2].iter().sum::<f64>() / 5.0;
                    py[i] = oy[i - 2..=i + 2].iter().sum::<f64>() / 5.0;
                }
            }
            (0..n).flat_map(|i| [px[i], py[i], 0.5]).collect()
        });
        edit.removed.push(st.id.clone());
        edit.added
            .push(Element::Stroke(replacement(st, new_id(), out, st.w)));
    }
    Ok(edit)
}

/// When a chart is redrawn (size, labels), the drawn lines move along from the old `cur` onto the
/// new plot area `new`. Empty if nothing changes or the chart is rotated.
pub fn remap_content(
    cur: &Geo,
    new: &Geo,
    elements: &[Element],
    mut new_id: impl FnMut() -> String,
) -> Edit {
    let mut edit = Edit::default();
    if cur.w <= 1.0 || cur.h <= 1.0 || cur.rot != 0.0 {
        return edit;
    }
    let area = Rect::of_diagram(cur);
    let (p0, p1) = (plot_of(cur), plot_of(new));
    let ox = p0.map_or(cur.x, |p| p.px);
    let oy = p0.map_or(cur.y, |p| p.py);
    let nx0 = p1.map_or(new.x, |p| p.px);
    let ny0 = p1.map_or(new.y, |p| p.py);
    let sx = p1.map_or(new.w, |p| p.pw) / p0.map_or(cur.w, |p| p.pw);
    let sy = p1.map_or(new.h, |p| p.ph) / p0.map_or(cur.h, |p| p.ph);
    let (dx, dy) = (nx0 - ox, ny0 - oy);
    if (sx - 1.0).abs() <= 0.005 && (sy - 1.0).abs() <= 0.005 && dx.abs() < 0.05 && dy.abs() < 0.05
    {
        return edit;
    }
    let kw = (sx * sy).sqrt().clamp(0.35, 2.5);
    let mx = |x: f64| nx0 + (x - ox) * sx;
    let my = |y: f64| ny0 + (y - oy) * sy;
    for el in elements {
        match el {
            Element::Stroke(e) if stroke_rect(e).is_some_and(|r| area.contains(&r)) => {
                let p =
                    e.p.as_chunks::<3>()
                        .0
                        .iter()
                        .flat_map(|q| [mx(q[0]), my(q[1]), q[2]])
                        .collect();
                edit.removed.push(e.id.clone());
                edit.added
                    .push(Element::Stroke(replacement(e, new_id(), p, e.w * kw)));
            }
            // Signals keep their axis values; `signal::follow` redraws them on the new axes.
            Element::Shape(e)
                if e.k != crate::signal::KIND
                    && shape_rect(e).is_some_and(|r| area.contains(&r)) =>
            {
                let p =
                    e.p.as_chunks::<2>()
                        .0
                        .iter()
                        .flat_map(|q| [mx(q[0]), my(q[1])])
                        .collect();
                edit.removed.push(e.id.clone());
                edit.added.push(Element::Shape(Shape {
                    id: new_id(),
                    p,
                    w: e.w * kw,
                    ..e.clone()
                }));
            }
            _ => {}
        }
    }
    edit
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagram::{Axis, Spec};

    fn dg(spec: Spec) -> Geo {
        Geo {
            id: "d".into(),
            x: 0.0,
            y: 0.0,
            w: 300.0,
            h: 200.0,
            rot: 0.0,
            spec,
        }
    }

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

    fn ids() -> impl FnMut() -> String {
        let mut n = 0;
        move || {
            n += 1;
            format!("neu{n}")
        }
    }

    #[test]
    fn nearly_straight_lines_snap_to_grid_values() {
        let d = dg(Spec::default());
        let p = plot_of(&d).unwrap();
        let (x0, y0) = (p.px + p.pw * 0.101, p.py + p.ph * 0.502);
        let (x1, y1) = (p.px + p.pw * 0.399, p.py + p.ph * 0.2);
        let mid = ((x0 + x1) / 2.0, (y0 + y1) / 2.0 + 0.8);
        let els = vec![
            stroke("a", &[(x0, y0), mid, (x1, y1)]),
            stroke(
                "kurz",
                &[(p.px + 5.0, p.py + 5.0), (p.px + 8.0, p.py + 6.0)],
            ),
            stroke("draussen", &[(-50.0, -50.0), (-10.0, -10.0)]),
        ];
        let e = snap_lines(&d, &els, ids()).unwrap();
        assert_eq!(e.removed, ["a"]);
        let Element::Stroke(s) = &e.added[0] else {
            panic!()
        };
        assert_eq!(s.p.len(), 6);
        let (vx, vy) = crate::diagram::value_at(&d, s.p[0], s.p[1]).unwrap();
        assert!(
            (vx - 1.0).abs() < 0.11 && (vy - 5.0).abs() < 0.11,
            "{vx} {vy}"
        );
        let mut turned = d.clone();
        turned.rot = 0.3;
        assert!(snap_lines(&turned, &els, ids()).is_err());
        assert!(snap_lines(
            &dg(Spec {
                grid: 3,
                ..Spec::default()
            }),
            &els,
            ids()
        )
        .is_err());
        assert!(snap_lines(&d, &[], ids()).unwrap().is_empty());
    }

    fn curve(f: impl Fn(f64) -> f64, noise: f64) -> Element {
        let pts: Vec<(f64, f64)> = (0..60)
            .map(|i| {
                let x = 60.0 + i as f64 * 3.0;
                (
                    x,
                    100.0 + f((x - 60.0) / 180.0) + noise * ((i * 7 % 5) as f64 - 2.0),
                )
            })
            .collect();
        stroke("k", &pts)
    }

    #[test]
    fn curves_become_smooth_formulas() {
        let d = dg(Spec::default());
        // Parabola with some noise: 91 points, y inside the chart.
        let e = smooth_curves(&d, &[curve(|t| 160.0 * (t - 0.5).powi(2), 0.4)], ids()).unwrap();
        let Element::Stroke(s) = &e.added[0] else {
            panic!()
        };
        assert_eq!(s.p.len(), 91 * 3);
        assert_eq!(e.removed, ["k"]);
        // The middle of the parabola is the lowest point (smallest y) at x ≈ middle.
        let ys: Vec<f64> = s.p.as_chunks::<3>().0.iter().map(|p| p[1]).collect();
        let (imin, _) = ys
            .iter()
            .enumerate()
            .min_by(|a, b| a.1.total_cmp(b.1))
            .unwrap();
        assert!((40..=50).contains(&imin), "{imin}");
        // A sine is recognized and stays wavy.
        let sine = smooth_curves(
            &d,
            &[curve(|t| 40.0 * (std::f64::consts::TAU * t).sin(), 0.0)],
            ids(),
        )
        .unwrap();
        let Element::Stroke(s) = &sine.added[0] else {
            panic!()
        };
        let ys: Vec<f64> = s.p.as_chunks::<3>().0.iter().map(|p| p[1]).collect();
        let sign_changes = ys
            .windows(2)
            .filter(|w| (w[0] - 100.0) * (w[1] - 100.0) < 0.0)
            .count();
        assert!(sign_changes >= 2, "{sign_changes}");
        // Strokes that are too small or too short stay untouched.
        let tiny = stroke(
            "t",
            &(0..10).map(|i| (50.0 + i as f64, 50.0)).collect::<Vec<_>>(),
        );
        assert!(smooth_curves(&d, &[tiny], ids()).unwrap().is_empty());
        let mut turned = d.clone();
        turned.rot = 0.1;
        assert!(smooth_curves(&turned, &[], ids()).is_err());
    }

    #[test]
    fn resizing_carries_the_drawn_lines_along() {
        let spec = Spec {
            x: Axis {
                min: 0.0,
                max: 10.0,
                step: 1.0,
            },
            ..Spec::default()
        };
        let cur = dg(spec.clone());
        let mut new = cur.clone();
        new.w = 600.0;
        let p0 = plot_of(&cur).unwrap();
        let line = stroke(
            "l",
            &[(p0.px + 10.0, p0.py + 10.0), (p0.px + 100.0, p0.py + 50.0)],
        );
        let shape = Element::Shape(Shape {
            id: "s".into(),
            k: "LINE".into(),
            pen: "BALLPOINT".into(),
            c: -1,
            w: 2.0,
            p: vec![p0.px + 20.0, p0.py + 20.0, p0.px + 60.0, p0.py + 20.0],
            d: None,
            f: None,
            extra: Default::default(),
        });
        let outside = stroke("o", &[(-20.0, -20.0), (-5.0, -5.0)]);
        let e = remap_content(&cur, &new, &[line, shape, outside], ids());
        assert_eq!(e.removed, ["l", "s"]);
        let p1 = plot_of(&new).unwrap();
        let Element::Stroke(s) = &e.added[0] else {
            panic!()
        };
        assert!((s.p[0] - (p1.px + 10.0 * p1.pw / p0.pw)).abs() < 1e-9);
        assert!(
            (s.p[1] - (p1.py + 10.0)).abs() < 1e-9,
            "y bleibt, da die Höhe gleich ist"
        );
        assert!(s.w > 1.5, "Strichstärke wächst mit");
        let Element::Shape(sh) = &e.added[1] else {
            panic!()
        };
        assert_eq!(sh.p.len(), 4);
        // Nothing changed: no edit.
        assert!(remap_content(
            &cur,
            &cur.clone(),
            &[stroke("l", &[(1.0, 1.0), (2.0, 2.0)])],
            ids()
        )
        .is_empty());
        let mut turned = cur.clone();
        turned.rot = 0.2;
        assert!(remap_content(&turned, &new, &[], ids()).is_empty());
    }
}
