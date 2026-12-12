//! Three favorite sets from the legacy Android ToolState; identical keys k/c/w and 16 slots.
use crate::{model::Extra, settings::Settings};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Preset {
    #[serde(rename = "k")]
    pub kind: String,
    #[serde(rename = "c")]
    pub color: i32,
    #[serde(rename = "w")]
    pub width: f64,
    #[serde(flatten)]
    pub extra: Extra,
}
impl Preset {
    pub fn pen(&self) -> Option<&'static str> {
        pen_kind(&self.kind)
    }
    pub fn matches(&self, other: &Self) -> bool {
        self.kind == other.kind
            && self.color == other.color
            && (self.width - other.width).abs() < 0.05
            && self.dash() == other.dash()
    }
    /// Line style of this pen: 0 solid, 1 dashed, 2 dotted, 3 dash-dot (like `Stroke::d`). Markers are always solid.
    pub fn dash(&self) -> i64 {
        self.extra
            .get(DASH_KEY)
            .and_then(|v| v.as_i64())
            .filter(|d| (1..=3).contains(d) && self.kind != "HIGHLIGHTER")
            .unwrap_or(0)
    }
    /// Solid is the default and not stored, so pens without a line style look the same in older apps.
    pub fn set_dash(&mut self, dash: i64) {
        if (1..=3).contains(&dash) {
            self.extra.insert(DASH_KEY.into(), dash.into());
        } else {
            self.extra.remove(DASH_KEY);
        }
    }
}
pub fn pen_kind(kind: &str) -> Option<&'static str> {
    match kind {
        "BALLPOINT" => Some("BALLPOINT"),
        "FOUNTAIN" => Some("FOUNTAIN"),
        "PENCIL" => Some("PENCIL"),
        "HIGHLIGHTER" => Some("HIGHLIGHTER"),
        "BRUSH" => Some("BRUSH"),
        "CALLIGRAPHY" => Some("CALLIGRAPHY"),
        "CRAYON" => Some("CRAYON"),
        "REAL_BALLPOINT" => Some("REAL_BALLPOINT"),
        _ => None,
    }
}

/// All pen kinds with their label, in picker order. The first four are the pens of the legacy Android app,
/// the others were added later (older apps draw them as a smooth stroke).
pub const PEN_KINDS: [(&str, &str); 8] = [
    ("BALLPOINT", "Kugelschreiber"),
    ("FOUNTAIN", "Füller"),
    ("PENCIL", "Bleistift"),
    ("HIGHLIGHTER", "Textmarker"),
    ("BRUSH", "Pinsel"),
    ("CALLIGRAPHY", "Kalligrafiefeder"),
    ("CRAYON", "Buntstift"),
    ("REAL_BALLPOINT", "Kugelschreiber (echt)"),
];

/// The new pen kinds without their own slot in the classic header bar.
pub const EXTRA_KINDS: [&str; 4] = ["BRUSH", "CALLIGRAPHY", "CRAYON", "REAL_BALLPOINT"];

