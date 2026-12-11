//! PDF import through the registry: a thin adapter around [`crate::assets::pdf_notebook`], which keeps handwriting
//! from `/Ink` annotations editable ([`crate::pdf_ink`]) and turns notes into comments ([`crate::pdf_notes`]).
//!
//! Every PDF goes through it, also the editable exports of Goodnotes, browsers and other note apps (native
//! `.goodnotes` files have their own importer, `goodnotes`). PDF export keeps its own dialog (`pdf_export`).

use super::format::{
    Confidence, FormatInfo, ImportContext, ImportInput, Imported, Importer, Report,
};

/// Any PDF.
pub struct Pdf;
pub static PDF: Pdf = Pdf;

static PDF_INFO: FormatInfo = FormatInfo {
    id: "pdf",
    name: "PDF",
    extensions: &["pdf"],
    hint: "PDF als Heft übernehmen; Handschrift aus Anmerkungen wird editierbar",
};

fn sniff_pdf(bytes: &[u8], name: &str, info: &FormatInfo) -> Confidence {
    if bytes.starts_with(b"%PDF-") {
        Confidence::Content
    } else if info.matches_name(name) {
        Confidence::Extension
    } else {
        Confidence::No
    }
}

fn import_pdf(input: ImportInput<'_>, context: ImportContext) -> Result<Imported, String> {
    let file = crate::assets::pdf_notebook(context.id, context.title, context.now, input.bytes)?;
    let mut report = Report::default();
    report.counts.insert("Seiten", file.meta.pages.len());
    let strokes = file
        .pages
        .values()
        .flat_map(|p| &p.elements)
        .filter(|e| matches!(e, crate::model::Element::Stroke(_)))
        .count();
    if strokes > 0 {
        report.counts.insert("Striche", strokes);
    }
    Ok(Imported { file, report })
}

impl Importer for Pdf {
    fn info(&self) -> &'static FormatInfo {
        &PDF_INFO
    }
    fn sniff(&self, name: &str, bytes: &[u8]) -> Confidence {
        sniff_pdf(bytes, name, &PDF_INFO)
    }
    fn import(&self, input: ImportInput<'_>, context: ImportContext) -> Result<Imported, String> {
        import_pdf(input, context)
    }
}
