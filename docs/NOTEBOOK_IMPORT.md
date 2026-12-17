# OneNote import

As of 2026-11-16. OneNote sections (`.one`) and whole notebooks become Kritzel notebooks whose contents are editable as if drawn
in Kritzel. The goal is that the notebook looks like the page in OneNote.

## Usage

Library "Neu" › "Andere Dateitypen importieren" › **OneNote importieren** (import OneNote; classic and tablet menu), in the
OneNote view in the header bar menu. The dialog (`kritzel-desktop/src/folder_import.rs`) is shared with "Goodnotes importieren"
and "PDF-Ordner importieren" (`Kind`: the file type, texts and converter differ, the steps are the same, see
[FORMATS.md](FORMATS.md)). It guides through two steps:

1. **What to import?** "Abschnitte wählen" (choose sections; `.one`, also `Notizbuch öffnen.onetoc2` = whole folder) or "Ganzen
   Ordner wählen" (choose whole folder). Files and folders can also be dragged into the library or the open dialog. The list
   shows, per folder, all sections including section groups (subfolders) with size and check mark. The OneNote recycle bin
   (`OneNote_RecycleBin`) is deselected and only appears with its own check mark.
2. **Where to?** First the **subject** (all linked subjects and the previous Kritzel folder, not just the open one), then the
   location:
   - **Into the subject's Kritzel library** (`<subject> _Kritzel`, default): the notebooks appear in the library and tabs. Folders
     here are Kritzel folders (field `folder` in the notebook), all files lie flat in `00_Kritzel`.
   - **As files into a folder** (PC only; the suggestion is the subject folder, "Ändern …" (change) chooses another): real
     subfolders on disk, visible in the file explorer and under "Daneben öffnen › Dateien" (open alongside › files), not in the
     library.
   Optionally plus a new subfolder. "Ordnerstruktur übernehmen" (keep folder structure, default): the chosen notebook folder and
   its section groups become folders; if it has the same name as the subject or the target folder, no duplicate folder is
   created. Otherwise all notebooks land directly in the target. A preview names the target and subfolder. After an import into
   another subject, "Zu ‹Fach› wechseln" (switch to ‹subject›) goes there; after a file import, "Im Explorer zeigen" (show in
   explorer) opens the folder.

The import runs on its own thread with progress (section, PDF pages) and can be stopped; finished notebooks remain. Afterwards
the dialog lists every notebook with its contents (tapping opens it) and what did not work. The OneNote files are never changed.

## Reading

Reading is done by the library [`onenote_parser`](https://github.com/msiemens/onenote.rs) 2.1 (MPL-2.0, only as a dependency, no
copied code). It reads the desktop format of OneNote 2016/365 ([MS-ONESTORE] 2.3, file header `{109ADD3F-…}`) and files from
OneDrive (FSSHTTP). `kritzel-core/src/sectioned_notebook/read.rs` (feature `onenote`) translates into a small intermediate model,
`kritzel-core/src/sectioned_notebook/mod.rs` builds the notebook from it. That way all rules can be tested without a real `.one` file
(`onenote::sample_page`).

## Implementation

Each OneNote section becomes one Kritzel notebook with the section's name. Its pages stay in source order as separate
blank-paper infinite canvases in OneNote mode (`endlessCanvasMode: oneNote`), with their original titles and subpage
indentation. PDF printouts remain on the canvas where OneNote placed them.

In Ribbon view, select **Settings › Appearance › Notebook navigation › Sections and pages** to replace the horizontal
notebook tabs with the section tree and page list alongside the editor. The sidebar icon next to the library picker
shows or hides both lists. An imported notebook's folder is the top-level group, nested section groups are subfolders,
and each section is a Kritzel file. The page list can open, add, rename, reorder and delete pages. Importing again creates
new Kritzel files alongside existing imports.

| OneNote | Kritzel |
|---|---|
| Positions in half inches | × 36 = page points |
| Ink (0.01 mm, relative to the ink container, nested groups add up) | stroke `BALLPOINT`, color from COLORREF (BGR), width × 72/2540 pt, pressure 0.5 (OneNote stores none) |
| Highlighter (rectangular tip or translucent) | `HIGHLIGHTER` |
| Frames and lines with few corner points (rectangle = 5 points) | straight intermediate points every ≤ 2 pt: Kritzel lays arcs through the point midpoints; without filling, the rectangle would become an oval |
| PDF printout (`<name>_<n>.pdf`, page number n) | image with `src`/`idx` pointing to the embedded original PDF under `sources/`, sharply redrawn (2000 px, up to 6 threads, one core stays free); without a PDF OneNote's 96 dpi image. Background printouts locked (`lk`) |
| Image (PNG/JPEG) | image at its **displayed** size (`LayoutMax…`, after shrinking in OneNote), not the original size |
| Text box (outline) | formatted text box (`rt`): bold, italic, underlined, strikethrough, color, size (half points / 2), highlight, lists (bullets, numbers, levels), width of the outline |
| Web link | `href` (only http/https/mailto) |
| Page title, date, time | text boxes at OneNote's default position (36/12 pt, date 30 pt lower, date and time on one line) |
| Embedded Excel table (`.xlsx`, `.csv`) | linked table with an embedded copy; charts of the workbook (`xl/charts`, type and references) as a Kritzel chart to the right. Excel's EMF preview is dropped |
| OneNote table | linked CSV table |
| Attachment | file under `attachments/` (the original PDF of printouts under `sources/`), on the page a text box "Anhang: …" (attachment) with `att` |

## Limits (as of 2026-11-16)

- Links to files or other OneNote pages (`file:`, `onenote:`) stay text; the summary counts them.
- EMF/WMF/GIF/BMP/TIFF images are not taken over (reported). Apart from Excel's preview they did not occur in the test data.
- Math formulas (OneNote equations) come in as their text, tags without an icon, audio/video only as attachments.
- Attachments cannot be opened in Kritzel yet (they are stored in the notebook).
- Kritzel's chart is not Excel's chart: same data and type, its own axes and design.
- Thin OneNote pens (0.25 mm) look lighter in Kritzel at small zoom than in OneNote, because Kritzel does not widen lines below
  one pixel.
- Browser: only single `.one` files, no folder; the import runs in the foreground there. New Android app: no folder choice.
- Password-protected sections are reported by the dialog as unreadable.

## Testing

```bash
cargo test -p kritzel-core --features onenote --lib onenote            # rules (synthetic page)
cargo test -p kritzel-desktop --lib folder_import                       # dialog, folder choice
KRITZEL_ONENOTE_DIR=<folder> cargo test -p kritzel-core --release --features onenote,pdf --test section_import_real -- --ignored --nocapture
KRITZEL_ONENOTE_FILE=<section.one> cargo test -p kritzel-desktop --release --lib onenote_real_import -- --ignored
KRITZEL_QA_NOTEBOOK=<notebook> KRITZEL_QA_ZOOM=3 KRITZEL_QA_AT=x,y cargo test -p kritzel-desktop --release --lib onenote_snapshot -- --ignored
```

Checked on 2026-11-16 with a real notebook (11 sections, 358 MB, desktop format): 2653 strokes, 378 PDF pages, 10 images, text,
an Excel table with a scatter chart, all sections readable, 21 s for everything (sharp PDF pages, 6 threads). Headless renderings
compared against screenshots from OneNote (position, frames, handwriting at 300 %).
