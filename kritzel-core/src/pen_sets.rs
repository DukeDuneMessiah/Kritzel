//! Pen sets: any number of named favorite sets instead of the three fixed ones (plan "Pens that are fun",
//! `docs/PEN_FUN_PLAN.md`, part D).
//!
//! Stored as a JSON list in the settings field `penSets`; `presetSet` stays the number of the active set. As long as
//! `penSets` is empty, the three old keys (`presetsJson`, `presets1`, `presets2`) apply unchanged. The first
//! command from the sets menu migrates them to `penSets`; the old keys stay and are no longer written
//! afterwards. A damaged old key prevents the migration so nothing is lost.

use crate::model::Extra;
use crate::pen_presets::{self, Preset};
use crate::settings::Settings;
use serde::{Deserialize, Serialize};

/// At most this many sets, pens per set and characters in the name.
pub const MAX_SETS: usize = 24;
pub const MAX_PRESETS: usize = 16;
pub const MAX_NAME: usize = 24;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PenSet {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub presets: Vec<Preset>,
    #[serde(flatten)]
    pub extra: Extra,
}

/// Templates for "Aus Vorlage" (from template): key and name.
pub const TEMPLATES: [(&str, &str); 5] = [
    ("school", "Schule"),
    ("math", "Mathe"),
    ("draw", "Zeichnen"),
    ("pastel", "Textmarker pastell"),
    ("present", "Präsentation"),
];

fn preset(kind: &str, color: u32, width: f64) -> Preset {
    Preset {
        kind: kind.into(),
        color: color as i32,
        width,
        extra: Default::default(),
    }
}

/// Pens of a template.
pub fn template(key: &str) -> Option<Vec<Preset>> {
    let list: &[(&str, u32, f64)] = match key {
        "school" => &[
            ("FOUNTAIN", 0xff15_65c0, 1.0),
            ("FOUNTAIN", 0xff1a_1a1a, 1.0),
            ("PENCIL", 0xff75_7575, 1.5),
            ("BALLPOINT", 0xffd3_2f2f, 1.0),
            ("BALLPOINT", 0xff2e_7d32, 1.0),
            ("HIGHLIGHTER", 0xffff_e600, 14.0),
            ("HIGHLIGHTER", 0xff66_e07a, 14.0),
        ],
        "math" => &[
            ("PENCIL", 0xff42_4242, 1.0),
            ("BALLPOINT", 0xff1a_1a1a, 0.75),
            ("BALLPOINT", 0xff15_65c0, 0.75),
            ("BALLPOINT", 0xffd3_2f2f, 0.75),
            ("BALLPOINT", 0xff2e_7d32, 0.75),
            ("HIGHLIGHTER", 0xffff_e600, 12.0),
            ("HIGHLIGHTER", 0xffff_9800, 12.0),
        ],
        "draw" => &[
            ("PENCIL", 0xff75_7575, 1.5),
            ("PENCIL", 0xff21_2121, 3.0),
            ("BRUSH", 0xff1a_1a1a, 4.0),
            ("BRUSH", 0xff15_65c0, 6.0),
            ("CALLIGRAPHY", 0xff1a_1a1a, 3.0),
            ("CRAYON", 0xffd3_2f2f, 4.0),
            ("CRAYON", 0xfff5_7c00, 4.0),
            ("CRAYON", 0xff2e_7d32, 4.0),
            ("CRAYON", 0xff15_65c0, 4.0),
        ],
        "pastel" => &[
            ("HIGHLIGHTER", 0xffff_f3a3, 16.0),
            ("HIGHLIGHTER", 0xffff_c9a8, 16.0),
            ("HIGHLIGHTER", 0xffff_b3c7, 16.0),
            ("HIGHLIGHTER", 0xffd6_c2ff, 16.0),
            ("HIGHLIGHTER", 0xffb3_dcff, 16.0),
            ("HIGHLIGHTER", 0xffb8_ecc4, 16.0),
        ],
        "present" => &[
            ("FOUNTAIN", 0xffd3_2f2f, 3.0),
            ("FOUNTAIN", 0xff15_65c0, 3.0),
            ("FOUNTAIN", 0xff1a_1a1a, 3.0),
            ("HIGHLIGHTER", 0xffff_e600, 20.0),
            ("HIGHLIGHTER", 0xff66_e07a, 20.0),
        ],
        _ => return None,
    };
    Some(list.iter().map(|(k, c, w)| preset(k, *c, *w)).collect())
}

