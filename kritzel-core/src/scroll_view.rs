//! Continuous view ("Seiten im Heft: Scrollen", pages in notebook: scroll), rules without UI, like the web app (`Pane`
//! in `kritzel-web/src/main.ts`):
//!
//! - All pages lie below each other, spacing [`GAP`], horizontally centered on the widest page. Comment pages
//!   ([`crate::page_attach`]) lie to the right of their page, at its top ([`DocLayout::with_parents`]).
//!
//! - Current page = page under the pointer, otherwise the one in the middle of the window; the boundary lies in the
//!   middle of the gap between two pages.
//! - The whole notebook stays in the window: margin [`MARGIN`]; if it fits, it is centered.
//! - Momentum when swiping with a finger ([`FlingTracker`], [`Fling`]) or a touchpad ([`TouchpadScroll`]); mouse wheel
//!   notches glide ([`WheelGlide`]).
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
        let fling = self.velocity(t_ms, FLING_MAX);
        self.samples.clear();
        fling
    }

    /// The momentum a release at `t_ms` would give, at most `max` points per second; keeps the samples.
    pub fn velocity(&self, t_ms: f64, max: f64) -> Option<Fling> {
        let s = &self.samples;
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
        if sp > max {
            vx *= max / sp;
            vy *= max / sp;
        }
        Some(Fling { vx, vy })
    }
}

/// Once a step is this late, the momentum starts (Windows sends a step about every 8 ms while the fingers move; user
/// report 2026-12-15: after a fast swipe the page stood still for a moment before it carried on). Short pauses of the
/// fingers that are longer than this start the momentum too early; the steps that follow make up for it
/// ([`TouchpadScroll::step`]).
pub const TOUCHPAD_COAST_MS: f64 = 20.0;
/// Without a step for this long, the fingers on the touchpad count as lifted: a new step starts a new swipe.
pub const TOUCHPAD_LIFT_MS: f64 = 50.0;
/// After a swipe whose momentum started, Windows sends its own momentum as one lone, large wheel message in the
/// same direction, about 200–400 ms after the last step (scroll traces 2026-12-15: after every fast swipe, up to 2300
/// points at once, a second smaller one sometimes 300 ms later). Kritzel's momentum already carries on, so such a
/// message within this time after the last step is held back ([`TouchpadScroll::step`]).
pub const TOUCHPAD_AFTERGLOW_MS: f64 = 700.0;
/// A held-back message followed by another one within this time was the start of a new swipe: both move the view.
/// Windows sends steps about every 8 ms while the fingers move.
pub const TOUCHPAD_HOLD_MS: f64 = 40.0;
/// Most a swipe's first step moves at once (points). Windows' first message often brings 2-3 times the movement of
/// the next ones, everything the fingers moved before it took them for a scroll (scroll traces 2026-12-15: 39 of 94
/// swipes); applied at once it made the page hop. The rest follows with the next steps, at most half a step more each.
pub const TOUCHPAD_FIRST_STEP: f64 = 24.0;
/// Highest touchpad momentum (points per second). Fast touchpad swipes reach 11000–17000; the finger-swipe limit
/// ([`FLING_MAX`]) made the page carry on at less than half the speed of the fingers.
pub const TOUCHPAD_FLING_MAX: f64 = 15000.0;

/// Touchpad scrolling where the system adds no momentum of its own (user report 2026-12-14: on Windows the classic
/// wheel message arrives only while the fingers move, so the page stopped dead on lifting them). The steps move the
/// view at once; once none came for [`TOUCHPAD_COAST_MS`], the speed of the last 100 ms carries on as a [`Fling`],
/// like a finger swipe on the screen. If the fingers were still on the touchpad, the next steps first make up for
/// the distance the momentum already covered ([`Self::coasted`]), so the page never runs back. Positions are the
/// summed steps in screen points.
#[derive(Clone, Debug, Default)]
pub struct TouchpadScroll {
    tracker: FlingTracker,
    pos: (f64, f64),
    last_ms: Option<f64>,
    /// The momentum of these steps has started.
    coasting: bool,
    /// Distance the momentum covered while the fingers may still be on the touchpad.
    credit: (f64, f64),
    /// A lone step held back after the momentum started: time and movement ([`TOUCHPAD_AFTERGLOW_MS`]).
    held: Option<(f64, f64, f64)>,
    /// Movement of a swipe's first step that is still to come ([`TOUCHPAD_FIRST_STEP`]).
    lag: (f64, f64),
}

