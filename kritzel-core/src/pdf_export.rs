//! PDF output of a notebook (legacy Android `PdfExporter`): every page comes as a fully drawn JPEG image, so the PDF
//! looks exactly like the view (text, PDF backgrounds, covers). The hosts draw the pages; the core decides
//! which areas become pages and writes the PDF without further dependencies.
use crate::{
    endless,
    geom::Bounds,
    model::{DocMeta, Element},
};

/// A fully drawn page.
#[derive(Clone, Debug, PartialEq)]
pub struct PageImage {
    /// Page size in the PDF in points.
    pub width_pt: f64,
    pub height_pt: f64,
    pub px_w: u32,
    pub px_h: u32,
    /// JPEG (Baseline, RGB).
    pub jpeg: Vec<u8>,
}

/// Area of a notebook page that becomes a PDF page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slice {
    pub page: usize,
    /// Area drawn onto the PDF page (paper, template, content).
    pub rect: Bounds,
    /// Only content inside this area is drawn (output frame of an endless surface; the rest of `rect` stays empty
    /// paper). `None`: all of `rect`.
    pub clip: Option<Bounds>,
    /// Size of the PDF page in points (paper of the output frame); `None`: the page's own size.
    pub paper_pt: Option<(f64, f64)>,
}

/// Which areas become PDF pages: paper pages whole; an endless surface in its output frames or, without frames,
/// laid out automatically on A4 portrait fitted to the width with breaks between the lines
/// (`print_frames::auto_frames`).
pub fn slices<'a>(
    meta: &DocMeta,
    elements: impl Fn(&str) -> &'a [Element],
    frames: impl Fn(&str) -> Vec<endless::Frame>,
) -> Vec<Slice> {
    let mut out = Vec::new();
    for (index, page) in meta.pages.iter().enumerate() {
        if page.endless != Some(true) {
            if page.w > 0.0 && page.h > 0.0 {
                out.push(Slice {
                    page: index,
                    rect: Bounds {
                        l: 0.0,
                        t: 0.0,
                        r: page.w,
                        b: page.h,
                    },
                    clip: None,
                    paper_pt: None,
                });
            }
            continue;
        }
        let mut framed: Vec<endless::Frame> = frames(&page.id)
            .into_iter()
            .filter(endless::Frame::valid)
            .collect();
        if framed.is_empty() {
            framed = crate::print_frames::auto_frames(
                elements(&page.id),
                crate::print_frames::Layout::default(),
            );
        }
        framed.sort_by(|a, b| a.n.total_cmp(&b.n));
        for frame in framed {
            let paper = crate::print_frames::paper_of(&frame);
            let bounds = frame.bounds();
            out.push(Slice {
                page: index,
                rect: crate::print_frames::print_area(&bounds, paper),
                clip: Some(bounds),
                paper_pt: Some(paper),
            });
        }
    }
    out
}

/// Settings of the export dialog (setting `pdfExport`, kept between two exports).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ExportOptions {
    /// Vector: strokes, shapes and text stay sharp and small (`pdf_overlay::export_vector_with`). Pages with a
    /// PDF background and endless surfaces then go out as images (see [`vector_blocker`]).
    pub vector: bool,
    /// Resolution of the image output in dots per inch (100 draft, 200 default, 300 high).
    pub dpi: u32,
    /// Handwriting, shapes and charts.
    pub drawings: bool,
    pub text: bool,
    pub images: bool,
    /// Lines, squares and dots of the page template (the paper color stays).
    pub template: bool,
    /// Inserted PDF pages as background.
    pub pdf_backgrounds: bool,
    /// Comments (vector: markers with a number and comment pages).
    pub comments: bool,
    /// Pages attached beside a page ([`crate::page_attach`]): after their page, or left out.
    pub attached_pages: bool,
    /// Print study covers (tape) too. Default no: the PDF shows everything.
    pub covers: bool,
    /// Open with the system's program after saving.
    pub open_after: bool,
}