/// Name without control characters, truncated; empty becomes "Set".
pub fn clean_name(raw: &str) -> String {
    let name: String = raw.chars().filter(|c| !c.is_control()).collect();
    let name: String = name.trim().chars().take(MAX_NAME).collect();
    let name = name.trim().to_string();
    if name.is_empty() {
        "Set".into()
    } else {
        name
    }
}

/// Smallest free ID `sN`.
fn free_id(sets: &[PenSet]) -> String {
    (1..)
        .map(|n| format!("s{n}"))
        .find(|id| sets.iter().all(|s| &s.id != id))
        .expect("freie Kennung")
}

/// A name that does not exist yet: "Name", "Name 2", "Name 3" …
fn free_name(sets: &[PenSet], wanted: &str) -> String {
    let base = clean_name(wanted);
    if sets.iter().all(|s| s.name != base) {
        return base;
    }
    (2..)
        .map(|n| {
            let suffix = format!(" {n}");
            let keep: String = base
                .chars()
                .take(MAX_NAME - suffix.chars().count())
                .collect();
            format!("{}{suffix}", keep.trim_end())
        })
        .find(|name| sets.iter().all(|s| &s.name != name))
        .expect("freier Name")
}

fn validate(sets: &[PenSet]) -> Result<(), String> {
    if sets.is_empty() {
        return Err("Es muss mindestens ein Stift-Set geben.".into());
    }
    if sets.len() > MAX_SETS {
        return Err(format!("Höchstens {MAX_SETS} Stift-Sets sind möglich."));
    }
    for (i, set) in sets.iter().enumerate() {
        if set.id.is_empty() || sets[..i].iter().any(|s| s.id == set.id) {
            return Err("Stift-Sets mit fehlender oder doppelter Kennung.".into());
        }
        if set.presets.len() > MAX_PRESETS
            || set
                .presets
                .iter()
                .any(|p| p.pen().is_none() || !p.width.is_finite() || p.width <= 0.0)
        {
            return Err(format!("Ungültige Stifte im Set „{}“.", set.name));
        }
    }
    Ok(())
}

pub enum Command {
    /// Empty set with this name.
    New(String),
    /// Set from a template ([`TEMPLATES`]).
    Template(String),
    Rename(usize, String),
    Duplicate(usize),
    Move(usize, usize),
    /// Delete; the last set stays.
    Delete(usize),
}

/// Executes a command. `active` follows the active set (new sets become active). `Ok(false)` = nothing changed.
pub fn apply(sets: &mut Vec<PenSet>, active: &mut usize, command: Command) -> Result<bool, String> {
    let full = || format!("Höchstens {MAX_SETS} Stift-Sets sind möglich.");
    match command {
        Command::New(name) => {
            if sets.len() >= MAX_SETS {
                return Err(full());
            }
            let set = PenSet {
                id: free_id(sets),
                name: free_name(sets, &name),
                presets: vec![],
                extra: Default::default(),
            };
            sets.push(set);
            *active = sets.len() - 1;
        }
        Command::Template(key) => {
            if sets.len() >= MAX_SETS {
                return Err(full());
            }
            let presets = template(&key).ok_or("Unbekannte Vorlage.")?;
            let label = TEMPLATES
                .iter()
                .find(|(k, _)| *k == key)
                .map_or("Set", |(_, l)| l);
            let set = PenSet {
                id: free_id(sets),
                name: free_name(sets, label),
                presets,
                extra: Default::default(),
            };
            sets.push(set);
            *active = sets.len() - 1;
        }
        Command::Rename(i, name) if i < sets.len() => {
            let name = clean_name(&name);
            if sets[i].name == name {
                return Ok(false);
            }
            sets[i].name = name;
        }
        Command::Duplicate(i) if i < sets.len() => {
            if sets.len() >= MAX_SETS {
                return Err(full());
            }
            let mut copy = sets[i].clone();
            copy.id = free_id(sets);
            copy.name = free_name(sets, &copy.name);
            sets.insert(i + 1, copy);
            *active = i + 1;
        }
        Command::Move(i, to) if i < sets.len() && to < sets.len() && i != to => {
            let current = sets[(*active).min(sets.len() - 1)].id.clone();
            let set = sets.remove(i);
            sets.insert(to, set);
            *active = sets.iter().position(|s| s.id == current).unwrap_or(0);
        }
        Command::Delete(i) if i < sets.len() => {
            if sets.len() == 1 {
                return Err("Das letzte Stift-Set bleibt.".into());
            }
            sets.remove(i);
            if *active > i || *active >= sets.len() {
                *active = active.saturating_sub(1).min(sets.len() - 1);
            }
        }
        _ => return Ok(false),
    }
    validate(sets)?;
    Ok(true)
}

