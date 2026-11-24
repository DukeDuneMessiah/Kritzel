//! Continuous view ("Seiten im Heft: Scrollen", pages in notebook: scroll), rules without UI, like the web app (`Pane`
//! in `kritzel-web/src/main.ts`):
//!
//! - All pages lie below each other, spacing [`GAP`], horizontally centered on the widest page. Comment pages
//!   ([`crate::page_attach`]) lie to the right of their page, at its top ([`DocLayout::with_parents`]).
//!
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
    /// Rows from top to bottom: a page and its comment pages, left to right.
    pub rows: Vec<Vec<usize>>,
}

impl DocLayout {
    /// Page sizes in notebook order.
    pub fn new(sizes: &[(f64, f64)]) -> DocLayout {
        DocLayout::with_parents(sizes, &vec![None; sizes.len()])
    }

    /// Like [`DocLayout::new`], with the page each page is attached to ([`crate::page_attach::parents`]): an
    /// attached page lies to the right of its page (spacing [`GAP`], tops aligned), and the row is as high as its
    /// highest page. The pages of their own stay centered on the widest of them.
    pub fn with_parents(sizes: &[(f64, f64)], parents: &[Option<usize>]) -> DocLayout {
        let parent = |i: usize| {
            parents
                .get(i)
                .copied()
                .flatten()
                .filter(|&p| p < sizes.len())
        };
        let main_w = (0..sizes.len())
            .filter(|&i| parent(i).is_none())
            .map(|i| sizes[i].0)
            .fold(0.0, f64::max);
        let mut rows: Vec<Vec<usize>> = Vec::new();
        let mut row_of = vec![0; sizes.len()];
        for i in (0..sizes.len()).filter(|&i| parent(i).is_none()) {
            row_of[i] = rows.len();
            rows.push(vec![i]);
        }
        for i in 0..sizes.len() {
            if let Some(p) = parent(i) {
                rows[row_of[p]].push(i);
            }
        }
        let mut origins = vec![(0.0, 0.0); sizes.len()];
        let (mut y, mut w) = (0.0, main_w);
        for row in &rows {
            let main = row[0];
            let mut x = (main_w - sizes[main].0) / 2.0;
            let mut h: f64 = 0.0;
            for &i in row {
                origins[i] = (x, y);
                x += sizes[i].0 + GAP;
                h = h.max(sizes[i].1);
            }
            w = w.max(x - GAP);
            y += h + GAP;
        }
        DocLayout {
            origins,
            sizes: sizes.to_vec(),
            w,
            h: (y - GAP).max(0.0),
            rows,
        }
    }

    pub fn origin(&self, i: usize) -> (f64, f64) {
        self.origins.get(i).copied().unwrap_or_default()
    }

    /// Page at a notebook height (the page of its own in that row): boundary in the middle of the gap.
    pub fn page_at(&self, y: f64) -> usize {
        self.rows.get(self.row_at(y)).map_or(0, |r| r[0])
    }

    /// Page at a notebook point: the row by height, in it the page by the middle of the gaps.
    pub fn page_at_point(&self, x: f64, y: f64) -> usize {
        let Some(row) = self.rows.get(self.row_at(y)) else {
            return 0;
        };
        let mut page = row[0];
        for &i in &row[1..] {
            if x > self.origins[i].0 - GAP / 2.0 {
                page = i;
            }
        }
        page
    }

    fn row_at(&self, y: f64) -> usize {
        let bottom = |row: &Vec<usize>| {
            row.iter()
                .map(|&i| self.origins[i].1 + self.sizes[i].1)
                .fold(f64::MIN, f64::max)
        };
        let mut r = 0;
        while r + 1 < self.rows.len() && y > bottom(&self.rows[r]) + GAP / 2.0 {
            r += 1;
        }
        r
    }

    /// Left edge, top and size of the row of page `i` (notebook points), for fitting a page with its comment pages.
    pub fn row_rect(&self, i: usize) -> Option<(f64, f64, f64, f64)> {
        let row = self.rows.iter().find(|r| r.contains(&i))?;
        let (x0, y0) = self.origins[row[0]];
        let right = row
            .iter()
            .map(|&j| self.origins[j].0 + self.sizes[j].0)
            .fold(f64::MIN, f64::max);
        let bottom = row
            .iter()
            .map(|&j| self.origins[j].1 + self.sizes[j].1)
            .fold(f64::MIN, f64::max);
        Some((x0, y0, right - x0, bottom - y0))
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
    fn comment_pages_lie_right_of_their_page_and_the_row_is_as_high_as_its_highest_page() {
        // Page 0 (A4) with an A5 comment page and a high comment page; page 2 without.
        let sizes = [
            (595.0, 842.0),
            (420.0, 595.0),
            (300.0, 1000.0),
            (595.0, 842.0),
        ];
        let l = DocLayout::with_parents(&sizes, &[None, Some(0), Some(0), None]);
        assert_eq!(l.rows, [vec![0, 1, 2], vec![3]]);
        assert_eq!(l.origins[0], (0.0, 0.0));
        assert_eq!(l.origins[1], (595.0 + GAP, 0.0));
        assert_eq!(l.origins[2], (595.0 + GAP + 420.0 + GAP, 0.0));
        assert_eq!(
            l.origins[3],
            (0.0, 1000.0 + GAP),
            "below the highest page of the row"
        );
        assert_eq!(l.w, 595.0 + 420.0 + 300.0 + 2.0 * GAP);
        assert_eq!(l.h, 1000.0 + GAP + 842.0);
        assert_eq!(l.page_at(100.0), 0);
        assert_eq!(l.page_at(1000.0 + GAP), 3);
        assert_eq!(l.page_at_point(100.0, 100.0), 0);
        assert_eq!(l.page_at_point(595.0 + GAP / 2.0 + 1.0, 100.0), 1);
        assert_eq!(l.page_at_point(1300.0, 900.0), 2);
        assert_eq!(l.page_at_point(1300.0, 1100.0), 3, "next row");
        assert_eq!(l.row_rect(1), Some((0.0, 0.0, l.w, 1000.0)));
        // Without parents, as before.
        assert_eq!(DocLayout::new(&sizes[..2]).origins[1], (87.5, 842.0 + GAP));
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
