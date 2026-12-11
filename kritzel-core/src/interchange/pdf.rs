//! PDF import through the registry: a thin adapter around [`crate::assets::pdf_notebook`], which keeps handwriting
//! from `/Ink` annotations editable ([`crate::pdf_ink`]) and turns notes into comments ([`crate::pdf_notes`]).
//!
//! Two entries share it: plain "PDF" and "Goodnotes-PDF", the editable PDF export of Goodnotes (native `.goodnotes`
//! files have their own importer, `goodnotes`). PDF export keeps its own dialog (`pdf_export`).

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

/// The editable PDF export of Goodnotes, read like any PDF.
pub struct GoodnotesPdf;
pub static GOODNOTES_PDF: GoodnotesPdf = GoodnotesPdf;

static GOODNOTES_INFO: FormatInfo = FormatInfo {
    id: "goodnotes-pdf",
    name: "Goodnotes-PDF",
    extensions: &["pdf"],
    hint: "Als PDF exportierte Goodnotes-Notizbücher übernehmen; die Handschrift wird editierbar",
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

impl Importer for GoodnotesPdf {
    fn info(&self) -> &'static FormatInfo {
        &GOODNOTES_INFO
    }
    /// A Goodnotes export cannot be told apart cheaply; detection leaves PDFs to [`Pdf`], which reads them the same
    /// way. The menu entry "Goodnotes-PDF importieren …" picks this importer explicitly.
    fn sniff(&self, name: &str, bytes: &[u8]) -> Confidence {
        match sniff_pdf(bytes, name, &GOODNOTES_INFO) {
            Confidence::No => Confidence::No,
            _ => Confidence::Generic,
        }
    }
    fn import(&self, input: ImportInput<'_>, context: ImportContext) -> Result<Imported, String> {
        import_pdf(input, context)
    }
}
