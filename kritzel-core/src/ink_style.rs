//! Pen effects (user request, 2026-11-11, numbers after `stift-prototyp.html`): ink flow for the fountain pen, grain
//! for the pencil. Plus the shape of the further pens (2026-11-16): brush with attack and taper, calligraphy nib
//! with width by writing direction, colored pencil with strong grain, and true ballpoint (`REAL_BALLPOINT`) with
//! crisp pressure feel, tapered entry/exit and light-pressure/high-speed micro-skips. For them this is not an add-on
//! but the pen itself: they also apply with the setting "Stifteffekte: Aus" (pen effects: off).
//!
//! Pure functions without egui and GPU. An effect may only arise from position, pressure, point spacing (≈ speed) and
//! the stroke seed, because the format only stores x, y and pressure. The computation is causal (point `i`
//! only knows the points before it): the running stroke and the finished stroke give the same values for the same raw
//! points, so the stroke does not jump on lift-off. The only exception is the ink dot at the end of a fountain pen
//! stroke (`with_total`, can be switched off with `set_end_dot`). Noise comes from a hash, never from randomness.
//!
//! The file format stays unchanged; the legacy Android app simply shows the smooth stroke.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

/// Strength of the effects (setting `inkStyle`): off ("Aus") = 0, subtle ("Dezent") = 1, strong ("Kräftig") = 1.8.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StyleLevel {
    Off,
    #[default]
    Subtle,
    Strong,
}

impl StyleLevel {
    pub fn from_setting(value: &str) -> Self {
        match value {
            "off" => Self::Off,
            "strong" => Self::Strong,
            _ => Self::Subtle,
        }
    }
    pub fn setting(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Subtle => "subtle",
            Self::Strong => "strong",
        }
    }
    fn gain(self) -> f32 {
        match self {
            Self::Off => 0.0,
            Self::Subtle => 1.0,
            Self::Strong => 1.8,
        }
    }
}

static LEVEL: AtomicU8 = AtomicU8::new(1);
static END_DOT: AtomicBool = AtomicBool::new(true);

/// Level for all new strokes; the host sets it when loading the settings.
pub fn set_level(level: StyleLevel) {
    LEVEL.store(level as u8, Ordering::Relaxed);
}

pub fn level() -> StyleLevel {
    match LEVEL.load(Ordering::Relaxed) {
        0 => StyleLevel::Off,
        2 => StyleLevel::Strong,
        _ => StyleLevel::Subtle,
    }
}

/// Fountain pen: ink dot at the stroke end too (setting `inkEndDot`). The running stroke does not know its end; the
/// dot therefore only appears on lift-off, on the last three points.
pub fn set_end_dot(on: bool) {
    END_DOT.store(on, Ordering::Relaxed);
}

pub fn end_dot() -> bool {
    END_DOT.load(Ordering::Relaxed)
}

/// Effect on a raw point: factor for the radius and opacity of the two edges (1 = full).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shade {
    pub radius: f32,
    pub alpha_left: f32,
    pub alpha_right: f32,
}

impl Shade {
    pub const PLAIN: Self = Self {
        radius: 1.0,
        alpha_left: 1.0,
        alpha_right: 1.0,
    };
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Plain,
    Fountain,
    Pencil,
    Brush,
    Calligraphy,
    Crayon,
    RealBallpoint,
}

impl Kind {
    fn of(pen: &str) -> Self {
        match pen {
            "FOUNTAIN" => Self::Fountain,
            "PENCIL" => Self::Pencil,
            "BRUSH" => Self::Brush,
            "CALLIGRAPHY" => Self::Calligraphy,
            "CRAYON" => Self::Crayon,
            "REAL_BALLPOINT" => Self::RealBallpoint,
            _ => Self::Plain,
        }
    }
    fn pen(self) -> &'static str {
        match self {
            Self::Plain => "BALLPOINT",
            Self::Fountain => "FOUNTAIN",
            Self::Pencil => "PENCIL",
            Self::Brush => "BRUSH",
            Self::Calligraphy => "CALLIGRAPHY",
            Self::Crayon => "CRAYON",
            Self::RealBallpoint => "REAL_BALLPOINT",
        }
    }
    /// Pens whose shape belongs to the pen and cannot be switched off.
    fn always(self) -> bool {
        matches!(
            self,
            Self::Brush | Self::Calligraphy | Self::Crayon | Self::RealBallpoint
        )
    }
}

