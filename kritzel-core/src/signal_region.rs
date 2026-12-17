//! Smart area fill in coordinate systems (user wish 2026-12-17, "scribble a little and it paints the rest, but
//! cleverly, and writes the formula"): from a rough scribble the enclosed region is found. Above and below the
//! scribble's middle the nearest curves bound it (signals, the t axis, a line); to the left and right it closes
//! where those two curves meet, where another curve cuts in, at a drawn vertical line (or an impulse) or at the end
//! of the axis. The result is the region `a ≤ t ≤ b` between `lower` and `upper`, its area
//! `∫ₐᵇ (upper − lower) dt` and its outline. Runs once on pen lift, on a few curves.

type Point = [f64; 2];

/// A curve that can bound a region: a signal (its id) or the t axis (`None`).
pub struct Curve<'a> {
    pub id: Option<String>,
    pub f: Box<dyn Fn(f64) -> Option<f64> + 'a>,
}

impl Curve<'_> {
    /// The t axis, y = 0.
    pub fn axis() -> Curve<'static> {
        Curve {
            id: None,
            f: Box::new(|_| Some(0.0)),
        }
    }
}

/// A vertical line drawn into the chart (or an impulse): at `t`, from `lo` to `hi` (axis units).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bound {
    pub t: f64,
    pub lo: f64,
    pub hi: f64,
}

/// The region a scribble lies in.
#[derive(Clone, Debug, PartialEq)]
pub struct Region {
    pub a: f64,
    pub b: f64,
    /// Id of the upper and lower curve; `None` is the t axis.
    pub upper: Option<String>,
    pub lower: Option<String>,
    /// `∫ₐᵇ (upper − lower) dt`, never negative.
    pub area: f64,
    /// Outline in axis units: the upper curve from a to b, the lower one back.
    pub polygon: Vec<Point>,
}

