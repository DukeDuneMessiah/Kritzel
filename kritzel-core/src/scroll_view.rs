//! Continuous view ("Seiten im Heft: Scrollen", pages in notebook: scroll), rules without UI, like the web app (`Pane`
//! in `kritzel-web/src/main.ts`):
//!
//! - All pages lie below each other, spacing [`GAP`], horizontally centered on the widest page.
//! - Current page = page under the pointer, otherwise the one in the middle of the window; the boundary lies in the
//!   middle of the gap between two pages.
//! - The whole notebook stays in the window: margin [`MARGIN`]; if it fits, it is centered.
//! - Momentum when swiping with a finger ([`FlingTracker`], [`Fling`]).
//!
//! Coordinates: notebook points (like page points, origin at the top left of the notebook surface); the UI converts
//! to screen points with origin and zoom.

/// Gap between two pages (notebook points).
pub const GAP: f64 = 24.0;
/// Margin to the window edge when clamping (screen points).
pub const MARGIN: f64 = 24.0;

/// Position of all pages in the notebook.
#[derive(Clone, Debug, PartialEq)]
pub struct DocLayout {
    /// Top left of each page (notebook points).
    pub origins: Vec<(f64, f64)>,
    pub sizes: Vec<(f64, f64)>,
    /// Width (= widest page) and height of the whole notebook.
    pub w: f64,
    pub h: f64,
}

impl DocLayout {
    /// Page sizes in notebook order.
    pub fn new(sizes: &[(f64, f64)]) -> DocLayout {
        let w = sizes.iter().map(|s| s.0).fold(0.0, f64::max);
        let mut y = 0.0;
        let origins = sizes
            .iter()
            .map(|&(pw, ph)| {
                let o = ((w - pw) / 2.0, y);
                y += ph + GAP;
                o
            })
            .collect();
        DocLayout {
            origins,
            sizes: sizes.to_vec(),
            w,
            h: (y - GAP).max(0.0),
        }
    }

    pub fn origin(&self, i: usize) -> (f64, f64) {
        self.origins.get(i).copied().unwrap_or_default()
    }

    /// Page at a notebook height: boundary in the middle of the gap.
    pub fn page_at(&self, y: f64) -> usize {
        let mut i = 0;
        while i + 1 < self.origins.len() && y > self.origins[i].1 + self.sizes[i].1 + GAP / 2.0 {
            i += 1;
        }
        i
    }
}

/// Clamps one axis: `v` = position of the content in the window, `view` = window size, `content` = content size
/// (screen points). If the content fits with margin, it is centered, otherwise at most [`MARGIN`] of slack.
pub fn clamp_axis(v: f64, view: f64, content: f64) -> f64 {
    if content + 2.0 * MARGIN <= view {
        (view - content) / 2.0
    } else {
        v.min(MARGIN).max(view - content - MARGIN)
    }
}

/// Finger movements of the last 100 ms, to determine the momentum on release.
#[derive(Clone, Debug, Default)]
pub struct FlingTracker {
    samples: Vec<(f64, f64, f64)>,
}

/// Maximum and minimum speed for momentum (screen points per second).
pub const FLING_MAX: f64 = 6000.0;
pub const FLING_MIN: f64 = 150.0;
/// Decay time (seconds) and stop speed.
pub const FLING_DECAY_S: f64 = 0.325;
pub const FLING_STOP: f64 = 20.0;

impl FlingTracker {
    /// Fingerpunkt (Zeit in ms, Bildschirmpunkte).
    pub fn push(&mut self, t_ms: f64, x: f64, y: f64) {
        self.samples.push((t_ms, x, y));
        while self.samples.len() > 2 && t_ms - self.samples[0].0 > 100.0 {
            self.samples.remove(0);
        }
    }

    pub fn clear(&mut self) {
        self.samples.clear();
    }

    /// Release at time `t_ms`: momentum if fast enough and the finger did not stand still (> 60 ms).
    pub fn release(&mut self, t_ms: f64) -> Option<Fling> {
        let s = std::mem::take(&mut self.samples);
        let (a, b) = (s.first()?, s.last()?);
        if s.len() < 2 || t_ms - b.0 > 60.0 || b.0 - a.0 < 8.0 {
            return None;
        }
        let dt = (b.0 - a.0) / 1000.0;
        let (mut vx, mut vy) = ((b.1 - a.1) / dt, (b.2 - a.2) / dt);
        let sp = vx.hypot(vy);
        if sp < FLING_MIN {
            return None;
        }
        if sp > FLING_MAX {
            vx *= FLING_MAX / sp;
            vy *= FLING_MAX / sp;
        }
        Some(Fling { vx, vy })
    }
}

/// Running momentum (screen points per second).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fling {
    pub vx: f64,
    pub vy: f64,
}

