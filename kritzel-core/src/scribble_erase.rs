//! Scribble-to-erase gesture detection (GitHub #2(3)): a rapid back-and-forth zigzag over existing
//! ink or shapes erases the covered elements instead of leaving the scribble on the page.
//!
//! Pure core logic, runs once on pen lift-off (never per frame) and filters candidates by bounding
//! box first so its cost stays well below 0.1 ms even on large pages.

use crate::eraser::EraseFilter;
use crate::geom::{self, Bounds};
use crate::model::{Element, Stroke};
use crate::{selection, stroke_tools};

/// Minimum segment step (page points) when extracting heading directions so micro-jitter never
/// looks like a reversal.
const STEP_MIN: f64 = 4.0;
/// Default minimum sharp direction reversals (dot < -0.35, i.e. turn > ~110°) for a scratch-out gesture.
/// Letters such as `z` (2) or `m`/`w` (2–3 soft turns) stay below this default threshold.
pub const DEFAULT_TURNS: u8 = 4;
/// Minimum bounding box span (page points) so tiny dots/ticks are ignored.
const MIN_EXTENT: f64 = 12.0;

/// Clamps the user-configured scribble reversal threshold to the supported range (`2..=5`).
fn clamp_turns(turns: u8) -> u8 {
    turns.clamp(2, 5)
}

/// Returns `true` if `points` (`[x, y, p, ...]`) has the tight back-and-forth zigzag geometry of a
/// scratch-out gesture at the default threshold ([`DEFAULT_TURNS`]).
pub fn is_scribble(points: &[f64]) -> bool {
    is_scribble_with(points, DEFAULT_TURNS)
}

/// Returns `true` if `points` (`[x, y, p, ...]`) has the back-and-forth zigzag geometry of a
/// scratch-out gesture with at least `min_turns` sharp direction reversals (`2..=5`).
pub fn is_scribble_with(points: &[f64], min_turns: u8) -> bool {
    let min_reversals = clamp_turns(min_turns) as usize;
    // Lower turn counts also allow slightly looser density so a quick 2–3 pass scratch-out triggers reliably.
    let min_density_ratio = 1.65 + (min_reversals - 2) as f64 * 0.375;
    if points.len() < 3 * (min_reversals + 2) {
        return false;
    }
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut total_len = 0.0f64;

    let mut dirs: Vec<(f64, f64)> = Vec::new();
    let mut anchor: Option<(f64, f64)> = None;
    let mut prev_raw: Option<(f64, f64)> = None;

    for chunk in points.as_chunks::<3>().0 {
        let (x, y) = (chunk[0], chunk[1]);
        if !x.is_finite() || !y.is_finite() {
            continue;
        }
        min_x = min_x.min(x);
        max_x = max_x.max(x);
        min_y = min_y.min(y);
        max_y = max_y.max(y);
        if let Some((px, py)) = prev_raw {
            total_len += (x - px).hypot(y - py);
        }
        prev_raw = Some((x, y));

        match anchor {
            None => anchor = Some((x, y)),
            Some((ax, ay)) => {
                let dx = x - ax;
                let dy = y - ay;
                let len = dx.hypot(dy);
                if len >= STEP_MIN {
                    dirs.push((dx / len, dy / len));
                    anchor = Some((x, y));
                }
            }
        }
    }

    if !min_x.is_finite() || dirs.len() < min_reversals + 1 {
        return false;
    }
    let w = max_x - min_x;
    let h = max_y - min_y;
    let diag = w.hypot(h);
    if w.max(h) < MIN_EXTENT || diag < MIN_EXTENT {
        return false;
    }
    if total_len < diag * min_density_ratio {
        return false;
    }

    // Count sharp back-and-forth reversals using the last confirmed stroke leg direction.
    let mut reversals = 0usize;
    let mut leg = dirs[0];
    for &d in &dirs[1..] {
        let dot = leg.0 * d.0 + leg.1 * d.1;
        if dot < -0.35 {
            reversals += 1;
            leg = d;
        } else if dot > 0.5 {
            // Smoothly follow slight curvature along the same pass.
            let nx = leg.0 + d.0;
            let ny = leg.1 + d.1;
            let n = nx.hypot(ny);
            if n > 1e-6 {
                leg = (nx / n, ny / n);
            }
        }
    }
    reversals >= min_reversals
}

/// Finds indices of existing elements in `elements` that a scratch-out stroke `points` should erase
/// at the default threshold ([`DEFAULT_TURNS`]).
pub fn targets(points: &[f64], elements: &[Element], filter: EraseFilter) -> Vec<usize> {
    targets_with(points, elements, filter, DEFAULT_TURNS)
}

