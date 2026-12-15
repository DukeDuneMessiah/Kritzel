//! Text box as an element on the page: outline (tapping, lasso, selection frame) and scaling.
//! `geom` and `selection` only call these functions; the rules for text are here.

use super::format::TextFormat;
use super::layout::{layout_text, EstimateMeasure, Measure};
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

/// Areas of the characters `from..to` (char indices into `t.text`) of a laid-out box, one `[l, t, r, b]` per line,
/// relative to the box's top left corner (page points). For a comment on words of a box: the highlight is computed
/// again from the range whenever the box changes (text, size, width), so it stays on its words (user report
/// 2026-12-15: a line inserted above left the highlight behind). Characters the layout does not draw (line breaks,
/// spaces dropped at a wrap) add no area.
pub fn range_rects<M: Measure + ?Sized>(
    t: &Text,
    format: &TextFormat,
    measure: &M,
    from: usize,
    to: usize,
) -> Vec<[f64; 4]> {
    let lay = layout_text(t, format, measure);
    let text: Vec<char> = t.text.chars().collect();
    let mut at = 0;
    let mut out = Vec::new();
    for line in &lay.lines {
        let mut area: Option<[f64; 4]> = None;
        for frag in &line.frags {
            let chars: Vec<char> = frag.s.chars().collect();
            // The fragment's place in the text: after what the layout left out (only whitespace).
            while at < text.len() && !text[at..].starts_with(&chars) && text[at].is_whitespace() {
                at += 1;
            }
            if !text[at.min(text.len())..].starts_with(&chars) {
                return out;
            }
            let (start, end) = (at, at + chars.len());
            at = end;
            let (a, b) = (from.max(start), to.min(end));
            if a >= b {
                continue;
            }
            let prefix: String = chars[..a - start].iter().collect();
            let part: String = chars[..b - start].iter().collect();
            let x0 = lay.pad + line.dx + frag.x;
            let l = x0 + measure.width(&frag.font, &prefix);
            let r = x0 + measure.width(&frag.font, &part);
            let (top, bottom) = (lay.pad + line.top, lay.pad + line.top + line.h);
            area = Some(match area {
                Some([al, at, ar, ab]) => [al.min(l), at.min(top), ar.max(r), ab.max(bottom)],
                None => [l, top, r, bottom],
            });
        }
        out.extend(area.filter(|[l, _, r, _]| r > l));
        if at >= to {
            break;
        }
    }
    out
}

/// Position of a box `w` × `h` at `x`, `y` moved just enough to lie on the page (`page_w` × `page_h`). A box larger
/// than the page keeps its top left corner on the page. User report 2026-12-15: a text box could be dragged off the
/// page, out of the canvas and over the app's bars.
pub fn keep_on_page(x: f64, y: f64, w: f64, h: f64, page_w: f64, page_h: f64) -> (f64, f64) {
    let fit = |v: f64, size: f64, page: f64| {
        if !v.is_finite() || !page.is_finite() || page <= 0.0 {
            return v;
        }
        v.min(page - size.max(0.0)).max(0.0)
    };
    (fit(x, w, page_w), fit(y, h, page_h))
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
    fn range_rects_follow_the_words_when_a_line_is_inserted_above() {
        let t = tx(json!({ "text": "Hallo Welt" }));
        let format = TextFormat::read(&t);
        // 0.52 × 20 = 10.4 points per character; line height 25.
        let r = range_rects(&t, &format, &EstimateMeasure, 6, 10);
        assert_eq!(r.len(), 1);
        let [l, top, rr, b] = r[0];
        assert!(
            (l - 62.4).abs() < 1e-9 && (rr - 104.0).abs() < 1e-9,
            "{r:?}"
        );
        assert_eq!((top, b), (0.0, 25.0));
        // A new first line: the same words (now 9..13) lie one line lower.
        let t = tx(json!({ "text": "Neu\nHallo Welt" }));
        let format = TextFormat::read(&t);
        let r = range_rects(&t, &format, &EstimateMeasure, 10, 14);
        assert_eq!(r.len(), 1);
        assert!((r[0][0] - 62.4).abs() < 1e-9);
        assert_eq!((r[0][1], r[0][3]), (25.0, 50.0));
    }

    #[test]
    fn range_rects_span_lines_and_wraps() {
        // Width 60: "aaa bbb" wraps after "aaa " (the space at the wrap is dropped).
        let t = tx(json!({ "text": "aaa bbb\ncc", "w": 60 }));
        let format = TextFormat::read(&t);
        let r = range_rects(&t, &format, &EstimateMeasure, 2, 10);
        assert_eq!(r.len(), 3, "{r:?}");
        assert_eq!(r[1][1], 25.0);
        assert_eq!(r[2][1], 50.0);
        assert!((r[2][2] - r[2][0] - 2.0 * 10.4).abs() < 1e-9, "both c");
        // Nothing for an empty or reversed range.
        assert!(range_rects(&t, &format, &EstimateMeasure, 3, 3).is_empty());
    }

    #[test]
    fn a_box_is_kept_on_the_page() {
        assert_eq!(
            keep_on_page(-20.0, 30.0, 100.0, 50.0, 600.0, 800.0),
            (0.0, 30.0)
        );
        assert_eq!(
            keep_on_page(550.0, 780.0, 100.0, 50.0, 600.0, 800.0),
            (500.0, 750.0)
        );
        // Larger than the page: the top left corner stays on it.
        assert_eq!(
            keep_on_page(40.0, 10.0, 700.0, 50.0, 600.0, 800.0),
            (0.0, 10.0)
        );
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