/// Label of a pen kind; unknown ones are named like the fountain pen, as which they are drawn.
pub fn kind_label(kind: &str) -> &'static str {
    PEN_KINDS
        .iter()
        .find(|(k, _)| *k == kind)
        .map_or("Füller", |(_, label)| label)
}
pub fn defaults() -> Vec<Preset> {
    [
        0xff1a1a1a, 0xff757575, 0xffffffff, 0xffd32f2f, 0xfff57c00, 0xff2e7d32, 0xff1565c0,
    ]
    .into_iter()
    .map(|c| ("FOUNTAIN", c, 1.0))
    .chain(
        [
            0xffffe600, 0xffff9800, 0xffff5252, 0xffff4da6, 0xff66e07a, 0xff40c4ff,
        ]
        .into_iter()
        .map(|c| ("HIGHLIGHTER", c, 14.0)),
    )
    .map(|(k, c, w): (&str, u32, f64)| Preset {
        kind: k.into(),
        color: c as i32,
        width: w,
        extra: Default::default(),
    })
    .collect()
}
fn validate(presets: &[Preset]) -> Result<(), String> {
    if presets
        .iter()
        .any(|p| p.pen().is_none() || !p.width.is_finite() || p.width <= 0.)
    {
        return Err("Ungültige Stiftart oder Stärke im Favoriten-Set.".into());
    }
    Ok(())
}
pub fn add(presets: &mut Vec<Preset>, preset: Preset) -> Result<bool, String> {
    validate(std::slice::from_ref(&preset))?;
    if presets.len() >= 16 || presets.iter().any(|p| p.matches(&preset)) {
        return Ok(false);
    }
    presets.push(preset);
    Ok(true)
}
pub enum Command {
    Add(Preset),
    Replace(usize, Preset),
    Remove(usize),
    Move(usize, usize),
}
pub fn apply(presets: &mut Vec<Preset>, command: Command) -> Result<bool, String> {
    match command {
        Command::Add(p) => return add(presets, p),
        Command::Replace(i, mut p) if i < presets.len() => {
            validate(std::slice::from_ref(&p))?;
            // Fields of newer apps survive; the ones known here come from the edited pen, also when it dropped them
            // (a cleared name, back to a solid line).
            for (key, value) in &presets[i].extra {
                if ![NAME_KEY, DASH_KEY].contains(&key.as_str()) {
                    p.extra.entry(key.clone()).or_insert_with(|| value.clone());
                }
            }
            if presets[i] == p {
                return Ok(false);
            }
            presets[i] = p;
        }
        Command::Remove(i) if i < presets.len() => {
            presets.remove(i);
        }
        Command::Move(i, to) if i < presets.len() && to < presets.len() && i != to => {
            let p = presets.remove(i);
            presets.insert(to, p);
        }
        _ => return Ok(false),
    }
    Ok(true)
}
pub fn cycle(presets: &[Preset], current: Option<&Preset>, next: bool) -> Option<usize> {
    if presets.is_empty() {
        return None;
    }
    Some(
        match current.and_then(|current| presets.iter().position(|p| p.matches(current))) {
            Some(i) if next => (i + 1) % presets.len(),
            Some(i) => (i + presets.len() - 1) % presets.len(),
            None if next => 0,
            None => presets.len() - 1,
        },
    )
}
/// One of the three old sets (`presetsJson`, `presets1`, `presets2`), even if `penSets` already exists.
pub(crate) fn legacy_set(settings: &Settings, index: usize) -> Result<Vec<Preset>, String> {
    let raw = match index {
        0 => &settings.presets_json,
        1 => &settings.presets1,
        2 => &settings.presets2,
        _ => return Err("Unbekanntes Favoriten-Set.".into()),
    };
    if raw.is_empty() {
        return Ok(if index == 0 { defaults() } else { vec![] });
    }
    let presets: Vec<Preset> = serde_json::from_str(raw)
        .map_err(|e| format!("Favoriten konnten nicht gelesen werden: {e}"))?;
    validate(&presets)?;
    Ok(presets)
}
impl Settings {
    pub fn favorite_set(&self, index: usize) -> Result<Vec<Preset>, String> {
        // With `penSets` (any number of sets, `pen_sets.rs`) the pens come from there.
        if self.has_pen_sets() {
            return self
                .pen_sets()?
                .into_iter()
                .nth(index)
                .map(|set| set.presets)
                .ok_or_else(|| "Unbekanntes Favoriten-Set.".to_string());
        }
        let raw = match index {
            0 => &self.presets_json,
            1 => &self.presets1,
            2 => &self.presets2,
            _ => return Err("Unbekanntes Favoriten-Set.".into()),
        };
        if raw.is_empty() {
            return Ok(if index == 0 { defaults() } else { vec![] });
        }
        let presets: Vec<Preset> = serde_json::from_str(raw)
            .map_err(|e| format!("Favoriten konnten nicht gelesen werden: {e}"))?;
        validate(&presets)?;
        Ok(presets)
    }
    pub fn set_favorite_set(&mut self, index: usize, presets: &[Preset]) -> Result<(), String> {
        validate(presets)?;
        if self.has_pen_sets() {
            let mut sets = self.pen_sets()?;
            let set = sets.get_mut(index).ok_or("Unbekanntes Favoriten-Set.")?;
            set.presets = presets.to_vec();
            let active = self.preset_set;
            self.set_pen_sets(&sets)?;
            self.preset_set = active;
            return Ok(());
        }
        let raw = serde_json::to_string(presets).map_err(|e| e.to_string())?;
        match index {
            0 => self.presets_json = raw,
            1 => self.presets1 = raw,
            2 => self.presets2 = raw,
            _ => return Err("Unbekanntes Favoriten-Set.".into()),
        };
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn android_defaults_empty_sets_and_explicit_empty_are_distinct() {
        let mut s = Settings::default();
        assert_eq!(s.favorite_set(0).unwrap().len(), 13);
        assert!(s.favorite_set(1).unwrap().is_empty());
        s.set_favorite_set(0, &[]).unwrap();
        assert!(s.favorite_set(0).unwrap().is_empty());
    }
    #[test]
    fn add_limits_duplicates_cycle_and_roundtrip_match_android() {
        let mut presets = defaults();
        assert!(!add(&mut presets, defaults()[0].clone()).unwrap());
        for c in 0..3 {
            let mut p = defaults()[0].clone();
            p.color = c;
            assert!(add(&mut presets, p).unwrap());
        }
        let mut p = presets[0].clone();
        p.color = 123;
        assert!(!add(&mut presets, p).unwrap());
        assert_eq!(cycle(&presets, Some(&presets[0]), false), Some(15));
        assert_eq!(cycle(&presets, Some(&presets[15]), true), Some(0));
        let mut s = Settings::default();
        s.set_favorite_set(2, &presets).unwrap();
        assert_eq!(s.favorite_set(2).unwrap(), presets);
    }
    #[test]
    fn future_fields_survive_and_damaged_favorites_are_not_overwritten() {
        let mut s = Settings {
            presets1: r#"[{"k":"PENCIL","c":-1,"w":2.5,"future":17}]"#.into(),
            ..Default::default()
        };
        let presets = s.favorite_set(1).unwrap();
        s.set_favorite_set(1, &presets).unwrap();
        assert_eq!(s.favorite_set(1).unwrap()[0].extra["future"], 17);
        let before = s.presets1.clone();
        let mut bad = presets;
        bad[0].width = f64::NAN;
        assert!(s.set_favorite_set(1, &bad).is_err());
        assert_eq!(s.presets1, before);
        s.presets2 = "kaputt".into();
        assert!(s.favorite_set(2).is_err());
        assert_eq!(s.presets2, "kaputt");
    }
}

#[cfg(test)]
mod command_tests {
    use super::*;
    #[test]
    fn replacement_removal_and_order_keep_future_fields_and_invalid_commands_are_noops() {
        let mut presets = defaults();
        presets[0].extra.insert("future".into(), 17.into());
        let mut replacement = presets[0].clone();
        replacement.color = 12;
        replacement.extra.clear();
        assert!(apply(&mut presets, Command::Replace(0, replacement)).unwrap());
        assert_eq!(presets[0].extra["future"], 17);
        assert!(apply(&mut presets, Command::Move(0, 2)).unwrap());
        assert_eq!(presets[2].color, 12);
        let before = presets.clone();
        assert!(!apply(&mut presets, Command::Remove(99)).unwrap());
        assert_eq!(presets, before);
        assert!(apply(&mut presets, Command::Remove(2)).unwrap());
        assert_eq!(presets.len(), 12);
    }

