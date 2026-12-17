//! Paper template of a page like `Template` in the legacy Android app (`Model.kt`: BLANK, LINED, GRID, DOTS), extended
//! by the templates from [`crate::paper`] (Cornell, music, graph paper …). The UI uses it to switch the background
//! of individual paper pages.

use crate::model::{DocMeta, PageRef};

/// The four older templates in the order of the legacy Android picker. Endless surfaces and the quick picker only
/// know these; paper pages can carry any template from [`crate::paper::STYLES`].
pub const TEMPLATES: [&str; 4] = ["BLANK", "LINED", "GRID", "DOTS"];

/// Display name as in the legacy Android app; unknown values are called "Leer" (blank).
pub fn label(template: &str) -> &'static str {
    crate::paper::style(template).map_or("Leer", |s| s.label)
}

/// Is `template` valid for a paper page (older template or one from [`crate::paper`])?
pub fn known(template: &str) -> bool {
    crate::paper::known(template)
}

/// Sets the template of page `page_id`. `Ok(false)` if it already applies.
/// Endless surfaces carry their background in `endless.json` and are not changed here.
pub fn set(meta: &mut DocMeta, page_id: &str, template: &str) -> Result<bool, String> {
    if !known(template) {
        return Err(format!("Unbekannte Papiervorlage „{template}“."));
    }
    let page = meta
        .pages
        .iter_mut()
        .find(|page| page.id == page_id)
        .ok_or("Die Seite gibt es in diesem Heft nicht mehr.")?;
    if page.endless == Some(true) {
        return Err(
            "Den Hintergrund einer Endlosfläche stellst du in den Zeicheneinstellungen ein.".into(),
        );
    }
    if page.tpl == template {
        return Ok(false);
    }
    let before = std::mem::replace(&mut page.tpl, template.into());
    // The blueprint comes with its blue paper and takes it along when left (`paper::paper_for_template`).
    match crate::paper::paper_for_template(template, &before, paper(page)) {
        Some(c) if c != 0xFF_FFFF => {
            page.extra
                .insert("paper".into(), format!("#{c:06x}").into());
        }
        _ => {
            page.extra.remove("paper");
        }
    }
    Ok(true)
}

/// Sets the template for pages `first..=last` (page numbers from 0), like "Seitenhintergrund" (page background) with
/// "Ab dieser Seite" (from this page) and "Alle Seiten" (all pages) in the legacy Android app. PDF pages and endless
/// surfaces keep their background. Returns the number of pages actually changed.
pub fn set_range(
    meta: &mut DocMeta,
    first: usize,
    last: usize,
    template: &str,
) -> Result<usize, String> {
    set_range_spaced(meta, first, last, template, None)
}

/// Like [`set_range`], with line spacing in points (`Some(0.0)` = default, `None` = unchanged). Stored as `"sp"`
/// on the page (like the legacy Android `PageBg.spacing`).
pub fn set_range_spaced(
    meta: &mut DocMeta,
    first: usize,
    last: usize,
    template: &str,
    spacing: Option<f64>,
) -> Result<usize, String> {
    if !known(template) {
        return Err(format!("Unbekannte Papiervorlage „{template}“."));
    }
    if spacing.is_some_and(|s| !s.is_finite() || !(0.0..=200.0).contains(&s)) {
        return Err("Ungültiger Linienabstand.".into());
    }
    let mut changed = 0;
    for (index, page) in meta.pages.iter_mut().enumerate() {
        if index < first || index > last {
            continue;
        }
        if page.endless == Some(true) || page.extra.contains_key("src") {
            continue;
        }
        let mut touched = false;
        if page.tpl != template {
            page.tpl = template.into();
            touched = true;
        }
        if let Some(spacing) = spacing {
            let now = page.extra.get("sp").and_then(|v| v.as_f64()).unwrap_or(0.0);
            if (now - spacing).abs() > 1e-6 {
                if spacing > 0.0 && template != "BLANK" {
                    page.extra.insert("sp".into(), spacing.into());
                } else {
                    page.extra.remove("sp");
                }
                touched = true;
            }
        }
        if touched {
            changed += 1;
        }
    }
    Ok(changed)
}

/// Line spacing of a page in points (0 = the template's default).
pub fn spacing(page: &PageRef) -> f64 {
    page.extra
        .get("sp")
        .and_then(|v| v.as_f64())
        .filter(|s| s.is_finite() && *s > 0.0)
        .unwrap_or(0.0)
}

/// Paper color of a paper page (0xRRGGBB), stored as `"paper": "#rrggbb"` on the page; `None` is white.
pub fn paper(page: &PageRef) -> Option<u32> {
    let text = page.extra.get("paper")?.as_str()?.strip_prefix('#')?;
    if text.len() != 6 {
        return None;
    }
    u32::from_str_radix(text, 16).ok()
}

