//! How far the tip runs ahead. The model supplies trajectory and expected uncertainty, this rule the reach.
//!
//! It follows perception, not a fixed horizon:
//! - Slow: the pen tip covers a small distance. This remainder is not predicted.
//! - Medium: the eye follows the tip. Latency is compensated as far as the model is confident.
//! - Very fast: the eye loses the tip. It may then lag behind in favor of calmness.
//!
//! Speed holds its peak across turning points, so that zigzag does not switch at every zero crossing.

use std::collections::VecDeque;

use super::{norm, smoothstep, Point};

const CONTEXT_MS: f64 = 5_000.;
const MAX_CONTACTS: usize = 64;

/// Tuned with `examples/ink_frames.rs` on the same frames and target times.
#[derive(Clone, Copy, Debug)]
pub struct Tuning {
    /// Decay time of the held speed.
    pub tempo_tau_ms: f64,
    /// Speed range in mm/s in which the eye loses the tip.
    pub fast_mm_s: (f64, f64),
    /// Time by which the tip may lag at very high speed.
    pub fast_lag_ms: f64,
    /// Distance covered by the real pen tip.
    pub nib_mm: f64,
    /// Allowed expected error when drawing slowly and fast.
    pub tolerance_mm: (f64, f64),
    /// Speed range over which the tolerance grows.
    pub tolerance_mm_s: (f64, f64),
    /// Shortest reach, even when the model is uncertain.
    pub floor_ms: f64,
    /// Stroke start: no reach yet, then rising.
    pub start_ms: (f64, f64),
    /// Smaller tolerance for a sequence of short contacts.
    pub writing_tolerance: f64,
    /// Change of the reach per millisecond: growing and pulling back.
    pub slew: (f64, f64),
    /// From this distance to the last point on, the tip starts to fade.
    pub fade_ms: (f64, f64),
    /// Pull time intervals onto the device's sampling period.
    pub regular_clock: bool,
    /// Share of the reach that remains in a confirmed corner and when braking.
    pub turn_keep: f64,
    pub brake_keep: f64,
}

impl Default for Tuning {
    fn default() -> Self {
        Self {
            tempo_tau_ms: 280.,
            fast_mm_s: (600., 1_200.),
            fast_lag_ms: 45.,
            nib_mm: 0.35,
            tolerance_mm: (0.5, 1.6),
            tolerance_mm_s: (60., 320.),
            floor_ms: 6.,
            start_ms: (5., 30.),
            writing_tolerance: 0.3,
            slew: (1.5, 3.),
            fade_ms: (24., 45.),
            regular_clock: true,
            turn_keep: 0.7,
            brake_keep: 0.8,
        }
    }
}

struct Contact {
    ended_ms: f64,
    short: f64,
}

pub(super) struct Horizon {
    contacts: VecDeque<Contact>,
    start_ms: f64,
    clock_ms: f64,
    script: f64,
    pub writing: bool,
    /// Highest reach that model and movement currently allow.
    pub limit: f64,
    /// Speed in mm/s with held peak.
    pub tempo: f64,
    pub cadence_ms: f64,
}

impl Default for Horizon {
    fn default() -> Self {
        Self {
            contacts: VecDeque::with_capacity(MAX_CONTACTS),
            start_ms: 0.,
            clock_ms: 0.,
            script: 0.,
            writing: false,
            limit: 0.,
            tempo: 0.,
            cadence_ms: 7.5,
        }
    }
}

impl Horizon {
    pub fn begin(&mut self, time_ms: Option<f64>, tuning: &Tuning) {
        let previous = self.clock_ms;
        self.start_ms = self.clock_at(time_ms, 0.);
        self.clock_ms = self.start_ms;
        self.tempo *= (-(self.start_ms - previous).max(0.) / tuning.tempo_tau_ms).exp();
        while self
            .contacts
            .front()
            .is_some_and(|c| self.start_ms - c.ended_ms >= CONTEXT_MS)
        {
            self.contacts.pop_front();
        }
        let (mut short, mut long) = (0., 0.);
        for c in &self.contacts {
            let age = self.start_ms - c.ended_ms;
            let weight = 1. - smoothstep(age, 700., CONTEXT_MS);
            short += weight * c.short;
            long += weight * (1. - c.short);
        }
        self.script = smoothstep(short, 0.7, 3.) * (1. - 0.6 * smoothstep(long, 0.5, 3.));
        self.writing = self.script >= 0.5;
        self.limit = 0.;
    }

