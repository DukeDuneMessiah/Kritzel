//! A sine or cosine wave as numbers: where it runs, its middle line, amplitude, period and phase.
//!
//! Waves are stored like every curve, as a polyline (`CURVE`), so moving, turning and older versions keep working.
//! [`Wave::from_curve`] recovers the numbers from such a polyline whenever it still is an exact wave: a sine from the
//! shape menus or a wave made by draw and hold. This is the base for editing a wave as a wave: lengthen it by a
//! quarter, half or whole period ([`Wave::extended`]), type its amplitude or period, or carry it into a coordinate
//! system (see `docs/FEATURE_WISHES.md`, 2026-12-13).

use std::f64::consts::{PI, TAU};

/// `y(x) = middle + slope * (x - start) + amplitude * sin(phase + TAU * distance / period)`, where `distance` is how
/// far `x` lies from `start` in the direction of `end`. Page points; the wave is drawn from `start` to `end`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wave {
    pub start: f64,
    pub end: f64,
    /// Height of the middle line at `start`.
    pub middle: f64,
    /// Rise of the middle line per unit of x (a hand-drawn wave may slope).
    pub slope: f64,
    pub amplitude: f64,
    /// Length of one period along x, always positive.
    pub period: f64,
    /// Phase at `start`, in radians.
    pub phase: f64,
}

impl Wave {
    fn direction(&self) -> f64 {
        if self.end < self.start {
            -1.0
        } else {
            1.0
        }
    }

    /// Height of the wave at `x`.
    pub fn y(&self, x: f64) -> f64 {
        let distance = (x - self.start) * self.direction();
        self.middle
            + self.slope * (x - self.start)
            + self.amplitude * (self.phase + TAU * distance / self.period).sin()
    }

    /// Number of periods between `start` and `end`.
    pub fn periods(&self) -> f64 {
        (self.end - self.start).abs() / self.period
    }

    /// The wave as polyline points (x, y, x, y, …) from `start` to `end`, 64 segments per period.
    pub fn points(&self) -> Vec<f64> {
        let segments = ((self.periods() * 64.0).ceil() as usize).clamp(48, 1024);
        (0..=segments)
            .flat_map(|i| {
                let x = if i == segments {
                    self.end
                } else {
                    self.start + (self.end - self.start) * i as f64 / segments as f64
                };
                [x, self.y(x)]
            })
            .collect()
    }

    /// The same wave lengthened (or, with negative numbers, shortened) by whole or partial periods at its start and its
    /// end, e.g. `extended(0.0, 0.25)` adds a quarter period at the end. Its shape stays the same where it was.
    /// None if less than a tenth of a period would remain.
    pub fn extended(&self, at_start: f64, at_end: f64) -> Option<Self> {
        let dir = self.direction();
        let start = self.start - dir * at_start * self.period;
        let end = self.end + dir * at_end * self.period;
        if (end - start) * dir < 0.1 * self.period || !start.is_finite() || !end.is_finite() {
            return None;
        }
        Some(Self {
            start,
            end,
            middle: self.middle + self.slope * (start - self.start),
            phase: self.phase - TAU * at_start,
            ..*self
        })
    }

    /// The wave a polyline draws, if it is one: x steadily moving one way and every point on a sinusoid (with a
    /// straight, possibly sloping, middle line). Tolerates the 0.01-point rounding of saved files. Searches the
    /// period, so it costs a few hundred small fits: for editing a selected wave, never per frame.
    pub fn from_curve(points: &[f64]) -> Option<Self> {
        let pairs = points.as_chunks::<2>().0;
        let (&[x0, _], &[x1, _]) = (pairs.first()?, pairs.last()?);
        let dx = x1 - x0;
        if pairs.len() < 16 || !dx.is_finite() || dx.abs() < 1.0 {
            return None;
        }
        let mut us = Vec::with_capacity(pairs.len());
        let mut ys = Vec::with_capacity(pairs.len());
        for &[x, y] in pairs {
            let u = (x - x0) / dx;
            if !u.is_finite() || !y.is_finite() || us.last().is_some_and(|&last| u <= last) {
                return None;
            }
            us.push(u);
            ys.push(y);
        }
        // y = c + s·u + a·sin(w·u) + b·cos(w·u), with w = TAU × periods; refine the period in three passes.
        let fit = |periods: f64| {
            let w = TAU * periods;
            let rows = us.iter().map(|&u| {
                let (sin, cos) = (w * u).sin_cos();
                [1.0, u, sin, cos]
            });
            let c = crate::diagram_edit::lsq(rows, &ys)?;
            let err = us
                .iter()
                .zip(&ys)
                .map(|(&u, &y)| {
                    let (sin, cos) = (w * u).sin_cos();
                    (y - c[0] - c[1] * u - c[2] * sin - c[3] * cos).powi(2)
                })
                .sum::<f64>();
            Some((periods, c, (err / us.len() as f64).sqrt()))
        };
        let best = |candidates: &mut dyn Iterator<Item = f64>| {
            candidates
                .filter_map(fit)
                .min_by(|a, b| a.2.total_cmp(&b.2))
        };
        let (coarse, ..) = best(&mut (0..=156).map(|i| 0.2 + 0.05 * f64::from(i)))?;
        let (fine, ..) = best(&mut (-50..=50).map(|i| coarse + 0.001 * f64::from(i)))?;
        let (periods, c, rms) = best(&mut (-10..=10).map(|i| fine + 0.0001 * f64::from(i)))?;
        let amplitude = c[2].hypot(c[3]);
        if periods <= 0.0 || amplitude < 1.0 || rms > 0.005 * amplitude + 0.01 {
            return None;
        }
        Some(Self {
            start: x0,
            end: x1,
            middle: c[0],
            slope: c[1] / dx,
            amplitude,
            period: dx.abs() / periods,
            phase: c[3].atan2(c[2]).rem_euclid(TAU),
        })
    }
}

