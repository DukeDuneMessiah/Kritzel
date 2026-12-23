//! What makes sense in a coordinate system (user feedback 2026-12-17, `docs/COORDINATE_SYSTEMS.md` 3.6): every chart
//! has one domain (time, function, sequence, spectrum, normalized spectrum, z-plane, Bode). The domain decides which
//! kinds a chart may be re-labelled to, which signal forms can be inserted or switched to, and which transforms
//! exist. The UI only shows what this module allows, so a spectrum full of lines can no longer become a "function"
//! with nonsense axes, and an exponential cannot be inserted into a z-plane.

use crate::diagram::{Axis, ChartRole, Spec};
use crate::signal::{self, Axes, Form, Signal};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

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
    /// Complex plane (Re/Im) of a system: poles, zeros, H(s).
    Complex,
    /// Complex plane of phasors (`Spec::phasor`): arrows A·e^(jφ) of sines, their shifts and sums.
    Phasor,
    /// Bode magnitude in dB.
    BodeMagnitude,
    /// Bode phase in degrees.
    BodePhase,
}

impl Kind {
    /// All kinds in menu order.
    pub const ALL: [Kind; 11] = [
        Kind::Time,
        Kind::Function,
        Kind::Sequence,
        Kind::Spectrum,
        Kind::SpectrumFree,
        Kind::SpectrumNorm,
        Kind::ZPlane,
        Kind::Complex,
        Kind::Phasor,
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
            Kind::Phasor => "Zeigerdiagramm",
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
            Kind::Phasor => "Zeiger",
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
            Kind::Phasor => "Sinus als Zeiger A·e^(jφ)",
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
            Kind::Phasor => Spec::phasor_plane(),
            Kind::BodeMagnitude => Spec::bode_magnitude(),
            Kind::BodePhase => Spec::bode_phase(),
        }
    }

    /// What a chart is.
    pub fn of(spec: &Spec) -> Kind {
        // A phasor plane stays one when its arrows are erased (it has no poles to tell it apart).
        if spec.phasor && spec.y_imag && !spec.unit_circle {
            return Kind::Phasor;
        }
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
            Kind::Phasor => 8,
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
            | Kind::Phasor
            | Kind::BodeMagnitude
            | Kind::BodePhase => &[],
        }
    }

    /// Whether a typed equation fits (`f(x)` in the bar).
    pub fn takes_equation(self) -> bool {
        matches!(
            self,
            Kind::Time
                | Kind::Function
                | Kind::Sequence
                | Kind::Spectrum
                | Kind::SpectrumFree
                | Kind::SpectrumNorm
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
        !matches!(
            self,
            Kind::BodeMagnitude | Kind::BodePhase | Kind::Complex | Kind::Phasor
        )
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
    // The lettering and the formulas beside it stay as the user has them.
    next.print = from.print;
    next.transparent = from.transparent;
    next.label_size = from.label_size;
    next.formulas = from.formulas;
    next.formulas_at = from.formulas_at;
    next.formulas_auto = from.formulas_auto;
    next.formulas_size = from.formulas_size;
    next.formula_pairs = from.formula_pairs;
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
    /// s-plane → step response y(t) with final value, overshoot, rise and settling time.
    SStep,
    /// s-plane → Nyquist curve H(jω) in the complex plane with the stability margins.
    SNyquist,
    /// s-plane → the closed loop T = H/(1 + H) as a new s-plane.
    SClosedLoop,
    /// s-plane → the root locus of 1 + K·L(s) = 0 for K = 0 … ∞ (`root_locus`).
    SRootLocus,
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
            Transform::SStep => "Sprungantwort y(t)",
            Transform::SNyquist => "Ortskurve (Nyquist)",
            Transform::SClosedLoop => "Geschlossener Regelkreis",
            Transform::SRootLocus => "Wurzelortskurve",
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
                out.extend([
                    Transform::SBode,
                    Transform::SNyquist,
                    Transform::SImpulse,
                    Transform::SStep,
                    Transform::SClosedLoop,
                    Transform::SRootLocus,
                ]);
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

/// A steady level excites DC only. A single repeating tone cannot identify
/// a frequency response either. Use a phasor pair for a shared frequency.
pub fn bode_operands(input: &crate::model::Shape, output: &crate::model::Shape) -> bool {
    let (Some(x), Some(y)) = (Signal::of(input), Signal::of(output)) else {
        return false;
    };
    if x.form == Form::Discrete || y.form == Form::Discrete {
        return false;
    }
    // Something that has always been going on is no answer to anything: a line or formula that is not zero long
    // before t = 0 says nothing about a system.
    let ongoing = |sig: &Signal, shape: &crate::model::Shape| match sig.form {
        Form::Line => sig.from.is_none() && sig.to.is_none(),
        Form::Equation => crate::signal::equation(shape)
            .and_then(crate::plot_expression::Expression::parse)
            .is_none_or(|e| (1..=24).any(|k| e.at(-f64::from(k) * 1.37, 0.).abs() > 1e-6)),
        _ => false,
    };
    if ongoing(&x, input) || ongoing(&y, output) {
        return false;
    }
    if x.from.is_none() && x.to.is_none() && x.form == Form::Sine {
        return false;
    }
    !(x.period.is_some() && y.period.is_some())
}

/// A next step the app proposes for the signals of a chart (user feedback 2026-12-18: "two sines are on it – what
/// does he want now? Probably …"). The UI shows them as highlighted buttons beside "Umwandeln".
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Suggestion {
    /// Phasor diagram of these signals (indices), with the phase shifts between them and their sum.
    Phasors(Vec<usize>),
    /// `H(jω) = output / input` at the common frequency (indices of input and output).
    PhasorTransfer(usize, usize),
    /// A transform of the menu.
    Transform(Transform),
    /// `x₁ ∗ x₂` of two sequences (indices).
    Convolve(usize, usize),
    /// `H(z) = Y(z)/X(z)` of two sequences (indices of input and output).
    System(usize, usize),
    /// A sequence of impulses → `X(z)` with its poles and zeros in the unit circle.
    ZTransform(usize),
    /// A signal that starts at t = 0 → `X(s)` with its poles.
    Laplace(usize),
}

/// What the user most likely wants next with these signals of a chart, best first, at most two: sines of one
/// frequency → their transfer function and phasors (three and more: the phasors with all phase shifts first); an
/// input and a response → the Bode plot of H = Y/X; one sine → its phasor; anything else → its spectrum; an s-plane
/// → Bode and step response; a z-plane → Bode and impulse response. Made on request, never per frame.
pub fn suggest(spec: &Spec, shapes: &[&crate::model::Shape]) -> Vec<Suggestion> {
    let kind = Kind::of(spec);
    let options = transforms(spec, shapes.len(), false);
    let mut out = Vec::new();
    let offer = |t: Transform, out: &mut Vec<Suggestion>| {
        if options.contains(&t) {
            out.push(Suggestion::Transform(t));
        }
    };
    match kind {
        Kind::Time | Kind::Function => {
            let phasors = crate::phasor::phasors(shapes);
            // The largest group of one frequency (the first on a tie).
            let mut group: Vec<usize> = Vec::new();
            for (_, p) in &phasors {
                let g: Vec<usize> = phasors
                    .iter()
                    .filter(|(_, q)| q.same_frequency(p))
                    .map(|(j, _)| *j)
                    .collect();
                if g.len() > group.len() {
                    group = g;
                }
            }
            if group.len() >= 3 {
                out.push(Suggestion::Phasors(group.clone()));
                out.push(Suggestion::PhasorTransfer(group[0], group[1]));
            } else if group.len() == 2 {
                out.push(Suggestion::PhasorTransfer(group[0], group[1]));
                out.push(Suggestion::Phasors(group));
            } else {
                // An input and its response (not two sines of different frequencies): H = Y/X as a Bode plot.
                let periodic = |i: usize| phasors.iter().any(|(j, _)| *j == i);
                if let Some(t) = options.iter().copied().find(|t| {
                    matches!(t, Transform::TransferBode { input, output }
                        if !(periodic(*input) && periodic(*output)) && bode_operands(shapes[*input],shapes[*output]))
                }) {
                    out.push(Suggestion::Transform(t));
                }
                if shapes.len() == 1 && phasors.first().is_some_and(|(_, p)| p.exact) {
                    out.push(Suggestion::Phasors(vec![0]));
                }
                offer(Transform::Spectrum, &mut out);
                if let [one] = shapes {
                    if crate::solution::has_laplace(one) {
                        out.push(Suggestion::Laplace(0));
                    }
                }
            }
        }
        Kind::Sequence => {
            let finite = |s: &crate::model::Shape| crate::solution::z_plane(s, "x").is_some();
            match shapes {
                [a, b, ..] if finite(a) && finite(b) => {
                    out.push(Suggestion::Convolve(0, 1));
                    out.push(Suggestion::System(0, 1));
                }
                [a] if finite(a) => out.push(Suggestion::ZTransform(0)),
                _ => {}
            }
            offer(Transform::Spectrum, &mut out);
        }
        Kind::Spectrum | Kind::SpectrumFree | Kind::SpectrumNorm => {
            offer(Transform::Inverse, &mut out)
        }
        Kind::Complex => {
            offer(Transform::SBode, &mut out);
            offer(Transform::SStep, &mut out);
        }
        Kind::ZPlane => {
            offer(Transform::ZBode, &mut out);
            offer(Transform::ImpulseResponse, &mut out);
        }
        Kind::BodeMagnitude | Kind::BodePhase | Kind::Phasor => {}
    }
    out.truncate(2);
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
    // Numbers written by hand at drawn ticks stay the chart's numbers (`hide_x_nums` of hand-drawn axes).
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

/// The x axis for a drawn periodic wave (user feedback 2026-12-18: when a drawn sine becomes a coordinate system,
/// ask whether it is y(x) or a time signal, and on which time scale).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaveAxis {
    /// The angle ωt (or x) in multiples of π: one period is 2π, ticks every π/2. The usual axis for phase shifts.
    Angle,
    /// t in milliseconds, one period 20 ms (50 Hz mains).
    Mains,
    /// t in seconds, one period 1 s.
    Seconds,
    /// As drawn: one period is two units.
    Plain,
    /// k of a sequence, eight samples per period.
    Samples,
}

/// One way to read a sketch as a chart: a tile of the offer after drawing (user feedback 2026-12-22: one tap on a
/// picture of the result instead of two questions).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reading {
    pub kind: Kind,
    /// The x axis of a drawn periodic wave.
    pub axis: Option<WaveAxis>,
    /// Numbers at the axes and the formula beside the chart; else bare axes for a sketch.
    pub numbers: bool,
}

impl Reading {
    pub const fn new(kind: Kind, axis: Option<WaveAxis>) -> Self {
        Reading {
            kind,
            axis,
            numbers: true,
        }
    }

    const fn bare(axis: Option<WaveAxis>) -> Self {
        Reading {
            kind: Kind::Time,
            axis,
            numbers: false,
        }
    }

    /// The tiles for a drawn wave.
    pub const WAVE: [Reading; 6] = [
        Reading::new(Kind::Time, Some(WaveAxis::Seconds)),
        Reading::new(Kind::Time, Some(WaveAxis::Angle)),
        Reading::new(Kind::Time, Some(WaveAxis::Mains)),
        Reading::new(Kind::Function, Some(WaveAxis::Angle)),
        Reading::new(Kind::Sequence, Some(WaveAxis::Samples)),
        Reading::bare(Some(WaveAxis::Plain)),
    ];

    /// The tiles for every other sketch (drawn axes, a pulse).
    pub const SKETCH: [Reading; 6] = [
        Reading::new(Kind::Time, None),
        Reading::new(Kind::Function, None),
        Reading::new(Kind::Sequence, None),
        Reading::new(Kind::Spectrum, None),
        Reading::new(Kind::SpectrumNorm, None),
        Reading::bare(None),
    ];

    /// Caption of its tile (German).
    pub fn label(self) -> &'static str {
        match (self.kind, self.axis) {
            _ if !self.numbers => "ohne Zahlen",
            (_, Some(WaveAxis::Seconds)) => "Sekunden",
            (Kind::Time, Some(WaveAxis::Angle)) => "Winkel in π",
            (_, Some(WaveAxis::Mains)) => "Netz 50 Hz",
            (Kind::Function, _) => "Funktion f(x)",
            (Kind::Sequence, _) => "Folge x[k]",
            (Kind::Spectrum, _) => "Spektrum X(f)",
            (Kind::SpectrumNorm, _) => "Spektrum X(Ω)",
            _ => "Zeit x(t)",
        }
    }

    /// What it gives (German), its tooltip.
    pub fn hint(self) -> &'static str {
        match self.axis {
            _ if !self.numbers => "Nur die Achsen, ohne Zahlen und Formel",
            Some(axis) => axis.hint(self.kind),
            None => self.kind.hint(),
        }
    }

    /// The numbers under one and two periods of the wave on its tile.
    pub fn ticks(self) -> [&'static str; 2] {
        match self.axis {
            _ if !self.numbers => ["", ""],
            Some(WaveAxis::Seconds) => ["1", "2"],
            Some(WaveAxis::Mains) => ["20", "40"],
            Some(WaveAxis::Samples) => ["8", "16"],
            Some(WaveAxis::Angle) => ["2π", "4π"],
            _ => ["2", "4"],
        }
    }

    /// Leaves out the numbers and the formula, when chosen.
    pub fn dress(self, spec: &mut Spec) {
        if !self.numbers {
            spec.hide_x_nums = true;
            spec.hide_y_nums = true;
            spec.formulas = false;
        }
    }
}

