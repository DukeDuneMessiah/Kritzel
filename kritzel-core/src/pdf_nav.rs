//! Table of contents (bookmarks) and link areas of a PDF like the legacy Android `PdfOutline.kt` / `PdfLinks.kt`.
//! Page numbers are indices in the PDF (from 0); the caller maps them onto notebook pages.

use hayro::hayro_syntax::{
    object::{Array, Dict, MaybeRef, ObjRef, Object, ObjectIdentifier},
    Pdf,
};
use std::collections::HashMap;
use std::sync::Arc;

const MAX_ENTRIES: usize = 2000;
const MAX_LEVEL: u8 = 6;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutlineEntry {
    pub title: String,
    /// Page in the PDF (from 0).
    pub page: usize,
    pub level: u8,
}

/// Link area on a PDF page in page points of the visible page (origin top left).
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    /// Width and height of the visible page that the rectangle values refer to.
    pub page_w: f64,
    pub page_h: f64,
    pub uri: Option<String>,
    /// Target page in the PDF (from 0).
    pub page: Option<usize>,
    /// Where on the target page the link points: distance from the top of the visible target page in its page
    /// points (`/XYZ`, `/FitH`, `/FitBH`, `/FitR`); `None` for the whole page.
    pub target_y: Option<f64>,
    /// Height of the visible target page in its points (with `target_y`), to scale onto a page of another size.
    pub target_h: Option<f64>,
}

impl Link {
    pub fn contains(&self, x: f64, y: f64, pad: f64) -> bool {
        x >= self.left - pad
            && x <= self.right + pad
            && y >= self.top - pad
            && y <= self.bottom + pad
    }
}

/// Text string of a PDF: UTF-16 with a byte order mark or UTF-8 marker, otherwise Latin-1 (PDFDocEncoding
/// approximation).
pub fn decode_text(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        let units: Vec<u16> = rest
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16_lossy(&units);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let units: Vec<u16> = rest
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16_lossy(&units);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(rest).into_owned();
    }
    bytes.iter().map(|&b| b as char).collect()
}

struct Doc<'a> {
    pdf: &'a Pdf,
    catalog: Dict<'a>,
    pages: HashMap<ObjectIdentifier, usize>,
}

impl<'a> Doc<'a> {
    fn new(pdf: &'a Pdf) -> Result<Self, String> {
        let catalog = pdf
            .xref()
            .get::<Dict>(pdf.xref().root_id())
            .ok_or("PDF ohne Katalog.")?;
        let pages = pdf
            .pages()
            .iter()
            .enumerate()
            .filter_map(|(i, p)| p.raw().obj_id().map(|id| (id, i)))
            .collect();
        Ok(Doc {
            pdf,
            catalog,
            pages,
        })
    }

    fn page_of_ref(&self, r: ObjRef) -> Option<usize> {
        self.pages.get(&ObjectIdentifier::from(r)).copied()
    }

