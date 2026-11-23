//! Pen buttons from the legacy Android StylusSignalHub: bindings, combinations and holding.
//! The caller supplies time monotonically in milliseconds; no platform timers.
use crate::settings::{PenBinding, Settings};
use std::collections::{HashMap, HashSet};

/// Pen button actions: id and name. The name is the tool or command itself, as on the ribbon ("Radierer", "Lineal",
/// "Lasso"); how it acts (switching, only while held) is explained by [`action_help`] (user request 2026-11-20).
pub const ACTIONS: &[(&str, &str)] = &[
    ("ERASER", "Radierer"),
    ("LAST_TOOL", "Letztes Werkzeug"),
    ("PRESET_NEXT", "Nächster Stift"),
    ("PRESET_PREV", "Vorheriger Stift"),
    ("UNDO", "Rückgängig"),
    ("REDO", "Wiederholen"),
    ("LASSO", "Lasso"),
    ("CLIP", "Ausschnitt"),
    ("SCREEN_CLIP", "Bildschirmausschnitt"),
    ("TEXT", "Text"),
    ("SHAPE", "Formen"),
    ("RULER", "Lineal"),
    ("COPY", "Kopieren"),
    ("PASTE", "Einfügen"),
    ("CUT", "Ausschneiden"),
    ("PAGE_NEXT", "Nächste Seite"),
    ("PAGE_PREV", "Vorherige Seite"),
    ("FIT", "Seite einpassen"),
    ("QUICK_NOTE", "Schnelle Notiz"),
];
pub fn action_name(id: &str) -> &str {
    ACTIONS.iter().find(|a| a.0 == id).map_or(id, |a| a.1)
}
/// What an action does, for a hint next to its name.
pub fn action_help(id: &str) -> &'static str {
    match id {
        "ERASER" => {
            "Wechselt zwischen Stift und Radierer; mit „halten“ nur solange die Taste gedrückt ist."
        }
        "LAST_TOOL" => "Zurück zum Werkzeug davor.",
        "PRESET_NEXT" => "Der nächste gespeicherte Stift aus der Leiste.",
        "PRESET_PREV" => "Der vorherige gespeicherte Stift aus der Leiste.",
        "LASSO" => "Wechselt zum Lasso; mit „halten“ nur solange die Taste gedrückt ist.",
        "SHAPE" => "Wechselt zu den Formen; mit „halten“ nur solange die Taste gedrückt ist.",
        "CLIP" => "Rahmen ziehen: der Inhalt darin wird kopiert.",
        "SCREEN_CLIP" => "Ausschnitt aus einem anderen Programm ins Heft holen.",
        "RULER" => "Blendet das Lineal ein oder aus.",
        "COPY" => "Kopiert die Auswahl.",
        "CUT" => "Schneidet die Auswahl aus.",
        "PASTE" => "Fügt aus der Zwischenablage ein.",
        "FIT" => "Passt die Seite in das Fenster ein.",
        "QUICK_NOTE" => "Nur in der Bibliothek: legt eine schnelle Notiz an.",
        _ => "",
    }
}
/// Tool switches that can also apply "only while pressed". The legacy Android app has this for the eraser,
/// Kritzel additionally for lasso and shapes.
pub fn holdable(action: &str) -> bool {
    matches!(action, "ERASER" | "LASSO" | "SHAPE" | "CLIP")
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Action {
    pub id: String,
    /// Holding for tool switches (`holdable`): Some(true) on press, Some(false) on release.
    /// None means a one-time action.
    pub held: Option<bool>,
}
#[derive(Default)]
pub struct SignalRouter {
    bindings: Vec<PenBinding>,
    pressed: HashSet<String>,
    held: HashMap<String, String>,
    last: Option<(String, u64)>,
    pending: Vec<(u64, PenBinding)>,
    /// Double click window from the settings; 0 = [`DOUBLE_CLICK_MS`].
    double_ms: u64,
}
impl SignalRouter {
    pub fn bindings(settings: &Settings) -> Vec<PenBinding> {
        let mut all = settings.effective_bindings();
        // Only a separate single-press binding replaces the hold eraser; a double click of the same button does not.
        if settings.side_button_eraser && !all.iter().any(|b| b.signal == "BTN:PRIMARY") {
            all.push(PenBinding {
                signal: "BTN:PRIMARY".into(),
                action: "ERASER".into(),
                hold: true,
                extra: Default::default(),
            });
        }
        all
    }
    /// Bindings while Kritzel is in the background (another program in front, another desktop): only the screen
    /// clip applies there. "CLIP" becomes a screen clip because there is no notebook to clip from, so the same
    /// button clips inside the notebook in Kritzel and from the screen outside. Eraser, undo and the other bindings
    /// do nothing outside.
    pub fn background_bindings(settings: &Settings) -> Vec<PenBinding> {
        Self::bindings(settings)
            .into_iter()
            .filter(|b| matches!(b.action.as_str(), "CLIP" | "SCREEN_CLIP"))
            .map(|b| PenBinding {
                action: "SCREEN_CLIP".into(),
                hold: false,
                ..b
            })
            .collect()
    }
    /// Settings/document changes reliably release old hold actions.
    pub fn configure(&mut self, settings: &Settings) -> Vec<Action> {
        self.configure_bindings(settings, Self::bindings(settings))
    }
    /// Like [`Self::configure`], for the bindings of [`Self::background_bindings`].
    pub fn configure_background(&mut self, settings: &Settings) -> Vec<Action> {
        self.configure_bindings(settings, Self::background_bindings(settings))
    }
    fn configure_bindings(
        &mut self,
        settings: &Settings,
        bindings: Vec<PenBinding>,
    ) -> Vec<Action> {
        self.double_ms = settings.double_click_ms();
        if self.bindings == bindings {
            return vec![];
        }
        let out = self.cancel();
        self.bindings = bindings;
        out
    }
    /// Does the button have its own single-press binding? Only then does the button's default task step back;
    /// an additional double click leaves it in place.
    pub fn has_single(&self, signal: &str) -> bool {
        self.bindings.iter().any(|b| b.signal == signal)
    }
    pub fn is_mapped(&self, signal: &str) -> bool {
        self.bindings
            .iter()
            .any(|b| b.signal.split('>').any(|s| s == signal))
    }
    pub fn cancel(&mut self) -> Vec<Action> {
        self.pending.clear();
        self.last = None;
        self.pressed.clear();
        self.held
            .drain()
            .map(|(_, id)| Action {
                id,
                held: Some(false),
            })
            .collect()
    }
    fn fire(&mut self, b: &PenBinding, signal: &str, out: &mut Vec<Action>) {
        if b.hold && holdable(&b.action) {
            let already_held = self.held.values().any(|id| id == &b.action);
            if !already_held {
                out.push(Action {
                    id: b.action.clone(),
                    held: Some(true),
                });
            }
            if self.pressed.contains(signal) {
                self.held.insert(signal.into(), b.action.clone());
            } else if !already_held {
                out.push(Action {
                    id: b.action.clone(),
                    held: Some(false),
                });
            }
        } else {
            out.push(Action {
                id: b.action.clone(),
                held: None,
            });
        }
    }
    pub fn tick(&mut self, now: u64) -> Vec<Action> {
        let mut out = vec![];
        let pending = std::mem::take(&mut self.pending);
        for (deadline, b) in pending {
            if now >= deadline {
                self.fire(&b, &b.signal, &mut out);
            } else {
                self.pending.push((deadline, b));
            }
        }
        out
    }
    /// Time window of a double click of the same button.
    pub fn double_window(&self) -> u64 {
        if self.double_ms == 0 {
            DOUBLE_CLICK_MS
        } else {
            self.double_ms
        }
    }
    pub fn deadline(&self) -> Option<u64> {
        self.pending.iter().map(|p| p.0).min()
    }
    pub fn emit(&mut self, signal: &str, down: bool, now: u64) -> Vec<Action> {
        let mut out = self.tick(now);
        if !down {
            self.pressed.remove(signal);
            if let Some(id) = self.held.remove(signal) {
                if !self.held.values().any(|other| other == &id) {
                    out.push(Action {
                        id,
                        held: Some(false),
                    });
                }
            }
            return out;
        }
        if !self.pressed.insert(signal.into()) {
            return out;
        }
        if let Some((previous, time)) = &self.last {
            let combo = format!("{previous}>{signal}");
            // A double click of the same button only while the single press is waiting.
            let window = if previous == signal {
                self.double_window()
            } else {
                COMBO_MS
            };
            if now.saturating_sub(*time) < window {
                let matches: Vec<_> = self
                    .bindings
                    .iter()
                    .filter(|b| b.signal == combo)
                    .cloned()
                    .collect();
                if !matches.is_empty() {
                    self.pending.clear();
                    self.last = None;
                    for b in matches {
                        self.fire(&b, signal, &mut out);
                    }
                    return out;
                }
            }
        }
        self.last = Some((signal.into(), now));
        let wait = self
            .bindings
            .iter()
            .any(|b| b.signal.starts_with(&format!("{signal}>")));
        let matches: Vec<_> = self
            .bindings
            .iter()
            .filter(|b| b.signal == signal)
            .cloned()
            .collect();
        for b in matches {
            // Hold actions (eraser, lasso …) start immediately, even if a double click may follow:
            // otherwise erasing while holding would only start after the waiting time.
            if wait && !(b.hold && holdable(&b.action)) {
                self.pending
                    .push((now.saturating_add(self.double_window()), b));
            } else {
                self.fire(&b, signal, &mut out);
            }
        }
        out
    }
}

/// Time window for two buttons in a row (`A>B`).
pub const COMBO_MS: u64 = 800;
/// Time window for the double click of the same button (`A>A`); the single press also waits this long. Default of
/// the setting `penDoubleClickMs`, which may lie between the two limits below.
pub const DOUBLE_CLICK_MS: u64 = 450;
pub const DOUBLE_CLICK_MIN_MS: u64 = 150;
pub const DOUBLE_CLICK_MAX_MS: u64 = 1000;

/// Signal for the double click of a button.
pub fn double_click(signal: &str) -> String {
    format!("{signal}>{signal}")
}

/// Is `combo` the double click of a single button? Then returns the button.
pub fn double_click_of(combo: &str) -> Option<&str> {
    let (a, b) = combo.split_once('>')?;
    (a == b && !a.is_empty() && !b.contains('>')).then_some(a)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn settings(value: serde_json::Value) -> Settings {
        serde_json::from_value(value).unwrap()
    }
    #[test]
    fn lasso_and_shapes_can_be_held_but_one_shot_actions_cannot() {
        let mut r = SignalRouter::default();
        r.configure(&settings(serde_json::json!({"penBindings":[
            {"s":"BTN:SECONDARY","a":"LASSO","h":true},
            {"s":"BTN:PRIMARY","a":"UNDO","h":true}
        ]})));
        assert_eq!(
            r.emit("BTN:SECONDARY", true, 0),
            vec![Action {
                id: "LASSO".into(),
                held: Some(true)
            }]
        );
        assert!(r.emit("BTN:SECONDARY", true, 5).is_empty(), "Wiederholung");
        assert_eq!(
            r.emit("BTN:SECONDARY", false, 900),
            vec![Action {
                id: "LASSO".into(),
                held: Some(false)
            }]
        );
        // Undo stays a one-time action even if holding is stored.
        assert_eq!(r.emit("BTN:PRIMARY", true, 2000)[0].held, None);
        assert!(r.emit("BTN:PRIMARY", false, 2100).is_empty());
        assert!(holdable("SHAPE") && holdable("ERASER") && !holdable("TEXT"));
    }
    #[test]
    fn android_primary_defaults_hold_and_custom_mapping_overrides_it() {
        let mut r = SignalRouter::default();
        r.configure(&Settings::default());
        assert_eq!(r.emit("BTN:PRIMARY", true, 0)[0].held, Some(true));
        assert!(r.emit("BTN:PRIMARY", true, 1).is_empty());
        assert_eq!(r.emit("BTN:PRIMARY", false, 2)[0].held, Some(false));
        r.configure(&settings(
            serde_json::json!({"penBindings":[{"s":"BTN:PRIMARY","a":"UNDO"}]}),
        ));
        assert_eq!(
            r.emit("BTN:PRIMARY", true, 3),
            vec![Action {
                id: "UNDO".into(),
                held: None
            }]
        );
    }
    #[test]
    fn two_barrel_buttons_are_independently_programmable_and_repeat_safe() {
        let mut r = SignalRouter::default();
        r.configure(&settings(serde_json::json!({"penBindings":[
            {"s":"BTN:PRIMARY","a":"ERASER","h":true},
            {"s":"BTN:SECONDARY","a":"UNDO"}
        ]})));
        assert_eq!(r.emit("BTN:PRIMARY", true, 0)[0].held, Some(true));
        assert_eq!(r.emit("BTN:SECONDARY", true, 1)[0].id, "UNDO");
        assert!(r.emit("BTN:SECONDARY", true, 2).is_empty());
        assert!(r.emit("BTN:SECONDARY", false, 3).is_empty());
        assert_eq!(r.emit("BTN:PRIMARY", false, 4)[0].held, Some(false));
        assert_eq!(r.emit("BTN:SECONDARY", true, 5)[0].id, "UNDO");
    }
    #[test]
    fn android_combinations_suppress_pending_single_and_timer_works_without_motion() {
        let mut r = SignalRouter::default();
        r.configure(&settings(
            serde_json::json!({"penBindings":[{"s":"A","a":"UNDO"},{"s":"A>B","a":"REDO"}]}),
        ));
        assert!(r.emit("A", true, 0).is_empty());
        r.emit("A", false, 10);
        assert_eq!(r.emit("B", true, 300)[0].id, "REDO");
        assert!(r.tick(900).is_empty());
        r.emit("B", false, 901);
        r.emit("A", true, 1000);
        r.emit("A", false, 1001);
        assert_eq!(r.deadline(), Some(1450));
        assert_eq!(r.tick(1450)[0].id, "UNDO");
    }
    #[test]
    fn focus_and_configuration_changes_release_hold_and_cancel_old_timers() {
        let mut r = SignalRouter::default();
        r.configure(&Settings::default());
        r.emit("BTN:PRIMARY", true, 0);
        assert_eq!(r.cancel()[0].held, Some(false));
        assert!(r.emit("BTN:PRIMARY", false, 1).is_empty());
        r.emit("BTN:PRIMARY", true, 2);
        assert_eq!(
            r.configure(&settings(serde_json::json!({"sideButtonEraser":false})))[0].held,
            Some(false)
        );
        assert!(!r.is_mapped("BTN:PRIMARY"));
    }
}

#[cfg(test)]
mod double_click_tests {
    use super::*;
    #[test]
    fn the_double_click_window_comes_from_the_settings() {
        let mut r = SignalRouter::default();
        let bindings = serde_json::json!([
            {"s":"BTN:PRIMARY","a":"UNDO"},
            {"s":"BTN:PRIMARY>BTN:PRIMARY","a":"SCREEN_CLIP"}
        ]);
        r.configure(
            &serde_json::from_value(
                serde_json::json!({ "penBindings": bindings, "penDoubleClickMs": 250 }),
            )
            .unwrap(),
        );
        assert_eq!(r.double_window(), 250);
        // 300 ms apart: two single presses with a fast window, no double click.
        r.emit("BTN:PRIMARY", true, 0);
        r.emit("BTN:PRIMARY", false, 50);
        assert_eq!(r.tick(250)[0].id, "UNDO");
        r.emit("BTN:PRIMARY", true, 300);
        r.emit("BTN:PRIMARY", false, 350);
        assert!(r.tick(400).is_empty());
        assert_eq!(r.tick(550)[0].id, "UNDO");
        // A slow setting makes the same 300 ms a double click; values outside are clamped.
        r.configure(
            &serde_json::from_value(
                serde_json::json!({ "penBindings": bindings, "penDoubleClickMs": 5000 }),
            )
            .unwrap(),
        );
        assert_eq!(r.double_window(), DOUBLE_CLICK_MAX_MS);
        r.emit("BTN:PRIMARY", true, 5000);
        r.emit("BTN:PRIMARY", false, 5050);
        let double = r.emit("BTN:PRIMARY", true, 5300);
        assert_eq!(double[0].id, "SCREEN_CLIP");
        assert_eq!(Settings::default().double_click_ms(), DOUBLE_CLICK_MS);
    }
    fn router(bindings: serde_json::Value) -> SignalRouter {
        let mut r = SignalRouter::default();
        r.configure(
            &serde_json::from_value(serde_json::json!({ "penBindings": bindings })).unwrap(),
        );
        r
    }
    #[test]
    fn a_double_click_of_one_button_replaces_its_single_action() {
        let mut r = router(serde_json::json!([
            {"s":"BTN:SECONDARY","a":"UNDO"},
            {"s":"BTN:SECONDARY>BTN:SECONDARY","a":"REDO"}
        ]));
        assert!(
            r.emit("BTN:SECONDARY", true, 0).is_empty(),
            "wartet auf zweiten Druck"
        );
        r.emit("BTN:SECONDARY", false, 60);
        let out = r.emit("BTN:SECONDARY", true, 200);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].id, "REDO");
        r.emit("BTN:SECONDARY", false, 260);
        assert!(r.tick(2000).is_empty(), "kein verspäteter Einzeldruck");
        // A single press triggers the single action after the waiting time.
        assert!(r.emit("BTN:SECONDARY", true, 3000).is_empty());
        r.emit("BTN:SECONDARY", false, 3050);
        assert_eq!(r.deadline(), Some(3000 + DOUBLE_CLICK_MS));
        assert_eq!(r.tick(3000 + DOUBLE_CLICK_MS)[0].id, "UNDO");
        // Two slow presses are two single presses, not a double click.
        r.emit("BTN:SECONDARY", true, 5000);
        r.emit("BTN:SECONDARY", false, 5050);
        assert_eq!(r.tick(5000 + DOUBLE_CLICK_MS)[0].id, "UNDO");
        let late = r.emit("BTN:SECONDARY", true, 5000 + DOUBLE_CLICK_MS + 10);
        assert!(late.is_empty());
    }
    #[test]
    fn in_the_background_only_clips_fire_and_become_screen_clips() {
        let settings: Settings = serde_json::from_value(serde_json::json!({
            "sideButtonEraser": true,
            "penBindings": [
                {"s":"BTN:SECONDARY>BTN:SECONDARY","a":"CLIP","h":true},
                {"s":"BTN:SECONDARY","a":"UNDO"},
                {"s":"BTN:PRIMARY>BTN:PRIMARY","a":"SCREEN_CLIP"}
            ]
        }))
        .unwrap();
        let bindings = SignalRouter::background_bindings(&settings);
        assert_eq!(bindings.len(), 2);
        assert!(bindings
            .iter()
            .all(|b| b.action == "SCREEN_CLIP" && !b.hold));
        let mut r = SignalRouter::default();
        r.configure_background(&settings);
        // A single press (eraser, undo) does nothing outside.
        r.emit("BTN:SECONDARY", true, 0);
        r.emit("BTN:SECONDARY", false, 60);
        assert!(r.tick(5000).is_empty());
        // Double click of the second side button: screen clip.
        r.emit("BTN:SECONDARY", true, 6000);
        r.emit("BTN:SECONDARY", false, 6060);
        let out = r.emit("BTN:SECONDARY", true, 6200);
        assert_eq!(
            out,
            vec![Action {
                id: "SCREEN_CLIP".into(),
                held: None
            }]
        );
    }
    #[test]
    fn the_hold_eraser_starts_at_once_and_stays_next_to_a_double_click() {
        let settings: Settings = serde_json::from_value(serde_json::json!({
            "penBindings": [{"s":"BTN:PRIMARY>BTN:PRIMARY","a":"CLIP"}]
        }))
        .unwrap();
        let mut r = SignalRouter::default();
        r.configure(&settings);
        assert!(r.is_mapped("BTN:PRIMARY"));
        // Holding erases immediately, not only after the double click waiting time.
        assert_eq!(
            r.emit("BTN:PRIMARY", true, 0),
            vec![Action {
                id: "ERASER".into(),
                held: Some(true)
            }]
        );
        assert_eq!(r.emit("BTN:PRIMARY", false, 80)[0].held, Some(false));
        let out = r.emit("BTN:PRIMARY", true, 200);
        assert_eq!(
            out,
            vec![Action {
                id: "CLIP".into(),
                held: None
            }]
        );
        assert!(r.emit("BTN:PRIMARY", false, 260).is_empty());
        assert_eq!(double_click("BTN:PRIMARY"), "BTN:PRIMARY>BTN:PRIMARY");
        assert_eq!(
            double_click_of("BTN:PRIMARY>BTN:PRIMARY"),
            Some("BTN:PRIMARY")
        );
        assert_eq!(double_click_of("A>B"), None);
    }
}

#[cfg(test)]
mod multi_hold_tests {
    use super::*;
    #[test]
    fn releasing_one_of_two_buttons_keeps_the_other_hold_active() {
        let mut router = SignalRouter::default();
        let settings = serde_json::from_value(serde_json::json!({"penBindings":[{"s":"A","a":"ERASER","h":true},{"s":"B","a":"ERASER","h":true}]})).unwrap();
        router.configure(&settings);
        assert_eq!(router.emit("A", true, 0)[0].held, Some(true));
        assert!(router.emit("B", true, 1).is_empty());
        assert!(router.emit("A", false, 2).is_empty());
        assert_eq!(router.emit("B", false, 3)[0].held, Some(false));
    }
}
