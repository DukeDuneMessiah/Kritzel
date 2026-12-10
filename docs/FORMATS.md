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
| PDF, incl. editable Goodnotes PDF export | `.pdf` | yes (handwriting from `/Ink` annotations, notes as comments) | own dialog "Als PDF exportieren" (`pdf_export`) | `interchange/pdf.rs` (adapter around `assets::pdf_notebook`) | `pdf` |
| OneNote | `.one`, `.onetoc2`, folders | yes, own dialog (`onenote_import.rs`) | no | `onenote/` | `onenote` |

### Planned

Ordered by priority. Proprietary formats are only built once real sample files are available. Samples stay local and
are never committed; tests use small files we make ourselves.

| Format | Extension | Direction | Notes |
|---|---|---|---|
| SVG, PNG | `.svg`, `.png` | export | per page, vector or image |
| InkML (W3C) | `.inkml` | import and export | neutral handwriting format |
| Rnote | `.rnote` | import | gzip JSON whose schema changes between versions; check the version |
| Saber | `.sbn2`, `.sbn` | import | open-source notes app (Android, Linux); BSON/JSON, assets in sidecar files |
| Goodnotes | `.goodnotes` | import | ZIP with protobuf records and LZ4-compressed points, undocumented |
| Supernote, Notability | `.note` | import | both use `.note`; told apart by content (Supernote: `noteSN_FILE_VER_`, Notability: ZIP with `Session.plist`) |
| reMarkable, OpenBoard, tldraw | `.rmdoc`, `.ubz`, `.tldr` | import | later |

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
     (`Convert("als …")`) or cannot hold it (`Unsupported`). The export dialog shows the non-native kinds and the user
     chooses "Umwandeln" (convert) or "Weglassen" (leave out).
   - `export` calls `flatten::flatten`, which applies those choices once for all formats (shapes → strokes, charts →
     strokes, endless pages → pages per print frame, …), and writes the `FlatNotebook`. Extra files (e.g. a
     background PDF) go into `Exported::files` with a suffix; the UI writes them next to the main file.
5. **Register it** in `interchange/mod.rs` (`importers()` / `exporters()`) behind a feature in `kritzel-core/Cargo.toml`,
   and enable the feature in `kritzel-desktop/Cargo.toml`.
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
| `fill` on strokes | outline only (noted) | – |
| text | text box (size, color; font name dropped) | plain text, `Sans`; formatting dropped or the box left out, as chosen |
| image, teximage | picture (LaTeX stays a picture) | image; rotation dropped (noted) |
| – | – | shapes and charts as strokes, comments as a text box `[n] text`, linked tables as their picture — or left out, as chosen |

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