    fn named(&self, name: &[u8]) -> Option<Object<'a>> {
        let key = std::str::from_utf8(name).ok();
        if let (Some(key), Some(dests)) = (key, self.catalog.get::<Dict>("Dests")) {
            if let Some(o) = dests.get::<Object>(key) {
                return Some(o);
            }
        }
        let tree = self.catalog.get::<Dict>("Names")?.get::<Dict>("Dests")?;
        name_tree(&tree, name, 0)
    }

    /// Target page of a destination (array, name, text or dict with `D`).
    fn dest_page(&self, dest: Object<'a>, depth: u8) -> Option<usize> {
        self.dest_target(dest, depth).map(|(page, _)| page)
    }

    /// Target page and, if the destination names one, the top of the target area in PDF user space.
    fn dest_target(&self, dest: Object<'a>, depth: u8) -> Option<(usize, Option<f64>)> {
        if depth > 4 {
            return None;
        }
        match dest {
            Object::Array(a) => self.array_dest(&a),
            Object::Name(n) => self.dest_target(self.named(n.as_str().as_bytes())?, depth + 1),
            Object::String(s) => self.dest_target(self.named(s.as_bytes())?, depth + 1),
            Object::Dict(d) => self.dest_target(d.get::<Object>("D")?, depth + 1),
            _ => None,
        }
    }

    /// `[page /XYZ left top zoom]`, `[page /FitH top]`, `[page /FitBH top]`, `[page /FitR l b r t]`, `[page /Fit]` …
    fn array_dest(&self, a: &Array<'a>) -> Option<(usize, Option<f64>)> {
        let mut items = a.raw_iter();
        let page = match items.next()? {
            MaybeRef::Ref(r) => self.page_of_ref(r),
            MaybeRef::NotRef(o) => usize::try_from(o.into_i32()?).ok(),
        }
        .filter(|&p| p < self.pdf.pages().len())?;
        let kind = match items.next() {
            Some(MaybeRef::NotRef(Object::Name(n))) => n.as_str().to_string(),
            _ => return Some((page, None)),
        };
        // Numbers after the kind; `null` (unchanged) stays `None`.
        let numbers: Vec<Option<f64>> = items
            .map(|item| match item {
                MaybeRef::NotRef(Object::Number(n)) => Some(n.as_f64()),
                _ => None,
            })
            .collect();
        let top = match kind.as_str() {
            "XYZ" => numbers.get(1).copied().flatten(),
            "FitH" | "FitBH" => numbers.first().copied().flatten(),
            "FitR" => numbers.get(3).copied().flatten(),
            _ => None,
        };
        Some((page, top.filter(|t| t.is_finite())))
    }
}

fn name_tree<'a>(node: &Dict<'a>, name: &[u8], depth: u8) -> Option<Object<'a>> {
    if depth > 16 {
        return None;
    }
    if let Some(names) = node.get::<Array>("Names") {
        let mut it = names.flex_iter();
        while let Some(key) = it.next::<hayro::hayro_syntax::object::String>() {
            let value = it.next::<Object>()?;
            if key.as_bytes() == name {
                return Some(value);
            }
        }
    }
    node.get::<Array>("Kids")?
        .iter::<Dict>()
        .find_map(|kid| name_tree(&kid, name, depth + 1))
}

/// Bookmarks of the PDF in document order. Damaged parts are skipped.
pub fn outline(bytes: Arc<Vec<u8>>) -> Result<Vec<OutlineEntry>, String> {
    let pdf = Pdf::new(bytes).map_err(|e| format!("PDF kann nicht gelesen werden: {e:?}"))?;
    let doc = Doc::new(&pdf)?;
    let mut out = Vec::new();
    if let Some(first) = doc
        .catalog
        .get::<Dict>("Outlines")
        .and_then(|o| o.get::<Dict>("First"))
    {
        walk(&doc, first, 0, &mut out);
    }
    Ok(out)
}

fn walk<'a>(doc: &Doc<'a>, first: Dict<'a>, level: u8, out: &mut Vec<OutlineEntry>) {
    let mut cur = Some(first);
    let mut guard = 0;
    while let Some(item) = cur {
        guard += 1;
        if guard > MAX_ENTRIES || out.len() >= MAX_ENTRIES {
            return;
        }
        let dest = item.get::<Object>("Dest").or_else(|| {
            let action = item.get::<Dict>("A")?;
            (action
                .get::<hayro::hayro_syntax::object::Name>("S")?
                .as_str()
                == "GoTo")
                .then(|| action.get::<Object>("D"))
                .flatten()
        });
        if let Some(page) = dest.and_then(|d| doc.dest_page(d, 0)) {
            let title = item
                .get::<hayro::hayro_syntax::object::String>("Title")
                .map(|s| decode_text(s.as_bytes()))
                .unwrap_or_default();
            out.push(OutlineEntry { title, page, level });
        }
        if level < MAX_LEVEL {
            if let Some(child) = item.get::<Dict>("First") {
                walk(doc, child, level + 1, out);
            }
        }
        cur = item.get::<Dict>("Next");
    }
}

