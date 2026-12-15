//! Numbering, hits and editing of the legacy Android comment markers.
use crate::geom::Bounds;
use crate::model::{Comment, Element};

pub const WIDTH: f64 = 420.0;
pub const HEIGHT: f64 = 300.0;
pub const MARKER_RADIUS: f64 = 14.0;
pub const DEFAULT_COLOR: i64 = 0xffffb300_u32 as i32 as i64;
/// Built-in comment colors (ARGB): the color menu of a comment offers them unless another palette is chosen for
/// comments in the settings (setting `commentPalette`, see [`crate::settings::Settings::comment_palette_colors`]).
pub const PALETTE: [u32; 8] = [
    0xFFFFB300, 0xFFFB8C00, 0xFFE53935, 0xFFEC407A, 0xFF8E24AA, 0xFF1E88E5, 0xFF43A047, 0xFF757575,
];
/// Smallest and largest writing sheet of a comment (page points); it can be dragged larger (user request 2026-11-23).
pub const MIN_SIZE: [f64; 2] = [200.0, 120.0];
pub const MAX_SIZE: [f64; 2] = [1200.0, 1600.0];
/// Background of a writing sheet without its own choice: ruled like an exercise book (as before).
pub const DEFAULT_TEMPLATE: &str = "LINED";
const SIZE_KEY: &str = "size";
const TEMPLATE_KEY: &str = "tpl";

/// Size of the comment's writing sheet `[w, h]`: stored in the extra field `size`, otherwise the classic
/// [`WIDTH`] × [`HEIGHT`] (also for markers of the legacy Android app, which keeps unknown fields).
pub fn sheet_size(comment: &Comment) -> [f64; 2] {
    comment
        .extra
        .get(SIZE_KEY)
        .and_then(|v| serde_json::from_value::<[f64; 2]>(v.clone()).ok())
        .filter(|[w, h]| w.is_finite() && h.is_finite())
        .map_or([WIDTH, HEIGHT], clamp_size)
}

/// Clamps a sheet size to [`MIN_SIZE`]..[`MAX_SIZE`].
pub fn clamp_size([w, h]: [f64; 2]) -> [f64; 2] {
    [
        w.clamp(MIN_SIZE[0], MAX_SIZE[0]),
        h.clamp(MIN_SIZE[1], MAX_SIZE[1]),
    ]
}

/// Sets the sheet size; the classic size is not stored (the file stays as before).
pub fn set_sheet_size(comment: &mut Comment, size: [f64; 2]) {
    let size = clamp_size(size);
    if size == [WIDTH, HEIGHT] {
        comment.extra.remove(SIZE_KEY);
    } else {
        comment
            .extra
            .insert(SIZE_KEY.into(), serde_json::json!(size));
    }
}

/// Names of comment colors, keyed by "RRGGBB" (the alpha of the stored color does not count).
pub type ColorNames = std::collections::BTreeMap<String, String>;

/// Longest color name; longer input is cut.
pub const COLOR_NAME_MAX: usize = 32;

fn color_key(rgb: u32) -> String {
    format!("{:06X}", rgb & 0xFF_FFFF)
}

/// Name of a color (0xRRGGBB, alpha ignored), if it has one.
pub fn color_name(names: &ColorNames, rgb: u32) -> Option<&str> {
    names.get(&color_key(rgb)).map(String::as_str)
}

/// Gives a color a name; an empty name removes it. Returns whether anything changed.
pub fn set_color_name(names: &mut ColorNames, rgb: u32, name: &str) -> bool {
    let name: String = name.trim().chars().take(COLOR_NAME_MAX).collect();
    let key = color_key(rgb);
    if name.is_empty() {
        names.remove(&key).is_some()
    } else if names.get(&key) == Some(&name) {
        false
    } else {
        names.insert(key, name);
        true
    }
}

/// Named colors (0xRRGGBB, name), sorted by name: they come first in the color picker.
pub fn named_colors(names: &ColorNames) -> Vec<(u32, String)> {
    let mut list: Vec<(u32, String)> = names
        .iter()
        .filter_map(|(key, name)| Some((u32::from_str_radix(key, 16).ok()?, name.clone())))
        .collect();
    list.sort_by(|a, b| {
        a.1.to_lowercase()
            .cmp(&b.1.to_lowercase())
            .then(a.0.cmp(&b.0))
    });
    list
}

const DONE_KEY: &str = "done";

/// The comment is ticked off ("Erledigt", user request 2026-11-23): it turns grey and its card folds away.
pub fn is_done(comment: &Comment) -> bool {
    comment.extra.get(DONE_KEY).and_then(|v| v.as_bool()) == Some(true)
}

/// Ticks a comment off or on again; "open" is not stored (the file stays as before).
pub fn set_done(comment: &mut Comment, done: bool) {
    if done {
        comment.extra.insert(DONE_KEY.into(), true.into());
    } else {
        comment.extra.remove(DONE_KEY);
    }
}

/// Page edge where a comment's card sits (margin cards). Right by default, as before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

const SIDE_KEY: &str = "side";

/// Card side of a comment (extra field `side`: `"left"`; missing = right).
pub fn card_side(comment: &Comment) -> Side {
    match comment.extra.get(SIDE_KEY).and_then(|v| v.as_str()) {
        Some("left") => Side::Left,
        _ => Side::Right,
    }
}