    /// GitHub issue 2: the line style belongs to one pen, not to all of them.
    #[test]
    fn line_style_and_name_belong_to_the_edited_pen_and_can_be_taken_back() {
        let mut presets = defaults();
        let mut dotted = presets[1].clone();
        dotted.set_dash(2);
        set_preset_name(&mut dotted, "Punkte");
        assert!(apply(&mut presets, Command::Replace(1, dotted.clone())).unwrap());
        assert_eq!(presets[1].dash(), 2);
        assert!(presets
            .iter()
            .enumerate()
            .all(|(i, p)| i == 1 || p.dash() == 0));
        // Same kind, color and width, but another line style: a pen of its own.
        assert!(!presets[1].matches(&defaults()[1]));
        assert!(add(&mut presets, defaults()[1].clone()).unwrap());
        // Rename, then back to solid and nameless.
        set_preset_name(&mut dotted, "Raster");
        assert!(apply(&mut presets, Command::Replace(1, dotted.clone())).unwrap());
        assert_eq!(preset_name(&presets[1]), Some("Raster"));
        let shared = import_json(&export_json(&presets)).unwrap();
        assert_eq!(shared, presets);
        dotted.set_dash(0);
        set_preset_name(&mut dotted, "");
        assert!(apply(&mut presets, Command::Replace(1, dotted)).unwrap());
        assert_eq!(presets[1], defaults()[1]);
        // Out of range values and markers are solid.
        let mut marker = defaults()[12].clone();
        marker.set_dash(1);
        assert_eq!(marker.dash(), 0);
        marker.kind = "PENCIL".into();
        marker.set_dash(9);
        assert_eq!(marker.dash(), 0);
    }
}

/// Bridge contract for Android/iOS and other hosts; rules stay in the typed core.
pub fn command_json(settings_json: &str, request_json: &str) -> Result<String, String> {
    #[derive(Deserialize)]
    #[serde(tag = "op", rename_all = "snake_case")]
    enum Request {
        Read {
            set: usize,
        },
        Add {
            set: usize,
            preset: Preset,
        },
        Replace {
            set: usize,
            index: usize,
            preset: Preset,
        },
        Remove {
            set: usize,
            index: usize,
        },
        Move {
            set: usize,
            index: usize,
            to: usize,
        },
        Cycle {
            set: usize,
            current: Option<Preset>,
            next: bool,
        },
    }
    let mut settings: Settings = serde_json::from_str(settings_json).map_err(|e| e.to_string())?;
    let request: Request = serde_json::from_str(request_json).map_err(|e| e.to_string())?;
    let (set, command, current) = match request {
        Request::Read { set } => (set, None, None),
        Request::Add { set, preset } => (set, Some(Command::Add(preset)), None),
        Request::Replace { set, index, preset } => {
            (set, Some(Command::Replace(index, preset)), None)
        }
        Request::Remove { set, index } => (set, Some(Command::Remove(index)), None),
        Request::Move { set, index, to } => (set, Some(Command::Move(index, to)), None),
        Request::Cycle { set, current, next } => (set, None, Some((current, next))),
    };
    let mut presets = settings.favorite_set(set)?;
    let changed = if let Some(command) = command {
        apply(&mut presets, command)?
    } else {
        false
    };
    if changed {
        settings.set_favorite_set(set, &presets)?;
    }
    let selected = current.and_then(|(p, next)| cycle(&presets, p.as_ref(), next));
    serde_json::to_string(&serde_json::json!({"settings":settings,"presets":presets,"changed":changed,"selected":selected})).map_err(|e|e.to_string())
}

// ---------------------------------------------------------------------------------------------------------------
// Sharing pen looks (F03): exchange a favorite set as a small JSON file. Nothing is executed when reading and
// only a fixed list of fields is taken over; everything else in the file is discarded.

/// ID and version of the exchange format.
pub const LOOK_APP: &str = "kritzel-pen-looks";
pub const LOOK_VERSION: u32 = 1;
/// At most this many pens per file (a favorite set holds 16).
pub const LOOK_MAX_PRESETS: usize = 16;
/// Files above this size are not read.
pub const LOOK_MAX_BYTES: usize = 64 * 1024;
const LOOK_MAX_NAME: usize = 40;
const LOOK_MAX_WIDTH: f64 = 100.0;
/// Key of the name in `Preset::extra`.
pub const NAME_KEY: &str = "n";
/// Key of the line style in `Preset::extra` ([`Preset::dash`]).
pub const DASH_KEY: &str = "d";

/// Name of a pen, if it has one.
pub fn preset_name(p: &Preset) -> Option<&str> {
    p.extra.get(NAME_KEY).and_then(|v| v.as_str())
}

/// Sets or clears the name of a pen while it is being typed (control characters dropped, at most 40 characters,
/// spaces kept so words can be typed; export trims).
pub fn set_preset_name(p: &mut Preset, raw: &str) {
    let name: String = raw
        .chars()
        .filter(|c| !c.is_control())
        .take(LOOK_MAX_NAME)
        .collect();
    if name.trim().is_empty() {
        p.extra.remove(NAME_KEY);
    } else {
        p.extra.insert(NAME_KEY.into(), name.into());
    }
}

/// Removes control characters and truncates to the allowed length; empty gives `None`.
fn clean_name(raw: &str) -> Option<String> {
    let name: String = raw
        .chars()
        .filter(|c| !c.is_control())
        .take(LOOK_MAX_NAME)
        .collect();
    let name = name.trim().to_string();
    (!name.is_empty()).then_some(name)
}

/// The set as exchange JSON (version, pens with k/c/w, optional name n and line style d).
pub fn export_json(presets: &[Preset]) -> String {
    let list: Vec<serde_json::Value> = presets
        .iter()
        .take(LOOK_MAX_PRESETS)
        .map(|p| {
            let mut o = serde_json::Map::new();
            o.insert("k".into(), p.kind.clone().into());
            o.insert("c".into(), p.color.into());
            o.insert("w".into(), p.width.into());
            if let Some(name) = preset_name(p).and_then(clean_name) {
                o.insert(NAME_KEY.into(), name.into());
            }
            if p.dash() != 0 {
                o.insert(DASH_KEY.into(), p.dash().into());
            }
            o.into()
        })
        .collect();
    serde_json::json!({"app": LOOK_APP, "version": LOOK_VERSION, "presets": list}).to_string()
}

/// Reads an exchange JSON. Strict: known pen kinds, finite positive width, at most 16 pens, limited file
/// size, unknown fields are discarded. Newer versions are rejected instead of half read.
pub fn import_json(json: &str) -> Result<Vec<Preset>, String> {
    if json.len() > LOOK_MAX_BYTES {
        return Err("Die Datei ist zu gross für einen Stiftlook.".into());
    }
    let value: serde_json::Value = serde_json::from_str(json)
        .map_err(|_| "Das ist keine gültige Stiftlook-Datei.".to_string())?;
    let obj = value
        .as_object()
        .ok_or("Das ist keine gültige Stiftlook-Datei.")?;
    if obj.get("app").and_then(|v| v.as_str()) != Some(LOOK_APP) {
        return Err("Das ist keine Stiftlook-Datei von Kritzel.".into());
    }
    match obj.get("version").and_then(|v| v.as_u64()) {
        Some(v) if v >= 1 && v <= u64::from(LOOK_VERSION) => {}
        Some(_) => return Err("Die Datei stammt aus einer neueren Version von Kritzel.".into()),
        None => return Err("Die Datei hat keine Versionsangabe.".into()),
    }
    let list = obj
        .get("presets")
        .and_then(|v| v.as_array())
        .ok_or("Die Datei enthält keine Stifte.")?;
    if list.is_empty() {
        return Err("Die Datei enthält keine Stifte.".into());
    }
    if list.len() > LOOK_MAX_PRESETS {
        return Err(format!(
            "Zu viele Stifte: höchstens {LOOK_MAX_PRESETS} sind erlaubt."
        ));
    }
    let mut out = Vec::with_capacity(list.len());
    for (i, item) in list.iter().enumerate() {
        let n = i + 1;
        let item = item
            .as_object()
            .ok_or_else(|| format!("Stift {n}: ungültiger Eintrag."))?;
        let kind = item
            .get("k")
            .and_then(|v| v.as_str())
            .and_then(pen_kind)
            .ok_or_else(|| format!("Stift {n}: unbekannte Stiftart."))?;
        let color = item
            .get("c")
            .and_then(|v| v.as_i64())
            .filter(|c| (i64::from(i32::MIN)..=i64::from(u32::MAX)).contains(c))
            .ok_or_else(|| format!("Stift {n}: ungültige Farbe."))?;
        let width = item
            .get("w")
            .and_then(|v| v.as_f64())
            .filter(|w| w.is_finite() && *w > 0.0 && *w <= LOOK_MAX_WIDTH)
            .ok_or_else(|| format!("Stift {n}: ungültige Stärke."))?;
        let mut extra = Extra::new();
        if let Some(name) = item
            .get(NAME_KEY)
            .and_then(|v| v.as_str())
            .and_then(clean_name)
        {
            extra.insert(NAME_KEY.into(), name.into());
        }
        let mut preset = Preset {
            kind: kind.into(),
            // Colors may come as Android ARGB (negative) or as an unsigned number.
            color: color as u32 as i32,
            width,
            extra,
        };
        preset.set_dash(item.get(DASH_KEY).and_then(|v| v.as_i64()).unwrap_or(0));
        out.push(preset);
    }
    validate(&out)?;
    Ok(out)
}

#[cfg(test)]
mod look_tests {
    use super::*;

