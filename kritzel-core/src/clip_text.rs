//! Text layer of a PDF clip (an inserted task): the characters of the clipped area with their frames, kept inside the
//! image (`extra`, key [`KEY`]) so the PDF text marker and the text selection work on it although the clip is only a
//! picture and the PDF itself stays in the task sheet. Frames are fractions of the image, so moving, scaling and
//! copying the image keeps them right.
//!
//! Stored compactly: `{"t": "<text>", "g": [start, end, l, t, r, b, …]}` with byte offsets into the text and the frame
//! in ten-thousandths of the image width and height.
use crate::geom::Bounds;
use crate::model::{Element, Image};
use crate::pdf_select::{PageText, TextGlyph};
use serde_json::{json, Value};

/// Key in the `extra` of a clip image.
pub const KEY: &str = "clipText";

/// Scale of the stored frames (ten-thousandths).
const UNIT: f64 = 10_000.0;

/// Does the element carry a text layer?
pub fn has(element: &Element) -> bool {
    matches!(element, Element::Image(image) if image.extra.contains_key(KEY))
}

/// The text of `layout` (fractions of the whole PDF page) that lies inside the rectangle `area` (fractions of the page),
/// as the value for [`KEY`] with frames relative to `area`. `None` without any text there (scans, pictures).
pub fn encode(layout: &PageText, area: [f64; 4]) -> Option<Value> {
    let [l, t, r, b] = area;
    let (w, h) = (r - l, b - t);
    if !(w > 0.0 && h > 0.0 && area.iter().all(|v| v.is_finite())) {
        return None;
    }
    let inside = |g: &TextGlyph| {
        let (cx, cy) = (
            (g.bounds.l + g.bounds.r) / 2.0,
            (g.bounds.t + g.bounds.b) / 2.0,
        );
        cx >= l && cx <= r && cy >= t && cy <= b
    };
    let mut text = String::new();
    let mut flat: Vec<i64> = Vec::new();
    let mut previous: Option<usize> = None;
    for (i, glyph) in layout.glyphs.iter().enumerate().filter(|(_, g)| inside(g)) {
        let piece = layout.text.get(glyph.range.clone())?;
        // Separators (spaces, line breaks) between neighbouring characters come along; a gap in the page text becomes
        // a line break.
        let gap = match previous {
            Some(p) if p + 1 == i => layout
                .text
                .get(layout.glyphs[p].range.end..glyph.range.start)
                .filter(|s| s.trim().is_empty())
                .unwrap_or("\n"),
            Some(_) => "\n",
            None => "",
        };
        text.push_str(gap);
        let start = text.len();
        text.push_str(piece);
        let frame = [
            (glyph.bounds.l - l) / w,
            (glyph.bounds.t - t) / h,
            (glyph.bounds.r - l) / w,
            (glyph.bounds.b - t) / h,
        ];
        flat.extend([start as i64, text.len() as i64]);
        flat.extend(frame.map(|v| (v * UNIT).round() as i64));
        previous = Some(i);
    }
    (!flat.is_empty()).then(|| json!({ "t": text, "g": flat }))
}

/// The text layer of a clip image, frames as fractions of the image (0 to 1).
pub fn decode(image: &Image) -> Option<PageText> {
    let value = image.extra.get(KEY)?;
    let text = value.get("t")?.as_str()?.to_owned();
    let flat: Vec<i64> = value
        .get("g")?
        .as_array()?
        .iter()
        .filter_map(Value::as_i64)
        .collect();
    let glyphs: Vec<TextGlyph> = flat
        .as_chunks::<6>()
        .0
        .iter()
        .filter_map(|g| {
            let range = usize::try_from(g[0]).ok()?..usize::try_from(g[1]).ok()?;
            text.get(range.clone())?;
            let f = |v: i64| v as f64 / UNIT;
            Some(TextGlyph {
                range,
                bounds: Bounds {
                    l: f(g[2]),
                    t: f(g[3]),
                    r: f(g[4]),
                    b: f(g[5]),
                },
            })
        })
        .collect();
    (!glyphs.is_empty()).then_some(PageText { text, glyphs })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn glyph(range: std::ops::Range<usize>, l: f64, t: f64, r: f64, b: f64) -> TextGlyph {
        TextGlyph {
            range,
            bounds: Bounds { l, t, r, b },
        }
    }

    /// "Hi" and "Ok" on two lines of a page; the second line lies outside the area used below.
    fn layout() -> PageText {
        PageText {
            text: "Hi Ok\nZZ".into(),
            glyphs: vec![
                glyph(0..1, 0.10, 0.10, 0.14, 0.14),
                glyph(1..2, 0.14, 0.10, 0.18, 0.14),
                glyph(3..4, 0.22, 0.10, 0.26, 0.14),
                glyph(4..5, 0.26, 0.10, 0.30, 0.14),
                glyph(6..7, 0.10, 0.60, 0.14, 0.64),
                glyph(7..8, 0.14, 0.60, 0.18, 0.64),
            ],
        }
    }

    fn image(value: Value) -> Image {
        let mut image: Image = serde_json::from_value(json!(
            {"id": "a", "file": "a.png", "x": 0, "y": 0, "w": 100, "h": 50}
        ))
        .unwrap();
        image.extra.insert(KEY.into(), value);
        image
    }

    #[test]
    fn the_text_inside_the_clip_comes_with_frames_relative_to_the_clip() {
        // The clip covers the first line only: x 0.05..0.35, y 0.05..0.20.
        let value = encode(&layout(), [0.05, 0.05, 0.35, 0.20]).unwrap();
        let text = decode(&image(value)).unwrap();
        assert_eq!(text.text, "Hi Ok", "separator kept, other line left out");
        assert_eq!(text.glyphs.len(), 4);
        let first = &text.glyphs[0];
        assert_eq!(&text.text[first.range.clone()], "H");
        // (0.10 - 0.05) / 0.30 of the width, (0.10 - 0.05) / 0.15 of the height.
        assert!(
            (first.bounds.l - 1.0 / 6.0).abs() < 1e-3,
            "{:?}",
            first.bounds
        );
        assert!(
            (first.bounds.t - 1.0 / 3.0).abs() < 1e-3,
            "{:?}",
            first.bounds
        );
        assert!((first.bounds.r - 0.3).abs() < 1e-3, "{:?}", first.bounds);
        // The selection logic works on it as on a PDF page.
        let sel = text.select((0.0, 0.4), (1.0, 0.4), 0.2).expect("selection");
        assert_eq!(text.text_of(sel), "Hi Ok");
    }

    #[test]
    fn a_gap_in_the_page_text_becomes_a_line_break_and_empty_areas_have_no_layer() {
        // The area holds both lines but not the characters in between: "Hi" and "ZZ" only.
        let two = encode(&layout(), [0.05, 0.05, 0.20, 0.70]).unwrap();
        assert_eq!(decode(&image(two)).unwrap().text, "Hi\nZZ");
        assert!(encode(&layout(), [0.6, 0.6, 0.9, 0.9]).is_none());
        assert!(encode(&layout(), [0.5, 0.5, 0.5, 0.9]).is_none());
        assert!(decode(&image(json!({"t": "x", "g": [0, 9, 0, 0, 1, 1]}))).is_none());
        let plain: Image = serde_json::from_value(json!(
            {"id": "a", "file": "a.png", "x": 0, "y": 0, "w": 10, "h": 10}
        ))
        .unwrap();
        assert!(decode(&plain).is_none() && !has(&Element::Image(plain)));
    }
}
