//! Pomodoro cycle of the focus timer as a pure state machine: focus, short break, focus, … and a long break after
//! a set number of focus rounds. The UI feeds whole elapsed seconds into [`Cycle::advance`] and draws the state; the
//! machine never reads the clock, so it is cheap and testable.

/// One phase of the cycle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Focus,
    ShortBreak,
    LongBreak,
}

impl Phase {
    pub fn is_break(self) -> bool {
        self != Self::Focus
    }
}

/// Durations and behaviour of the cycle (settings).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config {
    pub focus_minutes: u32,
    pub short_break_minutes: u32,
    pub long_break_minutes: u32,
    /// Focus rounds until the long break (at least 1).
    pub rounds_until_long: u32,
    /// Start the next phase by itself instead of waiting for a click.
    pub auto_next: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            focus_minutes: 25,
            short_break_minutes: 5,
            long_break_minutes: 15,
            rounds_until_long: 4,
            auto_next: false,
        }
    }
}

impl Config {
    /// Limits every value to a sensible range, so a broken settings file cannot produce a zero-length phase.
    pub fn sanitized(self) -> Self {
        Self {
            focus_minutes: self.focus_minutes.clamp(1, 180),
            short_break_minutes: self.short_break_minutes.clamp(1, 60),
            long_break_minutes: self.long_break_minutes.clamp(1, 120),
            rounds_until_long: self.rounds_until_long.clamp(1, 12),
            auto_next: self.auto_next,
        }
    }

    fn minutes(&self, phase: Phase) -> u32 {
        match phase {
            Phase::Focus => self.focus_minutes,
            Phase::ShortBreak => self.short_break_minutes,
            Phase::LongBreak => self.long_break_minutes,
        }
    }
}

/// A phase that has just ended, returned by [`Cycle::advance`] and [`Cycle::skip`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PhaseEnd {
    pub finished: Phase,
    /// The phase that follows now (running if `auto_next`, otherwise waiting for a start).
    pub next: Phase,
    /// `true` when the time ran out, `false` when it was skipped.
    pub completed: bool,
}

/// State of the running cycle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cycle {
    pub config: Config,
    pub phase: Phase,
    /// Focus round within the current set, counted from 1.
    pub round: u32,
    pub remaining_secs: u64,
    /// Length this phase started with (for the report to a to-do app; grows with "+5 minutes").
    pub planned_secs: u64,
    pub running: bool,
    /// The previous phase has ended and this one waits for a click (only without `auto_next`).
    pub waiting: bool,
    /// Finished focus phases since the cycle started (statistics).
    pub completed_focus: u32,
}

impl Cycle {
    /// Starts a focus phase with the configured length.
    pub fn start(config: Config) -> Self {
        let config = config.sanitized();
        Self::start_phase(config, Phase::Focus, config.minutes(Phase::Focus))
    }

    /// Starts a phase with its own length (the presets "Kurz-Fokus", "Langer Fokus", "Pause").
    pub fn start_phase(config: Config, phase: Phase, minutes: u32) -> Self {
        let secs = u64::from(minutes.max(1)) * 60;
        Self {
            config: config.sanitized(),
            phase,
            round: 1,
            remaining_secs: secs,
            planned_secs: secs,
            running: true,
            waiting: false,
            completed_focus: 0,
        }
    }

    /// Whole seconds are subtracted; returns the phase that ended, if any. With `auto_next` the next phase
    /// runs on; otherwise it waits (paused at its full length) until [`Cycle::resume`].
    pub fn advance(&mut self, elapsed_secs: u64) -> Option<PhaseEnd> {
        if !self.running || elapsed_secs == 0 {
            return None;
        }
        self.remaining_secs = self.remaining_secs.saturating_sub(elapsed_secs);
        if self.remaining_secs == 0 {
            return Some(self.finish(true));
        }
        None
    }

    /// Ends the current phase early and moves on to the next one.
    pub fn skip(&mut self) -> PhaseEnd {
        self.finish(false)
    }

    fn finish(&mut self, completed: bool) -> PhaseEnd {
        let finished = self.phase;
        if finished == Phase::Focus && completed {
            self.completed_focus += 1;
        }
        let next = match finished {
            Phase::Focus if self.round >= self.config.rounds_until_long => Phase::LongBreak,
            Phase::Focus => Phase::ShortBreak,
            Phase::LongBreak => Phase::Focus,
            Phase::ShortBreak => Phase::Focus,
        };
        match (finished, next) {
            (Phase::LongBreak, _) => self.round = 1,
            (Phase::ShortBreak, Phase::Focus) => self.round += 1,
            _ => {}
        }
        self.phase = next;
        self.planned_secs = u64::from(self.config.minutes(next)) * 60;
        self.remaining_secs = self.planned_secs;
        self.running = self.config.auto_next;
        self.waiting = !self.config.auto_next;
        PhaseEnd {
            finished,
            next,
            completed,
        }
    }