/// New paper page as a model for `KritzelFile::insert_blank_page`: format in points, template, spacing (points,
/// 0 = default) and paper color. For "Seite aus Vorlage einfügen" (insert page from template); the UI suggests the
/// format of the current page. Checks all values so no broken page gets into the notebook.
pub fn paper_page(
    id: &str,
    width: f64,
    height: f64,
    template: &str,
    spacing: f64,
    paper: Option<u32>,
) -> Result<PageRef, String> {
    if !known(template) {
        return Err(format!("Unbekannte Papiervorlage „{template}“."));
    }
    let size_ok = |v: f64| v.is_finite() && (20.0..=14_400.0).contains(&v);
    if !size_ok(width) || !size_ok(height) {
        return Err("Ungültiges Seitenformat.".into());
    }
    if !spacing.is_finite() || !(0.0..=200.0).contains(&spacing) {
        return Err("Ungültiger Linienabstand.".into());
    }
    if paper.is_some_and(|c| c > 0xFF_FFFF) {
        return Err("Ungültige Papierfarbe.".into());
    }
    let mut extra = crate::model::Extra::default();
    if spacing > 0.0 && template != "BLANK" {
        extra.insert("sp".into(), spacing.into());
    }
    if let Some(c) = paper.filter(|&c| c != 0xFF_FFFF) {
        extra.insert("paper".into(), format!("#{c:06x}").into());
    }
    Ok(PageRef {
        id: id.into(),
        w: width,
        h: height,
        tpl: template.into(),
        endless: None,
        extra,
    })
}

/// Build a blank sheet with the paper properties of an ordinary notebook page.
pub fn paper_like(page: &PageRef, id: &str) -> Option<PageRef> {
    if page.endless == Some(true)
        || page.extra.contains_key("src")
        || page.extra.contains_key("attachedTo")
    {
        return None;
    }
    paper_page(id, page.w, page.h, &page.tpl, spacing(page), paper(page)).ok()
}

/// Sets the paper color for pages `first..=last` (page numbers from 0), like [`set_range`]: PDF pages and
/// endless surfaces stay unchanged, white or `None` removes the value. Returns the number of changed pages.
pub fn set_range_paper(
    meta: &mut DocMeta,
    first: usize,
    last: usize,
    color: Option<u32>,
) -> Result<usize, String> {
    if color.is_some_and(|c| c > 0xFF_FFFF) {
        return Err("Ungültige Papierfarbe.".into());
    }
    let color = color.filter(|&c| c != 0xFF_FFFF);
    let mut changed = 0;
    for (index, page) in meta.pages.iter_mut().enumerate() {
        if index < first
            || index > last
            || page.endless == Some(true)
            || page.extra.contains_key("src")
        {
            continue;
        }
        if paper(page) == color {
            continue;
        }
        match color {
            Some(c) => {
                page.extra
                    .insert("paper".into(), format!("#{c:06x}").into());
            }
            None => {
                page.extra.remove("paper");
            }
        }
        changed += 1;
    }
    Ok(changed)
}