/// The rule of a sampled sine over k (`1,5·sin(π/4·(k−2))`), as one would type it for a sequence.
pub fn sine_rule(sig: &Signal) -> Option<String> {
    let period = sig.period.filter(|p| *p > 1e-9)?;
    let height = signal::format_value(sig.height);
    let factor = match height.as_str() {
        "1" => String::new(),
        "−1" | "-1" => "−".into(),
        _ => format!("{height}·"),
    };
    let base = signal::format_value(sig.base);
    let base = match base.strip_prefix(['−', '-']) {
        Some(v) => format!(" − {v}"),
        None if base == "0" => String::new(),
        None => format!(" + {base}"),
    };
    let omega = crate::diagram::format_pi(TAU / period, FRAC_PI_2);
    let shift = signal::format_value(sig.t0);
    let k = match shift.strip_prefix(['−', '-']) {
        _ if shift == "0" => "k".to_string(),
        Some(v) => format!("(k + {v})"),
        None => format!("(k − {shift})"),
    };
    Some(format!("{factor}sin({omega}·{k}){base}"))
}

impl WaveAxis {
    /// Choices for a time signal x(t), the most used first.
    pub const TIME: [WaveAxis; 4] = [
        WaveAxis::Angle,
        WaveAxis::Mains,
        WaveAxis::Seconds,
        WaveAxis::Plain,
    ];
    /// Choices for a function y(x).
    pub const FUNCTION: [WaveAxis; 2] = [WaveAxis::Angle, WaveAxis::Plain];

