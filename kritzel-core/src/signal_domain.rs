//! What makes sense in a coordinate system (user feedback 2026-12-17, `docs/COORDINATE_SYSTEMS.md` 3.6): every chart
//! has one domain (time, function, sequence, spectrum, normalized spectrum, z-plane, Bode). The domain decides which
//! kinds a chart may be re-labelled to, which signal forms can be inserted or switched to, and which transforms
//! exist. The UI only shows what this module allows, so a spectrum full of lines can no longer become a "function"
//! with nonsense axes, and an exponential cannot be inserted into a z-plane.

use crate::diagram::{Axis, ChartRole, Spec};
use crate::signal::{Axes, Form, Signal};
use std::f64::consts::{FRAC_PI_2, PI};

/// The kind of a coordinate system as the user picks it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Continuous time signal x(t).
    Time,
    /// Plain function y(x).
    Function,
    /// Discrete sequence x[k].
    Sequence,
    /// Spectrum |X(f)| with numbers.
    Spectrum,
    /// Spectrum without numbers, for symbolic marks (fc, fs/2).
    SpectrumFree,
    /// Normalized frequency Ω on −π … π.
    SpectrumNorm,
    /// z-plane with the unit circle.
    ZPlane,
    /// Complex plane (Re/Im).
    Complex,
    /// Bode magnitude in dB.
    BodeMagnitude,
    /// Bode phase in degrees.
    BodePhase,
}

impl Kind {
    /// All kinds in menu order.
    pub const ALL: [Kind; 10] = [
        Kind::Time,
        Kind::Function,
        Kind::Sequence,
        Kind::Spectrum,
        Kind::SpectrumFree,
        Kind::SpectrumNorm,
        Kind::ZPlane,
        Kind::Complex,
        Kind::BodeMagnitude,
        Kind::BodePhase,
    ];

    /// Kinds offered when a free sketch becomes a coordinate system.
    pub const OFFER: [Kind; 5] = [
        Kind::Time,
        Kind::Spectrum,
        Kind::SpectrumNorm,
        Kind::Sequence,
        Kind::Function,
    ];

