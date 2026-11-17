//! Text box as an element on the page: outline (tapping, lasso, selection frame) and scaling.
//! `geom` and `selection` only call these functions; the rules for text are here.

use super::format::TextFormat;
use super::layout::{layout_text, EstimateMeasure};
use crate::geom::Bounds;
use crate::model::Text;
use serde_json::Value;

/// Outline without real font metrics. Unformatted boxes as before (longest line in UTF-16 units ×
/// 0.52 × size, lines × 1.25 × size); formatted ones after the layout (width, padding, run sizes).
pub fn bounds(t: &Text) -> Bounds {
    let format = TextFormat::read(t);
    if format.is_formatted() {
        return layout_text(t, &format, &EstimateMeasure).bounds(t);
    }
    let lines: Vec<&str> = t.text.split('\n').collect();
    let longest = lines
        .iter()
        .map(|l| l.encode_utf16().count())
        .max()
        .unwrap_or(0)
        .max(1);
    Bounds {
        l: t.x,
        t: t.y,
        r: t.x + longest as f64 * t.size * 0.52,
        b: t.y + lines.len() as f64 * t.size * 1.25,
    }
}

fn rnd(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// Scale the runs' own sizes (`rt[].sz`) by `s`, e.g. when the text size of the box is changed:
/// the ratio of the sizes in the box stays, width and frame stay. Rounded like the web app.
pub fn scale_run_sizes(t: &mut Text, s: f64) {
    if s == 1.0 || !s.is_finite() {
        return;
    }
    if let Some(Value::Array(runs)) = t.extra.get_mut("rt") {
        for r in runs.iter_mut().filter_map(Value::as_object_mut) {
            if let Some(sz) = r.get("sz").and_then(Value::as_f64).filter(|v| *v != 0.0) {
                r.insert("sz".into(), crate::num::value(rnd(sz * s)));
            }
        }
    }
}

/// When scaling by `s`, also scale run sizes (`rt[].sz`), width (`w`) and frame thickness (`bd.w`),
/// rounded like the web app. The caller scales `size` and position. Works on the stored values
/// so unknown fields in the runs are kept.
pub fn scale_extras(t: &mut Text, s: f64) {
    if s == 1.0 || !s.is_finite() {
        return;
    }
    scale_run_sizes(t, s);
    let x = &mut t.extra;
    if let Some(w) = x.get("w").and_then(Value::as_f64).filter(|v| *v != 0.0) {
        x.insert("w".into(), crate::num::value(rnd(w * s)));
    }
    if let Some(bd) = x.get_mut("bd").and_then(Value::as_object_mut) {
        if let Some(w) = bd.get("w").and_then(Value::as_f64) {
            bd.insert("w".into(), crate::num::value(rnd(w * s * 100.0) / 100.0));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tx(v: Value) -> Text {
        let mut base = json!({ "id": "t1", "x": 10, "y": 20, "size": 20, "c": -16777216 });
        base.as_object_mut()
            .unwrap()
            .extend(v.as_object().unwrap().clone());
        serde_json::from_value(base).unwrap()
    }

    #[test]
    fn unformatiert_wie_bisher() {
        let b = bounds(&tx(json!({ "text": "Hallo \nWelt", "extra_unbekannt": 1 })));
        assert_eq!((b.l, b.t), (10.0, 20.0));
        assert!((b.r - (10.0 + 6.0 * 20.0 * 0.52)).abs() < 1e-9);
        assert_eq!(b.b, 20.0 + 2.0 * 20.0 * 1.25);
    }

    #[test]
    fn formatiert_nach_layout() {
        // Fixed width 200: the outline is 200 wide even if the text is short.
        let b = bounds(&tx(json!({ "text": "ab", "w": 200 })));
        assert_eq!(b.r, 210.0);
        // Frame: padding on all sides.
        let b = bounds(&tx(
            json!({ "text": "ab", "bd": { "w": 2, "c": 0, "s": "solid" } }),
        ));
        assert!((b.b - (20.0 + 25.0 + 16.0)).abs() < 1e-9);
        // Larger runs make the line taller.
        let b = bounds(&tx(
            json!({ "text": "ab", "rt": [{ "s": "a" }, { "s": "b", "sz": 40 }] }),
        ));
        assert_eq!(b.b, 20.0 + 50.0);
    }

    #[test]
    fn skalieren_nimmt_stuecke_breite_und_rahmen_mit() {
        let mut t = tx(json!({
            "text": "ab", "w": 101, "bd": { "w": 1.5, "c": 0, "s": "dash" },
            "rt": [{ "s": "a", "sz": 30, "zz": 1 }, { "s": "b" }]
        }));
        scale_extras(&mut t, 1.5);
        assert_eq!(t.extra["w"], json!(151.5));
        assert_eq!(t.extra["bd"], json!({ "w": 2.25, "c": 0, "s": "dash" }));
        assert_eq!(
            t.extra["rt"],
            json!([{ "s": "a", "sz": 45, "zz": 1 }, { "s": "b" }])
        );
        let before = t.clone();
        scale_extras(&mut t, 1.0);
        assert_eq!(t, before);
    }

    #[test]
    fn lasso_skalieren_ueber_geom_und_selection() {
        use crate::model::Element;
        let e = Element::Text(tx(
            json!({ "text": "ab", "w": 100, "rt": [{ "s": "a", "sz": 30 }, { "s": "b" }] }),
        ));
        let Element::Text(g) = crate::geom::map_element(&e, |x, y| (x * 2.0, y * 2.0), 2.0, false)
        else {
            panic!("Text bleibt Text");
        };
        assert_eq!((g.size, g.extra["w"].clone()), (40.0, json!(200)));
        assert_eq!(g.extra["rt"][0]["sz"], json!(60));
        let tf = crate::selection::Transform {
            scale: 0.5,
            ..Default::default()
        };
        let Element::Text(h) = crate::selection::transform(&e, tf).unwrap() else {
            panic!("Text bleibt Text");
        };
        assert_eq!((h.size, h.extra["w"].clone()), (10.0, json!(50)));
        assert_eq!(h.extra["rt"][0]["sz"], json!(15));
    }

    #[test]
    fn textgroesse_aendern_nimmt_stueck_groessen_mit() {
        use crate::model::Element;
        use crate::selection::Command;
        let e = Element::Text(tx(json!({
            "text": "ab", "w": 100, "rt": [{ "s": "a", "sz": 30 }, { "s": "b" }]
        })));
        let out = crate::selection::apply(
            &[e],
            &["t1".to_string()],
            &Command::Thickness { factor: 2.0 },
        )
        .unwrap();
        let Element::Text(t) = &out[0] else {
            panic!("Text bleibt Text")
        };
        assert_eq!(t.size, 40.0);
        assert_eq!(t.extra["rt"][0]["sz"], json!(60));
        assert_eq!(t.extra["w"], json!(100), "Breite bleibt");
        // At the limit (300) the actual factor counts: 200 → 300 = 1.5.
        let big = Element::Text(tx(
            json!({ "text": "ab", "size": 200, "rt": [{ "s": "a", "sz": 100 }, { "s": "b" }] }),
        ));
        let out = crate::selection::apply(
            &[big],
            &["t1".to_string()],
            &Command::Thickness { factor: 2.0 },
        )
        .unwrap();
        let Element::Text(t) = &out[0] else {
            panic!("Text bleibt Text")
        };
        assert_eq!(
            (t.size, t.extra["rt"][0]["sz"].clone()),
            (300.0, json!(150))
        );
    }
}
