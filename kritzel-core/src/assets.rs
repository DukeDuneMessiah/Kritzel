//! Shared notebook changes when inserting images and PDF pages.
use crate::{
    model::{valid_archive_id, Element, Image, Page, PageRef},
    KritzelFile,
};

/// Inserts a checked image with a matching aspect ratio centered on the page.
pub fn insert_image(
    file: &mut KritzelFile,
    page: &str,
    id: &str,
    extension: &str,
    bytes: Vec<u8>,
    pixels: (u32, u32),
) -> Result<String, String> {
    if !valid_archive_id(id)
        || !matches!(extension, "png" | "jpg" | "webp" | "gif")
        || pixels.0 == 0
        || pixels.1 == 0
        || bytes.is_empty()
    {
        return Err("Das Bild hat kein unterstütztes Format oder eine ungültige Grösse.".into());
    }
    let page_ref = file
        .meta
        .pages
        .iter()
        .find(|p| p.id == page)
        .ok_or("Seite nicht gefunden.")?;
    if !page_ref.w.is_finite()
        || !page_ref.h.is_finite()
        || page_ref.w <= 0.0
        || page_ref.h <= 0.0
        || !file.pages.contains_key(page)
    {
        return Err("Die Seitengrösse ist ungültig.".into());
    }
    let name = format!("{id}.{extension}");
    if file.entry(&format!("images/{name}")).is_some()
        || file
            .pages
            .values()
            .any(|p| p.elements.iter().any(|e| e.id() == Some(id)))
    {
        return Err("Diese Bildkennung ist bereits vorhanden.".into());
    }
    let scale = (page_ref.w * 0.8 / pixels.0 as f64)
        .min(page_ref.h * 0.7 / pixels.1 as f64)
        .min(1.0);
    let (w, h) = (pixels.0 as f64 * scale, pixels.1 as f64 * scale);
    let element = Element::Image(Image {
        id: id.into(),
        file: name.clone(),
        x: (page_ref.w - w) / 2.0,
        y: (page_ref.h - h) / 2.0,
        w,
        h,
        lk: None,
        extra: Default::default(),
    });
    file.set_entry(&format!("images/{name}"), bytes);
    file.pages
        .get_mut(page)
        .ok_or("Seite nicht gefunden.")?
        .elements
        .push(element);
    Ok(name)
}

/// Appends PDF pages in the existing Android file format. The original PDF is kept.
pub fn append_pdf(
    file: &mut KritzelFile,
    source: &str,
    ids: &[String],
    bytes: Vec<u8>,
    sizes: &[(f64, f64)],
) -> Result<(), String> {
    if !valid_archive_id(source)
        || sizes.is_empty()
        || ids.len() != sizes.len()
        || !bytes.starts_with(b"%PDF-")
    {
        return Err("Die PDF enthält keine gültigen Seiten.".into());
    }
    let mut seen = std::collections::HashSet::new();
    for (id, &(w, h)) in ids.iter().zip(sizes) {
        if !valid_archive_id(id)
            || !seen.insert(id)
            || file.pages.contains_key(id)
            || file.meta.pages.iter().any(|p| &p.id == id)
            || !w.is_finite()
            || !h.is_finite()
            || w <= 0.0
            || h <= 0.0
        {
            return Err("Ungültige oder bereits vorhandene PDF-Seite.".into());
        }
    }
    let path = format!("sources/{source}.pdf");
    if file.meta.sources.iter().any(|s| s == source) || file.entry(&path).is_some() {
        return Err("Diese PDF-Quelle ist bereits vorhanden.".into());
    }
    file.set_entry(&path, bytes);
    file.meta.sources.push(source.into());
    for (index, (id, &(w, h))) in ids.iter().zip(sizes).enumerate() {
        let mut extra = crate::model::Extra::new();
        extra.insert("src".into(), source.into());
        extra.insert("idx".into(), index.into());
        file.meta.pages.push(PageRef {
            id: id.clone(),
            w,
            h,
            tpl: "BLANK".into(),
            endless: None,
            extra,
        });
        file.pages.insert(id.clone(), Page::default());
    }
    Ok(())
}

/// Long edge of the page images in pixels, sharp enough for reading and zooming in.
#[cfg(feature = "pdf")]
pub const CANVAS_PDF_EDGE: u16 = 2000;

/// A PDF page rendered as an image (size in page points).
#[cfg(feature = "pdf")]
pub struct PageImage {
    pub w: f64,
    pub h: f64,
    pub png: Vec<u8>,
}