/// State of a stroke. Feed it with the same raw points in the same order.
#[derive(Clone)]
pub struct StrokeStyle {
    kind: Kind,
    gain: f32,
    seed: u32,
    index: u32,
    last: Option<(f32, f32)>,
    /// The last three gaps, the sum of all gaps and the arc length in page points.
    steps: [f32; 3],
    sum: f32,
    arc: f32,
    /// Smoothed writing direction (vector) for the broad nib.
    dir: (f32, f32),
    /// Smoothed pressure: the pen delivers points less than one page point apart, and noisy
    /// pressure otherwise causes choppy width jumps in the handwriting (bug list 2026-11-12).
    pressure: f32,
    /// Number of points if already fixed (finished stroke): then the last three points of the
    /// fountain pen get an ink dot.
    total: Option<u32>,
}

/// Seed from the first point in page points (independent of zoom and screen).
pub fn seed_of(x: f64, y: f64) -> u32 {
    mix(mix(0x9e37_79b9, (x as f32).to_bits()), (y as f32).to_bits())
}

fn mix(a: u32, b: u32) -> u32 {
    let mut h = a ^ b.wrapping_mul(0x85eb_ca6b);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297a_2d39);
    h ^ (h >> 15)
}

/// Gleichverteilt in 0 … 1.
fn unit(seed: u32, cell: i64) -> f32 {
    (mix(mix(seed, cell as u32), (cell >> 32) as u32) >> 8) as f32 / (1u32 << 24) as f32
}

/// Smooth value noise 0 … 1 along the arc length `s` (page points), correlation length `k`.
fn value_noise(s: f32, seed: u32, k: f32) -> f32 {
    let x = s / k;
    let cell = x.floor();
    let f = x - cell;
    let f = f * f * (3.0 - 2.0 * f);
    let a = unit(seed, cell as i64);
    let b = unit(seed, cell as i64 + 1);
    a * (1.0 - f) + b * f
}

/// Strength of the broad nib: at "Dezent" (subtle) the width varies by ±16 % depending on the writing direction.
const CALLIGRAPHY: f32 = 0.16;
/// Distance in page points over which the pressure is smoothed.
const PRESSURE_LENGTH: f32 = 5.0;
/// Length of the pencil stripes in page points (prototype: about 5 center line points, around 8 px).
const STRIPE_LENGTH: f32 = 8.0;
/// Brush: distance in page points over which the stroke grows to its width after touchdown.
const BRUSH_START: f32 = 4.0;
/// Brush: number of last points over which the finished stroke tapers.
const BRUSH_TAIL: u32 = 5;
/// Calligraphy nib: angle of the nib edge against the horizontal (from bottom left to top right).
const NIB_ANGLE: f32 = 40.0;
/// Colored pencil: shorter stripes than the pencil (coarser grain) and the highest opacity.
const CRAYON_STRIPE: f32 = 5.0;
const CRAYON_ALPHA: f32 = 0.9;
/// True ballpoint: short pressure smoothing for crisp nib feel, entry/exit tapers, and organic multi-scale grain.
const REAL_BALLPOINT_PRESSURE_LENGTH: f32 = 1.6;
const REAL_BALLPOINT_START: f32 = 3.2;
const REAL_BALLPOINT_TAIL: u32 = 5;
const REAL_BALLPOINT_SKIP_FAST_SCALE: f32 = 2.4;
const REAL_BALLPOINT_SKIP_MID_SCALE: f32 = 6.7;
const REAL_BALLPOINT_ENV_SCALE: f32 = 15.5;
const REAL_BALLPOINT_EDGE_SCALE: f32 = 4.5;

impl StrokeStyle {
    /// `None` if there is nothing to do for this pen kind or level (then the stroke stays unchanged).
    pub fn new(pen: &str, level: StyleLevel, seed: u32) -> Option<Self> {
        let kind = Kind::of(pen);
        (kind != Kind::Plain && (level != StyleLevel::Off || kind.always())).then_some(Self {
            kind,
            // With "Aus" (off) the further pens keep their shape at the "Dezent" (subtle) strength.
            gain: if level == StyleLevel::Off {
                1.0
            } else {
                level.gain()
            },
            seed,
            index: 0,
            last: None,
            steps: [0.0; 3],
            sum: 0.0,
            arc: 0.0,
            dir: (0.0, 0.0),
            pressure: -1.0,
            total: None,
        })
    }