impl Settings {
    /// Have the sets already been migrated to `penSets`?
    pub fn has_pen_sets(&self) -> bool {
        !self.pen_sets.trim().is_empty()
    }

    /// Number of sets (three as long as the old keys apply or `penSets` is unreadable).
    pub fn pen_set_count(&self) -> usize {
        if !self.has_pen_sets() {
            return 3;
        }
        self.pen_sets().map_or(3, |sets| sets.len().max(1))
    }

    /// All sets. Without `penSets` the three old ones as "Set 1" to "Set 3".
    pub fn pen_sets(&self) -> Result<Vec<PenSet>, String> {
        if self.has_pen_sets() {
            let sets: Vec<PenSet> = serde_json::from_str(&self.pen_sets)
                .map_err(|e| format!("Stift-Sets konnten nicht gelesen werden: {e}"))?;
            validate(&sets)?;
            return Ok(sets);
        }
        (0..3)
            .map(|i| {
                Ok(PenSet {
                    id: format!("s{}", i + 1),
                    name: format!("Set {}", i + 1),
                    presets: self.legacy_favorite_set(i)?,
                    extra: Default::default(),
                })
            })
            .collect()
    }

    pub fn set_pen_sets(&mut self, sets: &[PenSet]) -> Result<(), String> {
        validate(sets)?;
        self.pen_sets = serde_json::to_string(sets).map_err(|e| e.to_string())?;
        self.preset_set = self.preset_set.clamp(0, sets.len() as i32 - 1);
        Ok(())
    }

    /// Command from the sets menu: read (migrating the old three), execute, save, set the active set.
    pub fn pen_set_command(&mut self, command: Command) -> Result<bool, String> {
        let mut sets = self.pen_sets()?;
        let mut active = self.preset_set_index().min(sets.len() - 1);
        if !apply(&mut sets, &mut active, command)? {
            return Ok(false);
        }
        self.set_pen_sets(&sets)?;
        self.preset_set = active as i32;
        Ok(true)
    }

    /// Summaries for the menu: name, count and up to five colors per set.
    pub fn pen_set_summaries(&self) -> Result<Vec<(String, usize, Vec<i32>)>, String> {
        Ok(self
            .pen_sets()?
            .into_iter()
            .map(|set| {
                let colors = set.presets.iter().take(5).map(|p| p.color).collect();
                (set.name, set.presets.len(), colors)
            })
            .collect())
    }
}

/// Bridge contract for Android/iOS: `{"op":"list"}`, `{"op":"new","name":…}`, `{"op":"template","key":…}`,
/// `{"op":"rename","index":…,"name":…}`, `{"op":"duplicate","index":…}`, `{"op":"move","index":…,"to":…}`,
/// `{"op":"delete","index":…}`, `{"op":"select","index":…}`. Response: settings, sets, active set, `changed`.
pub fn command_json(settings_json: &str, request_json: &str) -> Result<String, String> {
    #[derive(Deserialize)]
    #[serde(tag = "op", rename_all = "snake_case")]
    enum Request {
        List,
        New { name: String },
        Template { key: String },
        Rename { index: usize, name: String },
        Duplicate { index: usize },
        Move { index: usize, to: usize },
        Delete { index: usize },
        Select { index: usize },
    }
    let mut settings: Settings = serde_json::from_str(settings_json).map_err(|e| e.to_string())?;
    let request: Request = serde_json::from_str(request_json).map_err(|e| e.to_string())?;
    let changed = match request {
        Request::List => false,
        Request::New { name } => settings.pen_set_command(Command::New(name))?,
        Request::Template { key } => settings.pen_set_command(Command::Template(key))?,
        Request::Rename { index, name } => {
            settings.pen_set_command(Command::Rename(index, name))?
        }
        Request::Duplicate { index } => settings.pen_set_command(Command::Duplicate(index))?,
        Request::Move { index, to } => settings.pen_set_command(Command::Move(index, to))?,
        Request::Delete { index } => settings.pen_set_command(Command::Delete(index))?,
        Request::Select { index } => {
            let next = index.min(settings.pen_set_count() - 1) as i32;
            let changed = settings.preset_set != next;
            settings.preset_set = next;
            changed
        }
    };
    let sets = settings.pen_sets()?;
    let active = settings.preset_set_index();
    serde_json::to_string(&serde_json::json!({
        "settings": settings, "sets": sets, "active": active, "changed": changed,
        "templates": TEMPLATES, "maxSets": MAX_SETS,
    }))
    .map_err(|e| e.to_string())
}

