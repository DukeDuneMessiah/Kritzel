//! Phasors and the transfer function at one frequency (user wish 2026-12-18: "two sine curves are on it, then I want
//! to say: make me a transfer function, and show it in polar form and in the complex plane").
//!
//! A sinusoid `x(t) = x₀ + A·sin(ωt + φ)` is described by its phasor `X = A·e^{jφ}` (sine reference, the same
//! form the signal model uses: `height·sin(2π(t − t0)/T)` gives `φ = −ω·t0`). Other periodic signals give the
//! phasor of their fundamental (first Fourier coefficient). Two phasors of the same ω give the transfer function
//! at that one frequency, `H(jω) = Y/X`, with its gain, its phase shift and the time shift `Δt = Δφ/ω`.
//!
//! The texts here are formulas only (numbers with the language's decimal sign); words around them come from the UI.
//! Everything runs when the user asks for it, never per frame.

use crate::model::Shape;
use crate::signal::{format_value, Form, Signal};
use crate::transfer::Cx;
use std::f64::consts::{PI, TAU};

/// The phasor of a sinusoid (or of a periodic signal's fundamental).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Phasor {
    /// Peak amplitude `A ≥ 0`.
    pub amp: f64,
    /// Zero phase `φ` in rad on (−π, π], sine reference.
    pub phase: f64,
    /// Angular frequency `ω = 2π/T`.
    pub omega: f64,
    /// Constant part `x₀` (left out of the phasor).
    pub offset: f64,
    /// `true` for a sine (exact), `false` for the fundamental of another periodic form.
    pub exact: bool,
}

/// Angle wrapped to (−π, π].
pub fn wrap(a: f64) -> f64 {
    let mut a = a % TAU;
    if a <= -PI {
        a += TAU;
    } else if a > PI {
        a -= TAU;
    }
    a
}

impl Phasor {
    /// The phasor of a signal shape, `None` for signals without a period.
    pub fn of(shape: &Shape) -> Option<Phasor> {
        Self::of_signal(&Signal::of(shape)?)
    }

    pub fn of_signal(sig: &Signal) -> Option<Phasor> {
        let period = sig.period.filter(|t| t.is_finite() && *t > 1e-9)?;
        let omega = TAU / period;
        if sig.form == Form::Sine {
            let (amp, phase) = if sig.height < 0.0 {
                (-sig.height, -omega * sig.t0 + PI)
            } else {
                (sig.height, -omega * sig.t0)
            };
            return Some(Phasor {
                amp,
                phase: wrap(phase),
                omega,
                offset: sig.base,
                exact: true,
            })
            .filter(|p| p.amp > 1e-12);
        }
        // First Fourier coefficient c₁ = (2/T)·∫ x(t)·e^{−jωt} dt over one period; the fundamental is
        // |c₁|·cos(ωt + arg c₁) = |c₁|·sin(ωt + arg c₁ + π/2).
        let c1 = match sig.form {
            Form::Dirac => Cx(0.0, -omega * sig.t0)
                .exp()
                .scale(2.0 * sig.height / period),
            Form::Equation | Form::Discrete | Form::Sampled => return None,
            _ => {
                const N: usize = 720;
                let dt = period / N as f64;
                let mut acc = Cx(0.0, 0.0);
                for i in 0..N {
                    let t = sig.t0 + (i as f64 + 0.5) * dt;
                    acc = acc.add(Cx(0.0, -omega * t).exp().scale(sig.value(t, true)));
                }
                acc.scale(2.0 * dt / period)
            }
        };
        let amp = c1.abs();
        (amp > 1e-9).then(|| Phasor {
            amp,
            phase: wrap(c1.arg() + PI / 2.0),
            omega,
            offset: sig.base,
            exact: false,
        })
    }

    /// `A·e^{jφ}` as a complex number.
    pub fn cx(&self) -> Cx {
        Cx(self.phase.cos(), self.phase.sin()).scale(self.amp)
    }

    /// The same ω (within 0.1 %), so the two can be compared.
    pub fn same_frequency(&self, other: &Phasor) -> bool {
        (self.omega - other.omega).abs() <= 1e-3 * self.omega.max(other.omega)
    }
}