/// Renders all pages of a PDF as PNG. Pure computation without a notebook, suitable for a background job.
#[cfg(feature = "pdf")]
pub fn render_pdf_images(bytes: std::sync::Arc<Vec<u8>>) -> Result<Vec<PageImage>, String> {
    let sizes = crate::pdf::page_sizes(bytes.clone())?;
    sizes
        .iter()
        .enumerate()
        .map(|(index, &(w, h))| {
            let raster = crate::pdf::render_page(bytes.clone(), index, CANVAS_PDF_EDGE)?;
            Ok(PageImage {
                w,
                h,
                png: crate::pdf::raster_png(&raster)?,
            })
        })
        .collect()
}

/// Places all pages of a PDF as images below each other on surface `page`, starting at `at` (page points),
/// with `gap` spacing. Meant for endless surfaces where there are no paper pages. The original PDF stays under
/// `sources/`. Every image carries `src` and `idx` like a PDF page, so PDF text finds the source.
/// On an error the notebook stays unchanged. Returns the IDs of the new images.
#[cfg(feature = "pdf")]
pub fn place_pdf_pages(
    file: &mut KritzelFile,
    page: &str,
    source: &str,
    bytes: Vec<u8>,
    at: (f64, f64),
    gap: f64,
) -> Result<Vec<String>, String> {
    if !bytes.starts_with(b"%PDF-") {
        return Err("Die PDF enthält keine gültigen Seiten.".into());
    }
    let shared = std::sync::Arc::new(bytes);
    let images = render_pdf_images(shared.clone())?;
    place_pdf_images(
        file,
        page,
        source,
        std::sync::Arc::unwrap_or_clone(shared),
        images,
        at,
        gap,
    )
}

/// Like `place_pdf_pages`, with already rendered pages (`render_pdf_images`).
#[cfg(feature = "pdf")]
pub fn place_pdf_images(
    file: &mut KritzelFile,
    page: &str,
    source: &str,
    bytes: Vec<u8>,
    images: Vec<PageImage>,
    at: (f64, f64),
    gap: f64,
) -> Result<Vec<String>, String> {
    if !valid_archive_id(source) || !bytes.starts_with(b"%PDF-") || images.is_empty() {
        return Err("Die PDF enthält keine gültigen Seiten.".into());
    }
    if !file.pages.contains_key(page) || !at.0.is_finite() || !at.1.is_finite() {
        return Err("Seite nicht gefunden.".into());
    }
    let path = format!("sources/{source}.pdf");
    if file.meta.sources.iter().any(|s| s == source) || file.entry(&path).is_some() {
        return Err("Diese PDF-Quelle ist bereits vorhanden.".into());
    }
    let mut elements = Vec::with_capacity(images.len());
    let mut entries = Vec::with_capacity(images.len());
    let mut y = at.1;
    for (index, image) in images.into_iter().enumerate() {
        let id = format!("{source}-p{index}");
        let name = format!("{id}.png");
        if !valid_archive_id(&id)
            || !image.w.is_finite()
            || !image.h.is_finite()
            || image.w <= 0.0
            || image.h <= 0.0
            || file.entry(&format!("images/{name}")).is_some()
            || file
                .pages
                .values()
                .any(|p| p.elements.iter().any(|e| e.id() == Some(id.as_str())))
        {
            return Err("Ungültige oder bereits vorhandene PDF-Seite.".into());
        }
        let mut extra = crate::model::Extra::new();
        extra.insert("src".into(), source.into());
        extra.insert("idx".into(), index.into());
        elements.push(Element::Image(Image {
            id,
            file: name.clone(),
            x: at.0,
            y,
            w: image.w,
            h: image.h,
            lk: None,
            extra,
        }));
        entries.push((name, image.png));
        y += image.h + gap;
    }
    let ids = elements
        .iter()
        .filter_map(|e| e.id().map(str::to_owned))
        .collect();
    file.set_entry(&path, bytes);
    file.meta.sources.push(source.into());
    for (name, png) in entries {
        file.set_entry(&format!("images/{name}"), png);
    }
    file.pages
        .get_mut(page)
        .ok_or("Seite nicht gefunden.")?
        .elements
        .extend(elements);
    Ok(ids)
}

/// Source and page number of an image created from a PDF page.
pub fn pdf_image_source(element: &Element) -> Option<(String, usize)> {
    let Element::Image(image) = element else {
        return None;
    };
    let source = image.extra.get("src")?.as_str()?.to_owned();
    let index = image.extra.get("idx").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    Some((source, index))
}