    /// The choices for a kind (empty: the kind asks nothing more).
    pub fn choices(kind: Kind) -> &'static [WaveAxis] {
        match kind {
            Kind::Time => &Self::TIME,
            Kind::Function => &Self::FUNCTION,
            _ => &[],
        }
    }

    /// Short name on its chip (German).
    pub fn label(self, kind: Kind) -> &'static str {
        match self {
            WaveAxis::Angle if kind == Kind::Function => "x in π",
            WaveAxis::Angle => "ωt in π",
            WaveAxis::Mains => "t in ms · 50 Hz",
            WaveAxis::Seconds => "t in s · T = 1 s",
            WaveAxis::Plain => "ohne Einheit",
            WaveAxis::Samples => "k = 0, 1, 2 …",
        }
    }

    /// What it gives (German).
    pub fn hint(self, kind: Kind) -> &'static str {
        match self {
            WaveAxis::Angle if kind == Kind::Function => {
                "y = sin(x): Periode 2π, Achse 0, π/2, π …"
            }
            WaveAxis::Angle => "Periode 2π, Achse 0, π/2, π … – gut für Phasenverschiebungen",
            WaveAxis::Mains => "Periode 20 ms (Netz, 50 Hz), Achse t/ms",
            WaveAxis::Seconds => "Periode 1 s, Achse t/s",
            WaveAxis::Plain => "Periode 2, Achse ohne Einheit",
            WaveAxis::Samples => "Abgetastet: 8 Werte pro Periode, Achse k",
        }
    }

    /// One period in the new axis units, and the tick step.
    fn period_and_step(self) -> (f64, f64) {
        match self {
            WaveAxis::Angle => (2.0 * PI, FRAC_PI_2),
            WaveAxis::Mains => (20.0, 5.0),
            WaveAxis::Seconds => (1.0, 0.25),
            WaveAxis::Plain => (2.0, 0.5),
            WaveAxis::Samples => (8.0, 2.0),
        }
    }

    /// The x axis name for a kind.
    fn x_name(self, kind: Kind) -> &'static str {
        match (self, kind) {
            (_, Kind::Function) => "x",
            (WaveAxis::Angle, _) => "ωt",
            (WaveAxis::Mains, _) => "t/ms",
            (WaveAxis::Seconds, _) => "t/s",
            (WaveAxis::Plain, _) => "t",
            (WaveAxis::Samples, _) => "k",
        }
    }
}