impl TouchpadScroll {
    /// A step of `(dx, dy)` screen points at `t_ms`. Returns the movement to apply now: the step, less what an early
    /// momentum already moved in the same direction. `None`: the step is held back, the running momentum goes on
    /// (Windows' own momentum after a swipe, [`TOUCHPAD_AFTERGLOW_MS`]).
    pub fn step(&mut self, t_ms: f64, dx: f64, dy: f64) -> Option<(f64, f64)> {
        if let Some((held_ms, hx, hy)) = self.held.take() {
            if t_ms - held_ms < TOUCHPAD_HOLD_MS {
                // Another step right after it: a new swipe began, the held step was its first.
                *self = Self::default();
                let (ax, ay) = self.record(held_ms, hx, hy);
                let (bx, by) = self.record(t_ms, dx, dy);
                return Some((ax + bx, ay + by));
            }
        }
        let after = self.last_ms.map_or(f64::INFINITY, |last| t_ms - last);
        let onward = dx * self.pos.0 + dy * self.pos.1 > 0.0;
        if self.coasting && onward && (TOUCHPAD_LIFT_MS..TOUCHPAD_AFTERGLOW_MS).contains(&after) {
            self.held = Some((t_ms, dx, dy));
            return None;
        }
        Some(self.record(t_ms, dx, dy))
    }

    fn record(&mut self, t_ms: f64, dx: f64, dy: f64) -> (f64, f64) {
        let start = !self.swiping(t_ms);
        if start {
            *self = Self::default();
        }
        self.coasting = false;
        self.pos.0 += dx;
        self.pos.1 += dy;
        self.tracker.push(t_ms, self.pos.0, self.pos.1);
        self.last_ms = Some(t_ms);
        let (x, y) = (
            take_credit(dx, &mut self.credit.0),
            take_credit(dy, &mut self.credit.1),
        );
        if start {
            // The first step of a swipe: at most TOUCHPAD_FIRST_STEP now, the rest later.
            let size = x.hypot(y);
            if size > TOUCHPAD_FIRST_STEP {
                let now = TOUCHPAD_FIRST_STEP / size;
                self.lag = (x * (1.0 - now), y * (1.0 - now));
                return (x * now, y * now);
            }
            return (x, y);
        }
        (catch_up(x, &mut self.lag.0), catch_up(y, &mut self.lag.1))
    }

    /// The part of a swipe's first step not yet moved ([`TOUCHPAD_FIRST_STEP`]), once its momentum starts: the
    /// caller lets it glide in, so a lone large step still arrives in full.
    pub fn take_lag(&mut self) -> (f64, f64) {
        std::mem::take(&mut self.lag)
    }

    /// Whether a swipe is under way: its last step came less than [`TOUCHPAD_LIFT_MS`] ago.
    pub fn swiping(&self, t_ms: f64) -> bool {
        self.last_ms
            .is_some_and(|last| t_ms - last < TOUCHPAD_LIFT_MS)
    }

    /// Time in ms until [`Self::swiping`] ends, while it lasts.
    pub fn swipe_left_ms(&self, t_ms: f64) -> Option<f64> {
        self.last_ms
            .map(|last| last + TOUCHPAD_LIFT_MS - t_ms)
            .filter(|left| *left > 0.0)
    }

    /// Whether steps are running and their momentum has not started yet.
    pub fn running(&self) -> bool {
        self.last_ms.is_some() && !self.coasting
    }

    /// Time in ms until [`Self::lift`] can start the momentum; `None` without running steps.
    pub fn waiting_ms(&self, t_ms: f64) -> Option<f64> {
        if self.coasting {
            return None;
        }
        self.last_ms
            .map(|last| (last + TOUCHPAD_COAST_MS - t_ms).max(0.0))
    }