/// The signal whose phasor is `to` (user wish 2026-12-18, "drag a phasor, the sine follows"): its height scaled by
/// the change of amplitude and its start shifted by the change of phase (the nearest such shift, so the curve moves
/// as little as possible). Works for every periodic form (the fundamental scales and turns the same way). `None`
/// for a signal without a phasor or a zero phasor.
pub fn steer(sig: &Signal, to: Cx) -> Option<Signal> {
    let now = Phasor::of_signal(sig)?;
    let amp = to.abs();
    if amp.is_nan() || amp <= 1e-9 || !amp.is_finite() {
        return None;
    }
    let turn = wrap(to.arg() - now.phase);
    Some(Signal {
        height: sig.height * amp / now.amp,
        t0: sig.t0 - turn / now.omega,
        ..*sig
    })
}

/// The transfer function at one frequency between an input and an output phasor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointTransfer {
    /// `H(jω₀) = Y/X`.
    pub h: Cx,
    pub omega: f64,
    /// `|H|`.
    pub gain: f64,
    /// `20·log₁₀|H|` in dB.
    pub gain_db: f64,
    /// `Δφ = φ_y − φ_x` in rad on (−π, π] (positive: the output leads).
    pub shift: f64,
    /// Time shift `Δt = Δφ/ω` (positive: the output comes earlier).
    pub lead_time: f64,
    /// Both phasors exact (pure sines).
    pub exact: bool,
}

/// `H(jω) = Y/X` for two phasors of the same frequency, `None` otherwise.
pub fn transfer(x: &Phasor, y: &Phasor) -> Option<PointTransfer> {
    if !x.same_frequency(y) || x.amp <= 1e-12 {
        return None;
    }
    let gain = y.amp / x.amp;
    let shift = wrap(y.phase - x.phase);
    let omega = x.omega;
    Some(PointTransfer {
        h: Cx(shift.cos(), shift.sin()).scale(gain),
        omega,
        gain,
        gain_db: 20.0 * gain.max(1e-300).log10(),
        shift,
        lead_time: shift / omega,
        exact: x.exact && y.exact,
    })
}

/// An angle in degrees, at most one decimal (`−45°`, `30,5°`).
pub fn degrees(a: f64) -> String {
    let d = (a.to_degrees() * 10.0).round() / 10.0;
    format!("{}°", format_value(if d == 0.0 { 0.0 } else { d }))
}

/// An angle in rad as a multiple of π where it is one of π/12 (`π/4`, `−2π/3`), else as a number.
pub fn radians(a: f64) -> String {
    let twelfths = a / PI * 12.0;
    if (twelfths - twelfths.round()).abs() < 1e-6 {
        let n = twelfths.round() as i64;
        if n == 0 {
            return "0".into();
        }
        let g = gcd(n.unsigned_abs(), 12) as i64;
        let (num, den) = (n / g, 12 / g);
        let sign = if num < 0 { "−" } else { "" };
        let k = num.abs();
        let top = if k == 1 {
            "π".to_owned()
        } else {
            format!("{k}π")
        };
        return if den == 1 {
            format!("{sign}{top}")
        } else {
            format!("{sign}{top}/{den}")
        };
    }
    format_value(a)
}

pub(crate) fn gcd(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a.max(1)
}

/// Polar form `r∠φ` with φ in degrees: `0,707∠−45°`.
pub fn polar(c: Cx) -> String {
    format!("{}∠{}", format_value(c.abs()), degrees(c.arg()))
}

/// Exponential form `r·e^{jφ}` with φ in rad: `0,707·e^(−jπ/4)`.
pub fn exponential(c: Cx) -> String {
    let a = c.arg();
    if a.abs() < 1e-9 {
        return format_value(c.abs());
    }
    let (sign, k) = if a < 0.0 { ("−", -a) } else { ("", a) };
    format!("{}·e^({sign}j{})", format_value(c.abs()), radians(k))
}

/// Cartesian form `a + jb`: `0,5 − j0,5`.
pub fn cartesian(c: Cx) -> String {
    let (re, im) = (clean(c.0), clean(c.1));
    if im == 0.0 {
        return format_value(re);
    }
    let j = format!("j{}", format_value(im.abs()));
    if re == 0.0 {
        return if im < 0.0 { format!("−{j}") } else { j };
    }
    format!(
        "{} {} {j}",
        format_value(re),
        if im < 0.0 { "−" } else { "+" }
    )
}

/// Rounds away what the three shown decimals cannot show, so `−0,0004` is no `−0`.
fn clean(v: f64) -> f64 {
    if v.abs() < 5e-4 {
        0.0
    } else {
        v
    }
}