/// The chart and signal of a drawn periodic wave on the chosen x axis (`WaveAxis`): the axis is stretched so one
/// period becomes the axis' period, starts and ends on whole ticks and gets the matching names; on the angle axis the
/// phase snaps to 15°. `Plain` keeps the drawn numbers. `width` is the length of the axis in page points: the ticks
/// stand far enough apart for their numbers. Returns the new spec and signal.
pub fn wave_axis(
    spec: &Spec,
    sig: Signal,
    kind: Kind,
    axis: WaveAxis,
    width: f64,
) -> (Spec, Signal) {
    let (mut next, scale) = offer_spec(spec, kind);
    let sig = scaled(sig, scale);
    let Some(period) = sig.period.filter(|p| *p > 0.0 && p.is_finite()) else {
        return (next, sig);
    };
    if axis == WaveAxis::Plain {
        return (next, sig);
    }
    let (target, step) = axis.period_and_step();
    let factor = target / period;
    next.x = Axis {
        min: (next.x.min * factor / step + 1e-6).floor() * step,
        max: (next.x.max * factor / step - 1e-6).ceil() * step,
        step,
    };
    next.x_pi = axis == WaveAxis::Angle;
    let length = (next.x.max - next.x.min).max(1e-9);
    let room = next.label_size * 2.8;
    while next.x.step * width / length < room && next.x.step < length / 2.0 {
        next.x.step *= 2.0;
    }
    next.x_name = axis.x_name(kind).into();
    let mut sig = scaled(sig, factor);
    if axis == WaveAxis::Angle {
        let snap = target / 24.0;
        sig.t0 = ((sig.t0 / snap).round() * snap).rem_euclid(target);
    } else if axis == WaveAxis::Samples {
        sig.t0 = sig.t0.round().rem_euclid(target);
    }
    (next, sig)
}