/// All links of the PDF per page (only pages with links). Rotated pages have no links (like the legacy Android app).
pub fn links(bytes: Arc<Vec<u8>>) -> Result<Vec<(usize, Vec<Link>)>, String> {
    let pdf = Pdf::new(bytes).map_err(|e| format!("PDF kann nicht gelesen werden: {e:?}"))?;
    let doc = Doc::new(&pdf)?;
    let mut result = Vec::new();
    for (index, page) in pdf.pages().iter().enumerate() {
        if !matches!(page.rotation(), hayro::hayro_syntax::page::Rotation::None) {
            continue;
        }
        let Some(annots) = page.raw().get::<Array>("Annots") else {
            continue;
        };
        let crop = page.crop_box();
        let mut list = Vec::new();
        for a in annots.iter::<Dict>() {
            let is_link = a
                .get::<hayro::hayro_syntax::object::Name>("Subtype")
                .is_some_and(|n| n.as_str() == "Link");
            let Some(rect) = a
                .get::<hayro::hayro_syntax::object::Rect>("Rect")
                .filter(|_| is_link)
            else {
                continue;
            };
            let mut uri = None;
            let mut target = None;
            match a.get::<Dict>("A") {
                Some(action) => match action
                    .get::<hayro::hayro_syntax::object::Name>("S")
                    .map(|n| n.as_str().to_string())
                    .as_deref()
                {
                    Some("URI") => {
                        uri = action
                            .get::<hayro::hayro_syntax::object::String>("URI")
                            .map(|s| decode_text(s.as_bytes()));
                    }
                    Some("GoTo") => {
                        target = action
                            .get::<Object>("D")
                            .and_then(|d| doc.dest_target(d, 0));
                    }
                    _ => {}
                },
                None => target = a.get::<Object>("Dest").and_then(|d| doc.dest_target(d, 0)),
            }
            let uri = uri.filter(|u| !u.trim().is_empty());
            if uri.is_none() && target.is_none() {
                continue;
            }
            let (x0, x1) = (rect.x0.min(rect.x1), rect.x0.max(rect.x1));
            let (y0, y1) = (rect.y0.min(rect.y1), rect.y0.max(rect.y1));
            // Target height from the top of the visible target page (only unrotated pages, like the links).
            let target_at = target.and_then(|(page, top)| {
                let top = top?;
                let target_page = pdf.pages().get(page)?;
                if !matches!(
                    target_page.rotation(),
                    hayro::hayro_syntax::page::Rotation::None
                ) {
                    return None;
                }
                let crop = target_page.crop_box();
                let height = crop.y1 - crop.y0;
                Some(((crop.y1 - top).clamp(0.0, height), height))
            });
            let target = target.map(|(page, _)| page);
            list.push(Link {
                left: x0 - crop.x0,
                top: crop.y1 - y1,
                right: x1 - crop.x0,
                bottom: crop.y1 - y0,
                page_w: crop.x1 - crop.x0,
                page_h: crop.y1 - crop.y0,
                uri,
                page: target,
                target_y: target_at.map(|(y, _)| y),
                target_h: target_at.map(|(_, h)| h),
            });
        }
        if !list.is_empty() {
            result.push((index, list));
        }
    }
    Ok(result)
}