    pub fn finish(&mut self, time_ms: Option<f64>, duration_ms: f64, length_mm: f64) {
        self.clock_ms = self.clock_at(time_ms, duration_ms);
        let duration_ms = self.clock_ms - self.start_ms;
        let short =
            (1. - smoothstep(duration_ms, 125., 420.)) * (1. - smoothstep(length_mm, 7., 25.));
        if self.contacts.len() == MAX_CONTACTS {
            self.contacts.pop_front();
        }
        self.contacts.push_back(Contact {
            ended_ms: self.clock_ms,
            short,
        });
    }

    pub fn skip(&mut self, duration_ms: f64) {
        self.clock_ms = self.clock_at(None, duration_ms);
    }

    fn clock_at(&self, time_ms: Option<f64>, elapsed_ms: f64) -> f64 {
        time_ms
            .filter(|t| t.is_finite())
            .unwrap_or(self.start_ms + elapsed_ms)
            .max(self.clock_ms)
            .max(self.start_ms + elapsed_ms)
    }

    /// Time by which the tip may lag because of the speed.
    pub fn hold_ms(&self, tuning: &Tuning) -> f64 {
        tuning.fast_lag_ms * smoothstep(self.tempo, tuning.fast_mm_s.0, tuning.fast_mm_s.1)
    }

    /// One grid step. `errors` contains the expected error in mm for the model horizons.
    #[allow(clippy::too_many_arguments)]
    pub fn update(
        &mut self,
        step_ms: f64,
        duration_ms: f64,
        length_mm: f64,
        recent: Point,
        before: Point,
        pressures: [f64; 2],
        errors: Option<&[(f64, f64); 6]>,
        tuning: &Tuning,
    ) {
        let speed = norm(recent) * 1_000.;
        self.tempo = speed.max(self.tempo * (-step_ms / tuning.tempo_tau_ms).exp());
        let script = self.script * (1. - smoothstep(duration_ms, 1_600., CONTEXT_MS));
        let established = smoothstep(length_mm, 12. + 10. * script, 30. + 20. * script)
            * smoothstep(duration_ms, 55. + 35. * script, 135. + 55. * script);
        self.writing = established < 0.1 && script >= 0.5;

        let grow = smoothstep(self.tempo, tuning.tolerance_mm_s.0, tuning.tolerance_mm_s.1);
        let (slow, fast) = tuning.tolerance_mm;
        let allowed = (slow + (fast - slow) * grow) * (1. - tuning.writing_tolerance * script);
        let confident = errors.map_or(60., |errors| reach_within(errors, allowed));
        // The model often only sees the corner after it. The geometry confirms it earlier.
        let old_speed = norm(before);
        let turning =
            (recent.0 * before.0 + recent.1 * before.1) / (norm(recent) * old_speed).max(1e-9);
        let steady = smoothstep(turning, 0.3, 0.95);
        let holding = smoothstep(norm(recent) / old_speed.max(0.003), 0.35, 0.85);
        let shape = (tuning.turn_keep + (1. - tuning.turn_keep) * steady)
            * (tuning.brake_keep + (1. - tuning.brake_keep) * holding);
        let target = confident.max(tuning.floor_ms)
            * shape
            * smoothstep(duration_ms, tuning.start_ms.0, tuning.start_ms.1);
        self.limit = target.clamp(
            self.limit - tuning.slew.1 * step_ms,
            self.limit + tuning.slew.0 * step_ms,
        );
        // Lift-off announces itself in the pressure. There is nothing left to predict here.
        let [now, before] = pressures;
        let lift = smoothstep(before - now, 0.12, 0.35) * (1. - smoothstep(now, 0.1, 0.32));
        self.limit *= 1. - 0.9 * lift;
    }
}

/// Longest horizon whose expected error stays within the tolerance.
fn reach_within(errors: &[(f64, f64); 6], allowed: f64) -> f64 {
    let (mut time, mut error) = (0., 0.);
    for &(next_time, next_error) in errors {
        if next_error > allowed {
            let f = (allowed - error) / (next_error - error).max(1e-9);
            return time + (next_time - time) * f.clamp(0., 1.);
        }
        (time, error) = (next_time, next_error);
    }
    time
}
