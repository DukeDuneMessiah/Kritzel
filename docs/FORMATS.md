# Import and export of other apps' formats

Kritzel reads and writes other note apps' files through one small framework in the core,
`kritzel-core/src/interchange/`. Each format lives in its own module and is registered with one line. The archive, the
data model and the UI stay unchanged: a new format appears automatically in every import menu, in the file picker, and in
the "Exportieren als …" (export as) dialog.

## Status

| Format | Extension | Import | Export | Module | Cargo feature |
|---|---|---|---|---|---|
| Xournal++ / Xournal | `.xopp`, `.xoj` | yes | yes (`.xopp`) | `interchange/xournal/` | `xournal` |
| Excalidraw, Obsidian Excalidraw | `.excalidraw`, `.excalidraw.md`, `.excalidraw.json` | yes | yes (`.excalidraw`) | `interchange/excalidraw/` | `excalidraw` |
| SVG | `.svg` | no | yes, one file per page | `interchange/svg/` | `svg` |
| InkML (W3C) | `.inkml` | yes | yes | `interchange/inkml/` | `inkml` |
| PNG | `.png` | no | yes, one picture per page, drawn by the app as on screen (not in the browser) | `kritzel-desktop`: `pdf_export.rs` (`png`), listed by `export_as_dialog.rs` | – |
| Goodnotes | `.goodnotes`, folders | yes: PDF pages and paper templates, pen and highlighter ink with widths, shapes with fill, pictures, text boxes, infinite boards as endless pages, page order and deleted/erased content; whole folder trees in the OneNote dialog (`folder_import.rs`, `Kind::Goodnotes`). Not yet: comments, template colors | no | `interchange/notebook_archive/` (format notes in `mod.rs`) | `goodnotes` |
| PDF, incl. editable exports of Goodnotes, Firefox, Edge, Acrobat | `.pdf`, folders | yes ("PDF öffnen": handwriting from `/Ink` annotations, notes as comments, `/FreeText` as editable text boxes); whole folder trees via "PDF-Ordner importieren" (`folder_import.rs`, `Kind::Pdf`) | own dialog "Als PDF exportieren" (`pdf_export`) | `interchange/pdf.rs` (adapter around `assets::pdf_notebook`) | `pdf` |
| OneNote | `.one`, `.onetoc2`, folders | yes, own dialog (`folder_import.rs`) | no | `sectioned_notebook/` | `onenote` |

### Planned

Ordered by priority. Proprietary formats are only built once real sample files are available. Samples stay local and
are never committed; tests use small files we make ourselves.

| Format | Extension | Direction | Notes |
|---|---|---|---|
| Rnote | `.rnote` | import | gzip JSON whose schema changes between versions; check the version |
| Saber | `.sbn2`, `.sbn` | import | open-source notes app (Android, Linux); BSON/JSON, assets in sidecar files |
| Supernote, Notability | `.note` | import | both use `.note`; told apart by content (Supernote: `noteSN_FILE_VER_`, Notability: ZIP with `Session.plist`) |
| reMarkable, OpenBoard, tldraw | `.rmdoc`, `.ubz`, `.tldr` | import | later |
| SVG | `.svg` | import | e.g. the page-by-page SVG export of Xournal++; vector paths as strokes/shapes |

The import menus list Rnote, Saber, Supernote, Notability and reMarkable greyed out ("Kommt bald"; `PLANNED` in
`kritzel-desktop/src/library.rs`).

## Adding a format

1. **Create a module** `kritzel-core/src/interchange/<format>/` (or a single `<format>.rs`). Put a mapping table in the
   module comment (see `xournal/mod.rs`): which foreign element becomes what in Kritzel, and what is lost.
2. **Describe it** with a `static FormatInfo` (stable `id`, proper `name`, lowercase `extensions` with the written one
   first, German `hint`).
3. **Implement `Importer`** (`interchange/format.rs`):
   - `sniff(name, bytes)` returns a `Confidence`. Check magic bytes, not just the extension, so detection works for
     dropped or renamed files and for formats that share an extension.
   - `import(input, context)` builds the notebook only through `builder::NotebookBuilder`: `paper_page`,
     `endless_page`, `pdf_source` + `pdf_page`, `stroke` (give per-point widths; the builder picks the Kritzel pen and
     pressure), `text`, `image`, and `element` for anything else. Report conversions and losses with
     `builder.report().note(…)` (German, one complete sentence).
   - Files referenced from outside the file (background PDFs, images) come through `input.companions`. The browser and
     the tablet return `None`, so report what is missing instead of failing.