/// Sets the card side; right is not stored (the file stays as before).
pub fn set_card_side(comment: &mut Comment, side: Side) {
    match side {
        Side::Left => {
            comment.extra.insert(SIDE_KEY.into(), "left".into());
        }
        Side::Right => {
            comment.extra.remove(SIDE_KEY);
        }
    }
}

/// Moves the card of comment `id` to `side`. `None` if nothing changes (or the comment is missing).
pub fn move_card(elements: &[Element], id: &str, side: Side) -> Option<Vec<Element>> {
    let mut next = elements.to_vec();
    let comment = next.iter_mut().find_map(|e| match e {
        Element::Comment(c) if c.id == id => Some(c),
        _ => None,
    })?;
    if card_side(comment) == side {
        return None;
    }
    set_card_side(comment, side);
    Some(next)
}

/// Background of the writing sheet (a page template, [`crate::page_template::TEMPLATES`]).
pub fn sheet_template(comment: &Comment) -> &str {
    comment
        .extra
        .get(TEMPLATE_KEY)
        .and_then(|v| v.as_str())
        .filter(|t| crate::page_template::known(t))
        .unwrap_or(DEFAULT_TEMPLATE)
}

/// Sets the background; the default is not stored.
pub fn set_sheet_template(comment: &mut Comment, template: &str) {
    if template == DEFAULT_TEMPLATE || !crate::page_template::known(template) {
        comment.extra.remove(TEMPLATE_KEY);
    } else {
        comment.extra.insert(TEMPLATE_KEY.into(), template.into());
    }
}

/// Page fields of the writing sheet's background besides its template (user wish 2026-12-12: the page background
/// dialog works on the sheet): line spacing `sp` and paper color `paper`, stored on the comment under the same names
/// as on a page. Missing = the template's defaults (also for markers of the legacy Android app).
const SHEET_PAGE_KEYS: [&str; 2] = ["sp", "paper"];

/// Puts the comment's sheet background (template, spacing, paper color) on the sheet's page when it opens.
pub fn sheet_background_to_page(comment: &Comment, page: &mut crate::model::PageRef) {
    page.tpl = sheet_template(comment).into();
    for key in SHEET_PAGE_KEYS {
        match comment.extra.get(key) {
            Some(value) => {
                page.extra.insert(key.into(), value.clone());
            }
            None => {
                page.extra.remove(key);
            }
        }
    }
}

/// Stores the sheet page's background (template, spacing, paper color) on the comment when it closes.
pub fn set_sheet_background(comment: &mut Comment, page: &crate::model::PageRef) {
    set_sheet_template(comment, &page.tpl);
    for key in SHEET_PAGE_KEYS {
        match page.extra.get(key) {
            Some(value) => {
                comment.extra.insert(key.into(), value.clone());
            }
            None => {
                comment.extra.remove(key);
            }
        }
    }
}

pub fn new_comment(
    elements: &[Element],
    id: String,
    position: [f64; 2],
    page_size: Option<[f64; 2]>,
    color: i64,
) -> Result<Comment, String> {
    if id.is_empty()
        || elements.iter().any(|e| e.id() == Some(&id))
        || position.iter().any(|value| !value.is_finite())
    {
        return Err("Ungültige Kommentarmarke.".into());
    }
    let number = elements
        .iter()
        .filter_map(|element| match element {
            Element::Comment(comment) if comment.n.is_finite() => Some(comment.n),
            _ => None,
        })
        .fold(0.0_f64, f64::max)
        + 1.0;
    let [x, y] = match page_size {
        Some([w, h]) if w.is_finite() && w > 0.0 && h.is_finite() && h > 0.0 => {
            let clamp = |value: f64, size: f64| {
                let margin = MARKER_RADIUS.min(size / 2.0);
                value.clamp(margin, size - margin)
            };
            [clamp(position[0], w), clamp(position[1], h)]
        }
        Some(_) => return Err("Ungültige Seitengrösse.".into()),
        None => position,
    };
    Ok(Comment {
        id,
        x,
        y,
        n: number,
        col: Some(color),
        text: None,
        ink: None,
        extra: Default::default(),
    })
}

/// What a comment refers to (as in Word: highlighted text or a selection). Stored in the extra field `anchor`
/// of the marker; the legacy Android app keeps it as an unknown field. Without an anchor the marker stands alone.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "k", rename_all = "snake_case")]
pub enum Anchor {
    /// Fixed areas of the page (highlighted PDF text), each `[l, t, r, b]` in page points.
    Area { r: Vec<[f64; 4]> },
    /// Highlighted characters `from..to` of a text box. The areas are relative to the top left corner of the box and
    /// move along when it is moved.
    Text {
        id: String,
        from: usize,
        to: usize,
        r: Vec<[f64; 4]>,
    },
    /// Selected elements (strokes, shapes, images, text boxes …): the enclosing area, which follows them.
    Elements { ids: Vec<String> },
}

const ANCHOR_KEY: &str = "anchor";

/// Anchor of a comment, if it has one.
pub fn anchor(comment: &Comment) -> Option<Anchor> {
    serde_json::from_value(comment.extra.get(ANCHOR_KEY)?.clone()).ok()
}