    /// Once no step came for [`TOUCHPAD_COAST_MS`]: the momentum to carry on with, if the steps were fast enough.
    /// Starts it at most once per pause.
    pub fn lift(&mut self, t_ms: f64) -> Option<Fling> {
        let last = self.last_ms?;
        if self.coasting || t_ms - last < TOUCHPAD_COAST_MS {
            return None;
        }
        self.coasting = true;
        self.tracker.velocity(last, TOUCHPAD_FLING_MAX)
    }

    /// The momentum moved the view by `(dx, dy)` at `t_ms`: if the fingers turn out to be still on the touchpad,
    /// the next steps make up for it.
    pub fn coasted(&mut self, t_ms: f64, dx: f64, dy: f64) {
        if self.coasting && self.swiping(t_ms) {
            self.credit.0 += dx;
            self.credit.1 += dy;
        }
    }

    /// Something else took over the view: no momentum from these steps.
    pub fn cancel(&mut self) {
        *self = Self::default();
    }
}

/// A step plus some of the first step's movement still to come (`lag`): at most half the step more, in its
/// direction; a step back drops the rest.
fn catch_up(step: f64, lag: &mut f64) -> f64 {
    if step == 0.0 || *lag == 0.0 {
        return step;
    }
    if step.signum() != lag.signum() {
        *lag = 0.0;
        return step;
    }
    let more = if lag.abs() <= step.abs() * 0.5 {
        std::mem::take(lag)
    } else {
        let more = step * 0.5;
        *lag -= more;
        more
    };
    step + more
}

