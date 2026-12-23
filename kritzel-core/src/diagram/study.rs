//! User measurements stay separate from poles, zeros and generated curves.
use super::{Glyphs, Out, Spec};
use crate::transfer::Cx;
use serde::{Deserialize, Serialize};

#[derive(Default, Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Study {
    /// Cartesian coordinates or (positive frequency, measured value) for Bode plots.
    pub points: Vec<[f64; 2]>,
    pub bracket: Option<[f64; 2]>,
    pub connection: Option<Connection>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Connection {
    Star,
    Delta,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Input {
    Point,
    Polar,
    Series,
    ThreePhase,
    Bode,
    Pair,
    Pid,
    State,
}

impl Input {
    pub fn fields(self) -> &'static str {
        match self {
            Self::Point => "Re ; Im",
            Self::Polar => "A ; φ (°)",
            Self::Series => "R (Ω) ; L (mH) ; C (µF) ; f (Hz)",
            Self::ThreePhase => "A ; φ (°)",
            Self::Bode => "f ; y",
            Self::Pair => "f ; dB ; φ (°)",
            Self::Pid => "Kp ; Ki ; Kd",
            Self::State => "A₁₁ ; A₁₂ ; A₂₁ ; A₂₂ ; B₁ ; B₂ ; C₁ ; C₂ ; D",
        }
    }
    pub fn points(self, values: &[f64]) -> Option<Vec<[f64; 2]>> {
        let polar = |r: f64, a: f64| {
            let (s, c) = a.to_radians().sin_cos();
            [r * c, r * s]
        };
        let pts = match (self, values) {
            (Self::Point, &[x, y]) => vec![[x, y]],
            (Self::Polar, &[r, a]) if r >= 0. => vec![polar(r, a)],
            (Self::ThreePhase, &[r, a]) if r > 0. => {
                vec![polar(r, a), polar(r, a - 120.), polar(r, a + 120.)]
            }
            (Self::Series, &[r, l, c, f]) if r >= 0. && l >= 0. && c > 0. && f > 0. => {
                let w = std::f64::consts::TAU * f;
                vec![[r, w * l * 1e-3 - 1e6 / (w * c)]]
            }
            (Self::Bode, &[f, v]) if f > 0. => vec![[f, v]],
            (Self::Pair, &[f, m, a]) if f > 0. => vec![[f, m], [f, a]],
            _ => return None,
        };
        pts.iter()
            .flatten()
            .all(|x| x.is_finite() && x.abs() <= 1e9)
            .then_some(pts)
    }

    /// Use the existing H(s) parser and its validation, pole placement and linked responses.
    pub fn transfer(self, v: &[f64]) -> Option<String> {
        match (self, v) {
            (Self::Pid, &[p, i, d]) => Some(format!("({p})+({i})/s+({d})*s")),
            (Self::State, &[a, b, c, d, u, v, x, y, z]) => {
                // D + C adj(sI - A) B / det(sI - A).
                let trace = a + d;
                let det = a * d - b * c;
                let linear = x * u + y * v;
                let offset = x * (b * v - d * u) + y * (c * u - a * v);
                Some(format!(
                    "({z})+(({linear})*s+({offset}))/(s^2-({trace})*s+({det}))"
                ))
            }
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Operation {
    Add,
    Subtract,
    Multiply,
    Divide,
    Parallel,
}
impl Operation {
    pub fn apply(self, [a, b]: [[f64; 2]; 2]) -> Option<[f64; 2]> {
        let (a, b) = (Cx(a[0], a[1]), Cx(b[0], b[1]));
        let c = match self {
            Self::Add => a.add(b),
            Self::Subtract => a.sub(b),
            Self::Multiply => a.mul(b),
            Self::Divide if b.abs() > 0. => a.div(b),
            Self::Parallel if a.add(b).abs() > 0. => a.mul(b).div(a.add(b)),
            _ => return None,
        };
        (c.finite() && c.abs() <= 1e9).then_some([c.0, c.1])
    }
}

impl Spec {
    pub fn bracket_handles(&self) -> Option<[[f64; 2]; 2]> {
        let pair = self.study.bracket?;
        if self.x_log || self.x.min >= self.x.max {
            return None;
        }
        let y = self.y.max - (self.y.max - self.y.min) * 0.12;
        Some(pair.map(|t| [t.clamp(self.x.min, self.x.max), y]))
    }

    pub fn visible_measurement(&self, [x, y]: [f64; 2]) -> bool {
        let x = if self.x_log { x.log10() } else { x };
        (self.x.min..=self.x.max).contains(&x) && (self.y.min..=self.y.max).contains(&y)
    }
}

pub(super) fn draw(
    sp: &Spec,
    g: &Glyphs,
    o: &mut Out,
    size: f64,
    w: f64,
    page: &dyn Fn([f64; 2]) -> [f64; 2],
) {
    let accent = 0xffd45a22u32 as i32 as i64;
    let blue = 0xff2864b7u32 as i32 as i64;
    if let Some([a, b]) = sp.bracket_handles() {
        let [x, y] = page(a);
        let [u, _] = page(b);
        o.line(x, y, u, y, w, Some(blue));
        for t in [x, u] {
            o.line(t, y - size * 0.38, t, y + size * 0.38, w * 2., Some(blue));
        }
        let value = crate::signal::format_value((b[0] - a[0]).abs());
        let label = format!("Δt = {value}");
        let h = size * 0.82;
        let label = if g.width(&label, h) < (x - u).abs() {
            label
        } else {
            value
        };
        if g.width(&label, h) < (x - u).abs() {
            let color = o.color;
            o.color = blue;
            g.emit(
                o,
                &label,
                (x + u - g.width(&label, h)) / 2.,
                y - size * 0.22,
                h,
                w * 0.8,
            );
            o.color = color;
        }
    }
    let pts = &sp.study.points;
    for (i, &pt) in pts.iter().take(256).enumerate() {
        if !sp.visible_measurement(pt) {
            continue;
        }
        let [x, y] = page(pt);
        if sp.bode == 0 {
            let start = if sp.study.connection == Some(Connection::Delta) && pts.len() == 3 {
                pts[(i + 1) % 3]
            } else {
                [0., 0.]
            };
            if sp.visible_measurement(start) {
                let [a, b] = page(start);
                o.line(a, b, x, y, w, Some(blue));
                let len = (x - a).hypot(y - b);
                if len > size {
                    let old = o.color;
                    o.color = blue;
                    o.arrow(x, y, (x - a) / len, (y - b) / len, size * 0.64, w);
                    o.color = old;
                }
            }
        }
        o.line(x - w * 0.18, y, x + w * 0.18, y, w * 3.5, Some(accent));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transfer::Transfer;
    #[test]
    fn study_control_models() {
        let tf = |m: Input, v: &[f64]| Transfer::parse(&m.transfer(v).unwrap(), 's').unwrap();
        let pid = tf(Input::Pid, &[2., 4., 1.]);
        assert_eq!(pid.eval(Cx(2., 0.)).0, 6.);
        let h = tf(Input::State, &[0., 1., -2., -3., 0., 1., 1., 0., 2.]);
        assert!((h.eval(Cx(1., 0.)).0 - 2. - 1. / 6.).abs() < 1e-9);
    }
    #[test]
    fn study_phasor_and_impedance() {
        let v = Input::ThreePhase.points(&[2., 30.]).unwrap();
        let [x, y] = Operation::Subtract.apply([v[0], v[1]]).unwrap();
        assert!((x.hypot(y) - 2. * 3f64.sqrt()).abs() < 1e-9);
        assert_eq!(Operation::Parallel.apply([[4., 0.]; 2]), Some([2., 0.]));
        assert_eq!(Operation::Divide.apply([[1., 0.], [0., 0.]]), None);
        let z = Input::Series
            .points(&[4., 1., 1000., 1000. / std::f64::consts::TAU])
            .unwrap();
        assert!(z[0][1].abs() < 1e-9);
        assert!(Input::Pair.points(&[0., 1., 2.]).is_none());
    }
}