/// Millimetres per page point (pages are measured in points of 1/72 inch), for showing wave sizes to people.
pub const MM_PER_POINT: f64 = 25.4 / 72.0;

impl Wave {
    /// The same wave described from its left end to its right end (a stored polyline may run either way).
    pub fn left_to_right(&self) -> Self {
        if self.end >= self.start {
            return *self;
        }
        // Measured from the other end the distance runs backwards: sin(φ + τ(L − d)/P) = sin(π − φ − τL/P + τd/P).
        let length = self.start - self.end;
        Self {
            start: self.end,
            end: self.start,
            middle: self.middle + self.slope * (self.end - self.start),
            slope: self.slope,
            amplitude: self.amplitude,
            period: self.period,
            phase: (PI - self.phase - TAU * length / self.period).rem_euclid(TAU),
        }
    }

    /// Phase at the left end as in mathematics, where y points up (pages point down): 0° for a sine that rises
    /// first, 90° for a cosine that starts on a crest. 0 ≤ value < 360.
    pub fn math_phase_degrees(&self) -> f64 {
        let degrees = (self.left_to_right().phase + PI)
            .rem_euclid(TAU)
            .to_degrees();
        if degrees >= 359.9995 {
            0.0
        } else {
            degrees
        }
    }

    /// The wave with new numbers, described from its left end: `amplitude` and `period` in page points, the phase as
    /// in [`Self::math_phase_degrees`] and the length in periods. The left end and the middle line stay where they
    /// are. None for values that make no wave (not positive, less than a tenth of a period, not finite).
    pub fn with_values(
        &self,
        amplitude: f64,
        period: f64,
        math_phase_degrees: f64,
        periods: f64,
    ) -> Option<Self> {
        let valid = |v: f64| v.is_finite() && v > 0.0;
        if !valid(amplitude)
            || !valid(period)
            || !math_phase_degrees.is_finite()
            || !periods.is_finite()
            || periods < 0.1
            || periods * period > 1e6
        {
            return None;
        }
        let base = self.left_to_right();
        Some(Self {
            start: base.start,
            end: base.start + periods * period,
            middle: base.middle,
            slope: base.slope,
            amplitude,
            period,
            phase: (math_phase_degrees.to_radians() - PI).rem_euclid(TAU),
        })
    }

    /// Writes the wave into a stored curve: its polyline (rounded like saved files) replaces the old one. The marks of
    /// a sine from the shape menu (its fixed number of repetitions) and of the pixel eraser no longer fit and go.
    pub fn store(&self, shape: &mut crate::model::Shape) {
        shape.p = self
            .points()
            .into_iter()
            .map(|v| (v * 100.0).round() / 100.0)
            .collect();
        shape.extra.remove(crate::shapes::SINE_KEY);
        shape.extra.remove(crate::geom::CUT_KEY);
    }
}