/// Standalone notebook with exactly the pages of the embedded PDF. Handwriting stored in the PDF as ink annotations
/// (e.g. an editable Goodnotes export) becomes editable strokes on its page and leaves the background
/// ([`crate::pdf_ink`]).
#[cfg(feature = "pdf")]
pub fn pdf_notebook(
    id: String,
    title: String,
    now: i64,
    bytes: Vec<u8>,
) -> Result<KritzelFile, String> {
    if !valid_archive_id(&id) {
        return Err("Ungültige Heftkennung.".into());
    }
    let crate::pdf_ink::TakenOver { pdf, pages } = crate::pdf_ink::take_over(bytes)?;
    // Sticky notes and highlights with a note become comments, free text boxes text boxes ([`crate::pdf_notes`]).
    let crate::pdf_notes::TakenNotes {
        pdf,
        pages: notes,
        texts,
    } = crate::pdf_notes::take_over(pdf)?;
    let pdf = std::sync::Arc::new(pdf);
    let sizes = crate::pdf::page_sizes(pdf.clone())?;
    let pdf = std::sync::Arc::unwrap_or_clone(pdf);
    let comments = |file: &mut KritzelFile, index: usize, page_id: &str| {
        if let (Some(page), Some(list)) = (file.pages.get_mut(page_id), texts.get(index)) {
            page.elements
                .extend(list.iter().cloned().map(Element::Text));
        }
        if let (Some(page), Some(list)) = (file.pages.get_mut(page_id), notes.get(index)) {
            page.elements
                .extend(list.iter().cloned().map(Element::Comment));
        }
    };
    if is_canvas_export(&sizes) {
        let mut file = canvas_notebook(id, title, now, pdf, pages)?;
        if let Some(page) = file.meta.pages.first().map(|p| p.id.clone()) {
            comments(&mut file, 0, &page);
        }
        return Ok(file);
    }
    let mut file = pdf_background_notebook(id, title, now, pdf)?;
    for (index, strokes) in pages.into_iter().enumerate() {
        if let Some(page) = file.pages.get_mut(&format!("p{index}")) {
            page.elements
                .extend(strokes.into_iter().map(Element::Stroke));
        }
    }
    for index in 0..sizes.len() {
        comments(&mut file, index, &format!("p{index}"));
    }
    Ok(file)
}

/// Paper formats in points (portrait), from A6 to A0 plus the US formats. A page of these sizes stays a page.
const PAPER: [(f64, f64); 10] = [
    (298.0, 420.0),
    (420.0, 595.0),
    (595.0, 842.0),
    (842.0, 1191.0),
    (1191.0, 1684.0),
    (1684.0, 2384.0),
    (2384.0, 3370.0),
    (612.0, 792.0),
    (612.0, 1008.0),
    (792.0, 1224.0),
];

/// Long edge in pixels of the background image of a canvas export (the PDF renderer's limit).
#[cfg(feature = "pdf")]
const CANVAS_EXPORT_EDGE: u16 = 4096;

/// Longest side above which a single page counts as a canvas: clearly larger than A3 (1191 pt).
const CANVAS_EDGE: f64 = 1430.0;

/// Whether a PDF is the export of an endless canvas (Goodnotes "Infinite Space", whiteboards): exactly one page that
/// is clearly larger than A3 and matches no paper format. Goodnotes exports such a canvas as one page cropped to
/// what was written on it (e.g. 3052 × 2597 pt).
pub fn is_canvas_export(sizes: &[(f64, f64)]) -> bool {
    let [(w, h)] = *sizes else {
        return false;
    };
    let (short, long) = (w.min(h), w.max(h));
    long > CANVAS_EDGE
        && !PAPER
            .iter()
            .any(|&(pw, ph)| (short - pw).abs() < 3.0 && (long - ph).abs() < 3.0)
}

/// Endless notebook from a canvas export: the PDF page as a locked background image at the origin (like OneNote
/// printouts, with `src`/`idx` so PDF text and sharp redrawing find the source), the taken-over handwriting on top.
#[cfg(feature = "pdf")]
fn canvas_notebook(
    id: String,
    title: String,
    now: i64,
    pdf: Vec<u8>,
    strokes: Vec<Vec<crate::model::Stroke>>,
) -> Result<KritzelFile, String> {
    let mut file = KritzelFile::new(crate::model::DocMeta {
        id,
        title,
        folder: String::new(),
        created: now,
        modified: now,
        sources: vec![],
        pages: vec![crate::endless::new_page("p1".into())],
        extra: [("version".into(), 1.into())].into_iter().collect(),
    });
    // Blank paper: the exported page brings its own background.
    file.meta.pages[0].tpl = "BLANK".into();
    let mut endless = crate::endless::EndlessData::default();
    endless.set_config(
        "p1",
        crate::endless::Config {
            bg: "BLANK".into(),
            ..Default::default()
        },
    )?;
    file.set_entry("endless.json", endless.write()?);
    // Sharper than ordinary PDF pages on the canvas (`CANVAS_PDF_EDGE`): such a page is several A4 pages large, and
    // the canvas only redraws paper PDF pages sharply when zooming. The renderer's limit is 4096 pixels.
    let pdf = std::sync::Arc::new(pdf);
    let (w, h) = crate::pdf::page_sizes(pdf.clone())?[0];
    let edge = (w.max(h) * 2.0).clamp(CANVAS_PDF_EDGE as f64, CANVAS_EXPORT_EDGE as f64) as u16;
    let raster = crate::pdf::render_page(pdf.clone(), 0, edge)?;
    let image = PageImage {
        w,
        h,
        png: crate::pdf::raster_png(&raster)?,
    };
    drop(raster);
    let pdf = std::sync::Arc::unwrap_or_clone(pdf);
    place_pdf_images(&mut file, "p1", "pdf", pdf, vec![image], (0.0, 0.0), 0.0)?;
    let page = file.pages.get_mut("p1").ok_or("Seite nicht gefunden.")?;
    for element in &mut page.elements {
        if let Element::Image(image) = element {
            image.lk = Some(true);
        }
    }
    let strokes = strokes.into_iter().next().unwrap_or_default();
    page.elements
        .extend(strokes.into_iter().map(Element::Stroke));
    Ok(file)
}

