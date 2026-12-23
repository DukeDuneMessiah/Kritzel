//! Statistics drawn in a chart: the density of the normal distribution with probabilities as areas under it, and the
//! regression line through points drawn with the pen (user wish 2026-12-22: the exercises of a statistics course).

use crate::model::Element;
use crate::signal::Axes;
use std::f64::consts::TAU;

type Point = [f64; 2];

/// `N(μ; σ)`, by mean and standard deviation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Normal {
    pub mean: f64,
    pub deviation: f64,
}

impl Normal {
    /// A formula that is a normal density and nothing else: `N(0; 1)`, `f(x) = N(100; 15)`.
    pub fn read(text: &str) -> Option<Self> {
        let body = text.rsplit_once('=').map_or(text, |(_, b)| b).trim();
        let inner = body
            .strip_prefix(['N', 'n'])?
            .trim_start()
            .strip_prefix('(')?
            .strip_suffix(')')?;
        let (mean, deviation) = inner.split_once(';')?;
        let number = |t: &str| crate::plot_expression::Expression::parse(t)?.constant();
        let (mean, deviation) = (number(mean)?, number(deviation)?);
        (deviation > 0.0).then_some(Normal { mean, deviation })
    }

    pub fn density(self, x: f64) -> f64 {
        density(x - self.mean, self.deviation)
    }

    /// `P(X ≤ x)`.
    pub fn below(self, x: f64) -> f64 {
        let z = (x - self.mean) / self.deviation;
        if z.abs() > 9.0 {
            return if z < 0.0 { 0.0 } else { 1.0 };
        }
        // Simpson from the middle: exact to ten digits with these steps.
        let n = 200;
        let h = z / f64::from(n);
        let f = |i: i32| density(f64::from(i) * h, 1.0);
        let inner: f64 = (1..n)
            .map(|i| f(i) * if i % 2 == 1 { 4.0 } else { 2.0 })
            .sum();
        0.5 + h / 3.0 * (f(0) + inner + f(n))
    }

    /// The probability of a filled piece as one writes it, `P(X ≥ 1,96) = 0,025`. An end at the edge of the chart
    /// (`open`) goes on to infinity.
    pub fn chance(self, a: f64, b: f64, open: [bool; 2]) -> String {
        let num = crate::signal::format_value;
        let (what, p) = match open {
            [true, true] => ("P(X)".to_owned(), 1.0),
            [true, false] => (format!("P(X ≤ {})", num(b)), self.below(b)),
            [false, true] => (format!("P(X ≥ {})", num(a)), 1.0 - self.below(a)),
            _ => (
                format!("P({} ≤ X ≤ {})", num(a), num(b)),
                self.below(b) - self.below(a),
            ),
        };
        // Four digits, as in the tables.
        format!("{what} = {}", crate::diagram::format(p, 0.0001))
    }
}

/// The normal density at distance `d` from the mean.
pub(crate) fn density(d: f64, deviation: f64) -> f64 {
    (-(d / deviation).powi(2) / 2.0).exp() / (deviation * TAU.sqrt())
}

/// Largest dot and largest cross drawn as a point, in page points.
const DOT: f64 = 7.0;
const CROSS: f64 = 15.0;

/// Points drawn with the pen inside the plot: dots, and crosses of two short strokes.
pub fn drawn_points(elements: &[Element], axes: &Axes) -> Vec<Point> {
    let mut dots = Vec::new();
    let mut short: Vec<[f64; 4]> = Vec::new();
    for e in elements {
        let Element::Stroke(s) = e else { continue };
        // Handwriting is long: only small strokes are looked at closer.
        let (Some(&x), Some(&y)) = (s.p.first(), s.p.get(1)) else {
            continue;
        };
        if s.pen == "HIGHLIGHTER" || s.p.len() > 600 || !axes.contains([x, y], 0.0) {
            continue;
        }
        let xs = s.p.iter().step_by(3);
        let ys = s.p.iter().skip(1).step_by(3);
        let span = |it: &mut dyn Iterator<Item = &f64>| {
            it.fold((f64::MAX, f64::MIN), |(l, h), v| (l.min(*v), h.max(*v)))
        };
        let ((l, r), (t, b)) = (span(&mut xs.into_iter()), span(&mut ys.into_iter()));
        let size = (r - l).max(b - t);
        if size <= DOT {
            dots.push([(l + r) / 2.0, (t + b) / 2.0]);
        } else if size <= CROSS {
            short.push([l, t, r, b]);
        }
    }
    // Two short strokes over the same middle are one cross.
    let middle = |q: &[f64; 4]| [(q[0] + q[2]) / 2.0, (q[1] + q[3]) / 2.0];
    while let Some(q) = short.pop() {
        let m = middle(&q);
        let near = |o: &[f64; 4]| {
            let c = middle(o);
            (c[0] - m[0]).hypot(c[1] - m[1]) < 4.0
        };
        if let Some(i) = short.iter().position(near) {
            let c = middle(&short.swap_remove(i));
            dots.push([(m[0] + c[0]) / 2.0, (m[1] + c[1]) / 2.0]);
        }
    }
    let mut out: Vec<Point> = dots.into_iter().map(|p| axes.axis(p)).collect();
    out.sort_by(|a, b| a[0].total_cmp(&b[0]));
    out
}