/// Sets or (with `None`) removes the anchor.
pub fn set_anchor(comment: &mut Comment, anchor: Option<&Anchor>) {
    match anchor.and_then(|a| serde_json::to_value(a).ok()) {
        Some(value) => {
            comment.extra.insert(ANCHOR_KEY.into(), value);
        }
        None => {
            comment.extra.remove(ANCHOR_KEY);
        }
    }
}

fn rect([l, t, r, b]: [f64; 4]) -> Option<Bounds> {
    let bounds = Bounds {
        l: l.min(r),
        t: t.min(b),
        r: l.max(r),
        b: t.max(b),
    };
    [l, t, r, b].iter().all(|v| v.is_finite()).then_some(bounds)
}

/// Areas the comment highlights, in page points. Empty without an anchor or if the referenced content is missing
/// (deleted): the comment then stays as a plain marker.
pub fn anchor_rects(comment: &Comment, elements: &[Element]) -> Vec<Bounds> {
    match anchor(comment) {
        None => Vec::new(),
        Some(Anchor::Area { r }) => r.into_iter().filter_map(rect).collect(),
        Some(Anchor::Text { id, r, .. }) => {
            let Some((x, y)) = elements.iter().find_map(|e| match e {
                Element::Text(t) if t.id == id => Some((t.x, t.y)),
                _ => None,
            }) else {
                return Vec::new();
            };
            r.into_iter()
                .filter_map(|[l, t, r, b]| rect([l + x, t + y, r + x, b + y]))
                .collect()
        }
        Some(Anchor::Elements { ids }) => {
            const PAD: f64 = 4.0;
            elements
                .iter()
                .filter(|e| e.id().is_some_and(|id| ids.iter().any(|i| i == id)))
                .filter(|e| !matches!(e, Element::Comment(_)))
                .filter_map(crate::selection::bounds)
                .reduce(Bounds::union)
                .map(|b| Bounds {
                    l: b.l - PAD,
                    t: b.t - PAD,
                    r: b.r + PAD,
                    b: b.b + PAD,
                })
                .into_iter()
                .collect()
        }
    }
}

/// Where the commented characters `from..to` of a text box lie after its text changed from `old` to `new` (one
/// edit: typing, deleting, pasting, a command). Text inserted before them moves them along, text inserted right
/// after them does not join them; an edit inside them stretches or shrinks them. `None` once none of them is left.
pub fn remap_range(old: &str, new: &str, from: usize, to: usize) -> Option<(usize, usize)> {
    let old: Vec<char> = old.chars().collect();
    let new: Vec<char> = new.chars().collect();
    let (from, to) = (from.min(old.len()), to.min(old.len()));
    let prefix = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let room = old.len().min(new.len()) - prefix;
    let suffix = old[prefix..]
        .iter()
        .rev()
        .zip(new[prefix..].iter().rev())
        .take(room)
        .take_while(|(a, b)| a == b)
        .count();
    // Changed: old[prefix..old_end] became new[prefix..new_end].
    let (old_end, new_end) = (old.len() - suffix, new.len() - suffix);
    let map = |i: usize, start: bool| {
        if i < prefix || (i == prefix && !start) {
            i
        } else if i >= old_end {
            i + new_end - old_end
        } else if start {
            // Inside what was replaced: the range starts after it.
            new_end
        } else {
            prefix
        }
    };
    let (a, b) = (map(from, true), map(to, false));
    // An edit that covers the whole range: it lies in the replacement.
    let (a, b) = if from >= prefix && to <= old_end && from < to && prefix < old_end {
        (prefix, new_end)
    } else {
        (a, b)
    };
    (a < b).then_some((a, b))
}

/// Sets the commented characters of a comment on a text box (`range`, areas relative to the box). Without any
/// characters left the comment refers to the whole box.
pub fn set_text_range(comment: &mut Comment, range: Option<(usize, usize)>, r: Vec<[f64; 4]>) {
    let Some(Anchor::Text { id, .. }) = anchor(comment) else {
        return;
    };
    let next = match range {
        Some((from, to)) if !r.is_empty() => Anchor::Text { id, from, to, r },
        _ => Anchor::Elements { ids: vec![id] },
    };
    set_anchor(comment, Some(&next));
}

/// Order of two places of comment numbers: top to bottom, then left to right.
fn number_order(a: [f64; 2], b: [f64; 2]) -> std::cmp::Ordering {
    a[1].total_cmp(&b[1]).then(a[0].total_cmp(&b[0]))
}

/// The comments of a page in the order of their numbers (where the number shows, `badge_point`): from top to
/// bottom, then from left to right. With their places, so a new comment can be placed among them ([`rank`]).
pub fn page_order(elements: &[Element]) -> Vec<(String, [f64; 2])> {
    let mut list: Vec<(String, [f64; 2])> = elements
        .iter()
        .filter_map(|e| match e {
            Element::Comment(c) => Some((c.id.clone(), badge_point(c, elements).0)),
            _ => None,
        })
        .collect();
    list.sort_by(|a, b| number_order(a.1, b.1).then_with(|| a.0.cmp(&b.0)));
    list
}

/// How many comments of a page's [`page_order`] come before comment `id` at `point` (its own place if it is in the
/// list, otherwise where it would go).
pub fn rank(order: &[(String, [f64; 2])], id: &str, point: [f64; 2]) -> usize {
    order.iter().position(|(i, _)| i == id).unwrap_or_else(|| {
        order
            .iter()
            .take_while(|(_, p)| number_order(*p, point).is_le())
            .count()
    })
}