    /// Name shown in the app (German; the language tables translate it).
    pub fn label(self) -> &'static str {
        match self {
            Kind::Time => "Zeitsignal x(t)",
            Kind::Function => "Funktion y(x)",
            Kind::Sequence => "Folge x[k]",
            Kind::Spectrum => "Spektrum |X(f)|",
            Kind::SpectrumFree => "Spektrum ohne Zahlen",
            Kind::SpectrumNorm => "Spektrum |X(Ω)|, −π…π",
            Kind::ZPlane => "z-Ebene (Einheitskreis)",
            Kind::Complex => "s-Ebene (Gauß-Ebene)",
            Kind::BodeMagnitude => "Bode Betrag",
            Kind::BodePhase => "Bode Phase",
        }
    }

    /// Short name for a chip (the offer after a sketch, the bar).
    pub fn short(self) -> &'static str {
        match self {
            Kind::Time => "x(t)",
            Kind::Function => "y(x)",
            Kind::Sequence => "x[k]",
            Kind::Spectrum => "|X(f)|",
            Kind::SpectrumFree => "|X(f)|",
            Kind::SpectrumNorm => "Ω −π…π",
            Kind::ZPlane => "z-Ebene",
            Kind::Complex => "s-Ebene",
            Kind::BodeMagnitude => "Bode |H|",
            Kind::BodePhase => "Bode ∠H",
        }
    }

    /// One line that says what the kind is for.
    pub fn hint(self) -> &'static str {
        match self {
            Kind::Time => "Zeit t, Signale zeichnen",
            Kind::Function => "x und y, Gleichungen",
            Kind::Sequence => "Abtastwerte bei ganzen k",
            Kind::Spectrum => "Frequenz f, Linien und Pulse",
            Kind::SpectrumFree => "für fc, fs/2 von Hand",
            Kind::SpectrumNorm => "digitale Frequenz Ω",
            Kind::ZPlane => "Pole × und Nullstellen ○",
            Kind::Complex => "H(s), Pole × und Nullstellen ○",
            Kind::BodeMagnitude => "dB über log ω",
            Kind::BodePhase => "Grad über log ω",
        }
    }

    /// The preset for this kind.
    pub fn spec(self) -> Spec {
        match self {
            Kind::Time => Spec::signal(),
            Kind::Function => Spec::function(),
            Kind::Sequence => Spec::discrete(),
            Kind::Spectrum => Spec {
                hide_x_nums: false,
                hide_y_nums: false,
                ..Spec::spectrum_symbolic()
            },
            Kind::SpectrumFree => Spec::spectrum_symbolic(),
            Kind::SpectrumNorm => Spec::spectrum_pi(),
            Kind::ZPlane => Spec::unit_circle(),
            Kind::Complex => Spec::gauss_plane(),
            Kind::BodeMagnitude => Spec::bode_magnitude(),
            Kind::BodePhase => Spec::bode_phase(),
        }
    }

    /// What a chart is.
    pub fn of(spec: &Spec) -> Kind {
        match spec.role() {
            ChartRole::UnitCircle => Kind::ZPlane,
            ChartRole::Bode if spec.bode == 2 => Kind::BodePhase,
            ChartRole::Bode => Kind::BodeMagnitude,
            ChartRole::Spectrum if spec.x_pi => Kind::SpectrumNorm,
            ChartRole::Spectrum if spec.hide_x_nums => Kind::SpectrumFree,
            ChartRole::Spectrum => Kind::Spectrum,
            ChartRole::Discrete => Kind::Sequence,
            ChartRole::Signal => Kind::Time,
            ChartRole::Function if spec.y_imag => Kind::Complex,
            ChartRole::Function => Kind::Function,
        }
    }

    /// Kinds that read the same numbers the same way, so a chart with content may switch between them.
    fn family(self) -> u8 {
        match self {
            Kind::Time | Kind::Function => 0,
            Kind::Sequence => 1,
            Kind::Spectrum | Kind::SpectrumFree => 2,
            Kind::SpectrumNorm => 3,
            Kind::ZPlane => 4,
            Kind::Complex => 5,
            Kind::BodeMagnitude => 6,
            Kind::BodePhase => 7,
        }
    }

    /// Which signal forms can be inserted into (or a signal switched to) in a chart of this kind.
    pub fn forms(self) -> &'static [Form] {
        match self {
            Kind::Time | Kind::Function => &Form::ALL,
            Kind::Spectrum | Kind::SpectrumFree | Kind::SpectrumNorm => {
                &[Form::Dirac, Form::Rect, Form::Triangle]
            }
            Kind::Sequence
            | Kind::ZPlane
            | Kind::Complex
            | Kind::BodeMagnitude
            | Kind::BodePhase => &[],
        }
    }

    /// Whether a typed equation fits (`f(x)` in the bar).
    pub fn takes_equation(self) -> bool {
        matches!(
            self,
            Kind::Time | Kind::Function | Kind::Spectrum | Kind::SpectrumFree | Kind::SpectrumNorm
        )
    }

    /// The variable of a transfer function typed into a chart of this kind (`H(s)` or `H(z)`), if it takes one.
    pub fn transfer_var(self) -> Option<char> {
        match self {
            Kind::ZPlane => Some('z'),
            Kind::Complex | Kind::BodeMagnitude | Kind::BodePhase => Some('s'),
            _ => None,
        }
    }

    /// Whether drawn strokes are turned into signals in a chart of this kind.
    pub fn recognizes_drawing(self) -> bool {
        !matches!(self, Kind::BodeMagnitude | Kind::BodePhase | Kind::Complex)
    }
}

/// Whether a chart may become `to`. An empty chart may become anything; with content only kinds that read the
/// numbers the same way (x(t) ↔ y(x), spectrum with ↔ without numbers). Everything else goes through a transform.
pub fn can_switch(from: &Spec, to: Kind, has_content: bool) -> bool {
    let now = Kind::of(from);
    now == to || !has_content || now.family() == to.family()
}

/// The spec after switching a chart to `to`: its axes keep their ranges inside one family (so the signals stay
/// where they are), otherwise the preset is taken. Look (hand-drawn, color) is kept by the caller.
pub fn switched(from: &Spec, to: Kind) -> Spec {
    let mut next = to.spec();
    if Kind::of(from).family() == to.family() {
        next.x = from.x;
        next.y = from.y;
        next.grid = from.grid;
    }
    next
}