/// Whether a stroke is a scribble (back and forth), not a line or a curve: it turns around at least three times or
/// is much longer than its extent.
pub fn is_scribble(pts: &[Point]) -> bool {
    if pts.len() < 8 {
        return false;
    }
    let (mut l, mut r, mut t, mut b) = (
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
    );
    for p in pts {
        l = l.min(p[0]);
        r = r.max(p[0]);
        t = t.min(p[1]);
        b = b.max(p[1]);
    }
    let diag = (r - l).hypot(b - t).max(1e-9);
    let length: f64 = pts
        .windows(2)
        .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
        .sum();
    // Turns of direction along the main axis of the scribble.
    let horizontal = (r - l) >= (b - t);
    let mut turns = 0;
    let mut last = 0.0_f64;
    for w in pts.windows(2) {
        let d = if horizontal {
            w[1][0] - w[0][0]
        } else {
            w[1][1] - w[0][1]
        };
        if d.abs() < diag * 0.02 {
            continue;
        }
        if last * d < 0.0 {
            turns += 1;
        }
        last = d;
    }
    turns >= 3 || length > diag * 3.0
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

fn bisect(mut lo: f64, mut hi: f64, g: impl Fn(f64) -> Option<f64>) -> f64 {
    let sign = g(lo).unwrap_or(1.0).signum();
    for _ in 0..40 {
        let mid = 0.5 * (lo + hi);
        match g(mid) {
            Some(v) if v.signum() == sign => lo = mid,
            _ => hi = mid,
        }
    }
    0.5 * (lo + hi)
}

/// The region the scribble (points in axis units) lies in, or `None` when it is not enclosed or the scribble lies
/// mostly outside what was found. `x` is the visible t range, `y_span` the height of the value axis.
pub fn find(
    scribble: &[Point],
    curves: &[Curve],
    bounds: &[Bound],
    x: (f64, f64),
    y_span: f64,
) -> Option<Region> {
    if scribble.len() < 3 || curves.len() < 2 {
        return None;
    }
    let tm = median(scribble.iter().map(|p| p[0]).collect());
    let ym = median(scribble.iter().map(|p| p[1]).collect());
    let at = |c: &Curve, t: f64| (c.f)(t).filter(|v| v.is_finite());
    // Nearest curve above and below the middle of the scribble.
    let mut up: Option<(usize, f64)> = None;
    let mut lo: Option<(usize, f64)> = None;
    for (i, c) in curves.iter().enumerate() {
        let Some(v) = at(c, tm) else {
            continue;
        };
        if v > ym && up.is_none_or(|(_, u)| v < u) {
            up = Some((i, v));
        }
        if v < ym && lo.is_none_or(|(_, l)| v > l) {
            lo = Some((i, v));
        }
    }
    let (ui, _) = up?;
    let (li, _) = lo?;
    let (cu, cl) = (&curves[ui], &curves[li]);
    let gap = |t: f64| Some(at(cu, t)? - at(cl, t)?);
    let (x0, x1) = x;
    let dt = (x1 - x0) / 1500.0;
    let walk = |dir: f64| -> f64 {
        let mut t = tm;
        loop {
            let next = t + dir * dt;
            if next <= x0 {
                return x0;
            }
            if next >= x1 {
                return x1;
            }
            // A drawn vertical line that covers most of the gap here closes the region.
            if let (Some(u), Some(l)) = (at(cu, t), at(cl, t)) {
                for b in bounds {
                    if (b.t - t) * dir > 0.0 && (b.t - next) * dir <= 0.0 {
                        let overlap = b.hi.min(u) - b.lo.max(l);
                        if overlap >= 0.5 * (u - l) {
                            return b.t;
                        }
                    }
                }
            }
            match gap(next) {
                None => return t,
                Some(g) if g <= 0.0 => return bisect(t, next, gap),
                _ => {}
            }
            // Another curve cutting in between the two.
            let (u, l) = (at(cu, next).unwrap_or(0.0), at(cl, next).unwrap_or(0.0));
            for (i, c) in curves.iter().enumerate() {
                if i == ui || i == li {
                    continue;
                }
                let cuts = at(c, next).is_some_and(|v| v > l + 1e-9 && v < u - 1e-9);
                if cuts {
                    let between = |s: f64| {
                        let (v, u, l) = (at(c, s)?, at(cu, s)?, at(cl, s)?);
                        Some((v - l).min(u - v))
                    };
                    return bisect(t, next, between);
                }
            }
            t = next;
        }
    };
    let a = walk(-1.0);
    let b = walk(1.0);
    if b - a < dt * 4.0 {
        return None;
    }
    // Most of the scribble has to lie inside.
    let tol = y_span * 0.04;
    let inside = scribble
        .iter()
        .filter(|&&[t, y]| {
            t >= a - dt && t <= b + dt && {
                let (u, l) = (at(cu, t).unwrap_or(f64::NAN), at(cl, t).unwrap_or(f64::NAN));
                y >= l - tol && y <= u + tol
            }
        })
        .count() as f64
        / scribble.len() as f64;
    if inside < 0.6 {
        return None;
    }
    const N: usize = 600;
    let h = (b - a) / N as f64;
    let area: f64 = (0..N)
        .map(|i| {
            let (s0, s1) = (a + i as f64 * h, a + (i + 1) as f64 * h);
            0.5 * (gap(s0).unwrap_or(0.0).max(0.0) + gap(s1).unwrap_or(0.0).max(0.0)) * h
        })
        .sum();
    const M: usize = 160;
    let mut polygon = Vec::with_capacity(2 * M + 2);
    for i in 0..=M {
        let t = a + (b - a) * i as f64 / M as f64;
        polygon.push([t, at(cu, t).unwrap_or(0.0)]);
    }
    for i in (0..=M).rev() {
        let t = a + (b - a) * i as f64 / M as f64;
        polygon.push([t, at(cl, t).unwrap_or(0.0)]);
    }
    Some(Region {
        a,
        b,
        upper: cu.id.clone(),
        lower: cl.id.clone(),
        area,
        polygon,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    fn sine() -> Curve<'static> {
        Curve {
            id: Some("sin".into()),
            f: Box::new(|t| Some((PI * t / 4.0).cos() * 2.0)),
        }
    }

    fn zigzag(t0: f64, t1: f64, y0: f64, y1: f64) -> Vec<Point> {
        (0..=16)
            .map(|i| {
                let t = t0 + (t1 - t0) * i as f64 / 16.0;
                [t, if i % 2 == 0 { y0 } else { y1 }]
            })
            .collect()
    }

    #[test]
    fn scribbles_are_told_from_lines() {
        assert!(is_scribble(&zigzag(0.0, 1.0, 0.1, 0.9)));
        let line: Vec<Point> = (0..20).map(|i| [i as f64, i as f64 * 0.5]).collect();
        assert!(!is_scribble(&line));
    }

    #[test]
    fn under_a_curve_between_two_drawn_lines() {
        // Like the sketch: a hump above the axis, vertical lines at −1 and 1.
        let curves = [sine(), Curve::axis()];
        let bounds = [
            Bound {
                t: -1.0,
                lo: -0.2,
                hi: 2.2,
            },
            Bound {
                t: 1.0,
                lo: -0.2,
                hi: 2.2,
            },
        ];
        let r = find(
            &zigzag(-0.6, 0.6, 0.3, 1.5),
            &curves,
            &bounds,
            (-4.0, 6.0),
            4.0,
        )
        .expect("region");
        assert!(
            (r.a + 1.0).abs() < 1e-9 && (r.b - 1.0).abs() < 1e-9,
            "{} {}",
            r.a,
            r.b
        );
        assert_eq!(r.upper.as_deref(), Some("sin"));
        assert_eq!(r.lower, None);
        // ∫₋₁¹ 2 cos(πt/4) dt = 16/π · sin(π/4)
        let want = 16.0 / PI * (PI / 4.0).sin();
        assert!((r.area - want).abs() < 1e-3, "{}", r.area);
        // Without the lines it runs to the zeros of the curve at ±2.
        let r = find(&zigzag(-0.6, 0.6, 0.3, 1.5), &curves, &[], (-4.0, 6.0), 4.0).unwrap();
        assert!((r.a + 2.0).abs() < 1e-6 && (r.b - 2.0).abs() < 1e-6);
        // Outside a line: the small piece between the line and the zero.
        let r = find(
            &zigzag(-1.7, -1.3, 0.1, 0.4),
            &curves,
            &bounds,
            (-4.0, 6.0),
            4.0,
        )
        .unwrap();
        assert!((r.a + 2.0).abs() < 1e-6 && (r.b + 1.0).abs() < 1e-9);
    }

    #[test]
    fn between_a_curve_and_a_slanted_line() {
        // The second sketch: the area between the hump and a rising line, closed where they cross.
        let line = Curve {
            id: Some("ramp".into()),
            f: Box::new(|t| Some(0.8 + 0.25 * t)),
        };
        let curves = [sine(), line, Curve::axis()];
        let r = find(&zigzag(-0.8, 0.8, 1.2, 1.7), &curves, &[], (-4.0, 6.0), 4.0).expect("region");
        assert_eq!(r.upper.as_deref(), Some("sin"));
        assert_eq!(r.lower.as_deref(), Some("ramp"));
        // The ends are where 2cos(πt/4) = 0.8 + 0.25t.
        for t in [r.a, r.b] {
            assert!(((PI * t / 4.0).cos() * 2.0 - 0.8 - 0.25 * t).abs() < 1e-6);
        }
        assert!(r.a < -1.0 && r.b > 1.0);
        // A scribble above everything is not enclosed.
        assert!(find(&zigzag(-0.5, 0.5, 2.5, 3.0), &curves, &[], (-4.0, 6.0), 4.0).is_none());
    }
}
