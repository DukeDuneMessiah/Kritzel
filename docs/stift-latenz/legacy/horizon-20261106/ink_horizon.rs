//! Causal horizon policy. The trained model still supplies the path at the chosen time.

use std::collections::VecDeque;

use super::{norm, smoothstep, Point};

const CONTEXT_MS: f64 = 5_000.;
const MAX_CONTACTS: usize = 64;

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
    pub reach: f64,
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
            reach: 0.,
            cadence_ms: 7.5,
        }
    }
}

impl Horizon {
    pub fn begin(&mut self, time_ms: Option<f64>) {
        self.start_ms = self.clock_at(time_ms, 0.);
        self.clock_ms = self.start_ms;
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
        self.reach = 0.;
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

    pub fn update(
        &mut self,
        duration_ms: f64,
        length_mm: f64,
        steps: [Point; 2],
        pressures: [f64; 2],
        bias_ms: f64,
    ) {
        let [recent, previous] = steps;
        let (new_speed, old_speed) = (norm(recent), norm(previous));
        let direction =
            (recent.0 * previous.0 + recent.1 * previous.1) / (new_speed * old_speed).max(1e-8);
        let agreement = smoothstep(direction, 0.5, 0.97);
        let braking = smoothstep(new_speed / old_speed.max(0.003), 0.2, 0.72);
        let [now, before] = pressures;
        let lift = smoothstep(before - now, 0.12, 0.35) * (1. - smoothstep(now, 0.1, 0.32));
        let speed = new_speed * 1_000.;

        let script = self.script * (1. - smoothstep(duration_ms, 1_600., CONTEXT_MS));
        let established = smoothstep(length_mm, 12. + 10. * script, 30. + 20. * script)
            * smoothstep(duration_ms, 55. + 35. * script, 135. + 55. * script);
        self.writing = established < 0.1 && script >= 0.5;

        // Only a sustained stroke earns the long horizon. Speed alone also occurs in letters.
        let short = 10. + 5. * smoothstep(speed, 35., 120.);
        let long = 22. + 38. * smoothstep(speed, 22., 110.) - 16. * smoothstep(speed, 320., 1_100.);
        let writing_margin = 0.1 * smoothstep(script, 0.1, 0.5);
        let extension = ((established - writing_margin) / (1. - writing_margin)).max(0.)
            * (0.38 + 0.62 * agreement);
        let short_stability = (0.65 + 0.35 * braking) * (0.72 + 0.28 * agreement);
        let long_stability = braking * (0.4 + 0.6 * agreement);
        let limit = (short * short_stability
            + extension * (long + bias_ms - short).max(0.) * long_stability)
            * (1. - 0.9 * lift);
        // Retreat at once before a corner or stop, grow only as new points confirm the path.
        self.reach = limit.min(self.reach + 9.);
    }
}