/// A transform offered for a chart (or, with `single`, for one of its signals).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transform {
    /// x(t) → |X(f)|, x[k] → |X(Ω)|.
    Spectrum,
    /// |X(f)| → x(t), |X(Ω)| → x[k].
    Inverse,
    /// z-plane → h[k].
    ImpulseResponse,
    /// z-plane → |H(Ω)|.
    FrequencyResponse,
    /// z-plane → Bode magnitude and phase.
    ZBode,
    /// z-plane → phase response ∠H(Ω) on −π … π.
    PhaseResponse,
    /// s-plane (typed H(s) or drawn poles) → Bode over f in Hz.
    SBode,
    /// s-plane → impulse response h(t).
    SImpulse,
    /// Two signals → Bode of H = output / input (indices into the chart's signals).
    TransferBode { input: usize, output: usize },
}

impl Transform {
    /// Name of the menu row (German).
    pub fn label(self, kind: Kind) -> &'static str {
        match self {
            Transform::Spectrum if kind == Kind::Sequence => "Spektrum |X(Ω)| (DTFT)",
            Transform::Spectrum => "Spektrum |X(f)| (Fourier)",
            Transform::Inverse if kind == Kind::SpectrumNorm => "Folge x[k] (inverse DTFT)",
            Transform::Inverse => "Zeitsignal x(t) (inverse Fourier)",
            Transform::ImpulseResponse => "Impulsantwort h[k]",
            Transform::FrequencyResponse => "Frequenzgang |H(Ω)|",
            Transform::ZBode | Transform::SBode => "Bode-Diagramm",
            Transform::PhaseResponse => "Phasengang ∠H(Ω)",
            Transform::SImpulse => "Impulsantwort h(t)",
            Transform::TransferBode { .. } => "Bode-Diagramm H = Y/X",
        }
    }
}

/// The transforms that make sense for a chart of `kind` with `signals` signals (or the z-plane's poles and zeros).
/// `single`: only the selected signal is transformed, so pair transforms are left out.
pub fn transforms(spec: &Spec, signals: usize, single: bool) -> Vec<Transform> {
    let kind = Kind::of(spec);
    let mut out = Vec::new();
    match kind {
        Kind::ZPlane => {
            if !spec.poles.is_empty() || !spec.zeros.is_empty() {
                out.extend([
                    Transform::ImpulseResponse,
                    Transform::FrequencyResponse,
                    Transform::PhaseResponse,
                    Transform::ZBode,
                ]);
            }
        }
        Kind::Complex => {
            if !spec.poles.is_empty() || !spec.zeros.is_empty() {
                out.extend([Transform::SBode, Transform::SImpulse]);
            }
        }
        Kind::Time | Kind::Function | Kind::Sequence if signals > 0 => {
            out.push(Transform::Spectrum);
            if !single && kind != Kind::Sequence {
                for input in 0..signals.min(4) {
                    for output in 0..signals.min(4) {
                        if input != output {
                            out.push(Transform::TransferBode { input, output });
                        }
                    }
                }
            }
        }
        Kind::Spectrum | Kind::SpectrumFree | Kind::SpectrumNorm if signals > 0 => {
            out.push(Transform::Inverse);
        }
        _ => {}
    }
    out
}

/// A drawn sketch's signal and axes moved to another kind (the offer after a free sketch): names, π-scale (one drawn
/// unit becomes π/2) or a sequence sampled at whole k. Returns the new spec and the signal in the new axis units;
/// for a sequence the caller stores `sequence_stems` instead.
pub fn offer_spec(spec: &Spec, kind: Kind) -> (Spec, f64) {
    let mut next = spec.clone();
    let base = kind.spec();
    next.x_name = base.x_name.clone();
    next.y_name = base.y_name.clone();
    next.hide_x_nums = false;
    next.hide_y_nums = false;
    let mut scale = 1.0;
    match kind {
        Kind::SpectrumNorm => {
            scale = FRAC_PI_2 / spec.x.step.max(1e-9);
            next.x = Axis {
                min: (spec.x.min * scale).max(-PI * 4.0),
                max: (spec.x.max * scale).min(PI * 4.0),
                step: FRAC_PI_2,
            };
            next.x_pi = true;
        }
        Kind::Sequence => {
            next.x.step = 1.0;
        }
        _ => next.x_pi = false,
    }
    (next, scale)
}