4. **Implement `Exporter`** if the format can be written:
   - `support(content)` says for each `Content` kind whether the format keeps it (`Native`), can convert it
     (`Convert("als …")`) or cannot hold it (`Unsupported`); `Content::Handwriting` is always `Native`. The export
     dialog lists every kind on the chosen pages with a switch (off = `Handling::Drop`, also for native kinds), shows
     what a kind is converted into, and marks what the format cannot hold.
   - Several files (one per page, companions) go into `Exported::files`; `ExportedFile::name_for` names them after
     the file the user chose (`-2` before the extension for pages, `.bg.pdf` appended for companions).
   - `export` calls `flatten::flatten`, which applies those choices once for all formats (shapes → strokes, charts →
     strokes, endless pages → pages per print frame, …), and writes the `FlatNotebook`. Extra files (e.g. a
     background PDF) go into `Exported::files` with a suffix; the UI writes them next to the main file.
5. **Register it** in `interchange/mod.rs` (`importers()` / `exporters()`) behind a feature in `kritzel-core/Cargo.toml`,
   and enable the feature in `kritzel-desktop/Cargo.toml`. If it was in the greyed-out list `PLANNED`
   (`kritzel-desktop/src/library.rs`), remove it there. If the format usually comes as whole folder trees (as Goodnotes
   exports do), add a `Kind` to the folder dialog (`kritzel-desktop/src/folder_import.rs`): file type, texts and the
   importer id are all it needs.
6. **Test it** in `<format>/tests.rs`: a small synthetic sample, import, the export → import round trip, `sniff`. Add an
   example under `claude/beispiele/` (generator as an `#[ignore]` test).
7. **Translate** every new German string (hint, notes, errors) in `kritzel-desktop/i18n/en.tsv`.

Rules:

- **Licences:** implement from public format descriptions and from observing files. Do not port code from GPL projects
  (Xournal++, Rnote, Saber are GPL). A dependency is fine if its licence fits (as with `onenote_parser`, MPL-2.0).
- **Speed:** import and export always run in a background job (`host::spawn_job`), never on the UI thread, and never
  touch the pen path.
- **Limits:** decompress with a cap (`units::gunzip`, `units::MAX_INFLATED`) and never trust sizes from the file.

## Xournal++ (`.xopp`, `.xoj`)

Gzip-compressed XML (sometimes uncompressed, or a ZIP container in recent versions), in page points like Kritzel.

| Xournal++ | Kritzel import | Kritzel export |
|---|---|---|
| page size | paper page of the same size | page size; endless pages: one page per print frame, otherwise one around the content (36 pt margin) |
| background `solid`, style plain / lined, ruled / graph / dotted / isodotted, isograph / staves | BLANK / LINED / GRID / DOTS / ISOMETRIC / MUSIC with paper color | the closest style; Cornell, legal, checklist, handwriting lines → lined; squared, mm paper → graph; guitar tab → staves |
| background `pdf` (`domain="attach"`: `<file>.xopp.bg.pdf`; `absolute`: path, then the name beside the file) | PDF page as background, the PDF embedded once | `domain="attach"`, the PDF written as `<file>.xopp.bg.pdf`. Xournal++ holds one PDF per file; pages of other PDFs get no background |
| background `pixmap` (also `clone`) | locked picture covering the page | – |
| layers | flattened in order | one layer |
| stroke `pen` with widths (nominal, then one per point but the last) | ballpoint (uniform) or fountain pen whose pressure reproduces the widths | per-point widths from the pen's width curve |
| stroke `highlighter` (alpha `7f`) | highlighter | `highlighter` with alpha `7f` |
| stroke `eraser` (old Xournal whiteout) | white stroke | – |
| `fill` on strokes | outline only (noted for strokes that enclose an area; Xournal++ sets `fill` on every highlighter, a straight highlighter line is not reported) | – |
| text | text box (size, color; font name dropped) | plain text, `Sans`; formatting dropped or the box left out, as chosen |
| image, teximage | picture (LaTeX stays a picture) | image; rotation dropped (noted) |
| – | – | shapes and charts as strokes, comments as a text box `[n] text`, linked tables as their picture — or left out, as chosen |