/// Numbers of all comments in a notebook (user request 2026-12-15): page by page, on each page from top to bottom,
/// 1, 2, 3 … without gaps. Per page the comment ids with their numbers. The numbers are shown, not stored: the
/// stored `n` stays as it is, so a new or deleted comment does not change comments on other pages (sync, merge).
pub fn document_numbers<'a>(
    pages: impl IntoIterator<Item = &'a [Element]>,
) -> Vec<Vec<(String, u32)>> {
    let mut next = 1;
    pages
        .into_iter()
        .map(|elements| {
            page_order(elements)
                .into_iter()
                .map(|(id, _)| {
                    next += 1;
                    (id, next - 1)
                })
                .collect()
        })
        .collect()
}

/// New marker with an anchor: at the top right of the first area (start of the highlight, as Word highlights it),
/// slightly offset so it does not cover the text. The marker can be moved freely afterwards.
pub fn new_anchored(
    elements: &[Element],
    id: String,
    anchor: Anchor,
    page_size: Option<[f64; 2]>,
    color: i64,
) -> Result<Comment, String> {
    let mut probe = Comment {
        id: String::new(),
        x: 0.0,
        y: 0.0,
        n: 0.0,
        col: None,
        text: None,
        ink: None,
        extra: Default::default(),
    };
    set_anchor(&mut probe, Some(&anchor));
    let first = anchor_rects(&probe, elements)
        .into_iter()
        .next()
        .ok_or("Der Bezug des Kommentars ist leer.")?;
    let position = [first.r + MARKER_RADIUS * 0.6, first.t - MARKER_RADIUS * 0.6];
    let mut comment = new_comment(elements, id, position, page_size, color)?;
    set_anchor(&mut comment, Some(&anchor));
    Ok(comment)
}

/// Drags a marker to a new place (inside the page, as when creating it). Returns the changed element list.
pub fn move_marker(
    elements: &[Element],
    id: &str,
    position: [f64; 2],
    page_size: Option<[f64; 2]>,
) -> Result<Vec<Element>, String> {
    if position.iter().any(|v| !v.is_finite()) {
        return Err("Ungültige Stelle.".into());
    }
    let [x, y] = match page_size {
        Some([w, h]) if w > 0.0 && h > 0.0 => {
            let margin = |size: f64| MARKER_RADIUS.min(size / 2.0);
            [
                position[0].clamp(margin(w), w - margin(w)),
                position[1].clamp(margin(h), h - margin(h)),
            ]
        }
        _ => position,
    };
    let mut result = elements.to_vec();
    let comment = result
        .iter_mut()
        .find_map(|e| match e {
            Element::Comment(c) if c.id == id => Some(c),
            _ => None,
        })
        .ok_or("Kommentar nicht gefunden.")?;
    comment.x = x;
    comment.y = y;
    Ok(result)
}

/// Marker or badge under a page point. `scale`: size at which markers are drawn relative to [`MARKER_RADIUS`] in
/// page points (they do not grow when zooming in, so zoomed in they are smaller in page points); `slop`: extra reach
/// in page points (finger, mouse). Before 2026-11-23 the drawn size was folded into `slop`, which turned negative
/// above about 1.5x zoom, and then nothing could be hit (user report: a marker could not be dragged).
pub fn hit(elements: &[Element], x: f64, y: f64, scale: f64, slop: f64) -> Option<&Comment> {
    if ![x, y, scale, slop].iter().all(|v| v.is_finite()) || slop < 0.0 || scale <= 0.0 {
        return None;
    }
    elements.iter().rev().find_map(|element| match element {
        Element::Comment(comment) => {
            let ([bx, by], anchored) = badge_point(comment, elements);
            let radius = if anchored {
                BADGE_RADIUS
            } else {
                MARKER_RADIUS
            } * scale;
            ((bx - x).hypot(by - y) <= radius + slop).then_some(comment)
        }
        _ => None,
    })
}

/// Radius of the number badge of an anchored comment (smaller than a free marker).
pub const BADGE_RADIUS: f64 = MARKER_RADIUS * 0.65;

/// Where a comment's number shows and whether it is anchored. An anchored comment (highlighted text, an area, a
/// selection) has no free marker: its badge sits at the end of the highlight (top right of the first area), fixed,
/// also if an older marker was dragged elsewhere (user report 2026-11-23). Without an anchor, or if the referenced
/// content is gone, the free marker at `x`, `y`.
pub fn badge_point(comment: &Comment, elements: &[Element]) -> ([f64; 2], bool) {
    match anchor_rects(comment, elements).first() {
        Some(b) => ([b.r, b.t], true),
        None => ([comment.x, comment.y], false),
    }
}

/// Comment on highlighted PDF text whose highlight contains the point (with `slop` around it). For finger and mouse:
/// tapping the highlighted PDF text opens its comment; the pen keeps writing over it. Comments on a text box or on
/// selected objects open only from their badge: tapping the box or the objects selects and edits them as usual (user
/// report 2026-11-30).
pub fn hit_area(elements: &[Element], x: f64, y: f64, slop: f64) -> Option<&Comment> {
    if ![x, y, slop].iter().all(|v| v.is_finite()) || slop < 0.0 {
        return None;
    }
    elements.iter().rev().find_map(|element| match element {
        Element::Comment(comment)
            if matches!(anchor(comment), Some(Anchor::Area { .. }))
                && anchor_rects(comment, elements).iter().any(|b| {
                    x >= b.l - slop && x <= b.r + slop && y >= b.t - slop && y <= b.b + slop
                }) =>
        {
            Some(comment)
        }
        _ => None,
    })
}

