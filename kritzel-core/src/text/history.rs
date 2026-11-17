//! Undo/redo inside an open text box (independent of the page's undo).
//!
//! The UI reports the current state once per frame ([`History::observe`]). If it has changed, the
//! previous state goes onto the undo stack. Fast typing (gaps under one second) and ongoing
//! dragging are merged into one step each; everything else (formatting, list, paste) is its own
//! step. What counts as "equal" is decided by the state's `PartialEq` (the caret usually is not part of it).

/// Kind of a change, for merging.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeKind {
    Typing,
    Drag,
    Other,
}

/// Time window in which typing is merged into one step.
pub const MERGE_MS: f64 = 1000.0;
/// At most this many steps.
pub const LIMIT: usize = 200;

#[derive(Clone, Debug)]
pub struct History<T> {
    undo: Vec<T>,
    redo: Vec<T>,
    last: T,
    last_kind: Option<ChangeKind>,
    last_at: f64,
}

impl<T: Clone + PartialEq> History<T> {
    pub fn new(initial: T) -> History<T> {
        History {
            undo: Vec::new(),
            redo: Vec::new(),
            last: initial,
            last_kind: None,
            last_at: f64::NEG_INFINITY,
        }
    }

    /// Report the current state. `kind` describes the change since the last call.
    pub fn observe(&mut self, current: &T, kind: ChangeKind, now_ms: f64) {
        if *current == self.last {
            return;
        }
        let merge = match (kind, self.last_kind) {
            (ChangeKind::Typing, Some(ChangeKind::Typing)) => now_ms - self.last_at < MERGE_MS,
            (ChangeKind::Drag, Some(ChangeKind::Drag)) => true,
            _ => false,
        };
        if !merge {
            self.undo.push(self.last.clone());
            if self.undo.len() > LIMIT {
                self.undo.remove(0);
            }
            self.redo.clear();
        }
        self.last = current.clone();
        self.last_kind = Some(kind);
        self.last_at = now_ms;
    }

    /// One step back: returns the state that should apply now.
    pub fn undo(&mut self, current: &T) -> Option<T> {
        let prev = self.undo.pop()?;
        self.redo.push(current.clone());
        self.restored(prev)
    }

    /// One step forward.
    pub fn redo(&mut self, current: &T) -> Option<T> {
        let next = self.redo.pop()?;
        self.undo.push(current.clone());
        self.restored(next)
    }

    fn restored(&mut self, state: T) -> Option<T> {
        self.last = state.clone();
        // Afterwards a new step always begins.
        self.last_kind = None;
        Some(state)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ChangeKind::*;

    #[test]
    fn tippen_wird_zusammengefasst_anderes_nicht() {
        let mut h = History::new(String::new());
        h.observe(&"a".into(), Typing, 0.0);
        h.observe(&"ab".into(), Typing, 300.0);
        h.observe(&"abc".into(), Typing, 600.0);
        h.observe(&"ABC".into(), Other, 700.0);
        h.observe(&"ABCd".into(), Typing, 2000.0);
        h.observe(&"ABCde".into(), Typing, 3500.0);
        assert_eq!(
            h.undo(&"ABCde".into()).as_deref(),
            Some("ABCd"),
            "Pause > 1 s = neuer Schritt"
        );
        assert_eq!(h.undo(&"ABCd".into()).as_deref(), Some("ABC"));
        assert_eq!(h.undo(&"ABC".into()).as_deref(), Some("abc"));
        assert_eq!(h.undo(&"abc".into()).as_deref(), Some(""));
        assert_eq!(h.undo(&"".into()), None);
        assert_eq!(h.redo(&"".into()).as_deref(), Some("abc"));
        assert_eq!(h.redo(&"abc".into()).as_deref(), Some("ABC"));
    }

    #[test]
    fn neue_aenderung_verwirft_wiederholen_ziehen_ist_ein_schritt() {
        let mut h = History::new(0);
        for x in 1..=10 {
            h.observe(&x, Drag, x as f64);
        }
        assert_eq!(h.undo(&10), Some(0), "ganzes Ziehen ein Schritt");
        assert!(h.can_redo());
        h.observe(&5, Other, 100.0);
        assert!(!h.can_redo(), "neue Änderung verwirft Wiederholen");
        assert_eq!(h.undo(&5), Some(0));
        // An equal state does not count.
        h.observe(&0, Other, 200.0);
        assert!(!h.can_undo());
    }
}