/// The parts of an axis name with a unit: the symbol, how the unit is attached (`/`, ` in `, ` [`) and the unit
/// (`t/ms` → `("t", "/", "ms")`). `None` without a unit.
fn unit_parts(name: &str) -> Option<(&str, &str, &str)> {
    let name = name.trim();
    if let Some(open) = name.find('[') {
        let unit = name[open + 1..].strip_suffix(']')?;
        return Some((name[..open].trim_end(), " [", unit.trim()));
    }
    for sep in [" in ", "/"] {
        if let Some(at) = name.find(sep) {
            let (symbol, unit) = (name[..at].trim(), name[at + sep.len()..].trim());
            if !symbol.is_empty() && !unit.is_empty() {
                return Some((symbol, sep, unit));
            }
        }
    }
    None
}

fn with_unit(symbol: &str, sep: &str, unit: &str) -> String {
    match sep {
        " [" => format!("{symbol} [{unit}]"),
        " in " => format!("{symbol} in {unit}"),
        _ if unit.contains('/') => format!("{symbol}/({unit})"),
        _ => format!("{symbol}/{unit}"),
    }
}

/// Time units and the frequency units that belong to them (a period of 1 ms is 1 kHz).
const UNITS: [(&str, &str); 6] = [
    ("s", "Hz"),
    ("ms", "kHz"),
    ("µs", "MHz"),
    ("μs", "MHz"),
    ("us", "MHz"),
    ("ns", "GHz"),
];