    /// Starts the waiting phase or continues a paused one.
    pub fn resume(&mut self) {
        self.running = true;
        self.waiting = false;
    }

    pub fn pause(&mut self) {
        self.running = false;
    }

    /// Adds time to the running phase ("+5 Minuten").
    pub fn extend(&mut self, minutes: u32) {
        let extra = u64::from(minutes) * 60;
        self.remaining_secs = self.remaining_secs.saturating_add(extra);
        self.planned_secs = self.planned_secs.saturating_add(extra);
    }

    /// `MM:SS` of the remaining time (minutes grow past 99 for very long phases).
    pub fn formatted(&self) -> String {
        format!(
            "{:02}:{:02}",
            self.remaining_secs / 60,
            self.remaining_secs % 60
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(auto_next: bool) -> Config {
        Config {
            focus_minutes: 1,
            short_break_minutes: 1,
            long_break_minutes: 2,
            rounds_until_long: 2,
            auto_next,
        }
    }

    #[test]
    fn counts_down_and_formats() {
        let mut c = Cycle::start(cfg(false));
        assert_eq!(c.formatted(), "01:00");
        assert!(c.advance(15).is_none());
        assert_eq!(c.formatted(), "00:45");
    }

    #[test]
    fn follows_the_pomodoro_order_with_a_long_break() {
        let mut c = Cycle::start(cfg(true));
        let order: Vec<Phase> = (0..6)
            .map(|_| {
                let end = c.advance(10_000).expect("phase ends");
                assert!(end.completed);
                end.finished
            })
            .collect();
        assert_eq!(
            order,
            [
                Phase::Focus,
                Phase::ShortBreak,
                Phase::Focus,
                Phase::LongBreak,
                Phase::Focus,
                Phase::ShortBreak
            ]
        );
        assert_eq!(c.completed_focus, 3);
        assert_eq!(c.round, 2);
    }

    #[test]
    fn waits_for_a_click_without_auto_next() {
        let mut c = Cycle::start(cfg(false));
        let end = c.advance(60).unwrap();
        assert_eq!(end.next, Phase::ShortBreak);
        assert!(c.waiting && !c.running);
        assert_eq!(c.formatted(), "01:00");
        assert!(c.advance(30).is_none(), "a waiting phase does not run down");
        c.resume();
        assert!(c.running && !c.waiting);
        assert!(c.advance(30).is_none());
        assert_eq!(c.remaining_secs, 30);
    }

    #[test]
    fn long_break_resets_the_round_counter() {
        let mut c = Cycle::start(cfg(true));
        c.advance(60); // focus 1 -> short break
        c.advance(60); // short break -> focus 2
        assert_eq!(c.round, 2);
        c.advance(60); // focus 2 -> long break
        assert_eq!(c.phase, Phase::LongBreak);
        assert_eq!(c.planned_secs, 120);
        c.advance(120); // long break -> focus, round 1
        assert_eq!((c.phase, c.round), (Phase::Focus, 1));
    }

    #[test]
    fn skipping_does_not_count_as_completed_focus() {
        let mut c = Cycle::start(cfg(false));
        let end = c.skip();
        assert!(!end.completed);
        assert_eq!(c.completed_focus, 0);
        assert_eq!(c.phase, Phase::ShortBreak);
    }

    #[test]
    fn paused_cycle_does_not_run_and_extend_grows_the_plan() {
        let mut c = Cycle::start(cfg(false));
        c.pause();
        assert!(c.advance(500).is_none());
        assert_eq!(c.remaining_secs, 60);
        c.extend(5);
        assert_eq!((c.remaining_secs, c.planned_secs), (360, 360));
    }

    #[test]
    fn sanitizes_broken_settings() {
        let c = Config {
            focus_minutes: 0,
            short_break_minutes: 9999,
            long_break_minutes: 0,
            rounds_until_long: 0,
            auto_next: true,
        }
        .sanitized();
        assert_eq!((c.focus_minutes, c.short_break_minutes), (1, 60));
        assert_eq!((c.long_break_minutes, c.rounds_until_long), (1, 1));
    }
}