/// Helpers for the old three keys stay in `pen_presets`; only the access for the migration is here.
impl Settings {
    fn legacy_favorite_set(&self, index: usize) -> Result<Vec<Preset>, String> {
        pen_presets::legacy_set(self, index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(s: &Settings) -> Vec<String> {
        s.pen_sets().unwrap().into_iter().map(|s| s.name).collect()
    }

    #[test]
    fn the_three_old_sets_stay_untouched_until_the_first_menu_command() {
        let mut s = Settings {
            presets1: r#"[{"k":"PENCIL","c":-1,"w":2.5,"future":17}]"#.into(),
            preset_set: 1,
            ..Default::default()
        };
        assert!(!s.has_pen_sets());
        assert_eq!(s.pen_set_count(), 3);
        assert_eq!(names(&s), ["Set 1", "Set 2", "Set 3"]);
        // Changing favorites keeps writing the old key.
        let mut set = s.favorite_set(1).unwrap();
        set[0].width = 3.0;
        s.set_favorite_set(1, &set).unwrap();
        assert!(!s.has_pen_sets());
        assert!(s.presets1.contains("3.0"));
        // First menu command: migration with all pens and unknown fields, the old keys stay.
        let before = s.presets1.clone();
        assert!(s
            .pen_set_command(Command::Rename(1, "  Mathe\u{7}  ".into()))
            .unwrap());
        assert!(s.has_pen_sets());
        assert_eq!(names(&s), ["Set 1", "Mathe", "Set 3"]);
        assert_eq!(s.presets1, before);
        assert_eq!(s.favorite_set(0).unwrap().len(), 13);
        assert_eq!(s.favorite_set(1).unwrap()[0].extra["future"], 17);
        assert_eq!(s.preset_set_index(), 1);
        // Afterwards changes only go to `penSets`.
        s.set_favorite_set(1, &[]).unwrap();
        assert_eq!(s.presets1, before);
        assert!(s.favorite_set(1).unwrap().is_empty());
    }

    #[test]
    fn a_damaged_old_set_blocks_the_takeover_and_keeps_its_data() {
        let mut s = Settings {
            presets2: "kaputt".into(),
            ..Default::default()
        };
        assert!(s.pen_set_command(Command::New("Neu".into())).is_err());
        assert!(!s.has_pen_sets());
        assert_eq!(s.presets2, "kaputt");
        assert!(s.favorite_set(0).is_ok());
    }

    #[test]
    fn commands_keep_names_unique_follow_the_active_set_and_respect_the_limits() {
        let mut s = Settings::default();
        assert!(s.pen_set_command(Command::New("Schule".into())).unwrap());
        assert_eq!(s.preset_set_index(), 3);
        assert!(s.favorite_set(3).unwrap().is_empty());
        assert!(s
            .pen_set_command(Command::Template("school".into()))
            .unwrap());
        assert_eq!(names(&s)[4], "Schule 2");
        assert_eq!(s.preset_set_index(), 4);
        assert_eq!(s.favorite_set(4).unwrap().len(), 7);
        // The duplicate is placed directly behind and becomes active.
        assert!(s.pen_set_command(Command::Duplicate(0)).unwrap());
        assert_eq!(names(&s)[..2], ["Set 1", "Set 1 2"]);
        assert_eq!(s.preset_set_index(), 1);
        assert_eq!(s.favorite_set(1).unwrap(), s.favorite_set(0).unwrap());
        // Moving: the active set stays active.
        assert!(s.pen_set_command(Command::Move(1, 5)).unwrap());
        assert_eq!(names(&s)[5], "Set 1 2");
        assert_eq!(s.preset_set_index(), 5);
        // Deleting before the active set shifts the number; the active one itself falls to its neighbor.
        assert!(s.pen_set_command(Command::Delete(0)).unwrap());
        assert_eq!(s.preset_set_index(), 4);
        assert!(s.pen_set_command(Command::Delete(4)).unwrap());
        assert_eq!(s.preset_set_index(), 3);
        assert_eq!(s.pen_set_count(), 4);
        // Unchanged or invalid commands change nothing.
        assert!(!s
            .pen_set_command(Command::Rename(0, "Set 2".into()))
            .unwrap());
        assert!(!s.pen_set_command(Command::Move(0, 0)).unwrap());
        assert!(!s.pen_set_command(Command::Delete(99)).unwrap());
        assert!(s
            .pen_set_command(Command::Template("gibtsnicht".into()))
            .is_err());
        // IDs stay unique.
        let sets = s.pen_sets().unwrap();
        for (i, set) in sets.iter().enumerate() {
            assert!(sets[..i].iter().all(|other| other.id != set.id));
        }
    }

    #[test]
    fn the_last_set_stays_and_twenty_four_is_the_limit() {
        let mut s = Settings::default();
        s.pen_set_command(Command::Delete(2)).unwrap();
        s.pen_set_command(Command::Delete(1)).unwrap();
        assert!(s.pen_set_command(Command::Delete(0)).is_err());
        assert_eq!(s.pen_set_count(), 1);
        for _ in 1..MAX_SETS {
            assert!(s.pen_set_command(Command::New(String::new())).unwrap());
        }
        assert_eq!(s.pen_set_count(), MAX_SETS);
        assert!(s.pen_set_command(Command::New("zu viel".into())).is_err());
        assert!(s.pen_set_command(Command::Duplicate(0)).is_err());
        // Long names are truncated, also with a counter.
        let long = "x".repeat(60);
        s.pen_set_command(Command::Rename(0, long.clone())).unwrap();
        s.pen_set_command(Command::Rename(1, long)).unwrap();
        let sets = s.pen_sets().unwrap();
        assert_eq!(sets[0].name.chars().count(), MAX_NAME);
        // Equal names are allowed when renaming (the user decides), new sets get a free one.
        assert_eq!(sets[1].name, sets[0].name);
    }

    #[test]
    fn every_template_is_valid_and_fits_a_set() {
        for (key, label) in TEMPLATES {
            let presets = template(key).unwrap();
            assert!(!presets.is_empty() && presets.len() <= MAX_PRESETS, "{key}");
            assert!(presets.iter().all(|p| p.pen().is_some() && p.width > 0.0));
            assert!(!label.is_empty());
        }
        assert!(template("x").is_none());
    }

    #[test]
    fn the_bridge_lists_selects_and_changes_sets() {
        let settings = serde_json::to_string(&Settings::default()).unwrap();
        let out: serde_json::Value =
            serde_json::from_str(&command_json(&settings, r#"{"op":"list"}"#).unwrap()).unwrap();
        assert_eq!(out["sets"].as_array().unwrap().len(), 3);
        assert_eq!(out["changed"], false);
        let out: serde_json::Value = serde_json::from_str(
            &command_json(&settings, r#"{"op":"template","key":"draw"}"#).unwrap(),
        )
        .unwrap();
        assert_eq!(out["active"], 3);
        assert_eq!(out["sets"][3]["name"], "Zeichnen");
        assert_eq!(out["sets"][3]["presets"][2]["k"], "BRUSH");
        let next = out["settings"].to_string();
        let out: serde_json::Value =
            serde_json::from_str(&command_json(&next, r#"{"op":"select","index":99}"#).unwrap())
                .unwrap();
        assert_eq!(out["active"], 3);
        assert_eq!(out["changed"], false);
        assert!(command_json(&settings, r#"{"op":"unbekannt"}"#).is_err());
    }
}
