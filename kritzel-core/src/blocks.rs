//! Snippets from the legacy Android BlockLibrary/BlockSync: geometry, changes and the winner during sync.
use crate::{
    block_categories::cat_name,
    clipboard::Clipboard,
    model::{Element, Extra},
    selection::{self, Transform},
    KritzelFile,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::cmp::Ordering;

fn integer(value: Option<&Value>) -> i64 {
    value
        .and_then(Value::as_i64)
        .unwrap_or_else(|| value.and_then(Value::as_f64).unwrap_or(0.) as i64)
}
pub fn touch(stamp: i64, now: i64) -> Result<i64, String> {
    Ok(now.max(
        stamp
            .checked_add(1)
            .ok_or("Der Änderungszeitpunkt ist zu gross.")?,
    ))
}
pub fn id_of_main(name: &str) -> Option<String> {
    let id = name.strip_suffix(".json")?;
    (!id.is_empty() && id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_'))
        .then(|| id.into())
}
pub fn id_of_conflict(name: &str) -> Option<String> {
    let base = name.strip_suffix(".json")?;
    let length = base
        .bytes()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == b'_')
        .count();
    if length == 0 || length == base.len() || base.as_bytes()[length] == b'.' {
        None
    } else {
        Some(base[..length].into())
    }
}
pub fn hash_of(text: Option<&str>) -> String {
    match text {
        None => "-".into(),
        Some(text) => {
            let units: Vec<_> = text.encode_utf16().collect();
            let hash = units
                .iter()
                .fold(0i32, |h, c| h.wrapping_mul(31).wrapping_add(*c as i32));
            format!("{}:{hash}", units.len())
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Version {
    pub id: String,
    pub text: String,
    pub name: String,
    pub created: i64,
    pub modified: Option<i64>,
    pub gone: bool,
    pub cat: String,
    /// Manual position inside the category (`None`: by creation time).
    pub order: Option<f64>,
}
impl Version {
    pub fn read(id: &str, text: &str) -> Result<Self, String> {
        let value: Value =
            serde_json::from_str(text).map_err(|e| format!("Baustein ist nicht lesbar: {e}"))?;
        let name = value
            .get("name")
            .and_then(Value::as_str)
            .ok_or("Dem Baustein fehlt sein Name.")?;
        Ok(Self {
            id: id.into(),
            text: text.into(),
            name: name.into(),
            created: integer(value.get("created")),
            modified: value
                .get("modified")
                .filter(|v| v.is_number())
                .map(|v| integer(Some(v))),
            gone: value.get("gone") == Some(&Value::Bool(true)),
            cat: cat_name(value.get("cat").and_then(Value::as_str).unwrap_or("")),
            order: value
                .get("order")
                .and_then(Value::as_f64)
                .filter(|o| o.is_finite()),
        })
    }
    pub fn stamp(&self) -> i64 {
        self.created.max(self.modified.unwrap_or(0))
    }
    pub fn better<'a>(a: &'a Self, b: &'a Self) -> &'a Self {
        match a
            .stamp()
            .cmp(&b.stamp())
            .then_with(|| b.gone.cmp(&a.gone))
            .then_with(|| a.name.encode_utf16().cmp(b.name.encode_utf16()))
        {
            Ordering::Less => b,
            _ => a,
        }
    }
    fn edit(
        &self,
        now: i64,
        f: impl FnOnce(&mut serde_json::Map<String, Value>),
    ) -> Result<String, String> {
        let mut value: Value = serde_json::from_str(&self.text).map_err(|e| e.to_string())?;
        let object = value.as_object_mut().ok_or("Ungültiger Baustein.")?;
        object.insert("modified".into(), touch(self.stamp(), now)?.into());
        f(object);
        serde_json::to_string(&value).map_err(|e| e.to_string())
    }
    /// The snippet with changed elements (connection points marked by hand).
    pub fn with_elements(&self, elements: &[Element], now: i64) -> Result<String, String> {
        if self.gone {
            return Err("Der Baustein wurde gelöscht.".into());
        }
        let elements = serde_json::to_value(elements).map_err(|e| e.to_string())?;
        self.edit(now, |o| {
            o.insert("elements".into(), elements);
        })
    }
    pub fn renamed(&self, name: &str, now: i64) -> Result<String, String> {
        if self.gone {
            return Err("Der Baustein wurde gelöscht.".into());
        }
        let name = if name.trim().is_empty() {
            "Baustein"
        } else {
            name.trim()
        };
        self.edit(now, |o| {
            o.insert("name".into(), name.into());
        })
    }
    pub fn categorized(&self, name: &str, now: i64) -> Result<String, String> {
        if self.gone {
            return Err("Der Baustein wurde gelöscht.".into());
        }
        let name = cat_name(name);
        self.edit(now, |o| {
            o.remove("cat");
            // A new category starts at its end: the old position only meant something in the old one.
            o.remove("order");
            if !name.is_empty() {
                o.insert("cat".into(), name.into());
            }
        })
    }
    /// Manual position inside the category (see `sort_key`).
    pub fn reordered(&self, order: f64, now: i64) -> Result<String, String> {
        if self.gone {
            return Err("Der Baustein wurde gelöscht.".into());
        }
        let order = serde_json::Number::from_f64(order).ok_or("Ungültige Reihenfolge.")?;
        self.edit(now, |o| {
            o.insert("order".into(), Value::Number(order));
        })
    }
    pub fn tombstone(&self, now: i64) -> Result<String, String> {
        self.edit(now, |o| {
            o.insert("gone".into(), true.into());
            o.insert("elements".into(), json!([]));
        })
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Block {
    pub name: String,
    #[serde(serialize_with = "crate::num::f64")]
    pub w: f64,
    #[serde(serialize_with = "crate::num::f64")]
    pub h: f64,
    pub elements: Vec<Element>,
    #[serde(default)]
    pub created: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified: Option<i64>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub cat: String,
    /// Manual position inside the category; without it the creation time counts (see `sort_key`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<f64>,
    #[serde(flatten)]
    pub extra: Extra,
}
/// Where a snippet sits inside its category: the manual `order`, otherwise the creation time. Both live on one
/// scale, so old snippets without `order` keep their place between moved ones.
pub fn sort_key(order: Option<f64>, created: i64) -> f64 {
    order.unwrap_or(created as f64)
}
/// Smallest gap between two neighbours before the whole category is renumbered.
const MIN_GAP: f64 = 0.01;
/// The position for an item dropped between `before` and `after` (the keys of its new neighbours), or `None` when
/// the gap is too small and the category has to be renumbered with `renumbered`.
pub fn between(before: Option<f64>, after: Option<f64>) -> Option<f64> {
    match (before, after) {
        (None, None) => Some(0.),
        (Some(a), None) => Some(a.floor() + 1.),
        (None, Some(b)) => Some(b.ceil() - 1.),
        (Some(a), Some(b)) if b - a > 2. * MIN_GAP => Some((a + b) / 2.),
        _ => None,
    }
}
/// Dense positions 1, 2, 3 … for a category in its new order.
pub fn renumbered(count: usize) -> Vec<f64> {
    (1..=count).map(|i| i as f64).collect()
}
impl Block {
    pub fn placed(&self, x: f64, y: f64, namespace: &str) -> Result<Vec<Element>, String> {
        if !x.is_finite() || !y.is_finite() || namespace.is_empty() {
            return Err("Ungültige Bausteinposition oder Kennung.".into());
        }
        self.elements
            .iter()
            .enumerate()
            .map(|(i, e)| {
                let mut copy = selection::transform(
                    e,
                    Transform {
                        dx: x - self.w / 2.,
                        dy: y - self.h / 2.,
                        ..Default::default()
                    },
                )?;
                copy.set_id(format!("{namespace}-{i}"));
                Ok(copy)
            })
            .collect()
    }
    pub fn read(text: &str) -> Result<Self, String> {
        if Version::read("", text)?.gone {
            return Err("Der Baustein wurde gelöscht.".into());
        }
        let block: Self =
            serde_json::from_str(text).map_err(|e| format!("Baustein ist beschädigt: {e}"))?;
        if !block.w.is_finite() || !block.h.is_finite() || block.w < 0. || block.h < 0. {
            return Err("Ungültige Bausteingrösse.".into());
        }
        Ok(block)
    }
    pub fn capture(name: &str, elements: Vec<Element>, now: i64) -> Result<Self, String> {
        let usable: Vec<_> = elements
            .into_iter()
            .filter(|e| !matches!(e, Element::Image(_)))
            .collect();
        let mut bounds = None;
        for element in &usable {
            let b = selection::bounds(element)
                .ok_or("Diese Elementart kann noch nicht als Baustein gespeichert werden.")?;
            bounds = Some(bounds.map_or(b, |old: crate::geom::Bounds| old.union(b)));
        }
        let b = bounds.ok_or("Die Auswahl enthält keinen speicherbaren Baustein.")?;
        let elements = usable
            .iter()
            .map(|e| {
                selection::transform(
                    e,
                    Transform {
                        dx: -b.l,
                        dy: -b.t,
                        ..Default::default()
                    },
                )
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self {
            name: if name.trim().is_empty() {
                "Baustein".into()
            } else {
                name.trim().into()
            },
            w: b.r - b.l,
            h: b.b - b.t,
            elements,
            created: now,
            modified: Some(now),
            cat: String::new(),
            order: None,
            extra: Default::default(),
        })
    }
    pub fn json(&self) -> Result<String, String> {
        serde_json::to_string(self).map_err(|e| e.to_string())
    }
    pub fn paste(
        &self,
        file: &mut KritzelFile,
        page: &str,
        x: f64,
        y: f64,
        namespace: &str,
    ) -> Result<Vec<String>, String> {
        self.clipboard().paste(file, page, (x, y), namespace)
    }

    /// For inserting: lines that end freely get connection points, and a snippet with connection points becomes one
    /// component (`schematic`).
    pub fn component(&self) -> Clipboard {
        let mut clipboard = self.clipboard();
        crate::schematic::auto_pins(&mut clipboard.elements);
        crate::schematic::join(&mut clipboard.elements, "block");
        clipboard
    }

    pub fn clipboard(&self) -> Clipboard {
        Clipboard {
            elements: self.elements.clone(),
            images: Default::default(),
            covers: vec![],
        }
    }
}

#[cfg(test)]
mod order_tests {
    use super::*;

    #[test]
    fn missing_order_falls_back_to_creation_time() {
        assert_eq!(sort_key(None, 1_700_000_000_000), 1_700_000_000_000.);
        assert_eq!(sort_key(Some(3.5), 1_700_000_000_000), 3.5);
    }

    #[test]
    fn dropping_between_neighbours_takes_the_middle_or_asks_for_renumbering() {
        assert_eq!(between(None, None), Some(0.));
        assert_eq!(between(Some(10.), Some(20.)), Some(15.));
        assert_eq!(between(Some(10.), None), Some(11.));
        assert_eq!(between(None, Some(10.)), Some(9.));
        assert_eq!(between(Some(10.), Some(10.005)), None);
        assert_eq!(renumbered(3), vec![1., 2., 3.]);
    }

    #[test]
    fn reordering_keeps_other_fields_and_a_new_category_resets_the_position() {
        let text = r#"{"name":"R","w":1,"h":1,"elements":[],"created":5,"cat":"A","unknown":7}"#;
        let version = Version::read("b1", text).unwrap();
        assert_eq!(version.order, None);
        let moved = version.reordered(2.5, 10).unwrap();
        let moved_version = Version::read("b1", &moved).unwrap();
        assert_eq!(moved_version.order, Some(2.5));
        assert_eq!(moved_version.cat, "A");
        assert!(moved.contains("\"unknown\":7"));
        let other = moved_version.categorized("B", 20).unwrap();
        let other_version = Version::read("b1", &other).unwrap();
        assert_eq!(other_version.order, None);
        assert_eq!(other_version.cat, "B");
        assert_eq!(Block::read(&moved).unwrap().order, Some(2.5));
    }
}