/// Finishes a comment page. With an outdated draft the current content is protected.
pub fn finish(
    elements: &[Element],
    original: Option<&Comment>,
    draft: Comment,
    delete: bool,
) -> Result<Option<Vec<Element>>, String> {
    let index = elements
        .iter()
        .position(|element| element.id() == Some(draft.id.as_str()));
    match (index, original) {
        (None, None) => {}
        (Some(index), Some(original)) if matches!(&elements[index], Element::Comment(current) if current == original) =>
            {}
        _ => return Err("Dieser Kommentar hat sich geändert.".into()),
    }
    if !delete && original == Some(&draft) {
        return Ok(None);
    }
    let empty = draft
        .text
        .as_deref()
        .is_none_or(|text| text.trim().is_empty())
        && draft.ink.as_ref().is_none_or(Vec::is_empty);
    if delete || empty {
        return Ok(index.map(|index| {
            let mut result = elements.to_vec();
            result.remove(index);
            result
        }));
    }
    let mut result = elements.to_vec();
    if let Some(index) = index {
        result[index] = Element::Comment(draft);
    } else {
        result.push(Element::Comment(draft));
    }
    Ok(Some(result))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbered_comment_clamps_position_and_keeps_unknown_data_through_an_edit() {
        let first = serde_json::from_value(serde_json::json!({
            "t":"c","id":"first","x":50,"y":50,"n":8,"text":"Original","future":{"extra":true}
        }))
        .unwrap();
        let mut page = vec![first];
        let mut draft = new_comment(
            &page,
            "new".into(),
            [-3.0, 110.0],
            Some([100.0, 100.0]),
            DEFAULT_COLOR,
        )
        .unwrap();
        assert_eq!((draft.x, draft.y, draft.n), (14.0, 86.0, 9.0));
        assert!(finish(&page, None, draft.clone(), false).unwrap().is_none());
        draft.text = Some("Notiz".into());
        page = finish(&page, None, draft, false).unwrap().unwrap();
        let original = hit(&page, 53.0, 53.0, 1.0, 0.0).unwrap();
        let mut edited = original.clone();
        edited.text = Some("Überarbeitet".into());
        let result = finish(&page, Some(original), edited.clone(), false)
            .unwrap()
            .unwrap();
        let current = hit(&result, 53.0, 53.0, 1.0, 0.0).unwrap();
        assert_eq!(current.extra["future"]["extra"], true);
        assert!(finish(&result, Some(original), edited, false).is_err());
        assert_eq!(
            finish(&result, Some(current), current.clone(), true)
                .unwrap()
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn anchors_highlight_pdf_text_text_fields_and_selections_and_follow_them() {
        let mut page: Vec<Element> = serde_json::from_value(serde_json::json!([
            {"t":"s","id":"s1","pen":"BALLPOINT","c":-16777216,"w":2,"p":[100,100,0.5,140,120,0.5]},
            {"t":"x","id":"t1","text":"Hallo Welt","x":200,"y":300,"size":16,"c":-16777216}
        ]))
        .unwrap();
        // Selection: area around the stroke (with margin), marker at its top right.
        let comment = new_anchored(
            &page,
            "c1".into(),
            Anchor::Elements {
                ids: vec!["s1".into()],
            },
            Some([595.0, 842.0]),
            DEFAULT_COLOR,
        )
        .unwrap();
        let rects = anchor_rects(&comment, &page);
        assert_eq!(rects.len(), 1);
        assert!(rects[0].l < 100.0 && rects[0].r > 140.0);
        assert!(comment.x > rects[0].r && comment.y < rects[0].t);
        // Round trip through JSON: the anchor is kept.
        let back: Comment =
            serde_json::from_value(serde_json::to_value(&comment).unwrap()).unwrap();
        assert_eq!(anchor(&back), anchor(&comment));
        // Highlighted characters in the text box: areas move with the box.
        let text = Comment {
            extra: Default::default(),
            ..comment.clone()
        };
        let mut text = text;
        set_anchor(
            &mut text,
            Some(&Anchor::Text {
                id: "t1".into(),
                from: 0,
                to: 5,
                r: vec![[0.0, 0.0, 40.0, 18.0]],
            }),
        );
        assert_eq!(anchor_rects(&text, &page)[0].l, 200.0);
        if let Element::Text(t) = &mut page[1] {
            t.x += 50.0;
        }
        assert_eq!(anchor_rects(&text, &page)[0].l, 250.0);
        // Fixed area (PDF text) and deleted referenced content.
        let mut pdf = text.clone();
        set_anchor(
            &mut pdf,
            Some(&Anchor::Area {
                r: vec![[10.0, 20.0, 60.0, 30.0]],
            }),
        );
        assert_eq!(anchor_rects(&pdf, &[])[0].r, 60.0);
        assert!(anchor_rects(&comment, &[]).is_empty());
        set_anchor(&mut pdf, None);
        assert!(anchor(&pdf).is_none());
        // Empty anchor: no marker.
        assert!(new_anchored(
            &page,
            "c2".into(),
            Anchor::Elements { ids: vec![] },
            None,
            DEFAULT_COLOR
        )
        .is_err());
    }

    #[test]
    fn markers_move_inside_the_page() {
        let page: Vec<Element> = serde_json::from_value(serde_json::json!([
            {"t":"c","id":"m","x":50,"y":50,"n":1,"text":"x"}
        ]))
        .unwrap();
        let moved = move_marker(&page, "m", [500.0, -20.0], Some([300.0, 400.0])).unwrap();
        let Element::Comment(c) = &moved[0] else {
            panic!()
        };
        assert_eq!((c.x, c.y), (300.0 - MARKER_RADIUS, MARKER_RADIUS));
        assert!(move_marker(&page, "fehlt", [1.0, 1.0], None).is_err());
        assert!(move_marker(&page, "m", [f64::NAN, 1.0], None).is_err());
    }
}

#[cfg(test)]
mod sheet_tests {
    use super::*;

    fn marker() -> Comment {
        new_comment(&[], "c1".into(), [10.0, 10.0], None, DEFAULT_COLOR).unwrap()
    }

    #[test]
    fn a_new_sheet_is_the_classic_ruled_size_and_stores_nothing() {
        let c = marker();
        assert_eq!(sheet_size(&c), [WIDTH, HEIGHT]);
        assert_eq!(sheet_template(&c), "LINED");
        let mut c2 = c.clone();
        set_sheet_size(&mut c2, [WIDTH, HEIGHT]);
        set_sheet_template(&mut c2, "LINED");
        assert_eq!(c2, c, "defaults leave the file as before");
    }

    #[test]
    fn size_and_background_are_kept_clamped_and_survive_saving() {
        let mut c = marker();
        set_sheet_size(&mut c, [600.0, 900.0]);
        set_sheet_template(&mut c, "GRID");
        let json = serde_json::to_string(&c).unwrap();
        let back: Comment = serde_json::from_str(&json).unwrap();
        assert_eq!(sheet_size(&back), [600.0, 900.0]);
        assert_eq!(sheet_template(&back), "GRID");
        // Too small or too large is clamped; unknown backgrounds fall back to ruled.
        set_sheet_size(&mut c, [10.0, 99_999.0]);
        assert_eq!(sheet_size(&c), [MIN_SIZE[0], MAX_SIZE[1]]);
        c.extra.insert("tpl".into(), "WAVES".into());
        assert_eq!(sheet_template(&c), "LINED");
        c.extra.insert("size".into(), serde_json::json!("kaputt"));
        assert_eq!(sheet_size(&c), [WIDTH, HEIGHT]);
    }

    /// User wish 2026-12-12: the page background dialog works on the sheet, so spacing and paper color are kept too.
    #[test]
    fn the_whole_page_background_goes_to_the_sheet_and_back() {
        let mut c = marker();
        let mut page: crate::model::PageRef = serde_json::from_value(
            serde_json::json!({"id":"comment","w":420,"h":300,"tpl":"BLANK","sp":99,"paper":"#000000"}),
        )
        .unwrap();
        // A new comment: ruled, the template's own spacing and white paper; leftovers on the page go.
        sheet_background_to_page(&c, &mut page);
        assert_eq!(page.tpl, "LINED");
        assert!(!page.extra.contains_key("sp") && !page.extra.contains_key("paper"));
        // Chosen in the dialog: dotted, 7 mm, yellowish paper.
        page.tpl = "DOTS".into();
        page.extra.insert("sp".into(), 19.84.into());
        page.extra.insert("paper".into(), "#fff8dc".into());
        set_sheet_background(&mut c, &page);
        let back: Comment = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
        let mut reopened: crate::model::PageRef = serde_json::from_value(
            serde_json::json!({"id":"comment","w":420,"h":300,"tpl":"LINED"}),
        )
        .unwrap();
        sheet_background_to_page(&back, &mut reopened);
        assert_eq!(reopened.tpl, "DOTS");
        assert_eq!(crate::page_template::spacing(&reopened), 19.84);
        assert_eq!(crate::page_template::paper(&reopened), Some(0xfff8dc));
        // Back to plain ruled: nothing extra stays on the comment.
        reopened.tpl = "LINED".into();
        reopened.extra.remove("sp");
        reopened.extra.remove("paper");
        set_sheet_background(&mut c, &reopened);
        assert!(
            !c.extra.contains_key("tpl")
                && !c.extra.contains_key("sp")
                && !c.extra.contains_key("paper")
        );
    }
}

#[cfg(test)]
mod badge_tests {
    use super::*;

    fn page() -> Vec<Element> {
        serde_json::from_value(serde_json::json!([
            {"t":"c","id":"free","x":50,"y":50,"n":1},
            {"t":"c","id":"text","x":400,"y":400,"n":2,
             "anchor":{"k":"area","r":[[100,200,220,214]]}},
            {"t":"c","id":"gone","x":300,"y":30,"n":3,"anchor":{"k":"elements","ids":["deleted"]}}
        ]))
        .unwrap()
    }

    #[test]
    fn an_anchored_comment_shows_its_number_at_the_end_of_the_highlight() {
        let elements = page();
        let get = |id: &str| match elements.iter().find(|e| e.id() == Some(id)) {
            Some(Element::Comment(c)) => c.clone(),
            _ => panic!(),
        };
        // Even though its stored marker was dragged to 400/400.
        assert_eq!(badge_point(&get("text"), &elements), ([220.0, 200.0], true));
        assert_eq!(badge_point(&get("free"), &elements), ([50.0, 50.0], false));
        // Anchored content deleted: the free marker again.
        assert_eq!(badge_point(&get("gone"), &elements), ([300.0, 30.0], false));
    }

    #[test]
    fn the_badge_and_the_highlight_hit_but_not_the_old_marker_place() {
        let elements = page();
        assert_eq!(
            hit(&elements, 221.0, 201.0, 1.0, 0.0).map(|c| c.id.as_str()),
            Some("text")
        );
        assert!(
            hit(&elements, 400.0, 400.0, 1.0, 0.0).is_none(),
            "the dragged-away dot is gone"
        );
        assert_eq!(
            hit(&elements, 52.0, 48.0, 1.0, 0.0).map(|c| c.id.as_str()),
            Some("free")
        );
        assert_eq!(
            hit_area(&elements, 150.0, 207.0, 0.0).map(|c| c.id.as_str()),
            Some("text")
        );
        assert!(hit_area(&elements, 150.0, 240.0, 0.0).is_none());
        assert!(
            hit_area(&elements, 52.0, 48.0, 0.0).is_none(),
            "free markers have no area"
        );
    }

    #[test]
    fn a_comment_on_a_text_box_leaves_the_box_to_tapping_and_opens_from_its_badge() {
        let elements: Vec<Element> = serde_json::from_value(serde_json::json!([
            {"t":"x","id":"t1","text":"Hallo World","x":100,"y":100,"size":20,"c":0},
            {"t":"c","id":"on-text","x":0,"y":0,"n":1,
             "anchor":{"k":"text","id":"t1","from":0,"to":5,"r":[[0,0,60,24]]}},
            {"t":"c","id":"on-box","x":0,"y":0,"n":2,"anchor":{"k":"elements","ids":["t1"]}}
        ]))
        .unwrap();
        assert!(
            hit_area(&elements, 130.0, 112.0, 0.0).is_none(),
            "tapping the commented words selects the text box"
        );
        let (badge, anchored) = badge_point(
            match &elements[1] {
                Element::Comment(c) => c,
                _ => unreachable!(),
            },
            &elements,
        );
        assert!(anchored);
        assert_eq!(
            hit(&elements, badge[0], badge[1], 1.0, 0.0).map(|c| c.id.as_str()),
            Some("on-text"),
            "the badge opens the comment"
        );
    }
}

#[cfg(test)]
mod zoom_hit_tests {
    use super::*;

    /// User report 2026-11-23: zoomed in, a marker could not be hit (the slop turned negative).
    #[test]
    fn markers_are_hit_at_their_drawn_size_also_zoomed_in() {
        let page: Vec<Element> = serde_json::from_value(serde_json::json!([
            {"t":"c","id":"m","x":100,"y":100,"n":1}
        ]))
        .unwrap();
        // At 4x zoom the marker is drawn 14 screen points large, i.e. 3.5 page points.
        let scale = 1.0 / 4.0;
        assert!(
            hit(&page, 102.0, 101.0, scale, 0.0).is_some(),
            "on the drawn marker"
        );
        assert!(hit(&page, 105.0, 100.0, scale, 0.0).is_none(), "beside it");
        assert!(
            hit(&page, 105.0, 100.0, scale, 6.0 / 4.0).is_some(),
            "with a finger's reach"
        );
        assert!(
            hit(&page, 100.0, 100.0, scale, -1.0).is_none(),
            "negative reach is invalid"
        );
    }
}

#[cfg(test)]
mod side_tests {
    use super::*;

    #[test]
    fn cards_sit_right_unless_moved_left_and_right_is_not_stored() {
        let elements: Vec<Element> = serde_json::from_value(serde_json::json!([
            {"t":"c","id":"a","x":10,"y":10,"n":1,"text":"x"}
        ]))
        .unwrap();
        let Element::Comment(c) = &elements[0] else {
            panic!()
        };
        assert_eq!(card_side(c), Side::Right);
        assert!(
            move_card(&elements, "a", Side::Right).is_none(),
            "nothing to change"
        );
        let left = move_card(&elements, "a", Side::Left).unwrap();
        let Element::Comment(c) = &left[0] else {
            panic!()
        };
        assert_eq!(card_side(c), Side::Left);
        let back = move_card(&left, "a", Side::Right).unwrap();
        assert_eq!(back, elements, "back to the right: the file is as before");
        assert!(move_card(&elements, "missing", Side::Left).is_none());
    }
}

#[cfg(test)]
mod done_tests {
    use super::*;

    #[test]
    fn a_comment_can_be_ticked_off_and_open_is_not_stored() {
        let mut c = new_comment(&[], "c".into(), [1.0, 1.0], None, DEFAULT_COLOR).unwrap();
        let before = c.clone();
        assert!(!is_done(&c));
        set_done(&mut c, true);
        assert!(is_done(&c));
        let back: Comment = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
        assert!(is_done(&back));
        set_done(&mut c, false);
        assert_eq!(c, before);
    }
}

#[cfg(test)]
mod color_name_tests {
    use super::*;

    #[test]
    fn any_color_can_get_a_name_and_lose_it_again() {
        let mut names = ColorNames::new();
        assert!(set_color_name(&mut names, 0xFFFB8C00, "  Frage "));
        assert_eq!(
            color_name(&names, 0x00FB8C00),
            Some("Frage"),
            "alpha does not count"
        );
        assert!(!set_color_name(&mut names, 0xFB8C00, "Frage"), "unchanged");
        assert!(set_color_name(&mut names, 0x1E88E5, "Antwort"));
        assert!(set_color_name(&mut names, 0xE53935, "unklar"));
        let order: Vec<String> = named_colors(&names).into_iter().map(|(_, n)| n).collect();
        assert_eq!(order, ["Antwort", "Frage", "unklar"]);
        assert!(set_color_name(&mut names, 0xFB8C00, ""));
        assert_eq!(color_name(&names, 0xFB8C00), None);
        set_color_name(&mut names, 0x43A047, &"x".repeat(80));
        assert_eq!(color_name(&names, 0x43A047).unwrap().len(), COLOR_NAME_MAX);
        // Stored like the settings file has it.
        let json = serde_json::to_string(&names).unwrap();
        assert!(json.contains("\"1E88E5\":\"Antwort\""), "{json}");
    }
}

#[cfg(test)]
mod numbering_tests {
    use super::*;

    #[test]
    fn commented_characters_follow_edits_of_their_box() {
        // A line inserted above: the words move along (user report 2026-12-15).
        assert_eq!(
            remap_range("Hallo Welt", "Neu\nHallo Welt", 6, 10),
            Some((10, 14))
        );
        // Typed right before or right after: before moves them, after does not join them.
        assert_eq!(
            remap_range("Hallo Welt", "Hallo XWelt", 6, 10),
            Some((7, 11))
        );
        assert_eq!(remap_range("Hallo Welt", "HalloX Welt", 0, 5), Some((0, 5)));
        // Inside: the range stretches or shrinks.
        assert_eq!(
            remap_range("Hallo Welt", "Hallo WeXlt", 6, 10),
            Some((6, 11))
        );
        assert_eq!(remap_range("Hallo Welt", "Hallo Wt", 6, 10), Some((6, 8)));
        // Deleted over its start: the rest stays commented.
        assert_eq!(remap_range("Hallo Welt", "Hallt", 6, 10), Some((4, 5)));
        // Typed over: the new words are commented; all deleted: nothing left.
        assert_eq!(
            remap_range("Hallo Welt", "Hallo Erde", 6, 10),
            Some((6, 10))
        );
        assert_eq!(remap_range("Hallo Welt", "Hallo", 5, 10), None);
        // Behind it: unchanged.
        assert_eq!(remap_range("Hallo Welt", "Hallo Welt!", 0, 5), Some((0, 5)));
    }

    #[test]
    fn a_comment_whose_words_are_gone_refers_to_the_whole_box() {
        let mut c: Comment = serde_json::from_value(serde_json::json!({
            "t":"c","id":"c1","x":0,"y":0,"n":1,
            "anchor":{"k":"text","id":"t1","from":0,"to":5,"r":[[2,0,42,20]]}
        }))
        .unwrap();
        set_text_range(&mut c, Some((3, 8)), vec![[1.0, 25.0, 40.0, 45.0]]);
        assert_eq!(
            anchor(&c),
            Some(Anchor::Text {
                id: "t1".into(),
                from: 3,
                to: 8,
                r: vec![[1.0, 25.0, 40.0, 45.0]]
            })
        );
        set_text_range(&mut c, None, Vec::new());
        assert_eq!(
            anchor(&c),
            Some(Anchor::Elements {
                ids: vec!["t1".into()]
            })
        );
    }

    #[test]
    fn comments_are_numbered_through_the_notebook_from_top_to_bottom() {
        let page =
            |list: serde_json::Value| -> Vec<Element> { serde_json::from_value(list).unwrap() };
        // Stored numbers in a different order and with gaps (one was deleted).
        let first = page(serde_json::json!([
            {"t":"c","id":"low","x":100,"y":500,"n":1},
            {"t":"c","id":"high","x":300,"y":100,"n":4},
            {"t":"c","id":"left","x":50,"y":500,"n":7}
        ]));
        let second = page(serde_json::json!([
            {"t":"s","id":"s1","pen":"BALLPOINT","c":-16777216,"w":2,"p":[100,100,0.5,140,120,0.5]},
            {"t":"c","id":"b","x":0,"y":0,"n":1,"anchor":{"k":"elements","ids":["s1"]}},
            {"t":"c","id":"a","x":20,"y":20,"n":2}
        ]));
        let numbers = document_numbers([first.as_slice(), &[], second.as_slice()]);
        let ids =
            |p: &[(String, u32)]| p.iter().map(|(id, n)| (id.clone(), *n)).collect::<Vec<_>>();
        assert_eq!(
            ids(&numbers[0]),
            [("high".into(), 1), ("left".into(), 2), ("low".into(), 3)]
        );
        assert!(numbers[1].is_empty());
        // An anchored comment counts where its number shows (top right of its highlight, y 96), after "a" (y 20).
        assert_eq!(ids(&numbers[2]), [("a".into(), 4), ("b".into(), 5)]);
        // A new comment between two others gets the place between them.
        let order = page_order(&first);
        assert_eq!(rank(&order, "new", [10.0, 300.0]), 1);
        assert_eq!(rank(&order, "low", [0.0, 0.0]), 2, "its own place");
    }
}