/// Phase that puts a cosine-shaped crest (`sign` 1) or trough (`sign` -1) at `at_periods` periods from the start.
pub(crate) fn phase_for_extreme(sign: f64, at_periods: f64) -> f64 {
    let crest = PI / 2.0 - TAU * at_periods;
    if sign < 0.0 { crest + PI } else { crest }.rem_euclid(TAU)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: &Wave, b: &Wave) -> bool {
        let tol = 1e-3 * b.amplitude.max(1.0);
        let phase = (a.phase - b.phase).rem_euclid(TAU);
        (a.start - b.start).abs() < 1e-9
            && (a.end - b.end).abs() < 1e-9
            && (a.middle - b.middle).abs() < tol
            && (a.slope - b.slope).abs() < 1e-4
            && (a.amplitude - b.amplitude).abs() < tol
            && (a.period - b.period).abs() < 1e-3 * b.period
            && phase.min(TAU - phase) < 5e-3
    }

    #[test]
    fn a_wave_survives_its_own_polyline_in_both_directions() {
        for (start, end) in [(40.0, 420.0), (420.0, 40.0)] {
            let wave = Wave {
                start,
                end,
                middle: 300.0,
                slope: 0.05,
                amplitude: 37.0,
                period: 151.0,
                phase: 1.2,
            };
            let rounded: Vec<f64> = wave
                .points()
                .iter()
                .map(|v| (v * 100.0).round() / 100.0)
                .collect();
            let back = Wave::from_curve(&rounded).expect("an exact wave");
            assert!(close(&back, &wave), "{back:?} vs {wave:?}");
        }
    }

    #[test]
    fn a_sine_from_the_shape_menu_is_a_wave() {
        let Some(crate::model::Element::Shape(sine)) = crate::shapes::shape_from_drag(
            "SINE",
            (100.0, 200.0),
            (400.0, 280.0),
            "s",
            "BALLPOINT",
            0,
            2.0,
        ) else {
            panic!("sine shape");
        };
        let wave = Wave::from_curve(&sine.p).expect("menu sine");
        assert!((wave.periods() - 2.0).abs() < 1e-3);
        assert!((wave.amplitude - 40.0).abs() < 0.05);
        assert!((wave.middle - 240.0).abs() < 0.05);
    }

    #[test]
    fn lengthening_keeps_the_drawn_part_and_adds_whole_or_partial_periods() {
        let wave = Wave {
            start: 0.0,
            end: 200.0,
            middle: 50.0,
            slope: 0.0,
            amplitude: 20.0,
            period: 100.0,
            phase: 0.3,
        };
        let longer = wave.extended(0.5, 0.25).unwrap();
        assert!((longer.periods() - 2.75).abs() < 1e-9);
        assert_eq!((longer.start, longer.end), (-50.0, 225.0));
        for x in [0.0, 37.0, 120.0, 200.0] {
            assert!((longer.y(x) - wave.y(x)).abs() < 1e-9);
        }
        assert!(wave.extended(0.0, -1.95).is_none());
    }

    #[test]
    fn a_wave_read_from_the_left_is_the_same_wave_with_the_math_phase_of_its_left_end() {
        let wave = Wave {
            start: 420.0,
            end: 40.0,
            middle: 300.0,
            slope: 0.05,
            amplitude: 37.0,
            period: 151.0,
            phase: 1.2,
        };
        let left = wave.left_to_right();
        assert_eq!((left.start, left.end), (40.0, 420.0));
        for x in [40.0, 97.0, 250.0, 420.0] {
            assert!((left.y(x) - wave.y(x)).abs() < 1e-9, "{x}");
        }
        // The sine of the shape menu rises first: 0° as in mathematics.
        let Some(crate::model::Element::Shape(sine)) = crate::shapes::shape_from_drag(
            "SINE",
            (100.0, 200.0),
            (400.0, 280.0),
            "s",
            "BALLPOINT",
            0,
            2.0,
        ) else {
            panic!("sine shape");
        };
        let phase = Wave::from_curve(&sine.p).unwrap().math_phase_degrees();
        assert!(phase.min(360.0 - phase) < 0.5, "{phase}");
    }

    #[test]
    fn typed_numbers_make_a_new_wave_from_the_same_left_end() {
        let wave = Wave {
            start: 300.0,
            end: 100.0,
            middle: 50.0,
            slope: 0.0,
            amplitude: 20.0,
            period: 100.0,
            phase: 0.3,
        };
        let changed = wave.with_values(10.0, 40.0, 90.0, 2.5).unwrap();
        assert_eq!((changed.start, changed.end), (100.0, 200.0));
        assert!((changed.math_phase_degrees() - 90.0).abs() < 1e-9);
        // A cosine starts on a crest: the top of the page is the smallest y.
        assert!((changed.y(100.0) - 40.0).abs() < 1e-9);
        assert!(wave.with_values(0.0, 40.0, 0.0, 1.0).is_none());
        assert!(wave.with_values(10.0, 40.0, 0.0, 0.05).is_none());
        let mut shape = crate::model::Shape {
            id: "w".into(),
            k: "CURVE".into(),
            pen: "BALLPOINT".into(),
            c: 0,
            w: 2.0,
            p: wave.points(),
            d: None,
            f: None,
            extra: [(crate::shapes::SINE_KEY.to_owned(), 2.into())]
                .into_iter()
                .collect(),
        };
        changed.store(&mut shape);
        assert!(!shape.extra.contains_key(crate::shapes::SINE_KEY));
        let back = Wave::from_curve(&shape.p).expect("still a wave");
        assert!((back.amplitude - 10.0).abs() < 0.01 && (back.period - 40.0).abs() < 0.05);
    }

    #[test]
    fn curves_that_are_not_waves_are_not_taken_for_one() {
        let arc: Vec<f64> = (0..=40)
            .flat_map(|i| {
                let a = PI * f64::from(i) / 40.0;
                [100.0 - 100.0 * a.cos(), -100.0 * a.sin()]
            })
            .collect();
        let zigzag: Vec<f64> = (0..=60)
            .flat_map(|i| {
                let t = f64::from(i) / 60.0;
                [
                    300.0 * t,
                    40.0 * (4.0 * ((3.0 * t).fract() - 0.5).abs() - 1.0),
                ]
            })
            .collect();
        assert!(Wave::from_curve(&arc).is_none());
        assert!(Wave::from_curve(&zigzag).is_none());
    }
}
