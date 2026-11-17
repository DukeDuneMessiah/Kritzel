//! Writes numbers like `JSON.stringify` in the web app: integers without ".0" (3 instead of 3.0).

use serde::ser::{SerializeSeq, Serializer};

/// Largest integer an f64 still represents exactly (like `Number.MAX_SAFE_INTEGER`).
const SAFE: f64 = 9_007_199_254_740_991.0;

pub(crate) fn write<S: Serializer>(v: f64, s: S) -> Result<S::Ok, S::Error> {
    if v.fract() == 0.0 && v.abs() <= SAFE {
        s.serialize_i64(v as i64)
    } else {
        s.serialize_f64(v)
    }
}

pub(crate) fn f64<S: Serializer>(v: &f64, s: S) -> Result<S::Ok, S::Error> {
    write(*v, s)
}

pub(crate) fn opt<S: Serializer>(v: &Option<f64>, s: S) -> Result<S::Ok, S::Error> {
    match v {
        Some(x) => write(*x, s),
        None => s.serialize_none(),
    }
}

struct Num(f64);
impl serde::Serialize for Num {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        write(self.0, s)
    }
}

pub(crate) fn vec<S: Serializer>(v: &[f64], s: S) -> Result<S::Ok, S::Error> {
    let mut seq = s.serialize_seq(Some(v.len()))?;
    for x in v {
        seq.serialize_element(&Num(*x))?;
    }
    seq.end()
}

/// JSON number like `JSON.stringify`: integers without ".0". For values created directly as `serde_json::Value`.
pub(crate) fn value(v: f64) -> serde_json::Value {
    if v.fract() == 0.0 && v.abs() <= SAFE {
        serde_json::Value::from(v as i64)
    } else {
        serde_json::Value::from(v)
    }
}