    /// Finished stroke with `count` points: the fountain pen also gets an ink dot at the end.
    pub fn with_total(mut self, count: usize) -> Self {
        self.total = Some(count as u32);
        self
    }

    /// Next raw point (page points, pressure 0 … 1).
    pub fn next(&mut self, x: f32, y: f32, pressure: f32) -> Shade {
        let i = self.index;
        self.index += 1;
        let mut step = 0.0;
        if let Some((px, py)) = self.last {
            step = (x - px).hypot(y - py);
            self.steps = [self.steps[1], self.steps[2], step];
            self.sum += step;
            self.arc += step;
            if step > 0.05 {
                // Direction weighted by step length, so jitter on small steps does not turn it.
                let (nx, ny) = ((x - px) / step, (y - py) / step);
                let keep = 0.65;
                self.dir = (
                    keep * self.dir.0 + (1.0 - keep) * nx,
                    keep * self.dir.1 + (1.0 - keep) * ny,
                );
            }
        }
        self.last = Some((x, y));
        let p = pressure.clamp(0.0, 1.0);
        let g = self.gain;
        let pressure_length = if self.kind == Kind::RealBallpoint {
            REAL_BALLPOINT_PRESSURE_LENGTH
        } else {
            PRESSURE_LENGTH
        };
        self.pressure = if self.pressure < 0.0 {
            p
        } else {
            self.pressure + (1.0 - (-step / pressure_length).exp()) * (p - self.pressure)
        };
        let pen = self.kind.pen();
        // Width from the smoothed instead of the raw pressure (ratio to the width the host already computes).
        let smooth = crate::ink_geometry::width_factor(pen, self.pressure)
            / crate::ink_geometry::width_factor(pen, p).max(0.05);
        match self.kind {
            Kind::Plain => Shade::PLAIN,
            Kind::Fountain => {
                // v = average gap of the last three steps against the average of the stroke so far.
                // The average grows with the stroke (the running stroke does not know its end); up to the
                // fourth point there is no flow.
                let flow = if i >= 3 && self.sum > 1e-6 {
                    let v = (self.steps.iter().sum::<f32>() / 3.0) / (self.sum / i as f32);
                    (1.0 - v).clamp(-1.0, 1.0)
                } else {
                    0.0
                };
                let mut radius = 1.0 + (if flow > 0.0 { 0.12 } else { 0.10 }) * flow * g;
                // Slightly calligraphic (user request, 2026-11-12): an oblique broad nib (edge from bottom left to
                // top right) writes broad across the edge and slim along the edge. The stroke stays fully
                // opaque, only the width follows the direction.
                let len = self.dir.0.hypot(self.dir.1);
                if len > 0.2 {
                    let (dx, dy) = (self.dir.0 / len, self.dir.1 / len);
                    // The nib edge points to (1, -1): cross product = sine of the angle to the edge.
                    let across = ((-dx - dy).abs() / std::f32::consts::SQRT_2).clamp(0.0, 1.0);
                    radius *= 1.0 + CALLIGRAPHY * g * (2.0 * across - 1.0);
                }
                let alpha = 1.0;
                // Ink dot: the first and (for the finished stroke) last three points.
                let end = match self.total {
                    Some(n) if end_dot() => (n - 1).saturating_sub(i),
                    _ => u32::MAX,
                };
                let e = i.min(end);
                if e < 3 {
                    radius *= 1.0 + 0.15 * g * (1.0 - e as f32 / 3.0);
                }
                Shade {
                    radius: (radius * smooth).clamp(0.5, 2.0),
                    alpha_left: alpha,
                    alpha_right: alpha,
                }
            }
            Kind::Brush => {
                // Attack: the hair tip touches down thin and opens up over the first page points.
                let start = (self.arc / BRUSH_START).clamp(0.0, 1.0);
                let mut radius = 0.3 + 0.7 * start * start * (3.0 - 2.0 * start);
                // Fast strokes become slimmer, slow ones fuller (like the fountain pen's ink flow, somewhat stronger).
                if i >= 3 && self.sum > 1e-6 {
                    let v = (self.steps.iter().sum::<f32>() / 3.0) / (self.sum / i as f32);
                    radius *= 1.0 + 0.16 * (1.0 - v).clamp(-1.0, 1.0);
                }
                // Taper: only the finished stroke knows it; it appears on lift-off like the fountain pen's ink dot.
                if let Some(n) = self.total {
                    let end = (n - 1).saturating_sub(i);
                    if end < BRUSH_TAIL {
                        radius *= 0.25 + 0.75 * end as f32 / BRUSH_TAIL as f32;
                    }
                }
                Shade {
                    radius: (radius * smooth).clamp(0.1, 2.0),
                    alpha_left: 1.0,
                    alpha_right: 1.0,
                }
            }
            Kind::Calligraphy => {
                // Broad nib: full width across the nib edge, a quarter of it along the edge.
                let len = self.dir.0.hypot(self.dir.1);
                let across = if len > 0.2 {
                    let (dx, dy) = (self.dir.0 / len, self.dir.1 / len);
                    let (sin, cos) = NIB_ANGLE.to_radians().sin_cos();
                    // The edge points to (cos, −sin) (y down): cross product = sine of the angle to the edge.
                    (dx * sin + dy * cos).abs().clamp(0.0, 1.0)
                } else {
                    // Before the first direction (dot, touchdown): medium width.
                    0.5
                };
                Shade {
                    radius: ((0.25 + 0.75 * across) * smooth).clamp(0.2, 2.0),
                    alpha_left: 1.0,
                    alpha_right: 1.0,
                }
            }
            Kind::Crayon => {
                // Like the pencil, but coarser and never fully opaque: wax lets the paper show through.
                let amt = 0.45 * (1.0 - self.pressure) + 0.25;
                let side = |salt: u32| {
                    CRAYON_ALPHA
                        * (1.0 - g * amt * value_noise(self.arc, self.seed ^ salt, CRAYON_STRIPE))
                            .clamp(0.6, 1.0)
                };
                Shade {
                    radius: smooth.clamp(0.5, 2.0),
                    alpha_left: side(0x3333_3333),
                    alpha_right: side(0x5555_5555),
                }
            }
            Kind::Pencil => {
                // A separate noise sequence per side along the arc length: fine longitudinal stripes, stronger at light
                // pressure.
                let amt = 0.30 * (1.0 - self.pressure) + 0.10;
                let side = |salt: u32| {
                    (1.0 - g * amt * value_noise(self.arc, self.seed ^ salt, STRIPE_LENGTH) * 1.6)
                        .clamp(0.4, 1.0)
                };
                Shade {
                    radius: smooth.clamp(0.5, 2.0),
                    alpha_left: side(0x1111_1111),
                    alpha_right: side(0x7777_7777),
                }
            }
            Kind::RealBallpoint => {
                // Crisp entry taper (causal: identical while writing and after lift-off).
                let start = (self.arc / REAL_BALLPOINT_START).clamp(0.0, 1.0);
                let mut radius = 0.56 + 0.44 * start * start * (3.0 - 2.0 * start);
                // Subtle oil-paste speed response: fast strokes run slightly finer, slow ones fuller.
                if i >= 3 && self.sum > 1e-6 {
                    let v = (self.steps.iter().sum::<f32>() / 3.0) / (self.sum / i as f32);
                    radius *= 1.0 + 0.08 * (1.0 - v).clamp(-1.0, 1.0);
                }
                let fast = ((step - 2.2) / 4.0).clamp(0.0, 1.0);
                radius *= 1.0 - 0.10 * fast;
                // Crisp exit taper on lift-off (only for real strokes, leaving short dots intact).
                let mut lift_fade = 1.0f32;
                let mut exit_dryness = 0.0f32;
                if let Some(n) = self.total {
                    if n >= 6 {
                        let end = (n - 1).saturating_sub(i);
                        if end < REAL_BALLPOINT_TAIL {
                            let t = end as f32 / REAL_BALLPOINT_TAIL as f32;
                            radius *= 0.30 + 0.70 * t.powf(0.85);
                            // Ballpoint ink naturally feathers and thins slightly near stroke exits.
                            exit_dryness = 0.14 * (1.0 - t);
                            if end < 2 {
                                lift_fade = 0.72 + 0.28 * (end as f32 / 2.0);
                            }
                        }
                    }
                }
                // Pressure-sensitive paper bite and occasional organic micro-skips on very light / fast flicks
                // and stroke exits, while firm/normal writing remains crisp and legible.
                let light = (1.0 - self.pressure).clamp(0.0, 1.0);
                let very_light = ((0.55 - self.pressure) / 0.55).clamp(0.0, 1.0);
                let fast_skip = ((step - 2.6) / 4.2).clamp(0.0, 1.0);
                let skip_fast = value_noise(
                    self.arc,
                    self.seed ^ 0x4242_1337,
                    REAL_BALLPOINT_SKIP_FAST_SCALE,
                );
                let skip_mid = value_noise(
                    self.arc,
                    self.seed ^ 0x7331_CAFE,
                    REAL_BALLPOINT_SKIP_MID_SCALE,
                );
                let skip_env =
                    value_noise(self.arc, self.seed ^ 0x9191_7777, REAL_BALLPOINT_ENV_SCALE);
                // Multi-frequency modulation avoids periodic/artificial skip patterns while preserving tail reach.
                let skip_signal = (0.72 * skip_fast + 0.28 * skip_mid) * (0.74 + 0.26 * skip_env);
                // Fast firm strokes stay solid; dryness concentrates on light pressure, fast light flicks,
                // and stroke exits.
                let dryness = (0.30 * very_light * very_light
                    + 0.28 * fast_skip * (0.15 + 0.85 * light)
                    + 0.05 * (1.0 - start) * light
                    + exit_dryness)
                    * g.min(1.4);
                let threshold = (1.0 - dryness).clamp(0.50, 0.985);
                // Subtle pressure-dependent ink saturation & asymmetric edge tooth on paper.
                let ink_density = 0.86 + 0.132 * self.pressure.powf(0.65);
                let edge = |salt: u32| {
                    let n = value_noise(self.arc, self.seed ^ salt, REAL_BALLPOINT_EDGE_SCALE);
                    (ink_density - (0.025 + 0.08 * light * light) * n * g.min(1.4))
                        .clamp(0.72, 0.992)
                };
                let (mut alpha_left, mut alpha_right) = (edge(0x2121_4545), edge(0x6363_8787));
                if skip_signal > threshold {
                    let depth = ((skip_signal - threshold) / 0.14).clamp(0.0, 1.0);
                    if depth > 0.78 && light > 0.45 {
                        // Rare hairline micro-skip on genuinely light/fast strokes (softened, not stark black/white).
                        radius *= 0.74;
                        alpha_left *= 0.10;
                        alpha_right *= 0.14;
                    } else {
                        // Gentle dry-nib fade keeps handwriting natural and legible.
                        let keep = (1.0 - 0.85 * depth).clamp(0.32, 1.0);
                        radius *= 1.0 - 0.18 * depth;
                        alpha_left *= keep;
                        alpha_right *= keep;
                    }
                }
                alpha_left = (alpha_left * lift_fade).clamp(0.0, 0.992);
                alpha_right = (alpha_right * lift_fade).clamp(0.0, 0.995);
                // Keep `alpha_left != alpha_right` and `< 0.999` so `StrokeTessellator` chunks and the
                // finished stroke always choose the exact same vertex layout and outward half-caps.
                if (alpha_left - alpha_right).abs() < 1e-4 {
                    alpha_right = (alpha_left + 0.002).min(0.995);
                }
                Shade {
                    radius: (radius * smooth).clamp(0.18, 2.0),
                    alpha_left,
                    alpha_right,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(pen: &str, level: StyleLevel, step: f32) -> Vec<Shade> {
        let mut style = StrokeStyle::new(pen, level, seed_of(10.0, 20.0)).unwrap();
        (0..60)
            .map(|i| style.next(i as f32 * step, 0.0, 0.5))
            .collect()
    }

    /// Part E: brush, calligraphy nib and colored pencil keep their shape even with "Stifteffekte: Aus" (pen effects:
    /// off).
    #[test]
    fn the_new_pens_keep_their_shape_when_effects_are_off() {
        for pen in ["BRUSH", "CALLIGRAPHY", "CRAYON", "REAL_BALLPOINT"] {
            assert!(StrokeStyle::new(pen, StyleLevel::Off, 1).is_some(), "{pen}");
            let off = run(pen, StyleLevel::Off, 2.0);
            let subtle = run(pen, StyleLevel::Subtle, 2.0);
            assert_eq!(off, subtle, "{pen}: Aus zeichnet wie Dezent");
        }
    }

    #[test]
    fn real_ballpoint_tapers_skips_on_light_fast_strokes_and_stays_solid_when_firm() {
        let mut live_style = StrokeStyle::new("REAL_BALLPOINT", StyleLevel::Subtle, 11).unwrap();
        let live: Vec<Shade> = (0..60)
            .map(|i| live_style.next(i as f32 * 1.0, 0.0, 0.75))
            .collect();
        // Entry taper: first point is finer than the middle, opens over the first ~3.5 page points.
        assert!(live[0].radius < 0.65, "fine entry: {}", live[0].radius);
        assert!(live[8].radius > 0.9, "open after entry: {}", live[8].radius);
        // Finished stroke: identical prefix up to the last 5 points, then crisp exit taper.
        let mut done_style = StrokeStyle::new("REAL_BALLPOINT", StyleLevel::Subtle, 11)
            .unwrap()
            .with_total(60);
        let done: Vec<Shade> = (0..60)
            .map(|i| done_style.next(i as f32 * 1.0, 0.0, 0.75))
            .collect();
        assert_eq!(done[..55], live[..55]);
        assert!(done[59].radius < 0.4 * live[59].radius);
        assert!(done[56].radius > done[58].radius);
        // Short dot (<= 5 points) stays visible on lift-off.
        let mut dot_style = StrokeStyle::new("REAL_BALLPOINT", StyleLevel::Subtle, 11)
            .unwrap()
            .with_total(1);
        let dot = dot_style.next(0.0, 0.0, 0.6);
        assert!(dot.radius >= 0.5, "dot stays visible: {}", dot.radius);
        // Firm steady stroke stays solid; normal medium writing stays legible; fast light stroke shows subtle skips.
        let dry_count = |step: f32, pressure: f32| {
            let mut s = StrokeStyle::new("REAL_BALLPOINT", StyleLevel::Subtle, 23).unwrap();
            (0..500)
                .map(|i| s.next(i as f32 * step, 0.0, pressure))
                .filter(|sh| sh.alpha_left < 0.7)
                .count()
        };
        let firm_dry = dry_count(1.0, 0.85);
        let normal_dry = dry_count(2.0, 0.55);
        let fast_light_dry = dry_count(5.0, 0.15);
        assert_eq!(
            firm_dry, 0,
            "firm stroke stays completely solid: {firm_dry}"
        );
        assert!(
            normal_dry <= 10,
            "normal steady writing stays legible without excessive fading: {normal_dry}"
        );
        assert!(
            fast_light_dry > 15 && fast_light_dry < 250,
            "fast light stroke shows organic skips without becoming illegible: {fast_light_dry}"
        );
        // Distinct halves & translucent invariant for live/chunked tessellation parity.
        for s in &live {
            assert_ne!(s.alpha_left, s.alpha_right);
            assert!(s.alpha_left < 0.999 && s.alpha_right < 0.999);
        }
        // Standard BALLPOINT stays completely untouched (old files remain identical).
        assert!(StrokeStyle::new("BALLPOINT", StyleLevel::Strong, 1).is_none());
    }

    #[test]
    fn the_brush_starts_thin_opens_up_and_tapers_only_in_the_finished_stroke() {
        let live = run("BRUSH", StyleLevel::Subtle, 1.0);
        assert!(live[0].radius < 0.4, "Ansatz dünn: {}", live[0].radius);
        assert!(
            live[6].radius > 0.9,
            "nach 4 Seitenpunkten offen: {}",
            live[6].radius
        );
        assert!(live.windows(2).take(5).all(|w| w[1].radius >= w[0].radius));
        assert!(live
            .iter()
            .all(|s| s.alpha_left == 1.0 && s.alpha_right == 1.0));
        // Finished stroke: equal except for the last points, the end tapers.
        let mut style = StrokeStyle::new("BRUSH", StyleLevel::Subtle, seed_of(10.0, 20.0))
            .unwrap()
            .with_total(60);
        let done: Vec<Shade> = (0..60).map(|i| style.next(i as f32, 0.0, 0.5)).collect();
        assert_eq!(done[..55], live[..55]);
        assert!(done[59].radius < 0.35 * live[59].radius.max(0.5));
        assert!(done[56].radius > done[58].radius);
    }

    #[test]
    fn the_calligraphy_nib_is_broad_across_its_edge_and_thin_along_it() {
        let line = |dx: f32, dy: f32| {
            let mut style = StrokeStyle::new("CALLIGRAPHY", StyleLevel::Subtle, 1).unwrap();
            (0..40)
                .map(|i| style.next(i as f32 * dx, i as f32 * dy, 0.5))
                .last()
                .unwrap()
                .radius
        };
        let (sin, cos) = NIB_ANGLE.to_radians().sin_cos();
        // Slim along the edge (toward top right), full across it (toward bottom right).
        let along = line(cos, -sin);
        let across = line(sin, cos);
        assert!((along - 0.25).abs() < 0.03, "entlang der Kante: {along}");
        assert!((across - 1.0).abs() < 0.03, "quer zur Kante: {across}");
        // Horizontal and vertical lie in between; the vertical is wider (edge flatter than 45°).
        let (h, v) = (line(1.0, 0.0), line(0.0, 1.0));
        assert!(along < h && h < v && v < across, "{along} {h} {v} {across}");
        // The first point has no direction yet: medium width, no jump to zero.
        let mut style = StrokeStyle::new("CALLIGRAPHY", StyleLevel::Subtle, 1).unwrap();
        assert!((style.next(0.0, 0.0, 0.5).radius - 0.625).abs() < 0.01);
    }

    #[test]
    fn the_crayon_is_grainy_never_fully_opaque_and_lighter_under_light_pressure() {
        let mean = |pressure: f32| {
            let mut style = StrokeStyle::new("CRAYON", StyleLevel::Subtle, 9).unwrap();
            let shades: Vec<Shade> = (0..200)
                .map(|i| style.next(i as f32 * 1.5, 0.0, pressure))
                .collect();
            assert!(shades
                .iter()
                .all(|s| (0.5..=CRAYON_ALPHA).contains(&s.alpha_left)
                    && (0.5..=CRAYON_ALPHA).contains(&s.alpha_right)));
            // Grain: both sides diverge.
            assert!(shades
                .iter()
                .any(|s| (s.alpha_left - s.alpha_right).abs() > 0.05));
            shades.iter().map(|s| s.alpha_left).sum::<f32>() / 200.0
        };
        assert!(mean(0.1) < mean(0.9));
        // Wider than the pencil at the same pressure.
        use crate::ink_geometry::width_factor;
        assert!(width_factor("CRAYON", 0.5) > 1.5 * width_factor("PENCIL", 0.5));
        assert!(width_factor("BRUSH", 0.0) < 0.1 && width_factor("BRUSH", 1.0) > 1.9);
    }

    #[test]
    fn ballpoint_and_off_do_nothing() {
        assert!(StrokeStyle::new("BALLPOINT", StyleLevel::Strong, 1).is_none());
        assert!(StrokeStyle::new("HIGHLIGHTER", StyleLevel::Strong, 1).is_none());
        assert!(StrokeStyle::new("FOUNTAIN", StyleLevel::Off, 1).is_none());
        assert!(StrokeStyle::new("PENCIL", StyleLevel::Off, 1).is_none());
    }

    #[test]
    fn the_same_points_always_give_the_same_shades() {
        for pen in ["FOUNTAIN", "PENCIL"] {
            assert_eq!(
                run(pen, StyleLevel::Subtle, 1.5),
                run(pen, StyleLevel::Subtle, 1.5)
            );
        }
    }

    #[test]
    fn values_stay_in_range() {
        for pen in ["FOUNTAIN", "PENCIL"] {
            for level in [StyleLevel::Subtle, StyleLevel::Strong] {
                for step in [0.0, 0.3, 1.0, 4.0, 40.0] {
                    for s in run(pen, level, step) {
                        assert!((0.5..=2.0).contains(&s.radius), "{s:?}");
                        assert!((0.4..=1.0).contains(&s.alpha_left), "{s:?}");
                        assert!((0.4..=1.0).contains(&s.alpha_right), "{s:?}");
                    }
                }
            }
        }
    }

    /// Written fast first, then slow: slow is wider than the average.
    #[test]
    fn fountain_is_wider_when_slower_than_its_own_average() {
        let mut style = StrokeStyle::new("FOUNTAIN", StyleLevel::Subtle, 3).unwrap();
        let mut x = 0.0;
        let v: Vec<Shade> = (0..80)
            .map(|i| {
                x += if i < 40 { 2.0 } else { 0.4 };
                style.next(x, 0.0, 0.5)
            })
            .collect();
        let (fast, slow) = (v[30], v[70]);
        assert!(slow.radius > fast.radius, "{slow:?} / {fast:?}");
        // The fountain pen stays fully opaque.
        assert_eq!((slow.alpha_left, fast.alpha_left), (1.0, 1.0));
    }

    /// A straight line in direction `(dx, dy)` with 40 points; radius in the middle.
    fn middle_radius(dx: f32, dy: f32) -> f32 {
        let mut style = StrokeStyle::new("FOUNTAIN", StyleLevel::Subtle, 1).unwrap();
        let v: Vec<Shade> = (0..40)
            .map(|i| style.next(i as f32 * dx, i as f32 * dy, 0.5))
            .collect();
        v[20].radius
    }

    #[test]
    fn the_fountain_pen_is_calligraphic_broad_across_its_nib_and_slim_along_it() {
        // Oblique nib: edge toward top right. Broad across it (bottom right), slim along it (top right).
        let across = middle_radius(1.0, 1.0);
        let along = middle_radius(1.0, -1.0);
        assert!(across > along * 1.15, "{across} / {along}");
        // "Slightly": at "Dezent" (subtle) at most about ±16 % around the base width.
        let plain = {
            let mut s = StrokeStyle::new("FOUNTAIN", StyleLevel::Subtle, 1).unwrap();
            let v: Vec<Shade> = (0..40).map(|i| s.next(i as f32, 0.0, 0.5)).collect();
            v[20].radius
        };
        assert!((across / plain - 1.0).abs() < 0.3 && (along / plain - 1.0).abs() < 0.3);
    }

    #[test]
    fn the_ink_dot_sits_at_the_start_and_only_a_finished_stroke_has_one_at_the_end() {
        let make = |total: Option<usize>| {
            let mut style = StrokeStyle::new("FOUNTAIN", StyleLevel::Subtle, 3).unwrap();
            if let Some(n) = total {
                style = style.with_total(n);
            }
            (0..30)
                .map(|i| style.next(i as f32, 0.0, 0.5))
                .collect::<Vec<_>>()
        };
        let live = make(None);
        let done = make(Some(30));
        assert!(live[0].radius > live[15].radius);
        assert!(done[29].radius > done[15].radius, "{:?}", done[29]);
        assert!(live[29].radius <= live[15].radius * 1.001, "{:?}", live[29]);
        // Except for the last three points the running and finished strokes are equal.
        assert_eq!(live[..27], done[..27]);
    }

    #[test]
    fn pencil_stripes_follow_the_arc_length_not_the_point_count() {
        let sample = |step: f32| {
            let mut s = StrokeStyle::new("PENCIL", StyleLevel::Subtle, 7).unwrap();
            (0..2000)
                .map(|i| {
                    let x = i as f32 * step;
                    (x, s.next(x, 0.0, 0.3).alpha_left)
                })
                .collect::<Vec<_>>()
        };
        let near = |v: &[(f32, f32)], x: f32| {
            v.iter()
                .min_by(|a, b| (a.0 - x).abs().total_cmp(&(b.0 - x).abs()))
                .unwrap()
                .1
        };
        // At the same place (arc length) dense and sparse point sequences give the same pattern.
        let (dense, sparse) = (sample(0.25), sample(0.5));
        for x in [60.0, 100.0, 140.0] {
            assert!((near(&dense, x) - near(&sparse, x)).abs() < 0.05, "{x}");
        }
    }

    #[test]
    fn pencil_grain_differs_by_side_and_is_calmer_with_firm_pressure() {
        let spread = |pressure: f32| {
            let mut s = StrokeStyle::new("PENCIL", StyleLevel::Subtle, 7).unwrap();
            let v: Vec<Shade> = (0..400)
                .map(|i| s.next(i as f32 * 0.5, 0.0, pressure))
                .collect();
            assert!(v.iter().any(|a| a.alpha_left != a.alpha_right));
            1.0 - v.iter().map(|a| a.alpha_left).fold(1.0, f32::min)
        };
        assert!(spread(0.1) > spread(1.0));
    }

    #[test]
    fn noisy_pressure_gives_smaller_width_jumps_than_the_raw_curve() {
        use crate::ink_geometry::width_factor;
        let mut style = StrokeStyle::new("FOUNTAIN", StyleLevel::Subtle, 5).unwrap();
        let (mut raw_jump, mut smooth_jump) = (0.0f32, 0.0f32);
        let mut prev: Option<(f32, f32)> = None;
        for i in 0..80 {
            let p = if i % 2 == 0 { 0.25 } else { 0.8 };
            let shade = style.next(i as f32 * 1.5, 0.0, p);
            let raw = width_factor("FOUNTAIN", p);
            let shown = raw * shade.radius;
            if let Some((r0, s0)) = prev.filter(|_| i > 5) {
                raw_jump += (raw - r0).abs();
                smooth_jump += (shown - s0).abs();
            }
            prev = Some((raw, shown));
        }
        assert!(smooth_jump < 0.7 * raw_jump, "{smooth_jump} / {raw_jump}");
    }
}
