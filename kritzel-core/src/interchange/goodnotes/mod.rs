//! Goodnotes (`.goodnotes`): import.
//!
//! The format is undocumented; this reader was written from exported files (schema version 26, 2026), not from
//! Goodnotes code. A `.goodnotes` file is a ZIP archive:
//!
//! | Entry | Content |
//! |---|---|
//! | `index.events.pb` | event log of the document (length-prefixed protobuf records, see below) |
//! | `index.attachments.pb` | attachment file id → `attachments/<id>` |
//! | `notes/<id>` | the elements of one page: per element a header record and a body record |
//! | `attachments/<id>` | PDFs (imported documents and paper templates) and pictures |
//! | `search/…`, `thumbnail.jpg`, `index.search.pb`, `index.notes.pb` | handwriting search, preview (not used) |
//!
//! Events used: `2` background (PDF attachment, page from 1, size), `6` attachment → file, `54` page (background,
//! fractional order key), `56` page deleted, `64` infinite canvas. Later events of an object overwrite earlier
//! fields. A page's element file is named after the page id with the last byte plus one (wrapping, no carry).
//!
//! Element headers carry the id, `3 = 1` for erased elements (they stay in the file) and the drawing order (`9`).
//! Bodies: `7` stroke, `1` picture, `21` text box, `9` fill of a shape (names the shape), `20` comment.
//! Stroke geometry is a `tpl` container compressed with Apple's LZ4 (`bv41`), see [`wire`]. Coordinates are in
//! Goodnotes units of 1/132 inch ([`read::PT_PER_UNIT`]), the origin top left.
//!
//! | Goodnotes | Kritzel |
//! |---|---|
//! | page with PDF background (also paper templates, which are PDFs) | PDF page; one PDF is stored once |
//! | infinite canvas | endless page, content moved near the origin |
//! | pen with varying width (quadratic segments with widths) | fountain pen or ballpoint, per-point widths |
//! | pen with one width, highlighter | ballpoint, highlighter |
//! | shape: line / polyline, rectangle, ellipse, with fill | shape `LINE` / `POLY`, `RECT`, `ELLIPSE`, fill color |
//! | shape: arc | stroke |
//! | picture | picture |
//! | text box | text box (size, color, width; not the font) |
//! | comment, page colors of templates | not yet (listed in the import summary) |

mod read;
#[cfg(test)]
mod tests;
mod wire;

use super::format::{Confidence, FormatInfo, ImportContext, ImportInput, Imported, Importer};

pub use read::PT_PER_UNIT;

pub struct Goodnotes;
pub static GOODNOTES: Goodnotes = Goodnotes;

static INFO: FormatInfo = FormatInfo {
    id: "goodnotes",
    name: "Goodnotes",
    extensions: &["goodnotes"],
    hint: "Goodnotes-Notizbücher (.goodnotes) mit PDF, Handschrift, Formen, Bildern und Text; auch ganze Ordner",
};

impl Importer for Goodnotes {
    fn info(&self) -> &'static FormatInfo {
        &INFO
    }

    fn sniff(&self, name: &str, bytes: &[u8]) -> Confidence {
        let named = INFO.matches_name(name);
        if !bytes.starts_with(b"PK\x03\x04") {
            return if named {
                Confidence::Extension
            } else {
                Confidence::No
            };
        }
        // The first entries are the small index files; the central directory at the end lists all names.
        let marker = |part: &[u8]| part.windows(15).any(|w| w == b"index.events.pb");
        let head = &bytes[..bytes.len().min(64 << 10)];
        let tail = &bytes[bytes.len().saturating_sub(256 << 10)..];
        if marker(head) || marker(tail) {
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