/// A line of best fit `y = slope·x + offset` with what one needs to write its calculation down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    pub mean: Point,
    /// Sums of products `S_xx`, `S_xy`, `S_yy` about the means.
    pub sums: [f64; 3],
    pub slope: f64,
    pub offset: f64,
    /// Correlation coefficient.
    pub r: f64,
}

/// Least squares through at least three points that do not stand above each other.
pub fn fit(points: &[Point]) -> Option<Fit> {
    let n = points.len() as f64;
    if points.len() < 3 {
        return None;
    }
    let mean = [0, 1].map(|i| points.iter().map(|p| p[i]).sum::<f64>() / n);
    let sum = |i: usize, j: usize| -> f64 {
        points
            .iter()
            .map(|p| (p[i] - mean[i]) * (p[j] - mean[j]))
            .sum()
    };
    let sums = [sum(0, 0), sum(0, 1), sum(1, 1)];
    let width = points.iter().fold(0.0_f64, |m, p| m.max(p[0].abs()));
    if sums[0] < 1e-9 * width.max(1e-6).powi(2) {
        return None;
    }
    let slope = sums[1] / sums[0];
    let r = if sums[2] > 0.0 {
        sums[1] / (sums[0] * sums[2]).sqrt()
    } else {
        1.0
    };
    Some(Fit {
        mean,
        sums,
        slope,
        offset: mean[1] - slope * mean[0],
        r,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signal_domain::Kind;

    #[test]
    fn areas_under_the_normal_density_are_the_table_values() {
        let n = Normal::read("N(0; 1)").unwrap();
        assert!((n.density(0.0) - 0.398_942).abs() < 1e-6);
        assert!((n.below(1.96) - 0.975_002).abs() < 1e-6);
        assert!((n.below(-1.0) - 0.158_655).abs() < 1e-6);
        assert_eq!(n.below(40.0), 1.0);
        assert_eq!(n.chance(1.96, 4.0, [false, true]), "P(X ≥ 1,96) = 0,0250");
        assert_eq!(n.chance(-1.0, 1.0, [false; 2]), "P(−1 ≤ X ≤ 1) = 0,6827");
        let n = Normal::read("f(x) = N(100; 7,5)").unwrap();
        assert_eq!((n.mean, n.deviation), (100.0, 7.5));
        for wrong in ["N(0; 0)", "N(1)", "2·N(0; 1)", "sin(x)"] {
            assert_eq!(Normal::read(wrong), None, "{wrong}");
        }
        let typed = crate::plot_expression::Expression::parse("2·N(1; 0,5)").unwrap();
        assert!((typed.value(1.0) - 2.0 * 0.797_885).abs() < 1e-5);
        assert!(crate::plot_expression::Expression::parse("N(1, 2)").is_none());
    }

    #[test]
    fn a_line_runs_through_drawn_dots_and_crosses() {
        let mut s = serde_json::Map::new();
        Kind::Function.spec().write_into(&mut s);
        let axes = Axes::of(&crate::model::Diagram {
            id: "g".into(),
            x: 0.0,
            y: 0.0,
            w: 400.0,
            h: 300.0,
            rot: None,
            s,
            extra: Default::default(),
        })
        .unwrap();
        let stroke = |pts: &[Point]| {
            Element::Stroke(crate::model::Stroke {
                id: "s".into(),
                pen: "BALLPOINT".into(),
                c: 0,
                w: 2.0,
                p: pts.iter().flat_map(|p| [p[0], p[1], 0.5]).collect(),
                d: None,
                extra: Default::default(),
            })
        };
        let (x0, x1) = axes.x_range();
        let mut drawn = Vec::new();
        for i in 0..5 {
            let x = x0 + (x1 - x0) * (0.2 + 0.15 * f64::from(i));
            let [a, b] = axes.page([x, 0.5 * x]);
            if i % 2 == 0 {
                drawn.push(stroke(&[[a - 1.0, b], [a + 1.0, b]]));
            } else {
                drawn.push(stroke(&[[a - 5.0, b - 5.0], [a + 5.0, b + 5.0]]));
                drawn.push(stroke(&[[a - 5.0, b + 5.0], [a + 5.0, b - 5.0]]));
            }
        }
        // A written digit and a dot outside are no points.
        let [a, b] = axes.page([x0 + 0.1, 0.0]);
        drawn.push(stroke(&[[a, b - 6.0], [a + 1.0, b + 6.0]]));
        drawn.push(stroke(&[[900.0, 900.0], [901.0, 900.0]]));
        let points = drawn_points(&drawn, &axes);
        assert_eq!(points.len(), 5);
        let line = fit(&points).unwrap();
        assert!((line.slope - 0.5).abs() < 1e-6 && line.offset.abs() < 1e-6);
        assert!((line.r - 1.0).abs() < 1e-9);
        assert_eq!(fit(&[[1.0, 0.0], [1.0, 2.0], [1.0, 3.0]]), None);
    }
}