/// Units through the transforms (user wish 2026-12-18): the name of the frequency axis of a spectrum made from a time
/// axis called `time` (`t/ms` → `f/kHz`, `t in s` → `f in Hz`, `t [µs]` → `f [MHz]`); `angular` gives the axis of ω
/// (`ω/(1/ms)`). `None` when the time axis names no unit of time.
pub fn frequency_name(time: &str, angular: bool) -> Option<String> {
    let (symbol, sep, unit) = unit_parts(time)?;
    if symbol != "t" {
        return None;
    }
    let (_, hz) = UNITS.iter().find(|(t, _)| *t == unit)?;
    Some(if angular {
        let unit = if unit == "us" || unit == "μs" {
            "µs"
        } else {
            unit
        };
        with_unit("ω", sep, &format!("1/{unit}"))
    } else {
        with_unit("f", sep, hz)
    })
}

/// The unit of time of a time axis (`t/ms` → `ms`), to write after a time read off the chart.
pub fn time_unit(name: &str) -> Option<&'static str> {
    let (symbol, _, unit) = unit_parts(name)?;
    if symbol != "t" {
        return None;
    }
    UNITS.iter().find(|(t, _)| *t == unit).map(|(t, _)| *t)
}

/// A time axis: `t`, or `t` with a unit of time (`t/ms`, `t in s`), so the chart reads as a signal over time.
pub fn is_time_axis(name: &str) -> bool {
    name == "t" || frequency_name(name, false).is_some()
}

/// A frequency axis with a unit (`f/kHz`, `ω/(1/ms)`), as the transforms write it.
pub fn is_frequency_axis(name: &str) -> bool {
    time_name(name).is_some() || unit_parts(name).is_some_and(|(symbol, _, _)| symbol == "ω")
}

/// The other way: the time axis of a signal made from a spectrum whose axis is called `frequency` (`f/kHz` → `t/ms`).
pub fn time_name(frequency: &str) -> Option<String> {
    let (symbol, sep, unit) = unit_parts(frequency)?;
    if symbol != "f" {
        return None;
    }
    let (t, _) = UNITS.iter().find(|(_, hz)| *hz == unit)?;
    Some(with_unit("t", sep, t))
}