/// Like [`pdf_notebook`], but the PDF stays exactly as it is, annotations included. For a PDF opened directly
/// ([`crate::pdf_overlay::open`]): its file must not change just by opening it.
#[cfg(feature = "pdf")]
pub fn pdf_background_notebook(
    id: String,
    title: String,
    now: i64,
    bytes: Vec<u8>,
) -> Result<KritzelFile, String> {
    if !valid_archive_id(&id) {
        return Err("Ungültige Heftkennung.".into());
    }
    let bytes = std::sync::Arc::new(bytes);
    let sizes = crate::pdf::page_sizes(bytes.clone())?;
    let pages: Vec<_> = (0..sizes.len()).map(|index| format!("p{index}")).collect();
    let mut file = KritzelFile::new(crate::model::DocMeta {
        id,
        title,
        folder: String::new(),
        created: now,
        modified: now,
        sources: vec![],
        pages: vec![],
        extra: [("version".into(), 1.into())].into_iter().collect(),
    });
    let bytes = std::sync::Arc::unwrap_or_clone(bytes);
    append_pdf(&mut file, "pdf", &pages, bytes, &sizes)?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn file() -> KritzelFile {
        let mut file = KritzelFile::new(
            serde_json::from_str(
                r#"{"id":"doc","pages":[{"id":"p1","w":600,"h":800,"tpl":"BLANK"}]}"#,
            )
            .unwrap(),
        );
        file.pages.insert("p1".into(), Page::default());
        file
    }
    #[test]
    fn image_roundtrip_keeps_asset_aspect_and_existing_content() {
        let mut file = file();
        file.set_entry("unknown", vec![9]);
        insert_image(&mut file, "p1", "image1", "png", vec![1, 2, 3], (1200, 600)).unwrap();
        let reopened = KritzelFile::read(&file.write().unwrap()).unwrap();
        let Element::Image(image) = &reopened.pages["p1"].elements[0] else {
            panic!()
        };
        assert_eq!((image.w, image.h), (480.0, 240.0));
        assert_eq!((image.x, image.y), (60.0, 280.0));
        assert_eq!(reopened.entry("images/image1.png"), Some(&[1, 2, 3][..]));
        assert_eq!(reopened.entry("unknown"), Some(&[9][..]));
    }
    #[test]
    fn pdf_roundtrip_retains_source_and_android_page_references() {
        let mut file = file();
        append_pdf(
            &mut file,
            "source1",
            &["pdf1".into(), "pdf2".into()],
            b"%PDF-test".to_vec(),
            &[(595.0, 842.0), (842.0, 595.0)],
        )
        .unwrap();
        let reopened = KritzelFile::read(&file.write().unwrap()).unwrap();
        assert_eq!(reopened.meta.pages.len(), 3);
        assert_eq!(reopened.meta.pages[2].extra["idx"], 1);
        assert_eq!(reopened.meta.pages[2].extra["src"], "source1");
        assert_eq!(
            reopened.entry("sources/source1.pdf"),
            Some(&b"%PDF-test"[..])
        );
    }
    #[test]
    fn rejected_import_does_not_change_the_document() {
        let mut file = file();
        let before = file.write().unwrap();
        assert!(insert_image(&mut file, "p1", "../bad", "png", vec![1], (100, 100)).is_err());
        assert!(append_pdf(
            &mut file,
            "s",
            &["p1".into()],
            b"%PDF-test".to_vec(),
            &[(1.0, 1.0)]
        )
        .is_err());
        assert_eq!(file.write().unwrap(), before);
    }
}