/// Finds indices of existing elements in `elements` that a scratch-out stroke `points` should erase
/// using the user-configured `min_turns` threshold (`2..=5`).
/// Returns an empty vector if `points` is not a scribble or does not touch any erasable element
/// (so scribbling on empty paper stays normal ink).
pub fn targets_with(
    points: &[f64],
    elements: &[Element],
    filter: EraseFilter,
    min_turns: u8,
) -> Vec<usize> {
    if !is_scribble_with(points, min_turns) || elements.is_empty() {
        return Vec::new();
    }
    let mut sb = Bounds {
        l: f64::INFINITY,
        t: f64::INFINITY,
        r: f64::NEG_INFINITY,
        b: f64::NEG_INFINITY,
    };
    let mut xy: Vec<[f64; 2]> = Vec::with_capacity(points.len() / 3);
    for c in points.as_chunks::<3>().0 {
        if c[0].is_finite() && c[1].is_finite() {
            sb.l = sb.l.min(c[0]);
            sb.r = sb.r.max(c[0]);
            sb.t = sb.t.min(c[1]);
            sb.b = sb.b.max(c[1]);
            xy.push([c[0], c[1]]);
        }
    }
    if xy.len() < 2 || !sb.l.is_finite() {
        return Vec::new();
    }
    let margin = 4.0;
    let expanded = Bounds {
        l: sb.l - margin,
        t: sb.t - margin,
        r: sb.r + margin,
        b: sb.b + margin,
    };

    // Subsample scribble points for fast hit tests (at most ~64 probe points).
    let stride = (xy.len() / 64).max(1);
    let mut hit = Vec::new();
    for (idx, el) in elements.iter().enumerate() {
        // Never erase images, PDFs, comments, locked elements, or elements filtered out by eraser settings.
        let allowed = match el {
            Element::Stroke(s) => filter.allows_pen(&s.pen),
            Element::Shape(s) => filter.allows_pen(&s.pen),
            Element::Text(_) => filter.text,
            _ => false,
        };
        if !allowed || el.locked() {
            continue;
        }
        let Some(eb) = selection::bounds(el) else {
            continue;
        };
        if !expanded.intersects(&eb) {
            continue;
        }
        // Check if any probe point along the scribble hits the element (or its interior for text).
        let radius = margin + 2.0;
        let touched = match el {
            Element::Text(_) => xy.iter().step_by(stride).any(|&[px, py]| {
                px >= eb.l - margin
                    && px <= eb.r + margin
                    && py >= eb.t - margin
                    && py <= eb.b + margin
            }),
            Element::Stroke(s) => xy
                .iter()
                .step_by(stride)
                .any(|&[px, py]| stroke_tools::hits_circle(s, px, py, radius)),
            Element::Shape(s) => {
                let outline = Stroke {
                    id: s.id.clone(),
                    pen: s.pen.clone(),
                    c: s.c,
                    w: s.w,
                    p: if geom::stored_head(s).is_some() {
                        geom::shape_outline(s)
                    } else {
                        geom::shape_points(&s.k, &s.p, s.w)
                    },
                    d: s.d,
                    extra: Default::default(),
                };
                xy.iter()
                    .step_by(stride)
                    .any(|&[px, py]| stroke_tools::hits_circle(&outline, px, py, radius))
            }
            _ => false,
        };
        if touched {
            hit.push(idx);
        }
    }
    hit
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Shape, Stroke};

    fn zigzag(x0: f64, y0: f64, width: f64, height: f64, passes: usize) -> Vec<f64> {
        let mut pts = Vec::new();
        for p in 0..passes {
            let y_a = y0 + height * (p as f64 / passes as f64);
            let y_b = y0 + height * ((p + 1) as f64 / passes as f64);
            let (xa, xb) = if p % 2 == 0 {
                (x0, x0 + width)
            } else {
                (x0 + width, x0)
            };
            for s in 0..8 {
                let t = s as f64 / 8.0;
                pts.extend([xa + (xb - xa) * t, y_a + (y_b - y_a) * t, 0.5]);
            }
        }
        pts
    }

    fn stroke_el(id: &str, x0: f64, y0: f64, x1: f64, y1: f64) -> Element {
        Element::Stroke(Stroke {
            id: id.into(),
            pen: "BALLPOINT".into(),
            c: -16_777_216,
            w: 2.0,
            p: vec![
                x0,
                y0,
                0.5,
                (x0 + x1) / 2.0,
                (y0 + y1) / 2.0,
                0.5,
                x1,
                y1,
                0.5,
            ],
            d: None,
            extra: Default::default(),
        })
    }

    #[test]
    fn zigzag_over_ink_is_recognized_and_erases_only_covered_elements() {
        let scribble = zigzag(100.0, 100.0, 60.0, 20.0, 6);
        assert!(is_scribble(&scribble));
        let elements = vec![
            stroke_el("hit", 105.0, 110.0, 155.0, 110.0),
            stroke_el("far", 400.0, 400.0, 460.0, 400.0),
        ];
        assert_eq!(
            targets(&scribble, &elements, EraseFilter::default()),
            vec![0]
        );
    }

    #[test]
    fn normal_handwriting_and_empty_paper_never_erase() {
        // Straight line and letter "Z" (only 2 reversals) are never scribbles.
        let line: Vec<f64> = (0..20).flat_map(|i| [i as f64 * 5.0, 50.0, 0.5]).collect();
        assert!(!is_scribble(&line));
        let z = zigzag(10.0, 10.0, 30.0, 30.0, 3);
        assert!(!is_scribble(&z));
        // Scribble on empty paper produces no targets.
        let scribble = zigzag(100.0, 100.0, 60.0, 20.0, 6);
        assert!(targets(&scribble, &[], EraseFilter::default()).is_empty());
    }

    #[test]
    fn locked_elements_and_filtered_text_are_protected() {
        let scribble = zigzag(100.0, 100.0, 60.0, 20.0, 6);
        let locked = Element::Shape(Shape {
            id: "sh".into(),
            k: "LINE".into(),
            pen: "BALLPOINT".into(),
            c: -1,
            w: 2.0,
            p: vec![100.0, 110.0, 160.0, 110.0],
            d: None,
            f: None,
            extra: [("lk".into(), serde_json::Value::Bool(true))]
                .into_iter()
                .collect(),
        });
        assert!(targets(&scribble, &[locked], EraseFilter::default()).is_empty());
    }

    #[test]
    fn configurable_turn_threshold_allows_earlier_or_stricter_triggering() {
        // 3 passes => 2 sharp reversals: triggers at turns=2 ("Sehr früh"), not at default turns=4.
        let quick = zigzag(100.0, 100.0, 60.0, 14.0, 3);
        assert!(is_scribble_with(&quick, 2));
        assert!(!is_scribble_with(&quick, 4));
        // 4 passes => 3 sharp reversals: triggers at turns=3 ("Früh"), not at turns=4.
        let medium = zigzag(100.0, 100.0, 60.0, 16.0, 4);
        assert!(is_scribble_with(&medium, 3));
        assert!(!is_scribble_with(&medium, 4));
        // 5 passes => 4 sharp reversals: triggers at default turns=4, not at strict turns=5.
        let normal = zigzag(100.0, 100.0, 60.0, 18.0, 5);
        assert!(is_scribble_with(&normal, 4));
        assert!(!is_scribble_with(&normal, 5));
        let elements = vec![stroke_el("hit", 105.0, 108.0, 155.0, 108.0)];
        assert_eq!(
            targets_with(&quick, &elements, EraseFilter::default(), 2),
            vec![0]
        );
        assert!(targets_with(&quick, &elements, EraseFilter::default(), 4).is_empty());
    }

    #[test]
    fn scribble_sensitivity_defaults_and_round_trips() {
        use crate::settings::Settings;

        let existing: Settings = serde_json::from_str(r#"{"scribbleErase":true}"#).unwrap();
        assert_eq!(existing.scribble_erase_turns, DEFAULT_TURNS);

        let early: Settings = serde_json::from_str(r#"{"scribbleEraseTurns":2}"#).unwrap();
        let saved = serde_json::to_string(&early).unwrap();
        let reopened: Settings = serde_json::from_str(&saved).unwrap();
        assert_eq!(reopened.scribble_erase_turns, 2);
    }

    #[test]
    #[ignore = "writes the example notebook"]
    fn example_notebook_scribble_erase() {
        use crate::archive::KritzelFile;
        use serde_json::{from_value, json};
        use std::{fs, path::Path};

        let meta = from_value(json!({
            "id": "beispiel-kritzeln",
            "title": "Beispiel: Durch Kritzeln radieren",
            "pages": [{"id": "p1", "w": 595, "h": 842, "tpl": "GRID"}]
        }))
        .unwrap();
        let mut book = KritzelFile::new(meta);
        let page = book.pages.get_mut("p1").unwrap();
        page.elements.extend([
            from_value(json!({
                "t": "x", "id": "title", "text": "Durch Kritzeln radieren",
                "x": 44, "y": 36, "size": 24, "c": -14540254
            }))
            .unwrap(),
            from_value(json!({
                "t": "x", "id": "instructions",
                "text": "In den Einstellungen unter Schreiben und Radieren: „Kritzeln zum Radieren“ einschalten.\nMit „Sehr früh“ zweimal die Richtung wechseln und den Stift anheben.\nZum Vergleichen „Normal“ wählen und die zweite Linie durchkritzeln.",
                "x": 44, "y": 84, "size": 12, "c": -14540254
            }))
            .unwrap(),
            stroke_el("early", 65.0, 208.0, 225.0, 208.0),
            stroke_el("normal", 65.0, 286.0, 225.0, 286.0),
        ]);
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../claude/beispiele/kritzeln");
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("Beispiel Durch Kritzeln radieren.kritzel"),
            book.write().unwrap(),
        )
        .unwrap();
    }
}