impl Fling {
    /// Displacement for `dt` seconds (at most 50 ms per step, like the web app).
    pub fn step(&self, dt: f64) -> (f64, f64) {
        let dt = dt.clamp(0.0, 0.05);
        (self.vx * dt, self.vy * dt)
    }

    /// After the step: report the actual movement (braked at the edge → this direction stops), decay.
    /// Returns `false` when the momentum is over.
    pub fn after_step(&mut self, dt: f64, wanted: (f64, f64), moved: (f64, f64)) -> bool {
        let dt = dt.clamp(0.0, 0.05);
        if (moved.0 - wanted.0).abs() > 0.5 {
            self.vx = 0.0;
        }
        if (moved.1 - wanted.1).abs() > 0.5 {
            self.vy = 0.0;
        }
        let f = (-dt / FLING_DECAY_S).exp();
        self.vx *= f;
        self.vy *= f;
        self.vx.hypot(self.vy) >= FLING_STOP
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seiten_untereinander_zentriert_mit_abstand() {
        let l = DocLayout::new(&[(595.0, 842.0), (842.0, 595.0), (595.0, 842.0)]);
        assert_eq!(l.w, 842.0);
        assert_eq!(l.origins[0], ((842.0 - 595.0) / 2.0, 0.0));
        assert_eq!(l.origins[1], (0.0, 842.0 + GAP));
        assert_eq!(l.origins[2].1, 842.0 + GAP + 595.0 + GAP);
        assert_eq!(l.h, 842.0 + 595.0 + 842.0 + 2.0 * GAP);
        assert_eq!(DocLayout::new(&[]).h, 0.0);
    }

    #[test]
    fn seite_an_einer_hoehe_grenze_in_der_lueckenmitte() {
        let l = DocLayout::new(&[(100.0, 100.0), (100.0, 100.0), (100.0, 100.0)]);
        assert_eq!(l.page_at(-50.0), 0);
        assert_eq!(l.page_at(100.0 + GAP / 2.0), 0);
        assert_eq!(l.page_at(100.0 + GAP / 2.0 + 0.1), 1);
        assert_eq!(l.page_at(1e6), 2);
    }

    #[test]
    fn begrenzen_zentriert_oder_rand() {
        assert_eq!(clamp_axis(-500.0, 800.0, 400.0), 200.0, "passt: zentriert");
        assert_eq!(
            clamp_axis(100.0, 800.0, 2000.0),
            MARGIN,
            "oben höchstens Rand"
        );
        assert_eq!(
            clamp_axis(-5000.0, 800.0, 2000.0),
            800.0 - 2000.0 - MARGIN,
            "unten höchstens Rand"
        );
        assert_eq!(clamp_axis(-300.0, 800.0, 2000.0), -300.0, "dazwischen frei");
    }

    #[test]
    fn schwung_nach_wisch_und_nicht_nach_stillhalten() {
        let mut t = FlingTracker::default();
        for k in 0..=10 {
            t.push(k as f64 * 10.0, 0.0, -(k as f64) * 10.0);
        }
        let f = t.release(105.0).expect("Schwung");
        assert!((f.vy + 1000.0).abs() < 1e-6, "{f:?}");
        // Held still: last point > 60 ms before release.
        for k in 0..=10 {
            t.push(k as f64 * 10.0, 0.0, -(k as f64) * 10.0);
        }
        assert_eq!(t.release(200.0), None);
        // Too slow.
        t.push(0.0, 0.0, 0.0);
        t.push(50.0, 0.0, 5.0);
        assert_eq!(t.release(55.0), None);
        // Too fast: clamped.
        t.push(0.0, 0.0, 0.0);
        t.push(10.0, 0.0, 1000.0);
        let f = t.release(12.0).unwrap();
        assert!((f.vy - FLING_MAX).abs() < 1e-6);
    }

    #[test]
    fn schwung_klingt_ab_und_stoppt_am_rand() {
        let mut f = Fling {
            vx: 0.0,
            vy: 1000.0,
        };
        let mut steps = 0;
        loop {
            let want = f.step(0.016);
            steps += 1;
            if !f.after_step(0.016, want, want) {
                break;
            }
        }
        // 1000 → 20 px/s with exp(-t/0.325): t = 0.325·ln(50) ≈ 1.27 s ≈ 80 frames.
        assert!((70..=90).contains(&steps), "{steps}");
        let mut f = Fling {
            vx: 300.0,
            vy: 1000.0,
        };
        let want = f.step(0.016);
        assert!(
            f.after_step(0.016, want, (want.0, 0.0)),
            "waagrecht läuft weiter"
        );
        assert_eq!(f.vy, 0.0, "am Rand gestoppt");
    }
}
