//! Shared snippet categories, including empty categories and syncable deletions.
use crate::{blocks::touch, model::Extra};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};
pub const GONE_KEEP_MS: i64 = 90 * 24 * 60 * 60 * 1000;
fn ws(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
    )
}
pub fn cat_name(text: &str) -> String {
    let mut out = String::new();
    let mut space = false;
    let mut units = 0;
    for mut c in text.chars() {
        if c == '/' {
            c = '-';
        }
        if ws(c) {
            space = !out.is_empty();
            continue;
        }
        if space {
            if units + 1 >= 40 {
                break;
            }
            out.push(' ');
            units += 1;
            space = false;
        }
        if units + c.len_utf16() > 40 {
            break;
        }
        units += c.len_utf16();
        out.push(c);
    }
    out.trim_end_matches(ws).into()
}
pub fn cat_key(text: &str) -> String {
    cat_name(text).to_lowercase()
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub name: String,
    pub pos: i64,
    pub t: i64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gone: bool,
    #[serde(flatten)]
    pub extra: Extra,
}
impl Entry {
    pub fn better<'a>(a: &'a Self, b: &'a Self) -> &'a Self {
        if a.t != b.t {
            if a.t > b.t {
                a
            } else {
                b
            }
        } else if a.gone != b.gone {
            if a.gone {
                b
            } else {
                a
            }
        } else {
            match a
                .name
                .encode_utf16()
                .cmp(b.name.encode_utf16())
                .then(a.pos.cmp(&b.pos))
            {
                std::cmp::Ordering::Less => b,
                _ => a,
            }
        }
    }
}
#[derive(Clone, Debug)]
pub struct Categories {
    root: Value,
    entries: BTreeMap<String, Entry>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Info {
    pub key: String,
    pub name: String,
    pub n: usize,
}
fn integer(v: Option<&Value>) -> i64 {
    v.and_then(Value::as_i64)
        .unwrap_or_else(|| v.and_then(Value::as_f64).unwrap_or(0.) as i64)
}
fn canon(v: Value) -> Value {
    match v {
        Value::Object(o) => Value::Object(
            o.into_iter()
                .map(|(k, v)| (k, canon(v)))
                .collect::<BTreeMap<_, _>>()
                .into_iter()
                .collect(),
        ),
        Value::Array(a) => a.into_iter().map(canon).collect(),
        v => v,
    }
}
impl Default for Categories {
    fn default() -> Self {
        Self {
            root: json!({"v":1,"cats":{}}),
            entries: Default::default(),
        }
    }
}
impl Categories {
    pub fn read(text: &str) -> Result<Self, String> {
        let root: Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))
            .map_err(|e| format!("Kategorien sind nicht lesbar: {e}"))?;
        let cats = root
            .get("cats")
            .and_then(Value::as_object)
            .ok_or("Die Kategorienliste ist beschädigt.")?;
        let entries = cats
            .iter()
            .filter_map(|(key, value)| {
                let object = value.as_object()?;
                let mut extra = object.clone();
                for field in ["name", "pos", "t", "gone"] {
                    extra.remove(field);
                }
                Some((
                    key.clone(),
                    Entry {
                        name: value
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or(key)
                            .into(),
                        pos: integer(value.get("pos")),
                        t: integer(value.get("t")),
                        gone: value.get("gone") == Some(&true.into()),
                        extra,
                    },
                ))
            })
            .collect();
        Ok(Self { root, entries })
    }
    fn editable(&self, key: &str) -> Result<(), String> {
        if self.root.get("v").is_some_and(|v| v.as_f64() != Some(1.)) {
            return Err("Diese Kategorienversion kann noch nicht bearbeitet werden.".into());
        }
        if self.root.get("cats").and_then(|c| c.get(key)).is_some()
            && !self.entries.contains_key(key)
        {
            return Err("Die Kategorie ist beschädigt und wird nicht überschrieben.".into());
        }
        Ok(())
    }
    pub fn write(&self, now: i64, keep_all: bool) -> Result<String, String> {
        let mut root = self.root.clone();
        let old = root
            .get("cats")
            .and_then(Value::as_object)
            .ok_or("Ungültige Kategorien.")?;
        let mut cats: serde_json::Map<String, Value> = old
            .iter()
            .filter(|(k, _)| !self.entries.contains_key(*k))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        for (key, entry) in &self.entries {
            if keep_all || !entry.gone || entry.t >= now.saturating_sub(GONE_KEEP_MS) {
                cats.insert(
                    key.clone(),
                    serde_json::to_value(entry).map_err(|e| e.to_string())?,
                );
            }
        }
        root.as_object_mut()
            .ok_or("Ungültige Kategorien.")?
            .insert("cats".into(), Value::Object(cats));
        serde_json::to_string(&canon(root)).map_err(|e| e.to_string())
    }
    pub fn add(&mut self, name: &str, now: i64) -> Result<(), String> {
        let name = cat_name(name);
        let key = cat_key(&name);
        self.editable(&key)?;
        let old = self.entries.get(&key);
        if key.is_empty() || old.is_some_and(|e| !e.gone) {
            return Err("Die Kategorie ist leer oder schon vorhanden.".into());
        }
        let pos = self
            .entries
            .values()
            .filter(|e| !e.gone)
            .map(|e| e.pos)
            .max()
            .unwrap_or(0)
            .max(0)
            .checked_add(1)
            .ok_or("Zu viele Kategorien.")?;
        let entry = Entry {
            name,
            pos,
            t: touch(old.map_or(0, |e| e.t), now)?,
            gone: false,
            extra: old.map(|e| e.extra.clone()).unwrap_or_default(),
        };
        self.entries.insert(key, entry);
        Ok(())
    }
    pub fn remove(&mut self, key: &str, now: i64) -> Result<(), String> {
        self.editable(key)?;
        let old = self.entries.get(key);
        let entry = Entry {
            name: old.map_or(key, |e| e.name.as_str()).into(),
            pos: old.map_or(0, |e| e.pos),
            t: touch(old.map_or(0, |e| e.t), now)?,
            gone: true,
            extra: old.map(|e| e.extra.clone()).unwrap_or_default(),
        };
        self.entries.insert(key.into(), entry);
        Ok(())
    }
    pub fn rename(&mut self, key: &str, name: &str, now: i64) -> Result<(), String> {
        self.editable(key)?;
        let name = cat_name(name);
        let next = cat_key(&name);
        self.editable(&next)?;
        if next.is_empty() || (next != key && self.entries.get(&next).is_some_and(|e| !e.gone)) {
            return Err("Die Kategorie ist leer oder schon vorhanden.".into());
        }
        let old = self.entries.get(key);
        let ex = self.entries.get(&next);
        let entry = Entry {
            name,
            pos: old.map_or(0, |e| e.pos),
            t: touch(ex.map_or(0, |e| e.t), now)?,
            gone: false,
            extra: ex.map(|e| e.extra.clone()).unwrap_or_default(),
        };
        if next != key {
            self.remove(key, now)?;
        }
        self.entries.insert(next, entry);
        Ok(())
    }
    pub fn merged(&self, other: &Self, now: i64) -> Result<Self, String> {
        self.editable("")?;
        other.editable("")?;
        let mut merged = self.clone();
        for (key, entry) in &other.entries {
            self.editable(key)?;
            merged
                .entries
                .entry(key.clone())
                .and_modify(|a| *a = Entry::better(a, entry).clone())
                .or_insert_with(|| entry.clone());
        }
        for key in self.entries.keys() {
            other.editable(key)?;
        }
        let root = merged.root.as_object_mut().ok_or("Ungültige Kategorien.")?;
        for (key, value) in other.root.as_object().ok_or("Ungültige Kategorien.")? {
            if key == "cats" {
                continue;
            }
            root.entry(key)
                .and_modify(|old| {
                    let current = canon(old.clone()).to_string();
                    let incoming = canon(value.clone()).to_string();
                    if current < incoming {
                        *old = value.clone();
                    }
                })
                .or_insert_with(|| value.clone());
        }
        // Also keep unknown records that are not understood as categories.
        if let (Some(a), Some(b)) = (
            root.get_mut("cats").and_then(Value::as_object_mut),
            other.root.get("cats").and_then(Value::as_object),
        ) {
            for (key, value) in b {
                a.entry(key).or_insert_with(|| value.clone());
            }
        }
        merged
            .entries
            .retain(|_, e| !e.gone || e.t >= now.saturating_sub(GONE_KEEP_MS));
        // Also remove outdated known tombstones from the raw version.
        let all: HashSet<_> = self.entries.keys().chain(other.entries.keys()).collect();
        if let Some(cats) = merged.root.get_mut("cats").and_then(Value::as_object_mut) {
            cats.retain(|key, _| !all.contains(key) || merged.entries.contains_key(key));
        }
        Ok(merged)
    }
    pub fn list(&self, block_categories: &[String]) -> Vec<Info> {
        let mut counts: BTreeMap<String, (String, usize)> = BTreeMap::new();
        for raw in block_categories {
            let name = cat_name(raw);
            if !name.is_empty() {
                let entry = counts.entry(cat_key(&name)).or_insert((name, 0));
                entry.1 += 1;
            }
        }
        let mut live: Vec<_> = self.entries.iter().filter(|(_, e)| !e.gone).collect();
        live.sort_by(|(ka, a), (kb, b)| {
            a.pos
                .cmp(&b.pos)
                .then_with(|| ka.encode_utf16().cmp(kb.encode_utf16()))
        });
        let mut out: Vec<_> = live
            .into_iter()
            .map(|(key, e)| Info {
                key: key.clone(),
                name: e.name.clone(),
                n: counts.remove(key).map_or(0, |(_, n)| n),
            })
            .collect();
        let mut remaining: Vec<_> = counts.into_iter().collect();
        remaining.sort_by(|(a, _), (b, _)| a.encode_utf16().cmp(b.encode_utf16()));
        out.extend(
            remaining
                .into_iter()
                .map(|(key, (name, n))| Info { key, name, n }),
        );
        out
    }
}