/// The part of a step still to apply after an early momentum moved `credit` ahead: steps in the same direction use
/// the credit up first, a step back drops it.
fn take_credit(step: f64, credit: &mut f64) -> f64 {
    if step == 0.0 || *credit == 0.0 {
        return step;
    }
    if step.signum() != credit.signum() {
        *credit = 0.0;
        return step;
    }
    if step.abs() >= credit.abs() {
        let rest = step - *credit;
        *credit = 0.0;
        rest
    } else {
        *credit -= step;
        0.0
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

/// Stiffness of the mouse wheel glide (1/s). A notch is about half done after 0.12 s and 95 % done after 0.34 s; at
/// four notches per second the view keeps moving between them (speed between about 700 and 170 points per second)
/// instead of jumping and stopping (egui's own smoothing: 90 % within 0.1 s, then standing still until the next notch).
pub const WHEEL_GLIDE_STIFFNESS: f64 = 14.0;
/// Below this distance (points) and speed (points per second) the glide is over and the rest is moved at once.
const WHEEL_GLIDE_REST: f64 = 0.5;
const WHEEL_GLIDE_STOP_SPEED: f64 = 8.0;

/// Mouse wheel glide (user report 2026-12-14: scrolling with the wheel went a step, stood still, went a step).
///
/// Each wheel notch moves the target; the view follows it like a critically damped spring: it starts gently, never
/// overshoots, and a notch arriving while the view still moves keeps the current speed, so a turning wheel gives one
/// continuous movement. Screen points, per axis; the step is the exact solution of the spring, so it does not depend on
/// the frame rate.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WheelGlide {
    /// Distance still to go to the target.
    pub remaining: (f64, f64),
    /// Current speed of the view (points per second).
    pub velocity: (f64, f64),
}

impl WheelGlide {
    /// A new notch: the target moves by `(dx, dy)`.
    pub fn add(&mut self, dx: f64, dy: f64) {
        self.remaining.0 += dx;
        self.remaining.1 += dy;
    }

    /// Movement for the next `dt` seconds (at most 0.1 s per step).
    pub fn step(&mut self, dt: f64) -> (f64, f64) {
        let dt = dt.clamp(0.0, 0.1);
        let w = WHEEL_GLIDE_STIFFNESS;
        let e = (-w * dt).exp();
        let axis = |r: f64, v: f64| {
            // u = position - target, critically damped: u(t) = (u0 + (v0 + w u0) t) e^(-wt).
            let u = -r;
            let c = v + w * u;
            let u_next = (u + c * dt) * e;
            let v_next = (v - w * c * dt) * e;
            (u_next - u, -u_next, v_next)
        };
        let (mx, rx, vx) = axis(self.remaining.0, self.velocity.0);
        let (my, ry, vy) = axis(self.remaining.1, self.velocity.1);
        self.remaining = (rx, ry);
        self.velocity = (vx, vy);
        if !self.moving() {
            // Close enough: the rest now, so the view ends exactly where the notches lead.
            let rest = self.remaining;
            *self = Self::default();
            return (mx + rest.0, my + rest.1);
        }
        (mx, my)
    }

    /// Still on its way.
    pub fn moving(&self) -> bool {
        self.remaining.0.hypot(self.remaining.1) > WHEEL_GLIDE_REST
            || self.velocity.0.hypot(self.velocity.1) > WHEEL_GLIDE_STOP_SPEED
    }

    /// After the step: the view moved less than wanted on an axis (edge of the notebook), so that axis stops.
    pub fn after_step(&mut self, wanted: (f64, f64), moved: (f64, f64)) {
        if (moved.0 - wanted.0).abs() > 0.5 {
            self.remaining.0 = 0.0;
            self.velocity.0 = 0.0;
        }
        if (moved.1 - wanted.1).abs() > 0.5 {
            self.remaining.1 = 0.0;
            self.velocity.1 = 0.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs a glide at 120 frames per second with notches of `notch` points at the given times; returns the movement
    /// per frame.
    fn glide_frames(notches: &[f64], notch: f64, seconds: f64) -> Vec<f64> {
        let dt = 1.0 / 120.0;
        let mut glide = WheelGlide::default();
        let mut out = Vec::new();
        let mut next = 0;
        for k in 0..(seconds / dt) as usize {
            let t = k as f64 * dt;
            while next < notches.len() && notches[next] <= t {
                glide.add(0.0, notch);
                next += 1;
            }
            out.push(glide.step(dt).1);
        }
        out
    }

    #[test]
    fn a_wheel_notch_glides_the_whole_way_and_starts_gently() {
        let frames = glide_frames(&[0.0], 120.0, 1.5);
        let total: f64 = frames.iter().sum();
        assert!(
            (total - 120.0).abs() < 1e-9,
            "ends exactly on target: {total}"
        );
        assert!(frames.iter().all(|m| *m >= 0.0), "never overshoots");
        // egui moved 25 % of a notch in the first 120 Hz frame; the glide starts gently.
        assert!(frames[0] < 0.05 * 120.0, "first frame {}", frames[0]);
        let peak = frames.iter().cloned().fold(0.0, f64::max);
        assert!(peak < 0.1 * 120.0, "no jump: largest frame {peak}");
        let done = frames.iter().position(|m| *m == 0.0).unwrap() as f64 / 120.0;
        assert!(done < 0.6, "over after {done} s");
    }

    #[test]
    fn a_turning_wheel_moves_on_between_the_notches() {
        // Four notches per second as in the user's recording.
        let notches: Vec<f64> = (0..6).map(|i| i as f64 * 0.25).collect();
        let frames = glide_frames(&notches, 120.0, 3.0);
        // From the second notch on, until the last one: always moving, the speed does not drop below a sixth of its
        // peak (egui's smoothing: about 0.3 %).
        let range = &frames[30..(1.25 * 120.0) as usize];
        let (lo, hi) = range
            .iter()
            .fold((f64::MAX, 0.0f64), |(lo, hi), m| (lo.min(*m), hi.max(*m)));
        assert!(lo > hi / 6.0, "slowest {lo}, fastest {hi} per frame");
        let total: f64 = frames.iter().sum();
        assert!((total - 720.0).abs() < 1e-9, "{total}");
    }

    #[test]
    fn the_glide_does_not_depend_on_the_frame_rate() {
        let mut fast = WheelGlide::default();
        let mut slow = WheelGlide::default();
        fast.add(0.0, 200.0);
        slow.add(0.0, 200.0);
        let a: f64 = (0..24).map(|_| fast.step(1.0 / 240.0).1).sum();
        let b: f64 = (0..6).map(|_| slow.step(1.0 / 60.0).1).sum();
        assert!((a - b).abs() < 1e-6, "{a} vs {b}");
    }

    #[test]
    fn a_fast_touchpad_swipe_carries_on_after_the_fingers_lift() {
        let mut pad = TouchpadScroll::default();
        // 12 steps of 20 points every 8 ms: 2500 points per second.
        for k in 0..12 {
            pad.step(k as f64 * 8.0, 0.0, -20.0).unwrap();
        }
        let last = 11.0 * 8.0;
        assert_eq!(pad.waiting_ms(last + 10.0), Some(TOUCHPAD_COAST_MS - 10.0));
        assert!(pad.lift(last + 10.0).is_none(), "fingers may still move");
        let fling = pad.lift(last + TOUCHPAD_COAST_MS).expect("momentum");
        assert!((fling.vy + 2500.0).abs() < 1.0, "{fling:?}");
        assert_eq!(fling.vx, 0.0);
        assert_eq!(pad.waiting_ms(last + 100.0), None, "over");
        assert!(pad.lift(last + 30.0).is_none(), "only once");
    }

    #[test]
    fn a_fast_touchpad_swipe_keeps_its_speed_up_to_the_touchpad_limit() {
        let mut pad = TouchpadScroll::default();
        // 120 points every 8 ms: 15000 points per second, faster than a finger swipe may carry on.
        for k in 0..12 {
            pad.step(k as f64 * 8.0, 0.0, -120.0).unwrap();
        }
        let fling = pad.lift(11.0 * 8.0 + TOUCHPAD_COAST_MS).expect("momentum");
        assert!(-fling.vy > FLING_MAX * 2.0, "{fling:?}");
        assert!(-fling.vy <= TOUCHPAD_FLING_MAX + 1e-9, "{fling:?}");
    }

    #[test]
    fn steps_after_an_early_momentum_make_up_for_its_distance() {
        let mut pad = TouchpadScroll::default();
        for k in 0..12 {
            pad.step(k as f64 * 8.0, 0.0, -20.0).unwrap();
        }
        let last = 11.0 * 8.0;
        assert!(pad.lift(last + TOUCHPAD_COAST_MS).is_some());
        // The momentum ran 45 points ahead, then the fingers moved on: the steps first make up for it.
        pad.coasted(last + 25.0, 0.0, -45.0);
        assert_eq!(pad.step(last + 30.0, 0.0, -20.0), Some((0.0, 0.0)));
        assert_eq!(pad.step(last + 38.0, 0.0, -20.0), Some((0.0, 0.0)));
        assert_eq!(pad.step(last + 46.0, 0.0, -20.0), Some((0.0, -15.0)));
        assert_eq!(pad.step(last + 54.0, 0.0, -20.0), Some((0.0, -20.0)));
        assert!(
            pad.running(),
            "steps run again, the next pause may start a momentum"
        );
    }

    #[test]
    fn a_step_back_or_a_new_swipe_drops_the_credit() {
        let mut pad = TouchpadScroll::default();
        for k in 0..12 {
            pad.step(k as f64 * 8.0, 0.0, -20.0).unwrap();
        }
        let last = 11.0 * 8.0;
        pad.lift(last + TOUCHPAD_COAST_MS);
        pad.coasted(last + 25.0, 0.0, -45.0);
        assert_eq!(pad.step(last + 30.0, 0.0, 10.0), Some((0.0, 10.0)), "back");
        pad.lift(last + 30.0 + TOUCHPAD_COAST_MS);
        pad.coasted(last + 55.0, 0.0, 30.0);
        // Long after the momentum started: a new swipe, the old credit no longer counts.
        assert_eq!(pad.step(last + 200.0, 0.0, 20.0), Some((0.0, 20.0)));
    }

    /// Scroll traces 2026-12-15: after a fast swipe Windows sends its own momentum as one lone, large message
    /// 200–400 ms later. It made the view jump (on a single page it could even turn the page); Kritzel's momentum
    /// already carries on, so it is dropped. A new swipe in the same direction still moves, one step later.
    #[test]
    fn windows_lone_momentum_message_after_a_swipe_is_dropped() {
        let mut pad = TouchpadScroll::default();
        for k in 0..12 {
            pad.step(k as f64 * 8.0, 0.0, -40.0).unwrap();
        }
        let last = 11.0 * 8.0;
        assert!(pad.lift(last + TOUCHPAD_COAST_MS).is_some());
        // Windows' lump 250 ms after the last step: held back, then dropped because nothing follows.
        assert_eq!(pad.step(last + 250.0, 0.0, -2300.0), None);
        assert_eq!(
            pad.step(last + 550.0, 0.0, -170.0),
            None,
            "a second, smaller one"
        );
        // A new swipe in the same direction: its first step is held, the second brings both.
        assert_eq!(pad.step(last + 600.0, 0.0, -60.0), None);
        // Both arrive, the first one spread out (TOUCHPAD_FIRST_STEP): 24 + 20 + 10 now, the rest with the next step.
        assert_eq!(pad.step(last + 608.0, 0.0, -20.0), Some((0.0, -54.0)));
        assert!(pad.running());
        assert_eq!(pad.step(last + 616.0, 0.0, -20.0), Some((0.0, -30.0)));
        assert_eq!(pad.step(last + 624.0, 0.0, -20.0), Some((0.0, -30.0)));
        assert_eq!(pad.step(last + 632.0, 0.0, -20.0), Some((0.0, -26.0)));
        assert_eq!(
            pad.step(last + 640.0, 0.0, -20.0),
            Some((0.0, -20.0)),
            "caught up"
        );
        // Long after a swipe every step moves at once again.
        pad.lift(last + 700.0);
        assert_eq!(pad.step(last + 2000.0, 0.0, -20.0), Some((0.0, -20.0)));
    }

    #[test]
    fn a_large_first_step_is_spread_over_the_next_steps() {
        let mut pad = TouchpadScroll::default();
        // Windows' first message of a swipe brings 60 points, the next ones 20 each.
        assert_eq!(pad.step(0.0, 0.0, -60.0), Some((0.0, -24.0)));
        let mut moved = 24.0;
        for k in 1..=4 {
            let (_, y) = pad.step(k as f64 * 8.0, 0.0, -20.0).unwrap();
            assert!(-y <= 30.0 + 1e-9, "at most half a step more: {y}");
            moved -= y;
        }
        assert!(
            (moved - 140.0).abs() < 1e-9,
            "the page ends up under the fingers: {moved}"
        );
        // Small first steps move at once.
        let mut pad = TouchpadScroll::default();
        assert_eq!(pad.step(0.0, 0.0, -20.0), Some((0.0, -20.0)));
    }

    #[test]
    fn a_swipe_back_after_the_momentum_moves_at_once() {
        let mut pad = TouchpadScroll::default();
        for k in 0..12 {
            pad.step(k as f64 * 8.0, 0.0, -40.0).unwrap();
        }
        let last = 11.0 * 8.0;
        pad.lift(last + TOUCHPAD_COAST_MS);
        assert_eq!(pad.step(last + 250.0, 0.0, 20.0), Some((0.0, 20.0)));
    }

    #[test]
    fn a_slow_touchpad_movement_stops_where_the_fingers_stop() {
        let mut pad = TouchpadScroll::default();
        // 1 point every 16 ms: about 60 points per second, below the momentum threshold.
        for k in 0..20 {
            pad.step(k as f64 * 16.0, 0.0, 1.0).unwrap();
        }
        assert!(pad.lift(19.0 * 16.0 + TOUCHPAD_COAST_MS).is_none());
        assert_eq!(pad.waiting_ms(1000.0), None);
    }

    #[test]
    fn the_edge_stops_the_glide_on_its_axis() {
        let mut glide = WheelGlide::default();
        glide.add(40.0, 300.0);
        let wanted = glide.step(0.05);
        glide.after_step(wanted, (wanted.0, 0.0));
        assert_eq!(glide.remaining.1, 0.0);
        assert_eq!(glide.velocity.1, 0.0);
        assert!(glide.remaining.0 > 0.0, "sideways goes on");
    }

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