impl Default for ExportOptions {
    fn default() -> Self {
        ExportOptions {
            vector: true,
            dpi: 200,
            drawings: true,
            text: true,
            images: true,
            template: true,
            pdf_backgrounds: true,
            comments: true,
            attached_pages: true,
            covers: false,
            open_after: false,
        }
    }
}

/// Resolutions of the image output for the choice in the dialog.
pub const DPI_CHOICES: [(u32, &str); 3] = [(100, "Entwurf"), (200, "Standard"), (300, "Hoch")];

/// Which pages are exported.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageChoice {
    All,
    /// Only this page (index from 0).
    One(usize),
    /// From–to inclusive (index from 0).
    Range(usize, usize),
    /// Pages 1, 3, 5 … as counted by people (indices 0, 2, 4 …).
    Odd,
    /// Pages 2, 4, 6 … (indices 1, 3, 5 …).
    Even,
}

/// Page ranges as in a printer dialog: `"1-4, 6-8, 12"` → indices from 0, ascending, each once. Accepts `-` and
/// `–`, commas, semicolons and spaces as separators, ranges in either direction and open ends (`"5-"` up to the
/// last page, `"-3"` from the first). Error (German, for the dialog) for numbers outside `1..=count` or other text.
pub fn parse_page_ranges(text: &str, count: usize) -> Result<Vec<usize>, String> {
    let mut chosen = std::collections::BTreeSet::new();
    let text = text.replace(['–', '—'], "-");
    let parts = text
        .split([',', ';'])
        .flat_map(|part| {
            // "1 3 5" without commas: spaces separate too, but not around a dash ("1 - 4").
            let part = part.trim();
            if part.contains('-') {
                vec![part.to_owned()]
            } else {
                part.split_whitespace().map(str::to_owned).collect()
            }
        })
        .filter(|part| !part.is_empty());
    let number = |s: &str| -> Result<usize, String> {
        let n: usize = s
            .trim()
            .parse()
            .map_err(|_| format!("„{}“ ist keine Seitenzahl.", s.trim()))?;
        if n == 0 || n > count {
            return Err(format!("Seite {n} gibt es nicht (1–{count})."));
        }
        Ok(n - 1)
    };
    for part in parts {
        match part.split_once('-') {
            Some((a, b)) => {
                let a = if a.trim().is_empty() { 0 } else { number(a)? };
                let b = if b.trim().is_empty() {
                    count.saturating_sub(1)
                } else {
                    number(b)?
                };
                chosen.extend(a.min(b)..=a.max(b));
            }
            None => {
                chosen.insert(number(&part)?);
            }
        }
    }
    Ok(chosen.into_iter().collect())
}

/// The other way round: indices from 0 → `"1-4, 6, 8-9"` (sorted, each once).
pub fn format_page_ranges(indices: &[usize]) -> String {
    let mut sorted = indices.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < sorted.len() {
        let start = sorted[i];
        while i + 1 < sorted.len() && sorted[i + 1] == sorted[i] + 1 {
            i += 1;
        }
        let end = sorted[i];
        out.push(if end > start {
            format!("{}-{}", start + 1, end + 1)
        } else {
            (start + 1).to_string()
        });
        i += 1;
    }
    out.join(", ")
}

impl PageChoice {
    /// Page indices in notebook order, only valid ones.
    pub fn indices(self, count: usize) -> Vec<usize> {
        match self {
            PageChoice::All => (0..count).collect(),
            PageChoice::One(i) => (i < count).then_some(i).into_iter().collect(),
            PageChoice::Range(a, b) => {
                let (a, b) = (a.min(b), a.max(b));
                (a..=b.min(count.saturating_sub(1)))
                    .filter(|i| *i < count)
                    .collect()
            }
            PageChoice::Odd => (0..count).step_by(2).collect(),
            PageChoice::Even => (1..count).step_by(2).collect(),
        }
    }
}

/// Why this notebook cannot be exported as a vector PDF (`None`: it can).
pub fn vector_blocker(meta: &DocMeta) -> Option<&'static str> {
    if meta.pages.iter().any(|p| p.endless == Some(true)) {
        Some("Endlosflächen gehen als Bild.")
    } else if meta.pages.iter().any(|p| p.extra.contains_key("src")) {
        Some("Seiten mit PDF-Hintergrund gehen als Bild.")
    } else {
        None
    }
}