/// The axis read anew after a tick number was typed over (user principle 2026-12-18, "no pop-ups"): the tick that
/// read `old` reads `new`, and every number of that axis (range, step, symbolic marks) is multiplied by the same
/// factor, as if other numbers were written at the same ticks. The drawing does not move. Returns the spec and the
/// factor, or why not (in German, for a toast).
pub fn relabel_axis(spec: &Spec, x: bool, old: f64, new: f64) -> Result<(Spec, f64), &'static str> {
    if !new.is_finite() || new == 0.0 || old == 0.0 {
        return Err("Die Null bleibt an ihrem Platz – andere Zahl antippen");
    }
    let factor = new / old;
    if factor <= 0.0 {
        return Err("Das Vorzeichen bleibt – für die Richtung die Achse ziehen");
    }
    let mut next = spec.clone();
    let axis = if x { &mut next.x } else { &mut next.y };
    *axis = Axis {
        min: axis.min * factor,
        max: axis.max * factor,
        step: axis.step * factor,
    };
    if x {
        for mark in &mut next.x_marks {
            mark.0 *= factor;
        }
        // A π axis stays one while its step is still a simple part of π.
        let quarters = next.x.step / FRAC_PI_2 * 2.0;
        next.x_pi = next.x_pi && (quarters - quarters.round()).abs() < 1e-6;
    }
    Ok((next, factor))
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

    fn sine(amp: f64, t0: f64, period: f64, id: &str) -> crate::model::Shape {
        let chart = crate::signal::tests::chart();
        let axes = Axes::of(&chart).unwrap();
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
        .shape(&axes, id.into(), "BALLPOINT", 0, 2.0)
    }

    #[test]
    fn suggestions_follow_what_is_in_the_chart() {
        let spec = Spec::signal();
        let (a, b, c) = (
            sine(1.0, 0.0, 2.0, "a"),
            sine(0.5, 0.25, 2.0, "b"),
            sine(1.0, 0.5, 2.0, "c"),
        );
        // Two sines of one frequency: H(jω) first, then the phasors.
        assert_eq!(
            suggest(&spec, &[&a, &b]),
            vec![
                Suggestion::PhasorTransfer(0, 1),
                Suggestion::Phasors(vec![0, 1])
            ]
        );
        // Three: all phasors with their shifts first.
        assert_eq!(
            suggest(&spec, &[&a, &b, &c])[0],
            Suggestion::Phasors(vec![0, 1, 2])
        );
        // One sine: its phasor and its spectrum.
        assert_eq!(
            suggest(&spec, &[&a]),
            vec![
                Suggestion::Phasors(vec![0]),
                Suggestion::Transform(Transform::Spectrum)
            ]
        );
        // Two sines of different frequencies: no H = Y/X between them, only the spectrum.
        let d = sine(1.0, 0.0, 3.0, "d");
        assert_eq!(
            suggest(&spec, &[&a, &d]),
            vec![Suggestion::Transform(Transform::Spectrum)]
        );
        // A pulse and a sine: input and response.
        let chart = crate::signal::tests::chart();
        let axes = Axes::of(&chart).unwrap();
        let pulse = Signal::new(Form::Rect, 1.0, 1.0).shape(&axes, "p".into(), "BALLPOINT", 0, 2.0);
        assert_eq!(
            suggest(&spec, &[&pulse, &d])[0],
            Suggestion::Transform(Transform::TransferBode {
                input: 0,
                output: 1
            })
        );
        assert!(!bode_operands(&d, &a));
        assert!(!bode_operands(&d, &pulse));
        assert!(bode_operands(&pulse, &d));
        // An s-plane with a pole: Bode and step response; a Bode chart: nothing.
        let mut s_plane = Kind::Complex.spec();
        s_plane.poles = vec![[-1.0, 0.0]];
        assert_eq!(
            suggest(&s_plane, &[]),
            vec![
                Suggestion::Transform(Transform::SBode),
                Suggestion::Transform(Transform::SStep)
            ]
        );
        assert!(suggest(&Kind::BodeMagnitude.spec(), &[]).is_empty());
    }

    #[test]
    fn a_drawn_wave_gets_the_chosen_time_axis() {
        let spec = Spec::signal();
        // One period was drawn as 2 units, starting a quarter period late.
        let sig = Signal {
            form: Form::Sine,
            t0: 0.52,
            width: 2.0,
            height: 1.0,
            base: 0.0,
            period: Some(2.0),
            from: None,
            to: None,
        };
        let (angle, s) = wave_axis(&spec, sig, Kind::Time, WaveAxis::Angle, 400.);
        assert!(angle.x_pi && angle.x_name == "ωt");
        assert!((s.period.unwrap() - 2.0 * PI).abs() < 1e-12);
        assert!((angle.x.step - FRAC_PI_2).abs() < 1e-12);
        // Starts on a whole tick, and the phase snapped to 15°: 0.52 of 2 → 93.6° → 90° = π/2.
        assert!((angle.x.min / FRAC_PI_2 - (angle.x.min / FRAC_PI_2).round()).abs() < 1e-9);
        assert!((s.t0 - FRAC_PI_2).abs() < 1e-9, "{}", s.t0);
        assert_eq!(
            Kind::of(&angle),
            Kind::Time,
            "a π axis over ωt is still a time signal"
        );
        let (mains, s) = wave_axis(&spec, sig, Kind::Time, WaveAxis::Mains, 400.);
        assert_eq!((mains.x_name.as_str(), mains.x.step), ("t/ms", 5.0));
        assert!((s.period.unwrap() - 20.0).abs() < 1e-9);
        assert_eq!(Kind::of(&mains), Kind::Time);
        let (f, s) = wave_axis(&spec, sig, Kind::Function, WaveAxis::Angle, 400.);
        assert!(f.x_pi && f.x_name == "x" && f.y_name == "y");
        assert_eq!(
            Kind::of(&f),
            Kind::Function,
            "y = sin(x) with x in π is a function"
        );
        assert!((s.period.unwrap() - 2.0 * PI).abs() < 1e-12);
        let (plain, s) = wave_axis(&spec, sig, Kind::Time, WaveAxis::Plain, 400.);
        assert_eq!((plain.x, s), (spec.x, sig));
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

    /// A typed tick number relabels its axis by one factor; zero and a change of sign are refused with a reason.
    #[test]
    fn units_go_through_the_transforms() {
        assert_eq!(frequency_name("t/ms", false).as_deref(), Some("f/kHz"));
        assert_eq!(frequency_name("t in s", false).as_deref(), Some("f in Hz"));
        assert_eq!(frequency_name("t [us]", false).as_deref(), Some("f [MHz]"));
        assert_eq!(frequency_name("t/ms", true).as_deref(), Some("ω/(1/ms)"));
        assert_eq!(frequency_name("t", false), None);
        assert_eq!(frequency_name("x/m", false), None);
        assert_eq!(time_name("f/kHz").as_deref(), Some("t/ms"));
        assert_eq!(time_name("f").as_deref(), None);
        assert_eq!(time_unit("t/ms"), Some("ms"));
        assert_eq!(time_unit("t"), None);
        // A spectrum made from a chart in ms is in kHz.
        let mut chart = crate::signal::tests::chart();
        let mut spec = Spec::from_map(&chart.s);
        spec.x_name = "t/ms".into();
        spec.write_into(&mut chart.s);
        let axes = crate::signal::Axes::of(&chart).unwrap();
        let sig = Signal {
            form: Form::Rect,
            t0: 0.0,
            width: 2.0,
            height: 1.0,
            base: 0.0,
            period: None,
            from: None,
            to: None,
        };
        let shape = sig.shape(&axes, "s".into(), "BALLPOINT", 1, 2.0);
        let res = crate::signal_transform::time_to_spectrum(&[&shape], &axes).unwrap();
        assert_eq!(res.spec.x_name, "f/kHz");
    }

    #[test]
    fn a_relabeled_tick_scales_its_axis() {
        let spec = Spec::signal();
        let (next, factor) = relabel_axis(&spec, true, 2.0, 20.0).unwrap();
        assert_eq!(factor, 10.0);
        assert_eq!((next.x.min, next.x.max, next.x.step), (-10.0, 60.0, 10.0));
        assert_eq!(next.y, spec.y);
        assert!(relabel_axis(&spec, true, 0.0, 1.0).is_err());
        assert!(relabel_axis(&spec, false, 1.0, -1.0).is_err());
        // A π axis stays one for π/2 steps, not for 0.3.
        let mut pi = spec.clone();
        pi.x = Axis {
            min: -FRAC_PI_2,
            max: 2.0 * PI,
            step: FRAC_PI_2,
        };
        pi.x_pi = true;
        assert!(relabel_axis(&pi, true, PI, 2.0 * PI).unwrap().0.x_pi);
        assert!(!relabel_axis(&pi, true, PI, 0.6).unwrap().0.x_pi);
    }
}