/// The time form of a phasor: `2·sin(3t + 30°)` (ω and offset as given).
pub fn time_form(p: &Phasor, var: &str) -> String {
    // ω as a multiple of π where it is one (`πt`, `(π/2)t`), else as a number.
    let w = radians(p.omega);
    let w = match w.as_str() {
        "1" => String::new(),
        _ if w.contains('/') => format!("({w})"),
        _ => w,
    };
    let phase = if p.phase.abs() < 1e-9 {
        String::new()
    } else if p.phase < 0.0 {
        format!(" − {}", degrees(-p.phase))
    } else {
        format!(" + {}", degrees(p.phase))
    };
    let amp = if (p.amp - 1.0).abs() < 1e-9 {
        String::new()
    } else {
        format!("{}·", format_value(p.amp))
    };
    let base = if p.offset.abs() > 1e-9 {
        format!("{} + ", format_value(p.offset))
    } else {
        String::new()
    };
    format!("{base}{amp}sin({w}{var}{phase})")
}

/// A phasor arrow from the origin to its tip in the complex plane (two points).
pub fn arrow(p: &Phasor) -> Vec<[f64; 2]> {
    let c = p.cx();
    vec![[0.0, 0.0], [c.0, c.1]]
}

/// The arc from angle `from` to `to` (rad, the short way) at `radius`, for the phase shift between two phasors.
pub fn arc(from: f64, to: f64, radius: f64) -> Vec<[f64; 2]> {
    let d = wrap(to - from);
    let n = ((d.abs() / PI * 48.0).ceil() as usize).max(4);
    (0..=n)
        .map(|i| {
            let a = from + d * i as f64 / n as f64;
            [radius * a.cos(), radius * a.sin()]
        })
        .collect()
}

/// The phasors of every periodic signal in `shapes` (index, phasor), in order.
pub fn phasors(shapes: &[&Shape]) -> Vec<(usize, Phasor)> {
    let models: Vec<Option<Signal>> = shapes.iter().map(|s| Signal::of(s)).collect();
    shapes
        .iter()
        .enumerate()
        // The pieces of one erased-apart signal are one phasor (the first piece stands for them).
        .filter(|(i, _)| {
            models[*i].is_none_or(|m| !models[..*i].iter().flatten().any(|o| o.same_model(&m)))
        })
        .filter_map(|(i, s)| Some((i, Phasor::of(s)?)))
        .collect()
}