/// Like [`vector_blocker`], but only for the selected pages and according to the options (without PDF backgrounds
/// such pages go out as vectors). For the dialog: checks without copying the notebook.
pub fn vector_blocker_for(
    meta: &DocMeta,
    pages: &[usize],
    options: &ExportOptions,
) -> Option<&'static str> {
    let chosen = || pages.iter().filter_map(|&i| meta.pages.get(i));
    if chosen().any(|p| p.endless == Some(true)) {
        Some("Endlosflächen gehen als Bild.")
    } else if options.pdf_backgrounds && chosen().any(|p| p.extra.contains_key("src")) {
        Some("Seiten mit PDF-Hintergrund gehen als Bild.")
    } else {
        None
    }
}

/// Copy of the notebook with the selected pages and content, ready for vector or image export.
/// Study covers stay in the copy; [`ExportOptions::covers`] decides whether they are printed.
pub fn prepare(
    file: &crate::archive::KritzelFile,
    pages: &[usize],
    options: &ExportOptions,
) -> crate::archive::KritzelFile {
    let mut out = file.clone();
    let keep: Vec<_> = pages
        .iter()
        .filter_map(|&i| file.meta.pages.get(i).cloned())
        .collect();
    out.meta.pages = keep;
    let ids: std::collections::HashSet<String> =
        out.meta.pages.iter().map(|p| p.id.clone()).collect();
    out.pages.retain(|id, _| ids.contains(id));
    for page in &mut out.meta.pages {
        if !options.template {
            page.tpl = "BLANK".into();
        }
        if !options.pdf_backgrounds {
            page.extra.remove("src");
            page.extra.remove("idx");
        }
    }
    for page in out.pages.values_mut() {
        page.elements.retain(|e| match e {
            Element::Stroke(_) | Element::Shape(_) | Element::Diagram(_) => options.drawings,
            Element::Text(_) => options.text,
            Element::Image(_) => options.images,
            Element::Comment(_) => options.comments,
            Element::Unknown(_) => true,
        });
    }
    out
}

pub(crate) fn pdf_text_string(text: &str) -> String {
    // UTF-16BE with BOM as a hex string: safe for umlauts and special characters.
    let mut out = String::from("<FEFF");
    for unit in text.encode_utf16() {
        out.push_str(&format!("{unit:04X}"));
    }
    out.push('>');
    out
}