/// Sets the paper color of page `page_id`; white or `None` removes the value. `Ok(false)` if it already applies.
pub fn set_paper(meta: &mut DocMeta, page_id: &str, color: Option<u32>) -> Result<bool, String> {
    if color.is_some_and(|c| c > 0xFF_FFFF) {
        return Err("Ungültige Papierfarbe.".into());
    }
    let color = color.filter(|&c| c != 0xFF_FFFF);
    let page = meta
        .pages
        .iter_mut()
        .find(|page| page.id == page_id)
        .ok_or("Die Seite gibt es in diesem Heft nicht mehr.")?;
    if page.endless == Some(true) {
        return Err("Die Papierfarbe einer Endlosfläche steht in den Endlos-Einstellungen.".into());
    }
    if paper(page) == color {
        return Ok(false);
    }
    match color {
        Some(c) => {
            page.extra
                .insert("paper".into(), format!("#{c:06x}").into());
        }
        None => {
            page.extra.remove("paper");
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta() -> DocMeta {
        serde_json::from_value(serde_json::json!({
            "id": "d", "title": "Heft", "pages": [
                {"id": "a", "w": 595, "h": 842, "tpl": "LINED", "pdf": "quelle.pdf"},
                {"id": "e", "w": 635, "h": 1904, "tpl": "GRID", "endless": true}
            ]
        }))
        .unwrap()
    }

    #[test]
    fn switches_only_the_requested_paper_page_and_keeps_unknown_fields() {
        let mut m = meta();
        assert!(set(&mut m, "a", "DOTS").unwrap());
        assert_eq!(m.pages[0].tpl, "DOTS");
        assert!(!set(&mut m, "a", "DOTS").unwrap());
        let json = serde_json::to_value(&m).unwrap();
        assert_eq!(json["pages"][0]["pdf"], "quelle.pdf");
        assert_eq!(m.pages[1].tpl, "GRID");
    }

    #[test]
    fn rejects_unknown_templates_missing_pages_and_endless_surfaces() {
        let mut m = meta();
        assert!(set(&mut m, "a", "UNBEKANNT").is_err());
        assert!(set(&mut m, "x", "GRID").is_err());
        assert!(set(&mut m, "e", "BLANK").is_err());
        assert_eq!(m, meta());
    }

    #[test]
    fn paper_pages_keep_their_own_color_and_white_removes_it() {
        let mut m = meta();
        assert!(set_paper(&mut m, "a", Some(0xFBF6E9)).unwrap());
        assert_eq!(paper(&m.pages[0]), Some(0xFBF6E9));
        assert!(!set_paper(&mut m, "a", Some(0xFBF6E9)).unwrap());
        assert_eq!(
            serde_json::to_value(&m).unwrap()["pages"][0]["pdf"],
            "quelle.pdf"
        );
        assert!(set_paper(&mut m, "a", Some(0xFFFFFF)).unwrap());
        assert_eq!(paper(&m.pages[0]), None);
        assert!(set_paper(&mut m, "e", Some(0x111214)).is_err());
        assert!(set_paper(&mut m, "a", Some(0x1_000000)).is_err());
    }

    #[test]
    fn new_paper_styles_are_accepted_and_named() {
        let mut m = meta();
        assert!(set(&mut m, "a", "CORNELL").unwrap());
        assert_eq!(label("CORNELL"), "Cornell");
        assert_eq!(label("UNBEKANNT"), "Leer");
        // The endless surface "e" keeps its background.
        assert_eq!(
            set_range_spaced(&mut m, 0, 9, "MUSIC", Some(6.0)).unwrap(),
            1
        );
        assert_eq!(m.pages[1].tpl, "GRID");
        let mut plain: DocMeta = serde_json::from_value(serde_json::json!({
            "id": "d", "title": "Heft", "pages": [{"id": "p", "w": 595, "h": 842, "tpl": "BLANK"}]
        }))
        .unwrap();
        assert_eq!(
            set_range_spaced(&mut plain, 0, 0, "MUSIC", Some(6.0)).unwrap(),
            1
        );
        assert_eq!(
            (plain.pages[0].tpl.as_str(), spacing(&plain.pages[0])),
            ("MUSIC", 6.0)
        );
    }

    #[test]
    fn paper_color_for_a_range_skips_pdf_and_endless_pages() {
        let mut m: DocMeta = serde_json::from_value(serde_json::json!({
            "id": "d", "title": "Heft", "pages": [
                {"id": "p1", "w": 595, "h": 842, "tpl": "LINED"},
                {"id": "pdf", "w": 595, "h": 842, "tpl": "BLANK", "src": "a.pdf"},
                {"id": "p2", "w": 595, "h": 842, "tpl": "GRID", "paper": "#fbf6e9"},
                {"id": "e", "w": 635, "h": 1904, "tpl": "GRID", "endless": true}
            ]
        }))
        .unwrap();
        assert_eq!(
            set_range_paper(&mut m, 0, usize::MAX, Some(0x26272B)).unwrap(),
            2
        );
        let colors: Vec<_> = m.pages.iter().map(paper).collect();
        assert_eq!(colors, [Some(0x26272B), None, Some(0x26272B), None]);
        assert_eq!(set_range_paper(&mut m, 2, 2, Some(0xFFFFFF)).unwrap(), 1);
        assert_eq!(paper(&m.pages[2]), None);
        assert!(set_range_paper(&mut m, 0, 0, Some(0x1_000000)).is_err());
    }

    #[test]
    fn a_page_from_a_template_keeps_format_style_spacing_and_paper() {
        let mut file = crate::KritzelFile::new(
            serde_json::from_value(serde_json::json!({
                "id": "d", "title": "Heft", "pages": [{"id": "a", "w": 595, "h": 842, "tpl": "LINED"}]
            }))
            .unwrap(),
        );
        let like = paper_page("vorbild", 842.0, 595.0, "MUSIC", 7.0, Some(0xFBF6E9)).unwrap();
        let at = file.insert_blank_page(1, "neu", &like).unwrap();
        let page = &file.meta.pages[at];
        assert_eq!(
            (page.id.as_str(), page.w, page.h, page.tpl.as_str()),
            ("neu", 842.0, 595.0, "MUSIC")
        );
        assert_eq!((spacing(page), paper(page)), (7.0, Some(0xFBF6E9)));
        assert!(file.pages.contains_key("neu"));
        // White and blank paper without extra fields.
        let plain = paper_page("p", 595.0, 842.0, "BLANK", 9.0, Some(0xFFFFFF)).unwrap();
        assert!(plain.extra.is_empty());
        for bad in [
            paper_page("p", 595.0, 842.0, "UNBEKANNT", 0.0, None),
            paper_page("p", f64::NAN, 842.0, "LINED", 0.0, None),
            paper_page("p", 595.0, 1.0, "LINED", 0.0, None),
            paper_page("p", 595.0, 842.0, "LINED", -1.0, None),
            paper_page("p", 595.0, 842.0, "LINED", 0.0, Some(0x1_000000)),
        ] {
            assert!(bad.is_err());
        }
    }

    #[test]
    fn labels_match_the_android_choice() {
        let labels: Vec<_> = TEMPLATES.iter().map(|t| label(t)).collect();
        assert_eq!(labels, ["Leer", "Liniert", "Kariert", "Gepunktet"]);
    }

    #[test]
    fn a_range_changes_paper_pages_but_not_pdf_pages() {
        let mut m: DocMeta = serde_json::from_value(serde_json::json!({
            "id": "d", "title": "Heft", "pages": [
                {"id": "p0", "w": 595, "h": 842, "tpl": "GRID"},
                {"id": "p1", "w": 595, "h": 842, "tpl": "GRID"},
                {"id": "p2", "w": 595, "h": 842, "tpl": "GRID", "src": "x"},
                {"id": "p3", "w": 595, "h": 842, "tpl": "GRID"}
            ]
        }))
        .unwrap();
        assert_eq!(set_range(&mut m, 1, 3, "DOTS").unwrap(), 2);
        assert_eq!(m.pages[0].tpl, "GRID");
        assert_eq!(m.pages[1].tpl, "DOTS");
        assert_eq!(m.pages[2].tpl, "GRID", "PDF-Seite bleibt");
        assert_eq!(m.pages[3].tpl, "DOTS");
        assert!(set_range(&mut m, 0, 3, "NOPE").is_err());
    }

    #[test]
    fn spacing_is_stored_per_page_and_cleared_for_blank_or_standard() {
        let mut m: DocMeta = serde_json::from_value(serde_json::json!({
            "id": "d", "title": "Heft", "pages": [
                {"id": "p0", "w": 595, "h": 842, "tpl": "GRID"},
                {"id": "p1", "w": 595, "h": 842, "tpl": "GRID", "src": "x"}
            ]
        }))
        .unwrap();
        assert_eq!(
            set_range_spaced(&mut m, 0, 1, "GRID", Some(14.2)).unwrap(),
            1
        );
        assert_eq!(spacing(&m.pages[0]), 14.2);
        assert_eq!(spacing(&m.pages[1]), 0.0, "PDF-Seite bleibt");
        assert_eq!(set_range_spaced(&mut m, 0, 0, "GRID", None).unwrap(), 0);
        assert_eq!(spacing(&m.pages[0]), 14.2, "ohne Angabe bleibt der Abstand");
        assert_eq!(
            set_range_spaced(&mut m, 0, 0, "GRID", Some(0.0)).unwrap(),
            1
        );
        assert_eq!(spacing(&m.pages[0]), 0.0);
        assert!(set_range_spaced(&mut m, 0, 0, "GRID", Some(-1.0)).is_err());
    }

    #[test]
    fn the_blueprint_template_brings_its_paper_and_takes_it_away_again() {
        let mut meta: DocMeta = serde_json::from_value(serde_json::json!({
            "id": "d", "title": "Heft", "pages": [
                {"id": "a", "w": 595, "h": 842, "tpl": "GRID"},
                {"id": "b", "w": 595, "h": 842, "tpl": "LINED", "paper": "#fbf6e9"}
            ]
        }))
        .unwrap();
        assert!(set(&mut meta, "a", "BLUEPRINT").unwrap());
        assert_eq!(paper(&meta.pages[0]), Some(crate::paper::BLUEPRINT_PAPER));
        assert!(set(&mut meta, "a", "GRID").unwrap());
        assert_eq!(paper(&meta.pages[0]), None);
        // A page with its own paper color keeps it.
        assert!(set(&mut meta, "b", "BLUEPRINT").unwrap());
        assert_eq!(paper(&meta.pages[1]), Some(0xFBF6E9));
    }
}
