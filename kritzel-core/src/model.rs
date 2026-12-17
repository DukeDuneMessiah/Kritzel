//! Data model of format v1, field-compatible with `kritzel-web/src/format.ts` and the legacy Android app.
//!
//! Unknown fields end up in `extra` and are written back unchanged,
//! so an older app does not delete anything a newer one has written.

use crate::num;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub type Extra = Map<String, Value>;

pub fn valid_archive_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Header of a notebook (`doc.json`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DocMeta {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub folder: String,
    #[serde(default)]
    pub created: i64,
    #[serde(default)]
    pub modified: i64,
    #[serde(default)]
    pub sources: Vec<String>,
    #[serde(default)]
    pub pages: Vec<PageRef>,
    /// Remaining fields (fav, opened, task, lastPage, conflict, quick, version, …).
    #[serde(flatten)]
    pub extra: Extra,
}

/// Entry of a page in `doc.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PageRef {
    pub id: String,
    #[serde(default, serialize_with = "num::f64")]
    pub w: f64,
    #[serde(default, serialize_with = "num::f64")]
    pub h: f64,
    #[serde(default)]
    pub tpl: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endless: Option<bool>,
    /// Remaining fields (src, idx, sp, mark, …).
    #[serde(flatten)]
    pub extra: Extra,
}

impl PageRef {
    pub fn navigation_depth(&self) -> usize {
        self.extra
            .get("navigationDepth")
            .and_then(Value::as_u64)
            .unwrap_or(0)
            .min(8) as usize
    }

    /// Sets the subpage indentation depth (0 = top-level, clamped to 8). Returns `true` if changed.
    pub fn set_navigation_depth(&mut self, depth: usize) -> bool {
        let depth = depth.min(8);
        if self.navigation_depth() == depth {
            return false;
        }
        if depth == 0 {
            self.extra.remove("navigationDepth");
        } else {
            self.extra
                .insert("navigationDepth".into(), (depth as u64).into());
        }
        true
    }

    pub fn title(&self) -> Option<&str> {
        self.extra
            .get("title")
            .and_then(Value::as_str)
            .filter(|title| !title.is_empty())
    }

    /// An empty title restores the default numbered label.
    pub fn set_title(&mut self, title: &str) -> bool {
        let title = title.trim();
        if self.title().unwrap_or_default() == title {
            return false;
        }
        if title.is_empty() {
            self.extra.remove("title");
        } else {
            self.extra.insert("title".into(), title.into());
        }
        true
    }
}

/// Content of `pages/<id>.json`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Page {
    #[serde(default)]
    pub elements: Vec<Element>,
    #[serde(flatten)]
    pub extra: Extra,
}

/// An element on the page. `t` determines the kind.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t")]
pub enum Element {
    #[serde(rename = "s")]
    Stroke(Stroke),
    #[serde(rename = "f")]
    Shape(Shape),
    #[serde(rename = "x")]
    Text(Text),
    #[serde(rename = "i")]
    Image(Image),
    #[serde(rename = "c")]
    Comment(Comment),
    #[serde(rename = "g")]
    Diagram(Diagram),
    /// Unknown kind or element that does not fit the schema: kept raw.
    #[serde(untagged)]
    Unknown(Value),
}

/// Handwriting. `p` = x, y, pressure (triples) in page points.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stroke {
    pub id: String,
    pub pen: String,
    pub c: i64,
    #[serde(serialize_with = "num::f64")]
    pub w: f64,
    #[serde(serialize_with = "num::vec")]
    pub p: Vec<f64>,
    /// Line style (bits 0–3: dashed/dotted, bit 4: square caps).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub d: Option<i64>,
    #[serde(flatten)]
    pub extra: Extra,
}

/// Shape (LINE, RECT, ELLIPSE, …). `p` = control points as x, y (pairs).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shape {
    pub id: String,
    pub k: String,
    pub pen: String,
    pub c: i64,
    #[serde(serialize_with = "num::f64")]
    pub w: f64,
    #[serde(serialize_with = "num::vec")]
    pub p: Vec<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub d: Option<i64>,
    /// Fill color.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub f: Option<i64>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Text {
    pub id: String,
    pub text: String,
    #[serde(serialize_with = "num::f64")]
    pub x: f64,
    #[serde(serialize_with = "num::f64")]
    pub y: f64,
    #[serde(serialize_with = "num::f64")]
    pub size: f64,
    pub c: i64,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Image {
    pub id: String,
    /// File name under `images/`.
    pub file: String,
    #[serde(serialize_with = "num::f64")]
    pub x: f64,
    #[serde(serialize_with = "num::f64")]
    pub y: f64,
    #[serde(serialize_with = "num::f64")]
    pub w: f64,
    #[serde(serialize_with = "num::f64")]
    pub h: f64,
    /// Locked (e.g. a PDF page on the endless page).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lk: Option<bool>,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Image {
    /// Rotation around the image center in radians, stored as `rot` like for charts. The legacy Android app does not
    /// know it for images yet and shows them unrotated.
    pub fn rotation(&self) -> f64 {
        self.extra
            .get("rot")
            .and_then(Value::as_f64)
            .filter(|r| r.is_finite())
            .unwrap_or(0.0)
    }

    /// Sets the rotation (normalized to ±180°); without rotation the field is dropped.
    pub fn set_rotation(&mut self, radians: f64) {
        let tau = std::f64::consts::TAU;
        let mut r = radians.rem_euclid(tau);
        if r > std::f64::consts::PI {
            r -= tau;
        }
        if !r.is_finite() || r.abs() < 1e-6 {
            self.extra.remove("rot");
        } else {
            self.extra
                .insert("rot".into(), ((r * 1e6).round() / 1e6).into());
        }
    }

    /// Corners clockwise from the top left, with rotation.
    pub fn corners(&self) -> [(f64, f64); 4] {
        let turn = crate::geom::rotation(
            self.x + self.w / 2.0,
            self.y + self.h / 2.0,
            self.rotation().to_degrees(),
        );
        [
            turn(self.x, self.y),
            turn(self.x + self.w, self.y),
            turn(self.x + self.w, self.y + self.h),
            turn(self.x, self.y + self.h),
        ]
    }
}

