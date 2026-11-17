//! How far the tip runs ahead. The model provides the path and the expected uncertainty, this rule the reach.
//!
//! It follows perception, not a fixed horizon:
//! - Slow: the pen tip hides a small distance. This remainder is not predicted.
//! - Medium speed: the eye follows the tip. Here latency is fully compensated.
//! - Very fast: the eye loses the tip. Then it may fall behind in favor of calm.
//!
//! The speed holds its peak across turning points so a zigzag does not switch at every zero crossing.
//! There is no separate error tolerance any more: where the model is uncertain, it shortens the path itself.

use std::collections::VecDeque;

use super::{norm, smoothstep, Point, MAX_AHEAD_MS, STEP};

const CONTEXT_MS: f64 = 5_000.;
const MAX_CONTACTS: usize = 64;

/// Tuned with `examples/ink_frames.rs` on the same frames and target times.
#[derive(Clone, Copy, Debug)]
pub struct Tuning {
    /// Decay time of the held speed.
    pub tempo_tau_ms: f64,
    /// Speed range in mm/s in which the eye loses the tip.
    pub fast_mm_s: (f64, f64),
    /// Time by which the tip may fall behind at very high speed.
    pub fast_lag_ms: f64,
    /// Distance hidden by the real pen tip.
    pub nib_mm: f64,
    /// Stroke start: no reach yet, then rising.
    pub start_ms: (f64, f64),
    /// From this distance to the last point on, the tip starts to disappear.
    pub fade_ms: (f64, f64),
    /// Snap time gaps to the device's sampling period.
    pub regular_clock: bool,
    /// The tip subtracts this many expected errors along the path. Confident paths keep their length.
    pub doubt: f64,
    /// For comparisons: do not use the hover movement before touchdown.
    pub ignore_hover: bool,
}

impl Default for Tuning {
    fn default() -> Self {
        Self {
            tempo_tau_ms: 280.,
            fast_mm_s: (600., 1_200.),
            fast_lag_ms: 45.,
            nib_mm: 0.2,
            start_ms: (5., 30.),
            fade_ms: (24., 45.),
            regular_clock: true,
            doubt: 1.,
            ignore_hover: false,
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
    /// Highest reach that the model and the movement currently allow.
    pub limit: f64,
    /// Speed in mm/s with the held peak.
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

    /// Time by which the tip may fall behind because of the speed.
    pub fn hold_ms(&self, tuning: &Tuning) -> f64 {
        tuning.fast_lag_ms * smoothstep(self.tempo, tuning.fast_mm_s.0, tuning.fast_mm_s.1)
    }

    /// One grid step: held speed, stroke start and announced lift-off.
    #[allow(clippy::too_many_arguments)]
    pub fn update(
        &mut self,
        step_ms: f64,
        duration_ms: f64,
        length_mm: f64,
        recent: Point,
        pressures: [f64; 2],
        hovered: bool,
        tuning: &Tuning,
    ) {
        let speed = norm(recent) * 1_000.;
        self.tempo = speed.max(self.tempo * (-step_ms / tuning.tempo_tau_ms).exp());
        let script = self.script * (1. - smoothstep(duration_ms, 1_600., CONTEXT_MS));
        let established = smoothstep(length_mm, 12. + 10. * script, 30. + 20. * script)
            * smoothstep(duration_ms, 55. + 35. * script, 135. + 55. * script);
        self.writing = established < 0.1 && script >= 0.5;
        // With hover movement the direction is already known at touchdown.
        let (start, full) = if hovered {
            (0., tuning.start_ms.1 * 0.5)
        } else {
            tuning.start_ms
        };
        // Lift-off announces itself in the pressure. Nothing is left to predict here.
        let [now, before] = pressures;
        let lift = smoothstep(before - now, 0.12, 0.35) * (1. - smoothstep(now, 0.1, 0.32));
        self.limit = MAX_AHEAD_MS * smoothstep(duration_ms + STEP, start, full) * (1. - 0.9 * lift);
    }
}