Background PDFs are found under the stored path, then by their name beside the `.xopp` (like Xournal++). Files moved
between machines often keep a relative path that no longer exists: then the pages arrive without background and the
summary asks to put the PDF beside the file. Xournal++'s own PDF export is flattened (cairo, no annotations): imported as
a PDF it shows everything, but nothing is editable; import the `.xopp`.

## Goodnotes (`.goodnotes`)

Undocumented ZIP with protobuf records, read from real exports (schema 26, 2026); the format notes are in
`kritzel-core/src/interchange/notebook_archive/mod.rs`. Coordinates are in units of 1/132 inch (points × 11/6).

| Goodnotes | Kritzel |
|---|---|
| page with PDF background (imported documents, also the paper templates, which are PDFs) | PDF page; one PDF is stored once |
| page order (fractional keys), deleted pages, erased elements (they stay in the file) | order kept, deleted and erased left out |
| infinite canvas | endless page, content moved near the origin |
| pen with varying width (quadratic segments with widths) | fountain pen or ballpoint, per-point widths |
| pen with one width, highlighter | ballpoint, highlighter |
| shape: line / polyline, rectangle, ellipse, and its fill (a separate record naming the shape) | shape `LINE` / `POLY`, `RECT`, `ELLIPSE` with fill color |
| shape: arc | stroke |
| picture | picture |
| text box | text box (size, color, width; not the font) |
| comment (with author), elbow connector, template colors, math conversion | not yet (listed in the import summary) |

Whole folders: "Goodnotes importieren" opens the folder dialog (`Kind::Goodnotes`); a Goodnotes folder export keeps its
structure, Goodnotes' PDF copies in the same folders are left alone.

## PDF (`.pdf`)

"PDF öffnen" (and "PDF-Ordner importieren" for folder trees) turns a PDF into a notebook with its pages as background
(`assets::pdf_notebook`). Annotations that Kritzel can edit leave the background PDF in an appended update, so nothing
is drawn twice:

| PDF annotation | Kritzel |
|---|---|
| `/Ink` (Goodnotes, Acrobat, PDFium, Firefox, Edge) | stroke; highlighter if transparent (`/CA` below 0.9 on the annotation or in its appearance), named `/IT /InkHighlight` (pdf.js, Edge) or drawn with `/BM /Multiply` (Firefox draws it opaque) |
| `/FreeText` (Goodnotes text box, Firefox, Edge typewriter) | text box at its place with box width, color and size; the size comes from the appearance as drawn (Goodnotes writes its own units into `/DA`), otherwise from `/DA`; rich text (`/RC`) as plain text |
| `/Text` note, markup with `/Contents`, replies (`/IRT`), popups | comment (replies appended), anchored to the marked text |
| markup without a note, `/Stamp` (Goodnotes pictures and connector arrows), links | stay in the background as drawn |
| one page far larger than A3 without a paper format (Goodnotes *Infinite Space*) | endless notebook with the page as locked background |

Files edited in several programs (Firefox, then Edge on top) arrive with all annotations of every program.

## Open items

- **Goodnotes:** comments (body `20`, with author), elbow connectors (body `22`; in PDF exports a stamp), handwriting
  converted to text (body `11`), template page colors (page field `17`), the text box font.
- **PDF:** pictures and connector arrows in stamps stay part of the background (not editable); text box fonts and rich
  text formatting are not kept.
- **Xournal++:** fills of shapes that enclose an area. (Since 2026-12-12 a missing background PDF can be chosen right
  after importing a single file: the dialog "Hintergrund-PDF fehlt" runs the import again with it; `Report::missing`.
  With several files at once only the notice remains.)
- **Folder dialog:** only on the PC (tablet and browser have no folder picker); comments are not counted in the summary.
- **New formats:** see "Planned" above.

## Excalidraw (`.excalidraw`, Obsidian `.excalidraw.md`)

JSON scene on one unbounded canvas in CSS pixels; one scene pixel becomes one page point. Obsidian notes keep the scene
in a "```compressed-json" block (LZ-String, `excalidraw/lz.rs`) or a plain "```json" block.