/// Comment pin with a number, optional text and its own handwriting.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Comment {
    pub id: String,
    #[serde(serialize_with = "num::f64")]
    pub x: f64,
    #[serde(serialize_with = "num::f64")]
    pub y: f64,
    #[serde(serialize_with = "num::f64")]
    pub n: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub col: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ink: Option<Vec<Element>>,
    #[serde(flatten)]
    pub extra: Extra,
}

/// Chart (snippet). `s` = settings of the chart.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Diagram {
    pub id: String,
    #[serde(serialize_with = "num::f64")]
    pub x: f64,
    #[serde(serialize_with = "num::f64")]
    pub y: f64,
    #[serde(serialize_with = "num::f64")]
    pub w: f64,
    #[serde(serialize_with = "num::f64")]
    pub h: f64,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "num::opt"
    )]
    pub rot: Option<f64>,
    #[serde(default)]
    pub s: Map<String, Value>,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Element {
    fn lock_extra(&self) -> Option<&Extra> {
        match self {
            Self::Stroke(e) => Some(&e.extra),
            Self::Shape(e) => Some(&e.extra),
            Self::Text(e) => Some(&e.extra),
            Self::Comment(e) => Some(&e.extra),
            Self::Diagram(e) => Some(&e.extra),
            _ => None,
        }
    }

    pub fn locked(&self) -> bool {
        if let Self::Image(image) = self {
            return image.lk == Some(true);
        }
        self.lock_extra()
            .and_then(|extra| extra.get("lk"))
            .and_then(Value::as_bool)
            == Some(true)
    }

    pub fn set_locked(&mut self, locked: bool) {
        let extra = match self {
            Self::Image(image) => {
                image.lk = Some(locked);
                return;
            }
            Self::Stroke(e) => &mut e.extra,
            Self::Shape(e) => &mut e.extra,
            Self::Text(e) => &mut e.extra,
            Self::Comment(e) => &mut e.extra,
            Self::Diagram(e) => &mut e.extra,
            Self::Unknown(_) => return,
        };
        if locked {
            extra.insert("lk".into(), true.into());
        } else {
            extra.remove("lk");
        }
    }

    pub fn set_id(&mut self, id: String) {
        match self {
            Self::Stroke(e) => e.id = id,
            Self::Shape(e) => e.id = id,
            Self::Text(e) => e.id = id,
            Self::Image(e) => e.id = id,
            Self::Comment(e) => e.id = id,
            Self::Diagram(e) => e.id = id,
            Self::Unknown(value) => {
                if let Some(value) = value.as_object_mut() {
                    value.insert("id".into(), id.into());
                }
            }
        }
    }
    /// Stable ID of the element (basis for selection, undo and merge).
    pub fn id(&self) -> Option<&str> {
        match self {
            Element::Stroke(e) => Some(&e.id),
            Element::Shape(e) => Some(&e.id),
            Element::Text(e) => Some(&e.id),
            Element::Image(e) => Some(&e.id),
            Element::Comment(e) => Some(&e.id),
            Element::Diagram(e) => Some(&e.id),
            Element::Unknown(v) => v.get("id").and_then(Value::as_str),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn navigation_depth_clamps_and_clears_zero() {
        let mut page = PageRef {
            id: "p1".into(),
            w: 595.0,
            h: 842.0,
            tpl: "BLANK".into(),
            endless: None,
            extra: Extra::default(),
        };
        assert_eq!(page.navigation_depth(), 0);
        assert!(!page.set_navigation_depth(0));
        assert!(page.set_navigation_depth(2));
        assert_eq!(page.navigation_depth(), 2);
        assert!(page.set_navigation_depth(99));
        assert_eq!(page.navigation_depth(), 8);
        assert!(page.set_navigation_depth(0));
        assert_eq!(page.navigation_depth(), 0);
        assert!(!page.extra.contains_key("navigationDepth"));
    }
}