/// Synthetic script with a table of contents (no real material): page 1 lists three sections whose lines link to
/// spots on pages 2 and 3 (`/XYZ`, `/FitH`, a named target) and a web link; pages 2 and 3 carry the headings at
/// those spots. A4, for tests and the example notebook `claude/beispiele/pdf-links/`.
#[cfg(any(test, feature = "test-data"))]
pub fn sample_toc_pdf() -> Vec<u8> {
    let text = |lines: &[(f64, f64, f64, &str)]| {
        lines
            .iter()
            .map(|(x, y, size, s)| format!("BT /F1 {size} Tf {x} {y} Td ({s}) Tj ET"))
            .collect::<Vec<_>>()
            .join(" ")
    };
    let toc = text(&[
        (60.0, 770.0, 22.0, "Inhalt"),
        (
            60.0,
            720.0,
            13.0,
            "1  Signale ........................................ 2",
        ),
        (
            60.0,
            695.0,
            13.0,
            "2  Systeme ........................................ 2",
        ),
        (
            60.0,
            670.0,
            13.0,
            "3  Faltung ........................................ 3",
        ),
        (60.0, 620.0, 11.0, "Mehr unter https://example.org/skript"),
    ]);
    let p2 = text(&[
        (60.0, 770.0, 18.0, "1  Signale"),
        (60.0, 400.0, 18.0, "2  Systeme"),
    ]);
    let p3 = text(&[(60.0, 600.0, 18.0, "3  Faltung")]);
    let stream = |data: &str| format!("<< /Length {} >>\nstream\n{data}\nendstream", data.len());
    let page = |content: usize, annots: &str| {
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents {content} 0 R \
             /Resources << /Font << /F1 9 0 R >> >> {annots} >>"
        )
    };
    let objs = [
        "<< /Type /Catalog /Pages 2 0 R /Names << /Dests 10 0 R >> >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R 4 0 R 5 0 R] /Count 3 >>".to_string(),
        page(
            6,
            "/Annots [\
             << /Type /Annot /Subtype /Link /Rect [56 715 500 735] /Border [0 0 0] /Dest [4 0 R /XYZ 0 795 null] >> \
             << /Type /Annot /Subtype /Link /Rect [56 690 500 710] /Border [0 0 0] \
             /A << /S /GoTo /D [4 0 R /FitH 425] >> >> \
             << /Type /Annot /Subtype /Link /Rect [56 665 500 685] /Border [0 0 0] /Dest (faltung) >> \
             << /Type /Annot /Subtype /Link /Rect [150 615 330 632] /Border [0 0 0] \
             /A << /S /URI /URI (https://example.org/skript) >> >> ]",
        ),
        page(7, ""),
        page(8, ""),
        stream(&toc),
        stream(&p2),
        stream(&p3),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
        "<< /Names [(faltung) [5 0 R /XYZ null 625 null]] >>".to_string(),
    ];
    let mut pdf = b"%PDF-1.4\n".to_vec();
    let mut offsets = vec![];
    for (i, o) in objs.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.extend(format!("{} 0 obj\n{}\nendobj\n", i + 1, o).bytes());
    }
    let xref = pdf.len();
    pdf.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).bytes());
    for off in offsets {
        pdf.extend(format!("{off:010} 00000 n \n").bytes());
    }
    pdf.extend(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objs.len() + 1
        )
        .bytes(),
    );
    pdf
}

/// The link under the point `(x, y)` of a notebook page of size `w` × `h` that shows a PDF page with `links`
/// (topmost first). `pad` enlarges small links for fingers. On an image of a PDF page (endless canvas) pass the
/// point relative to the image and the image size.
pub fn link_at(links: &[Link], w: f64, h: f64, x: f64, y: f64, pad: f64) -> Option<Link> {
    links
        .iter()
        .rev()
        .map(|link| link.scaled(w, h))
        .find(|link| link.contains(x, y, pad))
}

/// Notebook page (index in `pages`) that shows page `index` of the PDF source `source`.
pub fn notebook_page(pages: &[crate::model::PageRef], source: &str, index: usize) -> Option<usize> {
    pages.iter().position(|p| {
        p.extra.get("src").and_then(|v| v.as_str()) == Some(source)
            && p.extra.get("idx").and_then(|v| v.as_u64()).unwrap_or(0) as usize == index
    })
}