| Excalidraw | Kritzel import | Kritzel export |
|---|---|---|
| scene | one endless page; `viewBackgroundColor` → paper color, grid on → grid paper | paper pages one below the other, each a frame "Seite n" with a locked sheet in its paper color (marked in `customData`, so a re-import skips it); an endless page keeps its coordinates |
| `freedraw` with `pressures` | stroke; width `strokeWidth · 4.25 · (0.4 + 1.2 · pressure)`, like Excalidraw's outline | `freedraw` with pressures from the widths; highlighter as a translucent stroke |
| `rectangle`, `diamond` (`roundness`, `angle`) | rectangle / diamond with round corners; turned: polygon | `rectangle` / `diamond` |
| `ellipse` (`angle`) | ellipse, also turned | `ellipse` with `angle` |
| `line` (closed or `polygon`, rounded) | line, smooth curve or filled polygon | `line`; polygons closed and filled |
| `arrow` (heads, rounded, elbowed) | arrow, double arrow or curved arrow; a bent arrow with two heads keeps only the end head (noted) | `arrow` |
| colors, `opacity`, `strokeWidth`, `strokeStyle`, `backgroundColor` | color with alpha, width, dashed/dotted, fill; hatching becomes a solid fill and the sketchy look is drawn smooth (noted) | the same, `roughness` 0 |
| `text` (`fontFamily`, `textAlign`, fixed width, bound in a shape) | text box with hand / mono / sans font, alignment and width; rotation dropped (noted) | `text`; formatting inside the box becomes plain text, as chosen |
| `image` (`files` data URL, `angle`) | picture, turned; mirroring dropped (noted) | `image` + `files` entry |
| `frame`, `magicframe` | print frames of the endless page | print frames of an endless page |
| `embeddable`, `iframe` | skipped (noted) | – |
| – | – | stars, arcs and math shapes as lines; comments as text; charts as strokes; PDF pages and linked tables as pictures; lines of paper templates dropped — each converted or left out, as chosen |

## SVG (`.svg`)

One file per page: the first under the chosen name, the others `<name>-2.svg`, … Sizes in `pt`, so the page prints at
its real size.

| Kritzel | SVG |
|---|---|
| paper page | page size, the paper color as a rectangle, the template's lines and dots (`paper::pattern`, also the older lined, grid and dot paper) |
| endless page | one file per print frame, or one around the content (36 pt margin) |
| stroke | `path`s with round caps; pressure as sections of equal width along the smoothed center line, like the vector PDF |
| highlighter, shapes | translucent paths; shape outlines with fill and dashes; math symbols as filled areas |
| text box | one `text` per laid-out fragment (`text::layout_text`): font, size, bold, italic, color, highlight, underline, strike-through, background, border. Fonts by name (Inter, Noto Serif, Caveat) with generic fallbacks |
| picture, linked table | `image` with a data URL, turned |
| PDF page, comment, chart | picture of the page; numbered text box; strokes — or left out, as chosen |

## InkML (`.inkml`)

The W3C handwriting format: traces with channels, brushes, groups; no pages, text or pictures.

| InkML | Kritzel import | Kritzel export |
|---|---|---|
| `trace` with X, Y and force F | stroke; force scales the brush width per point | X, Y in mm and F = width / brush width |
| values `!`, `'`, `"` (explicit, first and second differences, per channel until changed), numbers separated by signs | decoded | explicit values |
| channel units mm, cm, in, pt, pc, px, himetric | converted; without units: points | mm |
| `brush`: width, color, `transparency` (0–1 or Windows 0–255), `rasterOp` maskPen or `tip` rectangle | width, color, alpha, highlighter | the same |
| `traceGroup` with the annotation `kritzel:page` (`w h`) | paper page of that size | one group per page |
| other traces | one endless page | endless pages as groups without size |
| – | – | shapes and charts as strokes; text boxes, pictures, PDF pages, templates and comments cannot be stored (shown in the dialog and noted) |

## PNG (`.png`)

Not a core exporter: the app draws each page with its own renderer (`pdf_export::PdfExport` with `png`), exactly as
on screen, at 100, 200 or 300 dpi, and writes `<name>.png`, `<name>-2.png`, … The browser has no off-screen rendering
yet and does not offer PNG; the tablet saves only the first page (the system grants one file).

