//! Double/triple tap with the pen tip from the legacy Android InkPageView.endDraw.
//! A first dot stays provisional for 440 ms; the host does not store gesture points as ink.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TapResult {
    None,
    Pending { deadline_ms: u64 },
    Double,
    Triple,
}
#[derive(Clone, Copy)]
struct Contact {
    time: u64,
    x: f64,
    y: f64,
    max_move_sq: f64,
}
#[derive(Clone, Copy)]
struct Tap {
    time: u64,
    x: f64,
    y: f64,
}
#[derive(Default)]
pub struct TipGestures {
    down: Option<Contact>,
    first: Option<Tap>,
    double: Option<Tap>,
    /// End of the last stroke or of the last tap that counted as writing (survives `cancel`).
    last_ink: Option<u64>,
}
/// No writing may have happened this long before a tap for it to be a double/triple tap command.
/// Otherwise dots in "…", ":" or "!" would switch tools (bug list 2026-11-11).
pub const QUIET_MS: u64 = 1000;
impl TipGestures {
    pub fn has_sequence(&self) -> bool {
        self.down.is_some() || self.first.is_some() || self.double.is_some()
    }
    pub fn cancel(&mut self) {
        self.down = None;
        self.first = None;
        self.double = None;
    }
    pub fn can_continue(&self, now: u64, x: f64, y: f64) -> bool {
        self.first
            .is_some_and(|t| now >= t.time && now - t.time < 420 && (x - t.x).hypot(y - t.y) < 12.)
            || self.double.is_some_and(|t| {
                now >= t.time && now - t.time < 650 && (x - t.x).hypot(y - t.y) < 26.
            })
    }
    pub fn begin(&mut self, now: u64, x: f64, y: f64, stylus: bool, tool_eligible: bool) {
        let triple_window = self
            .double
            .is_some_and(|t| now >= t.time && now - t.time < 650);
        if !stylus || !x.is_finite() || !y.is_finite() || !(tool_eligible || triple_window) {
            self.cancel();
            return;
        }
        self.down = Some(Contact {
            time: now,
            x,
            y,
            max_move_sq: 0.,
        });
    }
    /// false means: no longer a short tip tap; an earlier provisional dot can be committed.
    pub fn moved(&mut self, x: f64, y: f64) -> bool {
        if !x.is_finite() || !y.is_finite() {
            self.down = None;
            return false;
        }
        if let Some(down) = &mut self.down {
            down.max_move_sq = down
                .max_move_sq
                .max((x - down.x).powi(2) + (y - down.y).powi(2));
            return down.max_move_sq < 49.;
        }
        false
    }
    /// A short contact, even when the multi-tap commands are switched off.
    pub fn is_short_tap(&mut self, now: u64, x: f64, y: f64) -> bool {
        self.moved(x, y)
            && self.down.is_some_and(|down| {
                now.checked_sub(down.time)
                    .is_some_and(|elapsed| elapsed < 260)
            })
    }

    pub fn release(
        &mut self,
        now: u64,
        x: f64,
        y: f64,
        double_enabled: bool,
        triple_enabled: bool,
    ) -> TapResult {
        let short_tap = self.is_short_tap(now, x, y);
        let Some(down) = self.down.take() else {
            return TapResult::None;
        };
        // Not a short tap (a stroke) or a tap shortly after writing: ordinary writing, not a command.
        let recent = self
            .last_ink
            .is_some_and(|t| down.time >= t && down.time - t < QUIET_MS);
        if !(short_tap && (double_enabled || triple_enabled)) || recent {
            self.first = None;
            self.double = None;
            self.last_ink = Some(now);
            return TapResult::None;
        }
        if triple_enabled
            && self.double.is_some_and(|t| {
                now >= t.time && now - t.time < 650 && (x - t.x).hypot(y - t.y) < 26.
            })
        {
            self.cancel();
            return TapResult::Triple;
        }
        if self
            .first
            .is_some_and(|t| now >= t.time && now - t.time < 420 && (x - t.x).hypot(y - t.y) < 12.)
        {
            self.first = None;
            self.double = Some(Tap { time: now, x, y });
            return TapResult::Double;
        }
        self.first = Some(Tap { time: now, x, y });
        TapResult::Pending {
            deadline_ms: now.saturating_add(440),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn tap(g: &mut TipGestures, time: u64, x: f64) -> TapResult {
        g.begin(time, x, 0., true, true);
        g.release(time + 20, x, 0., true, true)
    }
    #[test]
    fn android_double_and_triple_windows_preserve_zero_timestamp() {
        let mut g = TipGestures::default();
        assert_eq!(tap(&mut g, 0, 0.), TapResult::Pending { deadline_ms: 460 });
        assert_eq!(tap(&mut g, 200, 2.), TapResult::Double);
        g.begin(600, 2., 0., true, false);
        assert_eq!(g.release(620, 2., 0., true, true), TapResult::Triple);
    }
    #[test]
    fn colon_dots_and_separate_taps_are_not_double_taps() {
        let mut g = TipGestures::default();
        tap(&mut g, 0, 0.);
        assert!(!g.can_continue(200, 15., 0.));
        assert!(matches!(tap(&mut g, 200, 15.), TapResult::Pending { .. }));
        assert!(!g.can_continue(1000, 15., 0.));
        assert!(matches!(tap(&mut g, 1000, 15.), TapResult::Pending { .. }));
    }
    #[test]
    fn taps_right_after_writing_are_dots_not_commands() {
        let mut g = TipGestures::default();
        // A stroke ends at 100 ms; two close dots ("…") follow immediately.
        g.begin(0, 0., 0., true, true);
        assert!(!g.moved(30., 0.));
        assert_eq!(g.release(100, 30., 0., true, true), TapResult::None);
        assert_eq!(tap(&mut g, 300, 40.), TapResult::None);
        assert_eq!(tap(&mut g, 500, 44.), TapResult::None);
        assert_eq!(tap(&mut g, 700, 47.), TapResult::None);
        // After one second of rest a double tap is a command again.
        assert!(matches!(tap(&mut g, 2000, 50.), TapResult::Pending { .. }));
        assert_eq!(tap(&mut g, 2200, 52.), TapResult::Double);
    }

    #[test]
    fn long_or_moving_contacts_are_ink_and_never_gestures() {
        let mut g = TipGestures::default();
        g.begin(0, 0., 0., true, true);
        assert!(!g.moved(7., 0.));
        assert_eq!(g.release(20, 0., 0., true, true), TapResult::None);
        g.begin(50, 0., 0., true, true);
        assert_eq!(g.release(310, 0., 0., true, true), TapResult::None);
    }
    #[test]
    fn mouse_disabled_cancel_and_invalid_coordinates_never_trigger() {
        let mut g = TipGestures::default();
        tap(&mut g, 0, 0.);
        g.begin(200, 0., 0., false, true);
        assert_eq!(g.release(220, 0., 0., true, true), TapResult::None);
        tap(&mut g, 300, 0.);
        g.cancel();
        assert!(matches!(tap(&mut g, 400, 0.), TapResult::Pending { .. }));
        g.begin(600, 0., 0., true, true);
        assert_eq!(g.release(620, 0., 0., false, false), TapResult::None);
        g.begin(700, 0., 0., true, true);
        assert_eq!(g.release(720, f64::NAN, 0., true, true), TapResult::None);
    }
}
