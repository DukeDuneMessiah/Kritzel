//! Xournal++ (`.xopp`) and Xournal (`.xoj`): import and export.
//!
//! Both are XML, usually gzip-compressed; recent Xournal++ versions can also write a ZIP container with the XML and
//! attachments (the background PDF) inside. Units are page points (1/72 inch, y down), the same as Kritzel's.
//! The format was implemented from files and the public documentation, not from Xournal++'s (GPL) code.
//!
//! | Xournal++ | Kritzel |
//! |---|---|
//! | `page` `width`/`height` | paper page of the same size |
//! | `background type="solid"` `style` plain/lined/ruled/graph/dotted/isodotted/isograph/staves | template BLANK/LINED/LINED/GRID/DOTS/ISOMETRIC/ISOMETRIC/MUSIC, paper color |
//! | `background type="pdf"` | PDF page as background (`src`/`idx`), the PDF embedded in the notebook |
//! | `background type="pixmap"` | locked picture covering the page |
//! | `layer` | flattened in order (Kritzel has no layers) |
//! | `stroke tool="pen"` with per-point widths | ballpoint (uniform) or fountain pen (pressure) |
//! | `stroke tool="highlighter"` | highlighter |
//! | `stroke tool="eraser"` (old Xournal whiteout) | white stroke |
//! | `text` | text box (font size, color; the font name is not kept) |
//! | `image`, `teximage` | picture (LaTeX stays a picture) |
//!
//! Export writes the same elements back. A PDF background goes next to the file as `<name>.xopp.bg.pdf`
//! (`domain="attach"`), as Xournal++ does itself. Xournal++ holds only one background PDF per file.

mod read;
#[cfg(test)]
mod tests;
mod write;

use super::format::{
    Confidence, Content, ExportOptions, Exported, Exporter, FormatInfo, ImportContext, ImportInput,
    Imported, Importer, Support,
};
use crate::KritzelFile;

pub struct Xournal;
pub static XOURNAL: Xournal = Xournal;

static INFO: FormatInfo = FormatInfo {
    id: "xournalpp",
    name: "Xournal++",
    extensions: &["xopp", "xoj"],
    hint: "Xournal++- und Xournal-Dateien (.xopp, .xoj) mit PDF-Hintergrund, Handschrift, Text und Bildern",
};

/// Suffix of the background PDF written next to an exported file (`Heft.xopp` → `Heft.xopp.bg.pdf`).
pub const BG_SUFFIX: &str = ".bg.pdf";

impl Importer for Xournal {
    fn info(&self) -> &'static FormatInfo {
        &INFO
    }

    fn sniff(&self, name: &str, bytes: &[u8]) -> Confidence {
        let named = INFO.matches_name(name);
        let head = &bytes[..bytes.len().min(512)];
        let xml = head.starts_with(b"<?xml") || head.starts_with(b"<xournal");
        let tagged = xml && head.windows(8).any(|w| w == b"<xournal");
        let container = super::units::is_gzip(bytes) || bytes.starts_with(b"PK\x03\x04") || xml;
        if tagged || (named && container) {
            Confidence::Content
        } else if named {
            Confidence::Extension
        } else {
            Confidence::No
        }
    }

    fn import(&self, input: ImportInput<'_>, context: ImportContext) -> Result<Imported, String> {
        read::import(input, context)
    }
}

impl Exporter for Xournal {
    fn info(&self) -> &'static FormatInfo {
        &INFO
    }

    fn support(&self, content: Content) -> Support {
        match content {
            Content::Handwriting | Content::Texts | Content::Images | Content::PdfBackgrounds => {
                Support::Native
            }
            Content::Shapes => Support::Convert("als Striche"),
            Content::TextFormatting => Support::Convert("als einfacher Text"),
            Content::Comments => Support::Convert("als Textfeld mit Nummer"),
            Content::Charts => Support::Convert("als Striche"),
            Content::LinkedTables => Support::Convert("als Bild"),
            Content::PaperTemplates => Support::Convert("als ähnliche Xournal++-Vorlage"),
            Content::EndlessPages => {
                Support::Convert("als Seiten pro Druckrahmen bzw. um den Inhalt")
            }
        }
    }

    fn export(&self, file: &KritzelFile, options: &ExportOptions) -> Result<Exported, String> {
        write::export(file, options)
    }
}