impl Link {
    /// Rectangle for a notebook page of size `w` × `h` (the legacy Android app scales the same way if the page has a
    /// different size).
    pub fn scaled(&self, w: f64, h: f64) -> Link {
        let kx = if self.page_w > 1.0 {
            w / self.page_w
        } else {
            1.0
        };
        let ky = if self.page_h > 1.0 {
            h / self.page_h
        } else {
            1.0
        };
        Link {
            left: self.left * kx,
            top: self.top * ky,
            right: self.right * kx,
            bottom: self.bottom * ky,
            page_w: w,
            page_h: h,
            ..self.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_strings_decode_utf16_and_latin1() {
        assert_eq!(decode_text(&[0xFE, 0xFF, 0x00, 0x41, 0x00, 0xE4]), "Aä");
        assert_eq!(decode_text(&[0xFF, 0xFE, 0x41, 0x00]), "A");
        assert_eq!(decode_text(&[0xEF, 0xBB, 0xBF, 0xC3, 0xA4]), "ä");
        assert_eq!(decode_text(&[0x41, 0xE4]), "Aä");
    }

    /// Small hand-made PDF: two pages, bookmark with a sub-item, link to page 2 and web link.
    fn sample() -> Vec<u8> {
        let objs = [
            "<< /Type /Catalog /Pages 2 0 R /Outlines 5 0 R >>",
            "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Annots [8 0 R 9 0 R] >>",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] >>",
            "<< /Type /Outlines /First 6 0 R /Last 6 0 R /Count 2 >>",
            "<< /Title (Kapitel) /Parent 5 0 R /Dest [3 0 R /Fit] /First 7 0 R /Last 7 0 R >>",
            "<< /Title <FEFF00C4> /Parent 6 0 R /Dest [4 0 R /Fit] >>",
            "<< /Type /Annot /Subtype /Link /Rect [10 20 60 40] /A << /S /URI /URI (https://example.org) >> >>",
            "<< /Type /Annot /Subtype /Link /Rect [100 10 150 30] /Dest [4 0 R /Fit] >>",
        ];
        let mut pdf = b"%PDF-1.4\n".to_vec();
        let mut offsets = vec![];
        for (i, o) in objs.iter().enumerate() {
            offsets.push(pdf.len());
            pdf.extend(format!("{} 0 obj\n{}\nendobj\n", i + 1, o).bytes());
        }
        let xref = pdf.len();
        pdf.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).bytes());
        for off in offsets {
            pdf.extend(format!("{off:010} 00000 n \n").bytes());
        }
        pdf.extend(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
                objs.len() + 1
            )
            .bytes(),
        );
        pdf
    }

    #[test]
    fn outline_follows_nesting_and_resolves_pages() {
        let o = outline(Arc::new(sample())).unwrap();
        assert_eq!(
            o,
            vec![
                OutlineEntry {
                    title: "Kapitel".into(),
                    page: 0,
                    level: 0
                },
                OutlineEntry {
                    title: "Ä".into(),
                    page: 1,
                    level: 1
                },
            ]
        );
    }

    #[test]
    fn links_are_flipped_to_top_left_and_carry_targets() {
        let l = links(Arc::new(sample())).unwrap();
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].0, 0);
        let (web, goto) = (&l[0].1[0], &l[0].1[1]);
        assert_eq!(web.uri.as_deref(), Some("https://example.org"));
        assert_eq!(
            (web.left, web.top, web.right, web.bottom),
            (10.0, 60.0, 60.0, 80.0)
        );
        assert_eq!(goto.page, Some(1));
        assert!(goto.contains(125.0, 80.0, 2.0) && !goto.contains(0.0, 0.0, 2.0));
        let s = web.scaled(400.0, 200.0);
        assert_eq!(
            (s.left, s.top, s.right, s.bottom),
            (20.0, 120.0, 120.0, 160.0)
        );
    }

    /// Table-of-contents page with targets at positions: `/XYZ`, `/FitH`, a named target (as LaTeX writes it) and a
    /// whole page, on a second page 200 × 400 high.
    fn toc() -> Vec<u8> {
        let objs = [
            "<< /Type /Catalog /Pages 2 0 R /Names << /Dests 6 0 R >> >>",
            "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Annots [             << /Subtype /Link /Rect [10 70 190 80] /Dest [4 0 R /XYZ 0 300 null] >>              << /Subtype /Link /Rect [10 50 190 60] /A << /S /GoTo /D [4 0 R /FitH 100] >> >>              << /Subtype /Link /Rect [10 30 190 40] /Dest (sec.2) >>              << /Subtype /Link /Rect [10 10 190 20] /Dest [4 0 R /Fit] >> ] >>",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 400] >>",
            "<< >>",
            "<< /Names [(sec.2) [4 0 R /XYZ null 380 null]] >>",
        ];
        let mut pdf = b"%PDF-1.4