/// Writes the pages as PDF.
pub fn write(pages: &[PageImage], title: &str) -> Vec<u8> {
    let mut out: Vec<u8> = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets: Vec<usize> = Vec::new();
    let object = |out: &mut Vec<u8>, offsets: &mut Vec<usize>, body: &[u8]| {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", offsets.len()).as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    };
    // 1 catalog, 2 page tree, 3 info, then per page: page, content, image.
    let page_ids: Vec<usize> = (0..pages.len()).map(|i| 4 + i * 3).collect();
    object(&mut out, &mut offsets, b"<< /Type /Catalog /Pages 2 0 R >>");
    let kids: Vec<String> = page_ids.iter().map(|id| format!("{id} 0 R")).collect();
    object(
        &mut out,
        &mut offsets,
        format!(
            "<< /Type /Pages /Kids [{}] /Count {} >>",
            kids.join(" "),
            pages.len()
        )
        .as_bytes(),
    );
    object(
        &mut out,
        &mut offsets,
        format!(
            "<< /Title {} /Producer {} >>",
            pdf_text_string(title),
            pdf_text_string("Kritzel")
        )
        .as_bytes(),
    );
    for (i, page) in pages.iter().enumerate() {
        let (w, h) = (page.width_pt.max(1.0), page.height_pt.max(1.0));
        let (page_id, content_id, image_id) = (4 + i * 3, 5 + i * 3, 6 + i * 3);
        debug_assert_eq!(offsets.len() + 1, page_id);
        object(
            &mut out,
            &mut offsets,
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w:.2} {h:.2}] \
                 /Resources << /XObject << /Im0 {image_id} 0 R >> >> /Contents {content_id} 0 R >>"
            )
            .as_bytes(),
        );
        let content = format!("q {w:.2} 0 0 {h:.2} 0 0 cm /Im0 Do Q");
        object(
            &mut out,
            &mut offsets,
            format!(
                "<< /Length {} >>\nstream\n{content}\nendstream",
                content.len()
            )
            .as_bytes(),
        );
        let mut image = format!(
            "<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB \
             /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n",
            page.px_w,
            page.px_h,
            page.jpeg.len()
        )
        .into_bytes();
        image.extend_from_slice(&page.jpeg);
        image.extend_from_slice(b"\nendstream");
        object(&mut out, &mut offsets, &image);
    }
    let xref = out.len();
    out.extend_from_slice(
        format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1).as_bytes(),
    );
    for offset in &offsets {
        out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R /Info 3 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            offsets.len() + 1
        )
        .as_bytes(),
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_a_valid_pdf_with_one_image_per_page_and_a_unicode_title() {
        let page = PageImage {
            width_pt: 595.0,
            height_pt: 842.0,
            px_w: 2,
            px_h: 3,
            jpeg: vec![0xFF, 0xD8, 0xFF, 0xD9],
        };
        let pdf = write(&[page.clone(), page], "Übung 5");
        let text = String::from_utf8_lossy(&pdf);
        assert!(text.starts_with("%PDF-1.4"));
        assert!(text.contains("/Count 2"));
        assert!(text.contains("/MediaBox [0 0 595.00 842.00]"));
        assert!(text.contains("/Title <FEFF00DC0062"));
        // Every entry of the cross-reference table points to its object.
        let xref = text.rfind("xref\n").unwrap();
        for (i, line) in text[xref..].lines().skip(3).take(9).enumerate() {
            let offset: usize = line[..10].parse().unwrap();
            assert!(
                text[offset..].starts_with(&format!("{} 0 obj", i + 1)),
                "{line}"
            );
        }
    }

    #[test]
    fn paper_pages_export_whole_and_endless_content_on_a4_pages() {
        let meta: DocMeta = serde_json::from_value(serde_json::json!({
            "id":"n","title":"T","pages":[
                {"id":"a","w":595,"h":842,"tpl":"BLANK"},
                {"id":"e","w":2000,"h":2000,"tpl":"BLANK","endless":true}
            ]
        }))
        .unwrap();
        let strokes: Vec<Element> = serde_json::from_value(serde_json::json!([
            {"t":"s","id":"s","pen":"BALLPOINT","c":-16777216,"w":2,"p":[100,100,0.5,500,1400,0.5]}
        ]))
        .unwrap();
        let out = slices(
            &meta,
            |id| if id == "e" { &strokes } else { &[] },
            |_| vec![],
        );
        assert_eq!(out[0].rect.r, 595.0);
        assert_eq!((out[0].clip, out[0].paper_pt), (None, None));
        let strips: Vec<_> = out.iter().filter(|s| s.page == 1).collect();
        assert_eq!(strips.len(), 3, "{strips:?}");
        let w = strips[0].rect.r - strips[0].rect.l;
        let (pw, ph) = crate::print_frames::Paper::A4.portrait_pt();
        assert!(((strips[0].rect.b - strips[0].rect.t) / w - ph / pw).abs() < 1e-9);
        assert!(strips[0].rect.l < 100.0 && strips[0].rect.t < 100.0);
        assert_eq!(strips[0].paper_pt, Some((pw, ph)));
        // Stored frames win, in the order of their number.
        let frames = crate::print_frames::auto_frames(
            &strokes,
            crate::print_frames::Layout {
                landscape: true,
                fit: crate::print_frames::Fit::OnePage,
                ..Default::default()
            },
        );
        let framed = slices(
            &meta,
            |id| if id == "e" { &strokes } else { &[] },
            |_| frames.clone(),
        );
        assert_eq!(framed.len(), 2);
        assert_eq!(framed[1].paper_pt, Some((ph, pw)));
    }
}