/// The signal stretched along t by `scale` (to go with `offer_spec`).
pub fn scaled(sig: Signal, scale: f64) -> Signal {
    if (scale - 1.0).abs() < 1e-12 {
        return sig;
    }
    Signal {
        t0: sig.t0 * scale,
        width: sig.width * scale,
        period: sig.period.map(|p| p * scale),
        from: sig.from.map(|v| v * scale),
        to: sig.to.map(|v| v * scale),
        ..sig
    }
}

/// A signal sampled at the whole k inside the chart's x range (stems in axis units), for a sequence x[k].
pub fn sequence_stems(sig: &Signal, axes: &Axes) -> Vec<[f64; 2]> {
    let (x0, x1) = axes.x_range();
    let (lo, hi) = sig.range(axes);
    let first = x0.ceil() as i64;
    let last = x1.floor() as i64;
    (first..=last.min(first + 200))
        .map(|k| k as f64)
        .filter(|&k| k >= lo - 1e-9 && k <= hi + 1e-9)
        .map(|k| [k, sig.value(k, true)])
        .filter(|p| p[1].is_finite())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chart_with_content_switches_only_within_its_family() {
        let time = Spec::signal();
        assert!(can_switch(&time, Kind::Function, true));
        assert!(!can_switch(&time, Kind::ZPlane, true));
        assert!(!can_switch(&time, Kind::SpectrumNorm, true));
        assert!(can_switch(&time, Kind::ZPlane, false));
        let spectrum = Kind::Spectrum.spec();
        assert_eq!(Kind::of(&spectrum), Kind::Spectrum);
        assert!(can_switch(&spectrum, Kind::SpectrumFree, true));
        assert!(!can_switch(&spectrum, Kind::Function, true));
    }

    #[test]
    fn every_kind_reads_back_from_its_preset() {
        for kind in Kind::ALL {
            assert_eq!(Kind::of(&kind.spec()), kind, "{kind:?}");
        }
    }

    #[test]
    fn switching_within_a_family_keeps_the_axes() {
        let mut time = Spec::signal();
        time.x.max = 9.0;
        let f = switched(&time, Kind::Function);
        assert_eq!(f.x.max, 9.0);
        assert_eq!(f.x_name, "x");
        let z = switched(&time, Kind::ZPlane);
        assert!(z.unit_circle);
    }

    #[test]
    fn only_sensible_forms_and_transforms_are_offered() {
        assert!(Kind::Spectrum.forms().contains(&Form::Dirac));
        assert!(!Kind::Spectrum.forms().contains(&Form::Exp));
        assert!(Kind::ZPlane.forms().is_empty());
        let time = Spec::signal();
        assert!(transforms(&time, 0, false).is_empty());
        assert_eq!(transforms(&time, 1, false), vec![Transform::Spectrum]);
        let two = transforms(&time, 2, false);
        assert!(two.contains(&Transform::TransferBode {
            input: 0,
            output: 1
        }));
        assert!(two.contains(&Transform::TransferBode {
            input: 1,
            output: 0
        }));
        assert_eq!(transforms(&time, 2, true), vec![Transform::Spectrum]);
        assert_eq!(
            transforms(&Kind::Spectrum.spec(), 1, false),
            vec![Transform::Inverse]
        );
        assert!(transforms(&Spec::unit_circle(), 0, false).is_empty());
        let mut z = Spec::unit_circle();
        z.poles.push([0.5, 0.0]);
        assert!(transforms(&z, 0, false).contains(&Transform::ZBode));
        assert!(transforms(&Spec::bode_magnitude(), 3, false).is_empty());
    }

    #[test]
    fn the_pi_offer_turns_one_drawn_unit_into_half_pi() {
        let spec = Spec::signal();
        let (next, scale) = offer_spec(&spec, Kind::SpectrumNorm);
        assert!(next.x_pi);
        assert!((scale - FRAC_PI_2).abs() < 1e-12);
        assert!((next.x.step - FRAC_PI_2).abs() < 1e-12);
        assert_eq!(Kind::of(&next), Kind::SpectrumNorm);
        let (seq, _) = offer_spec(&spec, Kind::Sequence);
        assert_eq!(Kind::of(&seq), Kind::Sequence);
    }
}