"
        .to_vec();
        let mut offsets = vec![];
        for (i, o) in objs.iter().enumerate() {
            offsets.push(pdf.len());
            pdf.extend(
                format!(
                    "{} 0 obj
{}
endobj
",
                    i + 1,
                    o
                )
                .bytes(),
            );
        }
        let xref = pdf.len();
        pdf.extend(
            format!(
                "xref
0 {}
0000000000 65535 f 
",
                objs.len() + 1
            )
            .bytes(),
        );
        for off in offsets {
            pdf.extend(
                format!(
                    "{off:010} 00000 n 
"
                )
                .bytes(),
            );
        }
        pdf.extend(
            format!(
                "trailer
<< /Size {} /Root 1 0 R >>
startxref
{xref}
%%EOF
",
                objs.len() + 1
            )
            .bytes(),
        );
        pdf
    }

    #[test]
    fn links_know_where_on_the_target_page_they_point() {
        let l = links(Arc::new(toc())).unwrap();
        let targets: Vec<(Option<usize>, Option<f64>)> = l[0]
            .1
            .iter()
            .map(|link| (link.page, link.target_y))
            .collect();
        // Heights from the top of the 400 pt target page: 400 - 300, 400 - 100, 400 - 380, whole page.
        assert_eq!(
            targets,
            [
                (Some(1), Some(100.0)),
                (Some(1), Some(300.0)),
                (Some(1), Some(20.0)),
                (Some(1), None)
            ]
        );
    }

    #[test]
    fn the_link_under_a_point_and_the_notebook_page_of_a_pdf_page() {
        let l = links(Arc::new(toc())).unwrap();
        let page = &l[0].1;
        // Notebook page twice as large as the PDF page: the second line (y 40..50 in the PDF view) at 80..100.
        let hit = link_at(page, 400.0, 200.0, 200.0, 90.0, 0.0).unwrap();
        assert_eq!((hit.target_y, hit.target_h), (Some(300.0), Some(400.0)));
        assert!(link_at(page, 400.0, 200.0, 200.0, 70.0, 0.0).is_none());
        // A finger pad reaches a line that is just missed.
        assert!(link_at(page, 400.0, 200.0, 200.0, 70.0, 12.0).is_some());
        let pages: Vec<crate::model::PageRef> = serde_json::from_value(serde_json::json!([
            {"id":"a","w":595,"h":842,"tpl":"BLANK"},
            {"id":"b","w":200,"h":100,"tpl":"BLANK","src":"pdf","idx":0},
            {"id":"c","w":200,"h":400,"tpl":"BLANK","src":"pdf","idx":1}
        ]))
        .unwrap();
        assert_eq!(notebook_page(&pages, "pdf", 1), Some(2));
        assert_eq!(notebook_page(&pages, "pdf", 5), None);
        assert_eq!(notebook_page(&pages, "other", 0), None);
    }

    #[test]
    fn broken_input_is_an_error_not_a_panic() {
        assert!(outline(Arc::new(b"kein pdf".to_vec())).is_err());
        assert!(links(Arc::new(Vec::new())).is_err());
    }
}

#[cfg(test)]
mod sample_tests {
    use super::*;

    #[test]
    fn the_sample_script_links_its_table_of_contents() {
        let pages = links(Arc::new(sample_toc_pdf())).unwrap();
        assert_eq!(pages.len(), 1, "only the contents page has links");
        let targets: Vec<(Option<usize>, Option<f64>, Option<&str>)> = pages[0]
            .1
            .iter()
            .map(|l| (l.page, l.target_y, l.uri.as_deref()))
            .collect();
        assert_eq!(
            targets,
            [
                (Some(1), Some(47.0), None),
                (Some(1), Some(417.0), None),
                (Some(2), Some(217.0), None),
                (None, None, Some("https://example.org/skript")),
            ]
        );
    }
}