/// Pairs (input, output) of signals that have a phasor of the same frequency: the transfer function at one ω
/// makes sense between them.
pub fn pairs(shapes: &[&Shape]) -> Vec<(usize, usize)> {
    let ps = phasors(shapes);
    let mut out = Vec::new();
    for (i, a) in &ps {
        for (j, b) in &ps {
            if i != j && a.same_frequency(b) {
                out.push((*i, *j));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signal::Axes;

    fn sine(amp: f64, t0: f64, period: f64) -> Signal {
        Signal {
            form: Form::Sine,
            t0,
            width: 1.0,
            height: amp,
            base: 0.0,
            period: Some(period),
            from: None,
            to: None,
        }
    }

    #[test]
    fn a_sine_shifted_right_lags() {
        // sin(2π(t − 0.25)/2) = sin(πt − π/4): amplitude 2, φ = −45°.
        let p = Phasor::of_signal(&sine(2.0, 0.25, 2.0)).unwrap();
        assert!((p.amp - 2.0).abs() < 1e-12);
        assert!((p.phase + PI / 4.0).abs() < 1e-12);
        assert!((p.omega - PI).abs() < 1e-12);
        assert!(p.exact);
        // A negative height is the same as half a period later.
        let n = Phasor::of_signal(&sine(-1.0, 0.0, 2.0)).unwrap();
        assert!((n.amp - 1.0).abs() < 1e-12 && (n.phase - PI).abs() < 1e-12);
    }

    #[test]
    fn transfer_of_two_sines_in_every_form() {
        let x = Phasor::of_signal(&sine(2.0, 0.0, 2.0)).unwrap();
        // Output: amplitude √2, a quarter of the period /2 later → −45°.
        let y = Phasor::of_signal(&sine(2f64.sqrt(), 0.25, 2.0)).unwrap();
        let h = transfer(&x, &y).unwrap();
        assert!((h.gain - 0.5f64.sqrt()).abs() < 1e-12);
        assert!((h.gain_db + 3.0103).abs() < 1e-3);
        assert!((h.shift + PI / 4.0).abs() < 1e-12);
        assert!((h.lead_time + 0.25).abs() < 1e-12, "lags by 0.25");
        let comma = crate::locale::decimal("0.5") == "0,5";
        let dec = |s: &str| {
            if comma {
                s.replace('.', ",")
            } else {
                s.to_owned()
            }
        };
        assert_eq!(polar(h.h), dec("0.707∠−45°"));
        assert_eq!(exponential(h.h), dec("0.707·e^(−jπ/4)"));
        assert_eq!(cartesian(h.h), dec("0.5 − j0.5"));
        // Different frequencies have no transfer at one ω.
        let z = Phasor::of_signal(&sine(1.0, 0.0, 3.0)).unwrap();
        assert!(transfer(&x, &z).is_none());
    }

    #[test]
    fn a_square_wave_has_its_fundamental() {
        // Rectangle 0/1 with duty 1/2: fundamental amplitude 2/π, in phase with sin.
        let sig = Signal {
            form: Form::Rect,
            t0: 0.0,
            width: 1.0,
            height: 1.0,
            base: 0.0,
            period: Some(2.0),
            from: None,
            to: None,
        };
        let p = Phasor::of_signal(&sig).unwrap();
        assert!((p.amp - 2.0 / PI).abs() < 1e-3, "{}", p.amp);
        assert!(p.phase.abs() < 1e-2, "{}", p.phase);
        assert!(!p.exact);
    }

    #[test]
    fn angles_read_as_fractions_of_pi() {
        assert_eq!(radians(PI / 4.0), "π/4");
        assert_eq!(radians(-2.0 * PI / 3.0), "−2π/3");
        assert_eq!(radians(PI), "π");
        assert_eq!(radians(PI / 2.0), "π/2");
        assert_eq!(degrees(-PI / 4.0), "−45°");
        assert_eq!(wrap(3.0 * PI / 2.0), -PI / 2.0);
        let a = arc(0.0, -PI / 2.0, 1.0);
        assert!((a.last().unwrap()[1] + 1.0).abs() < 1e-12);
    }

    #[test]
    fn time_form_reads_like_the_textbook() {
        let p = Phasor::of_signal(&sine(2.0, 0.25, 2.0)).unwrap();
        assert_eq!(time_form(&p, "t"), "2·sin(πt − 45°)");
        let q = Phasor::of_signal(&sine(1.0, 0.0, 4.0)).unwrap();
        assert_eq!(time_form(&q, "x"), "sin((π/2)x)");
        let r = Phasor::of_signal(&sine(1.0, 0.0, 1.0 / 0.3)).unwrap();
        assert_eq!(
            time_form(&r, "t"),
            format!("sin({}t)", format_value(0.6 * PI))
        );
    }

    /// A sine erased apart is two shapes of one model: one phasor, not two equal ones.
    #[test]
    fn the_pieces_of_one_sine_are_one_phasor() {
        let axes = Axes::of(&crate::signal::tests::chart()).unwrap();
        let whole = sine(1.0, 0.0, 2.0);
        let left = Signal {
            to: Some(1.5),
            ..whole
        };
        let right = Signal {
            from: Some(2.5),
            ..whole
        };
        let other = sine(1.0, 0.5, 2.0);
        let shapes: Vec<Shape> = [left, right, other]
            .iter()
            .enumerate()
            .map(|(i, s)| s.shape(&axes, format!("s{i}"), "BALLPOINT", 1, 2.0))
            .collect();
        let refs: Vec<&Shape> = shapes.iter().collect();
        let list = phasors(&refs);
        assert_eq!(list.iter().map(|(i, _)| *i).collect::<Vec<_>>(), vec![0, 2]);
        assert!(left.same_model(&right) && !left.same_model(&other));
    }

    /// Dragging a phasor's tip: the sine takes the new amplitude and phase with the least shift; a square wave's
    /// fundamental follows the same way.
    #[test]
    fn a_steered_signal_has_the_wanted_phasor() {
        for sig in [
            sine(2.0, 0.25, 2.0),
            Signal {
                form: Form::Rect,
                width: 1.0,
                ..sine(1.0, 0.0, 2.0)
            },
        ] {
            let want = Cx(-1.0, 1.0);
            let next = steer(&sig, want).unwrap();
            let got = Phasor::of_signal(&next).unwrap().cx();
            assert!((got.0 - want.0).abs() < 1e-6 && (got.1 - want.1).abs() < 1e-6);
            let half = sig.period.unwrap() / 2.0;
            assert!((next.t0 - sig.t0).abs() <= half + 1e-9, "the nearest shift");
        }
        assert!(steer(&sine(1.0, 0.0, 2.0), Cx(0.0, 0.0)).is_none());
    }
}
