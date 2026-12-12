//! InkML (W3C Ink Markup Language, `.inkml`): import and export of handwriting.
//!
//! InkML stores traces (point lists with channels such as X, Y and force F), brushes (width, color, highlighter)
//! and groups. It has no pages, text or pictures. Implemented from the W3C recommendation (2011).
//!
//! | InkML | Kritzel import | Kritzel export |
//! |---|---|---|
//! | `trace` with X, Y (and F) | stroke; force scales the brush width per point | `trace` with X, Y, F in millimeters; F = width / brush width |
//! | values `!` explicit, `'` first and `"` second differences | decoded | explicit values |
//! | channel units mm, cm, in, pt, pc, px, himetric | converted to points; without units: points | mm |
//! | `brush` width, color, `transparency`, `rasterOp` maskPen / `tip` rectangle | width, color, alpha; highlighter | the same; highlighter with `rasterOp` maskPen |
//! | `traceGroup` with Kritzel's page annotation | paper page of that size | one group per page |
//! | traces outside page groups | one endless page | endless pages as groups without a page size |
//! | – | – | shapes and charts as strokes; text, pictures, PDF pages, templates and comments cannot be stored (noted) |

mod read;
#[cfg(test)]
mod tests;
mod write;

use super::format::{
    Confidence, Content, ExportOptions, Exported, Exporter, FormatInfo, ImportContext, ImportInput,
    Imported, Importer, Support,
};
use crate::KritzelFile;

pub struct InkMl;
pub static INKML: InkMl = InkMl;

static INFO: FormatInfo = FormatInfo {
    id: "inkml",
    name: "InkML",
    extensions: &["inkml"],
    hint:
        "Handschrift im W3C-Format InkML, z. B. für Handschrifterkennung und Forschung; nur Striche",
};

/// Annotation type of a page group written by Kritzel (`<annotation type="…">w h</annotation>`, points).
pub const PAGE_ANNOTATION: &str = "kritzel:page";

impl Importer for InkMl {
    fn info(&self) -> &'static FormatInfo {
        &INFO
    }

    fn sniff(&self, name: &str, bytes: &[u8]) -> Confidence {
        let head = &bytes[..bytes.len().min(2048)];
        let has = |needle: &[u8]| head.windows(needle.len()).any(|w| w == needle);
        if has(b"<ink") && (has(b"http://www.w3.org/2003/InkML") || INFO.matches_name(name)) {
            Confidence::Content
        } else if INFO.matches_name(name) {
            Confidence::Extension
        } else {
            Confidence::No
        }
    }

    fn import(&self, input: ImportInput<'_>, context: ImportContext) -> Result<Imported, String> {
        read::import(input, context)
    }
}

impl Exporter for InkMl {
    fn info(&self) -> &'static FormatInfo {
        &INFO
    }

    fn support(&self, content: Content) -> Support {
        match content {
            Content::Shapes | Content::Charts => Support::Convert("als Striche"),
            Content::Handwriting | Content::EndlessPages => Support::Native,
            _ => Support::Unsupported,
        }
    }

    fn export(&self, file: &KritzelFile, options: &ExportOptions) -> Result<Exported, String> {
        write::export(file, options)
    }
}