    fn named(kind: &str, color: i32, width: f64, name: Option<&str>) -> Preset {
        let mut extra = Extra::new();
        if let Some(n) = name {
            extra.insert(NAME_KEY.into(), n.into());
        }
        Preset {
            kind: kind.into(),
            color,
            width,
            extra,
        }
    }

    #[test]
    fn a_set_survives_the_round_trip() {
        let set = vec![
            named("FOUNTAIN", 0xff1a_1a1a_u32 as i32, 1.0, Some("Schule")),
            named("PENCIL", 0xff75_7575_u32 as i32, 2.5, None),
            named("HIGHLIGHTER", 0xffff_e600_u32 as i32, 14.0, Some("Gelb")),
        ];
        assert_eq!(import_json(&export_json(&set)).unwrap(), set);
        // The default palette also makes the round trip.
        assert_eq!(import_json(&export_json(&defaults())).unwrap(), defaults());
    }

    #[test]
    fn broken_and_foreign_files_are_refused_with_a_message() {
        for bad in [
            "",
            "kein json",
            "[]",
            "{}",
            r#"{"app":"kritzel-pen-looks"}"#,
            r#"{"app":"anderes","version":1,"presets":[{"k":"PENCIL","c":1,"w":1}]}"#,
            r#"{"app":"kritzel-pen-looks","version":1,"presets":[]}"#,
            r#"{"app":"kritzel-pen-looks","version":99,"presets":[{"k":"PENCIL","c":1,"w":1}]}"#,
            r#"{"app":"kritzel-pen-looks","version":1,"presets":["PENCIL"]}"#,
        ] {
            assert!(import_json(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn hostile_values_are_rejected_and_unknown_fields_are_dropped() {
        let wrap = |entry: &str| {
            format!(r#"{{"app":"kritzel-pen-looks","version":1,"presets":[{entry}]}}"#)
        };
        for bad in [
            r#"{"k":"LASER","c":1,"w":1}"#,
            r#"{"k":"pencil","c":1,"w":1}"#,
            r#"{"k":"PENCIL","c":1,"w":0}"#,
            r#"{"k":"PENCIL","c":1,"w":-3}"#,
            r#"{"k":"PENCIL","c":1,"w":1e30}"#,
            r#"{"k":"PENCIL","c":1,"w":"1"}"#,
            r#"{"k":"PENCIL","c":9999999999999,"w":1}"#,
            r#"{"k":"PENCIL","c":1.5,"w":1}"#,
            r#"{"c":1,"w":1}"#,
        ] {
            assert!(import_json(&wrap(bad)).is_err(), "{bad}");
        }
        let ok = import_json(&wrap(
            r#"{"k":"PENCIL","c":16711680,"w":2,"n":"  Rot\u0000\u001b[31m  ","script":"alert(1)","x":{"y":1}}"#,
        ))
        .unwrap();
        assert_eq!(ok.len(), 1);
        // Only k, c, w and the cleaned name remain.
        assert_eq!(ok[0].extra.len(), 1);
        assert_eq!(preset_name(&ok[0]), Some("Rot[31m"));
    }

    #[test]
    fn size_and_count_limits_hold() {
        let many = |n: usize| {
            let items = vec![r#"{"k":"PENCIL","c":1,"w":1}"#; n].join(",");
            format!(r#"{{"app":"kritzel-pen-looks","version":1,"presets":[{items}]}}"#)
        };
        assert_eq!(import_json(&many(16)).unwrap().len(), 16);
        assert!(import_json(&many(17)).is_err());
        let huge = format!("{}{}", many(1), " ".repeat(LOOK_MAX_BYTES));
        assert!(import_json(&huge).is_err());
        // A very long name is truncated, not rejected.
        let long = format!(
            r#"{{"app":"kritzel-pen-looks","version":1,"presets":[{{"k":"PENCIL","c":1,"w":1,"n":"{}"}}]}}"#,
            "a".repeat(500)
        );
        assert_eq!(
            preset_name(&import_json(&long).unwrap()[0]).unwrap().len(),
            LOOK_MAX_NAME
        );
    }

    #[test]
    fn colors_may_come_signed_or_unsigned() {
        let json = r#"{"app":"kritzel-pen-looks","version":1,"presets":[
            {"k":"PENCIL","c":-14211289,"w":1},{"k":"PENCIL","c":4280756007,"w":1}]}"#;
        let set = import_json(json).unwrap();
        assert_eq!(set[0].color, -14211289);
        assert_eq!(set[1].color, 4280756007_u32 as i32);
    }
}

/// Result of [`Settings::import_looks`].
#[derive(Debug, PartialEq, Eq)]
pub struct LookImport {
    pub added: usize,
    /// Already in the set or beyond the room for 16 pens.
    pub skipped: usize,
}

impl Settings {
    /// The current favorite set as a pen look file.
    pub fn export_looks(&self) -> Result<String, String> {
        Ok(export_json(&self.favorite_set(self.preset_set_index())?))
    }

    /// Appends pens from a pen look file to the current set. Duplicates and surplus ones are skipped,
    /// existing pens stay unchanged.
    pub fn import_looks(&mut self, json: &str) -> Result<LookImport, String> {
        let incoming = import_json(json)?;
        let index = self.preset_set_index();
        let mut set = self.favorite_set(index)?;
        let (mut added, mut skipped) = (0, 0);
        for preset in incoming {
            if add(&mut set, preset)? {
                added += 1;
            } else {
                skipped += 1;
            }
        }
        if added > 0 {
            self.set_favorite_set(index, &set)?;
        }
        Ok(LookImport { added, skipped })
    }
}

#[cfg(test)]
mod look_settings_tests {
    use super::*;

    #[test]
    fn importing_appends_without_duplicates_or_overflow() {
        let mut s = Settings::default();
        let before = s.favorite_set(0).unwrap();
        let file = s.export_looks().unwrap();
        // The same set again: everything is already there.
        assert_eq!(
            s.import_looks(&file).unwrap(),
            LookImport {
                added: 0,
                skipped: before.len()
            }
        );
        // New pens are appended at the end until 16 are reached.
        let extra: Vec<Preset> = (0..10)
            .map(|i| Preset {
                kind: "PENCIL".into(),
                color: 0xff00_0000_u32 as i32 + i,
                width: 2.0,
                extra: Default::default(),
            })
            .collect();
        let result = s.import_looks(&export_json(&extra)).unwrap();
        assert_eq!(result.added + result.skipped, 10);
        assert_eq!(s.favorite_set(0).unwrap().len(), 16);
        assert_eq!(&s.favorite_set(0).unwrap()[..before.len()], &before[..]);
        // A broken file changes nothing.
        let snapshot = s.favorite_set(0).unwrap();
        assert!(s.import_looks("{}").is_err());
        assert_eq!(s.favorite_set(0).unwrap(), snapshot);
    }
}
