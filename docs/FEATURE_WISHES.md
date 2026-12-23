# Requested features and how they fit into Kritzel

As of 2026-11-05. Feature request package, compared with the existing project.

## Binding order

Refinement of 2026-11-05: **first make the input/rendering pipeline faster, then improve the model.** Investigate Windows and
Linux; do not assume an unproven higher OneNote scan rate or a precautionary driver fork. (Deep dive and the open output
separation are described in the latency reports of 2026-11-05/06, kept locally and not published.)

Recorded as binding for the later prediction: a real time-based 3–5 second window with short contacts, stroke duration/length,
pauses and context changes. Current user observation roughly 60 ms for lines versus 20–30 ms for writing; determine again after
pipeline improvements. Very fast movement, turns and deceleration should limit the look-ahead. Flickering, tip snap-backs and
overshoot remain separate acceptance criteria.

1. **Now: investigate and improve drawing speed, prediction and a calm stroke tip.**
   This is the explicitly prioritized work on the shared drawing core.
2. **Complete the remaining features** in the shared Rust core and UI ([ARCHITECTURE.md](../ARCHITECTURE.md)).
3. Then complete the additional features of this package.
4. Only then evolve the appearance, with OneNote as inspiration. **Not a 1:1 OneNote clone.**

The current Kritzel UI remains the template during the migration. The "very high" priorities in the supplied package describe
wishes within the project as planned at the time; they do not override this order. Domain logic goes into Rust, bindings stay
thin. Reuse existing models/history.

## Full scope and mapping

The IDs F01–F18, origin A/V/N/E/O, detailed rules and 16 acceptance cases were defined in the original feature package (kept
locally, not published). This table maps **every area** to an existing part of Kritzel; it does not replace any detailed
requirement. "Present" means the code read or the documented partial state, not a complete device acceptance.

| ID | Wish and relevant refinement | Existing basis / responsibility | Remaining work / phase |
|---|---|---|---|
| F01 | Notebook tabs; safe switching, contents and save operations preserved | Desktop `main.rs`, `library.rs`, `editor_split.rs`; Android `EditorScreen` | Align tab lifecycle, reopening/view and many tabs; existing navigation first as parity |
| F02 | Compact shared top bar; pens on the left; no necessary horizontal pen scroll bar, no detached groups | Android `EditorToolbar.kt`, desktop `editor.rs`, references R02/R04–R11 | Existing Android bars complete first; new compact design only after the features, check small windows/touch and menu overlap |
| F03 | Profiles with stable identity, color/type in the icon; add/duplicate/remove/order; persistence, import/export | Android `AppSettings.kt`, favorites/`PenBar`; desktop `settings_ui.rs`; core `settings.rs` | Android favorite/set rules first; additional profile properties/import centrally in Rust. Reuse the property UI, no duplicated large dialog |
| F04 | A profile switches matching styles for subsequent ink, shapes and texts together | Desktop `editor_tools.rs`, shared settings; old companion style adapters as behavior source | Separate the complete style switch matrix and profiles/object editing; old objects unchanged; marker opacity must not stick to the next pen |
| F05 | Direct pressure-sensitive ink, low latency, smoothing without strong lag, large documents | Core `predict.rs`, `stroke_tools.rs`, desktop `pen.rs`, `ink.rs`, `render.rs`; Android `ink/InkPageView.kt` | **Now** analyze/measure; compare raw data, smoothing, prediction and presentation separately; physical acceptance open |
| F06 | Small colored dot on hover, size matching width/zoom, other tool cursors matching | Desktop cursor in the editor; companion `integration/pen-cursor.ts` as reference | Check contrast/switching off, pressure/zoom and real hover; must not get its own delayed tracking |
| F07 | Draw and hold with the normal pen, preview before lift, editable shape, one undo | **Android already has** `holdRunnable`, `trySnapShape`, `trySnapPolyline`, `ShapeRecognizer`, `ShapeAssist` | Existing rules **parity first**, do not postpone. Configurable hold time (short/normal/long, 2026-11-23) and a progress ring are done; tolerance, arrow coverage and more recognition afterwards. Angle magnet: lines snap in 45° steps with hysteresis, also while dragging a held shape; "Einrasten" off frees all angles. After a held stroke became a shape a "Handschrift behalten" chip restores the ink for 4 s. An immediate lift stays ink; check timer/cancel/negative writing |
| F08 | Typed text in handwriting style, stays editable/copyable/searchable | Desktop `editor_media.rs`, core `model.rs`; current text editing | Handwriting font, multi-line texts/characters, persistent style and export after parity. No handwriting recognition needed for it; rich text separately optional |
| F09 | Geometrically editable sketchy shapes; reproducible outline | Core `shapes.rs`, desktop `editor_tools.rs`; Excalidraw as reference | First complete the existing shapes; then persistent style parameters/seed and shared Rust geometry. Zoom/reload must not re-roll the variation |
| F10 | Type-dependent context bar for ink/image/PDF/shape/text/mixed, groups, transforms, crop/lock/z-order | Core `selection.rs`, `clipboard.rs`, desktop `editor_clipboard.rs`; Android `SelectionBar` | Since 2026-11-09 basis in the core (`selection_bar.rs`): one order for every selection, specific buttons per kind (ink, shape, handwriting, text while writing), mixed only common items, common part on the right, two looks. Open: image (crop), PDF, diagram/table into the model, groups/bindings, Android actions cover, stroke style, snippet. Menus do not collide; cut only after a successful copy |
| F11 | Straighten a whole handwriting selection together, conservative angle, preview/cancel/one undo | `ink_alignment.rs`, shared lasso bar and UniFFI | Implemented. An ambiguous selection starts at 0°, manual correction remains available. Device comparison with real handwriting open. |
| F12 | Canvas open to the right/bottom, origin top left, switchable mode/home, visual edge springs | Core `endless.rs`, `print_frames.rs`, shared Rust UI and UniFFI | Single endless notebooks and converting a paper page, camera per notebook, "show content", home and access to negative old content implemented. Output frames with print preview since 2026-11-19 (below). Edge spring and device check open. |
| F13 | Task sheet/PDF clip, freely combine image/text/ink; preserve originals, crop/rotation and sharpness | Core `assets.rs`, `pdf.rs`, `clip.rs`; Android `TaskPicker`, desktop `editor_media.rs` | Existing task/PDF features first; freely placed clips, OS clipboard/drop and a bounded zoom-dependent render cache. Original and annotations separate |
| F14 | Switch grid/paper quickly; light/dark; optional full view | Core settings, desktop `render.rs`, `settings_ui.rs`, `editor_ribbon.rs` | Full view implemented 2026-11-19 (header bar and ribbon hidden, window in full screen, pens float at the top edge). Copilot in the reference image does not justify an AI feature |
| F15 | Reliable open format, links/embedding, exchange, conflicts and file references | `.kritzel` v1, core `archive.rs`, `merge.rs`, `storage.rs`, `sidecar.rs`; architecture §§5–6 | Keep v1, version new attributes/preserve unknown data; links/export according to the existing model. Excalidraw/Obsidian import optional; no vault requirement |
| F16 | Freely positionable contents; "card" not yet clearly defined | Existing `Element` types and library cards | Do not invent a new card/minimap type; specify the special meaning when implementing |
| F17 | Keyboard/touch, palm rules, focus/tab/window switching, consistent undo, load cases | Desktop `pen.rs`, editor/split tests; Android gestures | Throughout: one completion per gesture, old timers/jobs do not change another document; device and error checks remain necessary |
| F18 | Extensible tools, styles and actions; one scene/history/render basis | `kritzel-core` + UniFFI/WASM + shared egui UI, engine planned | Pure rules/contracts in Rust; no second Kotlin/TS geometry. A scripting runtime is not decided by the wish |
| F19 | Linked subject folders, each with its own physical storage location | User feedback 2026-11-06 | Desktop: link and switch storage locations in the library, freely named subfolder per subject. File paths validated and configuration stored persistently. Browser folder access follows with the browser host. |
| F20 | Switchable OneNote view with subject folder choice, notebook tabs, tab groups and one ribbon | User feedback 2026-11-06/07, OneNote reference images | The previous switch is under **Settings → Appearance**. The new window header and the ribbon are planned after the ongoing bug fixes and the porting. |
| F21 | Linked files as editable objects in the endless notebook, XLSX and CSV first | User feedback on linked tables in the subject folder | After the ongoing feature porting. Cell editing writes back into the same source file. Further table formats follow separately; code snippets are not planned (user decision 2026-11-19). |

## F19 and F20 after the user feedback of 2026-11-06

1. **Link storage locations.** A subject like "Mathe" points to a freely chosen folder. Inside it the user sets the name of the
   subfolder for `.kritzel` files, e.g. `00_Kritzel` or `01_Notizen`. Another subject folder can be in a completely different
   place. Existing libraries in `_data` stay accessible. Creating, opening, autosave and trash must use the same assigned storage
   location. Temporarily missing folders stay linked. The app shows the error instead of creating an empty notebook in the wrong
   place.
2. **One title row like in a browser.** The subject folder switcher stays fixed on the left. Next to it are the tabs of the
   chosen storage location, named after their notebook titles, e.g. "Woche 1" and "Woche 2". Users can combine tabs into
   groups. On the desktop the window buttons sit in the same row. When switching, page and camera are restored per notebook.
   The tab identity also includes the storage location.
3. **One ribbon.** Pens and context-dependent functions share the row directly below the tabs. Hand tool, endless page
   navigation and paper page options get unique places and labels. Both views use the same editor commands and the same
   notebook format.
4. **Check window functions.** Accept moving, maximizing, minimizing, closing, snap and scaling separately under Windows and
   Linux/Wayland. In the browser the title row is drawn inside the app.

Order for this pass: finish the current input, endless page and porting work, then F19 first and F20 on top of it. The
interaction reference was a set of OneNote screenshots (kept locally, not published).

**First F20 state of 2026-11-07.** The alternative view uses the same tool and favorite commands. The tabs belong to the active
subject storage location and remain available during the app session. When switching, the active notebook is saved together
with a notebook possibly open alongside. On activation, the tab reads the current file state and restores the remembered page
and camera. Undo history and the parallel view belong to the open editor and are rebuilt on a tab switch.

### F20: decision of 2026-11-07: concept A with pill tabs

In the [clickable prototype](referenzen/Wunschlayout_Mocku_zum_testen/Prototyp_Oberflaeche.html) **concept A** was chosen. The
tabs are shown as **pills**. Concept C with permanently visible pens was the second choice and is not built. Planned features
stay visible but greyed out. Tapping one says what is still missing.

- **Header bar, 40 pt:** on the left the subject with storage locations, library and new notebooks. Next to it the notebooks of
  the storage location as pills, subfolders as tab groups. Then `▾` for the overflow and `+`. On the right the sections
  **Draw, Insert, Page, Learn**.
- **Ribbon, 50 pt:** a line in the tab color runs along the top. On the left always undo, redo, hand, lasso and text. On the
  right always search, second notebook, full view, share and settings. In between, the row shows the chosen section.
- **Pens like in the concept image:** they hang from the top edge. The selected pen slides down. Tapping again opens the
  properties with type, color and width. `+` adds a new pen to the palette, dragging sorts. The arrow next to it switches the set.
- **Narrow windows:** first the rear groups lose their labels. Then pens are shortened, at least three remain, the active one
  always. Then groups move into `⋯`. Below 900 pt the right-hand commands go there too. Below 640 pt the sections become a picker.

**Implemented on 2026-11-07:** `notebook_tabs.rs` for the header, `editor_ribbon.rs` for the ribbon and `pen_art.rs` for the
pens. The paper background per page now comes from the core (`page_template.rs`). Checked headless with click tests on pens,
eraser and sections. Windowless GPU captures are produced by `cargo test -p kritzel-desktop --lib snapshots -- --ignored` into
`target/onenote-qa/`. Open: window buttons in the header bar with its own title bar, tab management (rename, color, move into a
group), pen names, opacity, profile import and export (F03), the full view (F14) and the device check under Windows and Linux.

### F20: arrangement and many tabs (user wish 2026-11-07)

The layout mockups were a template for experimenting, not a requirement (the images are kept locally; the
[clickable prototype](referenzen/Wunschlayout_Mocku_zum_testen/Prototyp_Oberflaeche.html) is published).

- Concept 1: notebook, tabs and menu in one row, tools directly below.
- Concept 2: menu at the top, tools below, notebook and tabs at the bottom directly above the page.
- Overflow like in OneNote, as an option for many tabs:
  - Tabs stand in one row as long as they fit. Behind them follow `▾` and `+`.
  - `▾` opens a list with the last visible tab, all tabs without space and the groups (in the image "Labor" and "Theorie").
  - If a tab is chosen there, for example "New Section 16", it replaces the last visible tab. That way it is always visible
    which tab you are in.

The existing notebook tab bar (`notebook_tabs.rs`) currently scrolls horizontally.

## F21 · Linked tables and files in the endless notebook

- Choose a file like `Mathe/Messdaten.xlsx` from the subject folder and embed it as a freely placeable object on the endless
  surface. The notebook in `Mathe/01 Kritzel/` stores the link, position, size, worksheet and the visible cell range. The file
  can still be opened separately in Excel or another office application.
- Read and edit cells directly on the endless surface. On save, Kritzel writes into the linked original file. Make external
  changes visible on reload. On simultaneous editing, a missing file or expired permission, show the state and keep unsaved
  changes. Moved sources should be reassignable.
- XLSX first. Changes must not lose unrelated sheets, formulas and formatting. Add charts as a later stage and store them in
  the same workbook. CSV should also be directly editable, preserving delimiter, encoding and line endings. Check further open
  table formats like ODS later.
- The Rust core manages the file reference, cell changes and conflict rules. The hosts handle file choice, access and safe
  saving. References within a subject storage location should be resolvable relatively after a joint move. The browser needs
  its own file access with explicit permission.
- Code snippets as linked objects are not built (user decision 2026-11-19); the greyed-out "Code" command was removed from the ribbon.
- **As of 2026-11-08:** core `linked_table::Csv` reads UTF-8 CSV (with BOM, `;`/`,`/tab, line breaks in cells), changes cells
  and writes unchanged lines back byte for byte.
- **As of 2026-11-08, surface (desktop/new browser):** Einfügen › Tabelle (classic: media menu › Tabelle (CSV) verknüpfen)
  chooses a CSV and places it at the insertion mark. On the page it is an image element with a `table` link
  (`linked_table::TableLink`: path, embedded copy `tables/…csv`, width), so that Android and older clients show it as an image.
  Right-click › "Tabelle bearbeiten" (edit table) opens the cell editor (append rows/columns); saving writes back atomically into
  the source via a sibling file, detects files changed in the meantime (reload / overwrite anyway) and keeps the edit if the
  file is locked. "Aus Datei aktualisieren" (update from file) and opening the notebook sync with the source. Without a path
  (browser) the table stays editable in the notebook.
- **XLSX since 2026-11-08:** `linked_table::xlsx::Xlsx` reads a sheet (shared and formatted texts, numbers with decimal comma,
  date and percent formats, 1904 date system) and writes only changed cells into the sheet XML via text replacement. The cell
  style stays; other sheets, formulas, formats, charts and macros are copied unchanged. Formula cells are locked, Excel
  recalculates on open (`fullCalcOnLoad`). The worksheet can be chosen in the editor; the link remembers it.
- **Editing directly on the surface since 2026-11-08 (user correction):** no separate window any more. Tapping/clicking a
  selected table, typing into it with the text tool or right-click › "Tabelle bearbeiten" opens the cell directly on the page
  (`editor_table_inline.rs`, layout from `linked_table::layout`, congruent with the image). Tab/Shift+Tab, Enter and arrows
  switch cells, Enter in the last row and "+" on the right/bottom append rows and columns, Esc or tapping next to it ends. Every
  cell left is written into the source file immediately (with conflict detection); on ending, one undo step is created.
  Einfügen › Tabelle offers "Neue Excel-Tabelle …" and "Neue CSV-Tabelle …" (new Excel/CSV table; location in the notebook
  folder, `xlsx::blank`, `Csv::blank`). Tables are scaled but not rotated or distorted. The list view remains for large tables
  (right-click › "Alle Zeilen in Liste …").
- **Charts from tables since 2026-11-08:** while editing, mark a range (drag over cells, Shift+click or Shift+arrows) and choose
  line, columns, scatter or pie in the bar above the table; without a selection the whole table. Also right-click on a table ›
  "Diagramm aus Tabelle" (chart from table). Read like Excel: the first column is the labels (as numbers for scatter/line with
  numbers), further columns are series, a text row at the top names them. The chart sits to the right of or below the table, is
  redrawn on every table change (core `chart`), can be changed to another type via right-click and scaled, not rotated. Open:
  axis titles, chart title, changing the range afterwards, writing the chart into the Excel workbook.
- **Relative paths since 2026-11-08:** the link additionally stores `rel`, the path relative to the notebook folder
  (`linked_table::relative_path`, `source_candidates`). If the absolute path is gone (other device, storage location moved), the
  host uses the relative one. Example notebook: `claude/beispiele/tabellen-diagramme/`.
  Open: choose a cell range, displayed number formats beyond date/percent, relative paths within the subject storage location,
  editing directly on the surface instead of in the dialog, ODS, Android binding via UniFFI.

## User wishes of 2026-11-19

- **Full view** (F14): ribbon › on the right "Vollansicht". Header bar and ribbon disappear, the window goes full screen; a
  small bar hangs from the top edge with undo/redo, eraser and pens, hand/lasso/text and "Vollansicht beenden" (also Esc).
- **No code snippets**: the greyed-out "Code" command is gone (F21).
- **Comments in the endless notebook**: the margin cards were switched off on endless pages, so comments could only be
  found as small markers. The cards of the comments visible in the window now sit at the right window edge.
- **PDF clip and PDF text in the endless notebook** silently required a selected PDF page and were greyed out otherwise. They
  now use the selected PDF page or the one that covers most of the window.
- **Mouse selects PDF text**: with a pen tool, pressing the mouse on PDF text and dragging selects it like in a PDF viewer;
  next to text the mouse draws. The pen always writes. Setting "Maus markiert PDF-Text" (on by default).
- **Compact menus**: the canvas and object menus are only as wide as their longest entry (before: the 600-point default size of
  an egui area). Paste, undo, redo and select all form an icon row with the shortcut in the tooltip.
- **Output frames with print preview** (F12, core `print_frames.rs`): exporting an endless notebook first shows the PDF pages
  as frames on the canvas. Paper (A5, A4, A3, Letter), portrait/landscape and size (fitted to the width, real size with pages
  side by side, everything on one page); page breaks go into gaps between lines instead of through handwriting, empty pages are
  left out. Frames move at their edge or number, resize at their corners, "×" removes one, "+ Seite" adds one. Stored in
  `endless.json` (`fmt` like the web app, e.g. `A4h`), the PDF page gets the frame's paper size. Also via Seite ›
  "Ausgaberahmen" and the classic endless menu. Example: `claude/beispiele/ausgaberahmen/`.
- **Screen clip from other programs** (like OneNote's "Bildschirmausschnitt"): Einfügen › screen clip icon, canvas menu, pen
  button action "Bildschirmausschnitt aus anderem Programm", or `kritzel-desktop --bildschirmausschnitt` from anywhere (a
  running Kritzel takes the request over a local socket). The frame is drawn by the desktop's tool, the image lands at the
  insertion mark. `kritzel-desktop/linux/install-desktop-entry.sh` installs the start menu entry with the action
  "Bildschirmausschnitt in Kritzel", which can be put on a key or a pen button in the KDE settings.
  Windows (2026-11-23): Kritzel takes the screenshot itself (GDI, its own windows excluded from the capture instead of
  minimizing) and shows the frame in its own topmost window, so the clip lands in the notebook directly instead of on the
  clipboard (Snipping Tool only as fallback). Ctrl+Alt+K from every program (setting "Kurzbefehl Strg+Alt+K", switchable
  while running), `--screen-clip` hands over to the running Kritzel through a message-only window, and side buttons bound
  to "Ausschnitt"/"Bildschirmausschnitt" clip the screen while another program is in front (Wacom, Raw Input with
  `RIDEV_INPUTSINK`, `SignalRouter::background_bindings`). On every desktop the clip keeps its size on screen and its
  background can be removed right away (`kritzel_core::screen_clip`). Example: `claude/beispiele/bildschirmausschnitt/`.
- **Settings that show what they do**: picture tiles for color scheme, layout (OneNote view / classic), page view and the
  endless canvas; animated previews for draw and hold, math mode, smoothing, pen prediction, lasso, pen effects and "only
  the pen draws" (`settings_preview.rs`). The long card "Eingabe" is split into "Finger und Stift", "Schreibhilfen" and
  "Auswahl".
- **README with recordings**: the pictures in `docs/media/` come from the real app, recorded without a window
  (`editor_readme_media.rs`, `tools/readme/make_media.sh`), with made-up notebooks only.
- **Settings gear**: a gear with even teeth instead of the jagged star. The app icon stays the original one (`kritzel-desktop/assets/icon.png`, Android launcher `ic_launcher.xml`); the short-lived SVG icon of 2026-11-19 was dropped on request.

- **German and English**: every interface text runs through `kritzel-desktop/src/i18n.rs` (catalog
  `kritzel-desktop/i18n/en.tsv`, setting "Sprache · Language", default the system language). `english_ui_check` renders
  the app in English and lists drawn German texts; every README recording does the same per scene (`german.txt`).
  Numbers and dates follow the language too (`kritzel_core::locale`: `0.5` and `3 Nov 2025` in English).
- **Math mode: the fraction bar covers the whole numerator.** A bar drawn under a numerator written with gaps ("x² + 1")
  covers every group under it, and it grows when a taller digit is written on the same base line ("x²+1" after "x²").
  The settings preview and the README show the real order: bar, denominator, longer numerator, equals, root, underline.
- **Ready for more languages**: a language is one row in `LANGUAGES` (`i18n.rs`) plus a catalog `i18n/<code>.tsv`;
  missing lines fall back to English, numbers and dates come from the language's `Locale`, counts use
  `i18n::plural` with the language's plural rule, the picker lists every language in its own name. Guide:
  `kritzel-desktop/i18n/README.md`. Still to do: convert the remaining `Heft(e)` texts (`extract.py --plural-hacks`).
- **README recordings as a tool**: `tools/readme/record.sh` records all scenes anonymously (empty config folder and home,
  made-up notebooks) in 16:9 and builds the GIFs; new scenes include the ribbon, PDF side by side with the clip tool,
  Excel tables with charts, math mode, study mode, OneNote import and the Nextcloud sign-in.
- **Tabs can be reordered** (OneNote view): press a notebook tab and drag it; the order is stored per notebook ID
  (`library::tab_order`, setting `tabOrder`), new notebooks appear at the end.
- **Bug: ink vanished when panning right after writing.** A short two-finger nudge counted as the two-finger tap
  (undo), and a cancel of a finger or of the pen threw away a running pen stroke. Now a tap requires an unmoved view and
  fingers lifted together, a foreign cancel leaves the pen stroke alone, and a cancelled pen stroke is kept.

## User wishes of 2026-12-10

- **Exchange with other apps** (F15): import and export as many foreign formats as possible, structured so that anyone
  can add a format without touching the core: framework `kritzel_core::interchange` (one module and one registry line
  per format, `NotebookBuilder` for importers, `flatten` for exporters), described in `docs/FORMATS.md`.
  - **Xournal++** `.xopp`/`.xoj`: import (PDF background beside the file, pressure widths, highlighter, text, images)
    and export as `.xopp` (background PDF as `<file>.xopp.bg.pdf`).
  - **"Exportieren als …"** (export as) in Teilen/Share of both views: format, pages (all, current, odd, even, range
    as in the PDF export), and a switch per kind of content on those pages (what stays, what is converted into what,
    what the format cannot hold).
  - Import menus and the file picker's detection come from the registry (planned formats are listed greyed out).
  - **Excalidraw** `.excalidraw` and Obsidian `.excalidraw.md`: import into an endless page (free-hand with pressure,
    shapes, arrows, text with font and alignment, images, frames → print frames) and export (paper pages as frames).
  - **SVG** (one vector file per page, paper templates, rich text), **PNG** (one picture per page from the app's
    renderer) and **InkML** (W3C handwriting, import and export) in "Exportieren als …".
  - **Goodnotes** `.goodnotes` (2026-12-11): native import, read from real exports (schema 26; format notes in
    `interchange/notebook_archive/mod.rs`). Whole Goodnotes folders come over in one go through the OneNote dialog, which now
    has a Goodnotes kind: pick or drop files or folders, Goodnotes folders become Kritzel folders. Library › Neu ›
    "Andere Dateitypen importieren" › "Goodnotes importieren"; Goodnotes PDF exports simply go through "PDF öffnen".
    Checked against Goodnotes' own PDF exports; 221 local notebooks (1.8 GB) import without errors. Not yet: comments,
    template colors.
  - **PDF import, 2026-12-11**: free text boxes (`/FreeText`, Goodnotes text boxes in an editable export) become
    editable Kritzel text boxes (size from the appearance as drawn, box width, color) and leave the background
    (`pdf_notes`). "PDF-Ordner importieren" (PC) takes whole folder trees of PDFs into the same dialog as OneNote and
    Goodnotes; subfolders become Kritzel folders. Highlighters keep Kritzel's marker look (decided).
  - **Library menus, 2026-12-11**: "Notizbuch mit Papierseiten" opens the template dialog (it replaces "Notizbuch
    mit Vorlage"); no "…" in the Neu and import menus; "Goodnotes-PDF importieren" removed (it was "PDF öffnen");
    planned importers (Rnote, Saber, Supernote, Notability, reMarkable) greyed out with "Kommt bald".
  - **Browser PDFs** (Firefox/pdf.js, Edge, also Edge saving over Firefox's annotations): highlighter drawings are
    recognized by `/IT /InkHighlight` or multiply blending (Firefox draws them opaque; before they became opaque pen
    strokes covering the text); Edge's typewriter text boxes keep size and color. Xournal++: the fill note only for
    strokes that enclose an area (highlighters carry `fill` by default). Xournal++'s own PDF export is flattened
    (no annotations): import the `.xopp` to keep it editable.
  - Next: the open items in `docs/FORMATS.md` ("Open items": Goodnotes comments and connectors, picker for a missing
    Xournal++ background PDF, Xournal++ fills), then Rnote and Saber import, `.note` (Supernote, Notability) and SVG
    import once sample files are available.

## User wishes of 2026-11-23

- **Goodnotes import** (F15): editable Goodnotes PDF exports keep their handwriting as editable strokes (core `pdf_ink`:
  `/Ink` annotations become strokes and leave the background PDF; also Acrobat/PDFium exports). Entry "Goodnotes
  importieren …"; reading `.goodnotes` files directly (zip with protobuf, LZ4-compressed points) is the next step. (Done 2026-12-11, see above.)
- **Goodnotes "Infinite Space" becomes an endless notebook**: Goodnotes exports it as one page cropped to the written
  area (e.g. 3052 × 2597 pt). A single page clearly larger than A3 that matches no paper format
  (`assets::is_canvas_export`) is imported as an endless canvas with the page as a locked background image (4096 px, so
  pasted pictures stay sharp) and the handwriting on top.
- **Imports from other apps in one submenu**: "Andere Dateitypen importieren" (import other file types) holds "OneNote
  importieren …" and "Goodnotes importieren …", in the library's "Neu" menu and the subject menu of the header bar
  (`library::OtherImport`). Later formats from other apps join there, e.g. Xournal++ (`.xopp`).
- **Tabs in the title bar, also in the classic view** (Windows/Linux): Kritzel draws its own title bar (logo "Kritzel" →
  library, tabs, minimize/maximize/close), like Firefox or the Windows Explorer; the empty row of the system title bar is
  gone. The classic view gets tabs of the opened notebooks with × and `+` like Goodnotes, kept across restarts. In the
  OneNote view the logo is left out (2026-11-24): the subject picker starts at the left edge, its menu opens the library.
  "Systemrahmen verwenden" brings the system frame back for desktops where the own frame causes trouble. Still open: Android
  (tablet layout), browser, Windows 11 snap layouts on the maximize button. Tab reordering and tab groups in the classic
  view followed on 2026-11-30.
- **Comments, phase 2: in place instead of a dialog** (`editor_comments.rs`): an open comment is a sheet next to its
  marker; the pens, colors, eraser, favorites and undo of the main toolbar write on it (no second pen menu); the sheet
  can be dragged larger at its corner and gets a background (blank, ruled, squared, dotted), stored per comment
  (`comments::sheet_size`, `sheet_template`; old comments stay 420 × 300 ruled). A press on the page outside, Esc, the
  back button or "Fertig" save it. Fixed: the sheet's ruled lines were drawn twice (once by the dialog, once by the
  sheet page) and did not match the writing area.
- **Comments, phase 1: comment tool** (`editor_comment_tool.rs`): Insert › "Kommentar" (classic: the comment button)
  switches it on; the next gesture becomes a comment: tap = comment at that spot, drag over PDF text = the text is
  highlighted and commented, drag elsewhere = the rectangle is commented. Pen, mouse and finger alike; it switches
  off after one comment, Esc cancels it. The open sheet moves like a window at its header and is never narrower than
  its header.
- **Comments, phase 3: cards on both page edges** (`editor_comment_margin.rs`): dragging a margin card across the page
  puts it on the other edge (field `side`, core `comments::move_card`, one undo step); the page is fitted with room
  only on the edges that have cards. Whether there are cards left or right is cached (before, the continuous view went
  through the comments of all pages on every frame while panning).
- **Comments: "Erledigt" and Ctrl+Alt+M**: the sheet's header ticks a comment off (field `done`): its marker, highlight
  and card turn grey and the card folds to one line; ticking it again reopens it. Ctrl+Alt+M comments the selection
  (PDF text, objects), otherwise places a new comment at the pointer. A new comment's text field takes the keyboard at
  once (desktop); Enter saves and closes, Shift+Enter makes a new line.
- **Comments: overview** (`editor_comment_list.rs`): Insert › "Alle Kommentare" (classic: ⋮ › Ansicht) opens a panel
  with every comment of the notebook (number, first line or "Handschrift", page), filtered by open/done and by the
  colors in use; a click goes to the page and opens the comment. Built only while open and only after changes.
- **Comments: named colors** (setting `commentColorNames`, core `comments::color_name`): colors stay free; the sheet's
  color menu can give the chosen color a name (e.g. orange = "Frage"), for all notebooks. Named colors come first in
  the menu, margin cards show the name next to the number, the overview's color chips carry it. Stored once the sheet
  closes. Comment text was already part of the notebook search (`search::TextKind::Comment`).
- **PDF notes <-> comments** (core `pdf_notes.rs`): importing a PDF turns sticky notes (`/Text`, replies appended) and
  highlights/underlines that carry a note into Kritzel comments (the latter anchored to the marked text); they leave
  the background PDF like converted ink. Markup without a note and free text boxes stay as they are; authors are not
  taken over. Exports with "Kommentare" and saving into an opened PDF write every comment as a real PDF note
  (`/Highlight` over anchored text, `/Text` at the marker), replaced on the next save instead of duplicated. The local
  Goodnotes exports contain no notes, so their import is unchanged.
- **Comments, next phases (agreed 2026-11-23):**
  4. Comment page: a real page attached to a page (`attachedTo`), A4/A5/…, shown next to it at the same zoom, not
     counted as its own page; optionally after its page in the PDF export. **Done so far (2026-11-24):** model and
     layout (`kritzel_core::page_attach`, `scroll_view::DocLayout::with_parents`), shown to the right of its page in
     both page views (flipping fits the whole row), all tools write on it, page numbers, flipping, the page count and
     "Zu Seite springen" skip it, the page strip shows "Kommentar zu n", deleting a page takes its comment pages along
     (one undo step), margin cards sit beside the whole row. Ribbon Seite › "Kommentarseite" (like the page, A4 or A5),
     classic menu "Kommentarseite anfügen". PDF export: the page choice counts pages as shown, "Angehängte Seiten"
     puts comment pages after their page or leaves them out. Duplicating a page copies its comment pages as a new
     row. In a directly opened PDF a comment page is kept in the embedded notebook (back in Kritzel on the next
     open), other readers show only the PDF's pages.

- **Links in PDFs work** (`editor_links.rs`, core `pdf_nav`): a finger tap (and the mouse or the hand tool where they do
  not draw) on a link inside the PDF jumps to the target page and to the spot on it (table of contents, named targets
  from LaTeX/Word); "← Zurück zu Seite n" leads back for a few seconds. Web and mail addresses open a small menu with
  "Öffnen", "Kopieren" and "Kommentieren" (comment with the address as its text); text-box links use the same menu
  instead of the old "Link öffnen?" prompt. Only http, https and mailto are offered. The pen keeps writing over links
  (user decision 2026-11-23). Works on PDF notebooks, PDFs opened directly and PDF pages on an endless canvas.
- **Bug: a starred pen jumped back after dragging it with pen or finger.** The pen release ends the pointer in the same
  frame; the drop now uses the gap the marker showed last.

## User wishes of 2026-11-24 (classic view)

- **Page sidebar as the place for everything about pages** (`editor_page_panel.rs`): selecting like in a file manager
  (click opens, Ctrl+click adds, Shift+click selects a range; on touch, hold a preview and "Auswählen"), selected pages
  tinted with a check mark. One page menu for the selection (right-click, holding still, or "⋯" in the bar header): new
  page above/below, page from template, PDF pages, duplicate, background ("Ausgewählte Seiten" in the background dialog),
  paper color as swatches, comment page, bookmark, move up/down, select, as a new notebook, export as PDF, delete
  (several pages with a confirmation, one undo step). The page items left the ⋯ menu. A second tab "Inhalt" shows own
  bookmarks and the PDF's table of contents (read only when opened); while it is open the bar is up to 280 points wide.
  The overview fills the whole window, with the same selection and menu.
- **"Modi" and "Ansicht"** (`editor_modes.rs`): one header button with a badge replaces the four mode buttons (shape on
  hold, math mode, magnet, "Nur der Stift zeichnet"); "Ansicht" switches the page sidebar and the saved pens.
- **Bug: with "Nur der Stift zeichnet" off, the mouse did not draw on PDF pages** (it selected PDF text instead); it now
  only selects text when only the pen draws.
- **Zoom at the bottom right** (`editor_zoom.rs`): − / percentage / + / fit next to the page numbers; the percentage
  opens presets (50–300 %), "Seite einpassen" and a field for an own value. The settings gear is back in the classic
  header.
- **Search as a card** (`editor_search.rs`): top right in the menu style, hits with page badge, kind and excerpt; a hit
  jumps and keeps the card open, Esc closes it. Only the card blocks the pen, not the whole page.
- **New look for the old menus and dialogs**: the ⋯ menu (rows, outline icons, as wide as its longest entry), the
  bookmark dialog and both delete confirmations (`material::card`, `card_title`, `card_buttons`: surface and border of
  the menus).
- **PDF export of chosen pages** (`export_dialog.rs`, core `pdf_export::parse_page_ranges`): "Welche Seiten" offers
  Alle, Aktuelle, Ungerade, Gerade and Bereich; Bereich is typed like in a printer dialog ("1-4, 6-8, 12", "5-", "-3")
  with an error under the field. "Als PDF exportieren …" in the page menu opens the dialog with the chosen pages as
  Bereich. Page numbers count as shown (comment pages belong to their page).
- **Still open:** other menus that may still look old (share, right-click on a tool, "+" menu) — waiting for the
  user's list. Since 2026-12-11 the files that still hold egui default widgets are listed in
  `kritzel-desktop/tests/ui_style_baseline.tsv` (see `docs/UI_STYLE.md`).

## User wishes of 2026-11-30

- **Old-looking menus in the new style**: "Neuer Ordner / Neuer Unterordner" is a card (`folder_dialog.rs`) with color
  and level (shade) like the folder's "Ordnerfarbe" menu; the classic endless-sheet menu and the ribbon's "Endlos-Modus"
  use the canvas menu rows (`menu_choice`, `editor_view.rs`, `editor_ribbon.rs`).
- **Library sorting** (core `library_sort`, setting `librarySort`): name (case and umlauts folded), created, last change
  (default, the old order), file format (paper, endless, with PDF, not yet downloaded); ascending or descending. Folders
  stay above the notebooks and follow only the name order.
- **Bug: a pasted picture only followed the pen at first.** Pasted and inserted content is selected like a tap
  (`select_inserted`): a finger drags it at once, a pinch scales it.
- **Bug: copied PDF text lost its spaces** in PDFs that place words by position instead of drawing a space (LaTeX, most
  generated files). The text collector adds a space for a gap wider than 0.2 em (`pdf.rs`, `WORD_GAP`).
- **"PDF-Text einfügen" removed**: it copied the whole page's text into a text box. Its place is taken by highlighting:
  the marker switch **"PDF-Text markieren, wenn vorhanden"** (setting `markerPdfText`, off by default) turns a marker
  stroke over PDF text into straight highlights, one per line (core `marker::text_highlights`), and **"Markieren"** next
  to "Kommentieren" above a PDF text selection highlights it in the marker color. One undo step each.
- **Bug: the marker slider** stood at the left end for the default width 14 and could not reach it again; 14 is a step
  now and other widths show at the nearest step.
- **Text bar: "Kommentieren" as a button** while writing (before only in "Mehr").
- **Classic tabs: drag, groups, group by folder** (`classic_tabs.rs`, core `tab_groups`, setting `tabGroups`): drag to
  move; drop onto a tab to group (or join its group); group label to collapse, its menu to rename, recolor, ungroup or
  close all; right-click for close others / to the right, group by top or exact folder, show in folder; Ctrl+Tab,
  Ctrl+Shift+Tab, Ctrl+W. Since 2026-12-12 a whole group is dragged by its label (`tab_groups::move_group`).
- **Bug: tapping a commented text box opened the comment** instead of the box. Only comments on PDF text open from their
  highlight; a text box's comment opens from its badge or with "Kommentieren" in the text bar (which opens the existing
  comment). Highlights and badges move with a box while it is moved or edited, and a new comment shows its highlight
  while its sheet is open.
- **One pen button in the classic header**: instead of five pen buttons, one shows the pen in use; tapping it again lists
  all pens (ballpoint, fountain pen, pencil, marker, brush, calligraphy nib, colored pencil).
- **Goodnotes style** (setting in Allgemein › Darstellung, classic view, with an animation; `editor_tool_row.rs`, core
  `tool_bar`): separate Pen and Marker buttons, no color/width pill, and a second row for the chosen tool. Pen: kinds |
  three presets (width, stroke type; tap the chosen one for a slider and the stroke types) | colors. Marker: three
  widths | colors. Eraser: mode | advanced (filter pens/pencil/highlighter/tape/text boxes, "Automatisch zurück",
  "Seite leeren") | three sizes. Shapes: lines and arrows | closed shapes | math | one thickness/stroke/color menu.
  Lasso: Lasso or Rechteck | what it selects | whole/half/touched. Text: defaults for new boxes (font, size, color,
  bold/italic, alignment). Laser: dot or line. Pen, color and preset are chosen independently; the selection bar then
  sits at the selection ("Auswahlleiste oben in der Mitte" greyed out).
- **New arrows for every view**: "Winkelpfeil" (right angle with a rounded corner) and "Freihandpfeil" (the drawn path,
  smoothed), stored as curved arrows (core `curve_shapes::elbow_arrow`, `shapes::freehand_arrow`).
- **Laser pointer** (new tool in the classic header and the ribbon's Draw section, `editor_laser.rs`): a red line that
  fades a second after lifting, or a dot; nothing is written into the notebook.
- **Goodnotes style, round 2** (user feedback 2026-11-30): the row hides while the settings are open, while the
  tape/study bar is shown (it takes the place) and while a text box is open; the marker row starts with "Text
  markieren / Frei markieren"; the text row is one "Neue Textfelder" button whose menu holds the defaults (font,
  size, colors, bold/italic, alignment), so it no longer looks like the text box's bar. New setting "Leistenstil"
  (Klassisch / Modern, picture tiles): modern draws the row like the study bar, translucent and round with small
  labels. The animation uses the OneNote pen colors.
- **Classic header pens again** (without Goodnotes style): Kugelschreiber, Füller, Bleistift (tapping it again: brush,
  calligraphy nib, colored pencil), Textmarker. The laser pointer sits right after the ruler; with it the mouse points
  instead of selecting, and over menus the normal cursor comes back.
- **Bug: the shape menu vanished under the mouse** (classic view): it has its own popup id now and closes only on a
  click outside; the vanishing did not show up in a windowless test, still to be confirmed in the app.
- **Goodnotes style round 3**: the Modern bar style looks like the favorites column (frosted glass, buttons on tiles,
  neutral grey selection instead of blue, no labels); its menus and, in the Goodnotes style, the tape and study bars
  follow the chosen bar style (`row_theme`). The shape tool opens its menu only from the row's ∑ (header and row both
  opened it), and that menu then shows only the math signs.
- **Arrows**: slimmer heads (3.5 × width, at least 7 pt, instead of 5 × and 14 pt), in the menu and on the page. The
  right-angle arrow follows the drawn path with several bends (axis-aligned legs, small round corners,
  `curve_shapes::elbow_path`); a plain drag still gives one bend.
- **Bug: a filled star covered the dents between its points**: shape fills are a fan from the center instead of a
  convex polygon (`render::fill_star_shaped`).
- **Eraser**: text boxes are no longer erased by default (`eraserErasesText` off).
- **Tapes with finger and mouse**: in the tape tool (outside study mode) a finger or the mouse on a tape selects, moves
  and resizes it; on empty space it still pans.
- **Selection bar width menu**: the tapered slider of the tool row with a stroke preview, for pens and markers; applied
  on release (one undo step).

## User wishes of 2026-12-01

- **Favorites column remembered** (setting `showFavorites`): hiding it in the view menu now lasts across tabs, menus
  and restarts.
- **Text defaults menu**: one common width, the size can be typed (4 to 144 pt), steps from 6 pt, underline and
  strikethrough defaults (`textUnderline`, `textStrike`).
- **Settings, Allgemein**: the selection bar choice has an animation and is hidden in the Goodnotes style; the window
  frame, the notebook preview and the task stacks are picture tiles (the last two only in the classic view, the OneNote
  view lists notebooks without cards). The header bar has one switch "Eigene Kopfzeile" (`customHeaderBar`, off; older
  files with moved-out tools count as on); when on, a mock header bar: tap = in the bar or behind the arrow, drag = own
  order (`toolbarOrder`, core `toolbar::order`/`move_to`).
- **Settings, pen and buttons**: no separate "hold to erase" switch; side button 1 without an assignment shows its hold
  eraser as a normal row of the list. The favorites set import/export moved to Farben; pen effects and the hovering pen
  moved to Schreiben und Radieren, with a new switch for the ink dot under the pen (`hoverDot`).
- **Settings, writing**: the modes of the first bar's "Modi" button (shape on hold, math, schematic, magnet, grid on
  lines, only the pen draws) together in one card.
- **"Lieblingsstifte"** (favourite pens) instead of "Gespeicherte Stifte" in the view menu. The page sidebar is
  remembered across tabs like the favorites column (`showPageBar`), whichever button toggles it.
- **Title bar tiles**: wide and low, "Kritzel-Titelleiste" against the plain grey "Windows-Titelleiste"; the notebook
  preview tiles show a picture page that "same size" crops. Hidden header tools are greyed and struck through.
- **Settings order**: the pen page is "Stift, Tasten und Gesten" and holds the finger gestures; on the writing page
  the frame presentation sits below the prediction time, the modes card further down (between hovering pen and
  selection); the text card holds the same defaults as the row's "Neue Textfelder" menu (font dropdown, size, color,
  B/I/U/S, alignment); the performance display moved to the end of Hilfe.
- **Goodnotes row never covers the side columns**: it stays right of the favorites column and the page bar and folds
  when narrow: pens (marker: the mode text, shapes: the shape buttons) behind one button, then the colors.
- **Own colors apart from the palette** (Goodnotes row): palette colors | own colors (`extraColors`, at most 8, core
  `palette::add_extra_color`) | "+". "+" adds an own color without touching the palette; a chosen own color opens the
  mixer to change or delete it; a chosen palette color shows "Farbpalette bearbeiten", which opens Settings › Farben.
- **Modern row**: small gaps between the pen and shape tiles; tiles at the row's ends have corners that follow the
  round ends. The settings text card's size and color now take effect (the editor wrote its old values back).
- **Laser**: strokes fade together; a new stroke while earlier ones are visible brings them back to full strength, so
  a word or sketch of several strokes stays until it is done.
- **First start in the classic view**: a machine without settings starts classic (not OneNote, not Goodnotes);
  saved settings without `oneNoteLayout` keep the OneNote view they had.
- **Notebook search like a code editor's find box**: hits on the current page are marked (yellow, the chosen one with
  an orange frame) without jumping; a counter with first/previous/next/last buttons, Enter/Shift+Enter and F3 step
  through them and bring the text box into view; the list shows about six compact rows. Core hits carry their text
  box or comment (`search::Hit::element`).

## Corrections and limits from the feedback

- Early suggestions with horizontal pen scrolling or restoring old shape styles are obsolete.
- Changes in the existing properties menu should reliably reach the active profile; editing selected old objects must not
  accidentally overwrite the profile.
- Profile name/color/type are not hard-wired slots; quick changes must not get lost against each other.
- Navigation springs are a view transform, not a displacement of all strokes or a document migration.
- Hold needs a real timer without new movement events and protection against late results.
- Handwriting style for text, geometric recognition and OCR are separate features.
- Partial erasing and paper lines are partly "optional" in the old package, but already exist in Kritzel; Android parity is not
  downgraded by that old classification.

## Acceptance and open meanings

The 16 concrete acceptance cases of the original feature package (section 21) are merged with parity cases during
implementation. No imported checkbox counts as passed. 10,000 strokes/200,000 samples and 30 PDF pages are proposed load cases,
not a performance promise. 90 % shape recognition or below 1 % false triggers are earlier planning goals, not measurement
results.

OCR, semantic/formula recognition beyond geometry, mixed rich text, textures, Excalidraw/Obsidian import and a special
card/minimap type remain optional. Check the origin of original icons, fonts or third-party modules separately before taking
them over. Technical source paths are in [RESEARCH.md](RESEARCH.md).

## 2026-11-30: Bode plots

Built: empty Bode plots (magnitude, phase) as presets of the chart (`Spec::bode_magnitude`, `Spec::bode_phase`): straight
frame, dotted grid, logarithmic frequency axis, axis titles. No curves are inserted (user decision 2026-11-30).

## 2026-11-30: circuit diagrams from snippets

Built (`kritzel-core/src/schematic.rs`): connection points on components that snap to each other, onto wires and onto
the grid; components selected and moved as a whole; wires drawn by hold (also with corners) connect to them; no
built-in symbol category (users keep their own, user decision 2026-11-30); turn by 90°, mirror, dissolve; category choice when
saving a snippet, assigning several snippets at once, small cards in two rows.
Schematic mode ("Modi"): pen strokes from a connection become right-angled wires with junction dots on lift
("keep handwriting" brings the stroke back), and wires follow moved, turned or mirrored components.
Wires move along live while dragging (only the neighbourhood gathered on grab is recomputed). Connection points of
own snippets can be marked by hand (long press on a snippet, "Anschlüsse …").
Open: labels that move with their component (not wanted for now, user 2026-11-30).

Arrow heads can be resized by dragging their tips (user request, 2026-11-30; replaces the short-lived voltage and
current arrow actions).

## 2026-12-09: Sync settings and configuration via OneDrive or Nextcloud

Wish: synchronize all portable Kritzel settings and configuration (appearance/theme, ribbon vs. classic view, pen presets, color palette, handwriting/text defaults, study options, shortcuts, subject/location metadata where portable) across devices via the existing OneDrive or Nextcloud connection.

Constraints to keep in mind when designing this later:
- Keep credentials/tokens (`onedrive.json`, `nextcloud.json`) and strictly device-local settings (local file-system paths, OS-specific window/frame/GPU/pen-driver calibration, local sync snapshots) out of the synced file, or split `config.json` into a synced portable profile (`settings-sync.json`) and local machine state.
- Reuse the existing OneDrive Graph / Nextcloud WebDAV provider abstraction (`onedrive_host::Conn`) and a field-wise or timestamped merge so two devices do not silently clobber each other's changes.

## 2026-12-09: Interactive stroke-by-stroke merge UI for Nextcloud and OneDrive conflicts

Wish: when a sync conflict occurs (Nextcloud direct sync, Nextcloud desktop client conflict copies, or OneDrive), let the user open a visual merge view directly inside the notebook instead of only choosing whole-file copies in the library.

Planned design on top of the existing `.kritzel` v1 format (no v2 format migration needed):
- Reuse stable per-element IDs and the existing element-level 3-way merge in `kritzel-core/src/merge.rs` (`base`, `ours`, `theirs`), plus a 2-way ID diff fallback when no local `base` snapshot is available (e.g. external Nextcloud Desktop client conflict files).
- Highlight elements on the page by provenance: unchanged (normal), only in my version, only in the other version, or modified on both sides.
- Let the user decide per stroke/element—and in bulk via lasso selection or a one-click "keep all additions from both"—whether to keep mine, keep theirs, keep both, or discard, then save the merged notebook and clean up the conflict copy.
- **Done 2026-12-13 (one-click part):** "Zusammenführen" in a conflict copy's menu keeps all additions from both
  (`kritzel_core::conflict::merge_copy`, 2-way: what both hold alike is the base). Elements changed differently on both
  sides stay twice (the copy's under a new ID), the copy goes to the trash. Works for Kritzel's own, OneDrive/Nextcloud
  and Git conflict copies.
- **Done 2026-12-13 (view inside the notebook, desktop):** "Im Heft vergleichen …" in a conflict copy's menu opens the
  original with everything the copy adds marked on its pages (green new, amber "2" for elements both sides changed);
  a tap leaves an element out (dashed red ×) or takes it again, "Übernehmen" writes the result into the original and
  trashes the copy, "Original behalten" drops the copy. `versions_ui.rs`, `editor_changes.rs`. Still open: lasso to
  leave out many at once, a 3-way view with the Git merge base for Git conflicts, the same view on the tablet.

## 2026-12-12: Tools from "Weitere Befehle" into the bar by drag and drop

Wish: a tool in the ribbon's "⋯" menu ("Weitere Befehle") can be dragged into the visible bar and back, instead of
choosing the Draw ribbon tools in the settings ("Draw ribbon tools" chips). Done the same day: the menu shows every
entry with its icon and a switch for on/off, in the interface language (a missing "✓" glyph and an untranslated
prefix had mixed languages and boxes).

**Done 2026-12-13:** a Draw tool row in "Weitere Befehle" can be dragged onto the bar (it is pinned, the bar is
outlined while it would take it); a pinned tool button dragged off the bar goes back into the menu. A ghost under the
pointer names the tool and what releasing does. Both write `ribbonDrawTools` like the chips in the settings. The
tools keep their fixed places in the bar (no own order yet). `editor_ribbon.rs` (`tool_drag_step`).

Plan (first draft): long press or drag a row out of the menu; while dragging, the bar shows the drop position between its groups;
dropping sets the bit in `ribbonDrawTools` and the order; dragging a bar button into the menu (or off the bar) unpins
it. Touch: long press starts the drag (48 dp targets). Keep it cheap: no work per frame unless a drag is running.

## 2026-12-12: Git as a storage location, sync settings in one place

Wish of the user (2026-12-12): sync belongs into the settings, not only behind the cloud symbol of the library, and
every notebook shows where its file stands. Later a **Git repository** should be a storage location like OneDrive and
Nextcloud, with conflicts shown in the notebook.

Done 2026-12-12:
- Settings › Storage and backup › "Cloud-Abgleich" shows the connection and opens the cloud window (sign-in, sync,
  conflicts); the cloud symbol of the library stays.
- Cards and list show the state of each file with an explanation: synced, waiting to sync, only in the cloud
  (downloaded when opened), and the states of the Nextcloud desktop client.

**Done 2026-12-13 (desktop):** a notebook folder inside a Git working tree is a Git storage location. When a notebook
or note is closed (or "Jetzt abgleichen" in Settings › Storage and backup) Kritzel commits the changed files of that
folder, fetches, merges and pushes with the system `git` in a background thread (`git_ablage.rs`, rules in
`kritzel_core::git_store`). A notebook changed on both sides is merged element by element with the merge base; what
cannot be merged cleanly stays as "ours" and "theirs" becomes a conflict copy the library resolves; other files keep
"ours" with a conflict copy next to them. Cards show "In Git gespeichert", "noch nicht hochgeladen", "Geändert" and
"Konflikt". "Klonen …" clones a repository beside the Kritzel folder (`Kritzel-Git/`) and links it as a subject. No
credentials in Kritzel: Git's credential helper or SSH agent, never a prompt. History: "Frühere Fassungen …" in a
card's menu lists the versions of that file (`git log --follow`); one comes as a copy beside it, marked like a
conflict copy so the library offers to keep it in place of the current one. **Change view (2026-12-13):** "Ansehen"
in that dialog, or "Verlauf" in the notebook (Ribbon Page › view group, classic modes menu; only for notebooks in
Git), opens the version on its pages with what changed against the version before it: new elements green, changed
ones amber with their earlier stroke dashed, removed ones as red ghosts; nearby marks form one step, "Änderung 2 / 5"
(or Space) jumps from step to step with a pulsing ring, ‹ › (or ←/→) go to the older/newer version, the state not yet
in Git leads. Notes show a line comparison instead (`kritzel_core::changes`). **New from others (2026-12-13):** a
sync that pulls remembers this device's commit before it and the files that came in; their cards get a green pill
"Neu von anderen" (and the menu entry "Neues von anderen ansehen"), an open notebook a green hint with "Ansehen" and
×. Ansehen opens the change view of HEAD against that commit, so it shows what the others added; looking or × takes
the mark off. The marks live in memory until the app closes. Still open: `.gitattributes` merge driver for merges outside Kritzel, Git LFS for large PDFs, Android.

Planned for Git (first plan):
- **Provider like OneDrive/Nextcloud** behind the same sync interface (`sync_all`, `sync_state`): a local clone per
  storage location, commit on save in the background (never on the UI thread, see `PERFORMANCE_RULES.md`), pull and
  push on the existing sync triggers, credentials only through the system's Git credential helper or SSH agent.
- **File states from Git** in the same badges: committed and pushed, changed locally, ahead/behind, conflict.
- **Conflicts** open the interactive merge view of 2026-12-09 (element-level 3-way merge in `kritzel-core/src/merge.rs`
  with the merge base from `git merge-base`) instead of text conflict markers inside a `.kritzel` ZIP; a
  `.gitattributes` entry (`*.kritzel merge=kritzel binary`) routes Git's merge to Kritzel.
- **History**: versions of a notebook from `git log`, open an older one read-only or restore it (one undo step).
- Open questions: one repository per subject or per library, large PDFs (Git LFS?), Android without a Git binary
  (`gitoxide` in Rust as the candidate).

## 2026-12-10: Community feedback (GitHub #1 & #2)

Implemented right away:
- Refined `REAL_BALLPOINT` ("True Ballpoint") feel in `kritzel-core/src/ink_style.rs` (natural pressure-dependent ink flow & subtler exit dryness instead of harsh gaps).
- Fixed Wayland custom-frame edge resizing (`title_bar.rs`, `pen.rs`), popup scroll leakage (`has_open_popup`), Android palm rejection & 2-finger tap vs. pan/zoom (`editor_gestures.rs`, `editor_view.rs`), pen customization popup keyboard avoidance on Android (`editor_ribbon.rs`, `color_picker.rs`), hold-to-shape on 60 Hz tablets (`shape_hold.rs`, `editor_shape_hold.rs`), shape active highlight + "Zurück zum Stift" (`editor_tools.rs`), laser toggle + Chaikin smoothing (`editor_laser.rs`), and hover pointer opacity slider (`hoverOpacity`).
- Added **Scribble-to-Erase** (`kritzel-core/src/scribble_erase.rs`, with "Handschrift behalten" undo chip), **quick note symbols** (✓, ✗, •, !, ?, ▶ in `math_shapes.rs`), **optional text labels under ribbon icons** (`showIconLabels`), **pinned tabs** in both Ribbon and Classic views (`pinnedTabs`), **Focus / Pomodoro countdown timer** (`FocusTimer`), **inline animated GIF playback** (`render.rs::ImageLoader`), and **embedded Audio/Video media cards** inside `.kritzel` v1 ZIPs (`kritzel-core/src/media_clip.rs`).

Tracked for future work (from GitHub #2):
- **Dockable / detachable toolbars and panels** (e.g. moving pen bar / favorites / ribbon to left/right/bottom edges). **Partly done 2026-12-16:** the favorites bar of the classic view can sit at the left, the right or the bottom edge (setting `favoritesSide`, `kritzel_core::toolbar::FavSide`; the page is fitted beside it, strokes never start on it). Free floating and detaching, and the other bars (page bar, tool row, selection bar), stay open.
- **Rich text formatting bar (Word / Google Docs style)**: dedicated persistent or floating formatting strip for text boxes (headings, alignment, lists, colors, indentation, callouts) beyond the current inline text format bar.
- **Handwriting OCR & math equation solver**: converting handwritten notes/equations to searchable text or LaTeX and evaluating expressions.
  **Step 1 done 2026-12-17 (teach your handwriting, GitHub #2):** the dialog "Zeichen anlernen" (long press or right-click
  on "Mathe" › "Zeichen anlernen …", `editor_teach.rs`) lets the user write a math sign a few times, or teach strokes as
  counter-examples. The examples (`kritzel_core::stroke_template`, template matching with a score instead of fixed
  thresholds, settings key `mathTemplates`, local to the device) decide for roots in math mode and for all math signs
  from drawing and holding; the geometric rules stay as the fallback. Still open: learning from "undo" after a
  correction, digits and operators for the solver, tuning the thresholds with real strokes.
- **Flood-fill / paint bucket tool** for closed ink shapes and diagrams. **Done 2026-12-16:** the paint bucket (`editor_bucket.rs`, core `region_fill.rs`) fills a shape, recolors an earlier fill or fills the closed area between the ink (gaps up to 5 points close); its options ("Deckend", "Füllung entfernen", "Muster") sit behind a long press, and it replaces "Form füllen" of the selection bar.
- **In-app audio recording with synced playback & optional transcription** (in addition to embedded audio/video file cards).
- **Reading-position sync / page bookmark across devices** (remembering last viewed page/scroll position per notebook across cloud sync).
  Checked 2026-12-12: the open page already travels inside the notebook (`lastPage` in `doc.json`, written when the
  notebook is closed or switched, restored on open), so every sync carries it. **Done 2026-12-12:** zoom and scroll
  position per notebook on this device (`reading-views.json` beside the configuration, `reading_views.rs`); they
  come back after a restart while the notebook opens on the page they were taken on (another device that moved on
  wins with its page).
- **Custom hover pointer styles** (e.g. crosshair, dot-only, ring-only in addition to opacity). **Done 2026-12-12:**
  "Form des Tintenpunkts" (`hoverStyle`: ring, dot, crosshair) under Schreiben › Schwebender Stift.

## 2026-12-11: Second round of feedback (GitHub #2)

Implemented:
- **Reading options for the notebook or PDF alongside** (menu "Leseansicht" in its header bar, `editor_split.rs`, setting
  `splitView`): continuous scrolling independent of the main notebook, zoom lock, vertical movement only, shown on the left.
- **Line style per pen** (`kritzel-core/src/pen_presets.rs`): a dotted pen no longer makes the others dotted.
- **Hold to shape in math mode** for large closed shapes and arrows (`MathRules` in `shape_hold.rs`), no ring while writing.
- **Scribble-to-erase** rule that leaves cursive handwriting alone (`scribble_erase.rs`).
- No blinking caret after a tap on a PDF; elsewhere it stops blinking after 10 s.

## 2026-12-11: Markdown notes and cards

Implemented (parser `pulldown-cmark`, everything else our own Rust code; `egui_commonmark` was tried and dropped, it draws
bold text without a bold font):
- **Notes as plain `.md` files** next to the notebooks, with their own page for writing and reading (`markdown.rs`,
  `markdown_view.rs`; core `markdown.rs`, `markdown_doc.rs`). Saved in the background; a change from another program is
  noticed and never overwritten without asking.
- **Cards in notebooks** (`editor_note_card.rs`, core `markdown_card.rs`): stored in the notebook or linked to a file, whole
  or one section. Written right on the page with floating tools, switchable between text, both and rendered (a dialog
  was tried first and dropped after user feedback). A card is an image element with the text in its extra fields, so older versions still show it.

Open:
- The OneDrive backup only carries notebooks; notes travel with a Nextcloud storage location or a sync client.
- Pictures inside a note are shown on its page, a card only names them. No formulas. (Footnotes: done 2026-12-12,
  numbered and raised, gathered at the end of the note below a rule; the number jumps there.)

Tracked for future work:
- **Streaming video by link** (play an online video next to the notes). A pasted link opens in the browser today. Playing it
  inside the app needs a web view or a video decoder on every platform; check the size and battery cost before choosing one.
- ~~Dark display of PDF pages alongside~~ **Done 2026-12-12** ("Dunkel anzeigen" in the reading menu of the document
  alongside; `paper::night`, applied to PDF images, ink and paper color). Pictures inside the PDF are inverted too.

## 2026-12-11: Third round of feedback (GitHub #2)

The tester checked v0.3.0, which did not contain the fixes of the second round yet; those come with v0.4.0.

Done for v0.4.0:
- **Shapes menu** as three tile grids (shapes, math, symbols) with short names, all in view; "Zurück zum Stift" on top.
  Before, the math signs sat below a long list and could only be reached by scrolling.
- **Tooltips on the tablet**: after the last finger is lifted egui no longer keeps a hovering pointer there, so the
  subject button no longer shows its tooltip over the tools ("a popup hides the eraser").
- **Draw ribbon tools in the settings**: chips with icons instead of checkboxes squeezed into 48 points.

Tracked for future work:
- **Search in the settings** is implemented in v0.4.3. The index comes from the existing setting rows and groups.
- **Math and science first**: calculation features for math, physics, chemistry, engineering, statistics,
  economics and IT get priority among new features.
- **Exam practice**: generate or import questions of written exams (SAT, GRE, GMAT, IELTS, TOEFL), timed practice and
  answers shown afterwards; or user-made templates, or questions taken from PDFs of past exams.
- Keep the shapes organized by use; check with the tester whether the new grid is enough.

## 2026-12-12: Feedback on v0.4.2 (GitHub #2)

The pen styles recording shows an existing blue patterned line turn solid around 21.7 s, then change color as
another line is completed. The math cleanup could consume old patterned ink and give generated geometry a solid
style. It now excludes patterned ink. The same recording shows the subject-button tooltip over the toolbar, and
the line-hold recording shows long lines with small hooks while the pen settles. Fixed the tooltip and expanded
line recognition without changing how short formula strokes are handled.

- Consider optional presentation frames on endless canvases. **Done 2026-12-12:** the presentation of an endless
  canvas uses its output frames as slides, moving and drawing back between them (`print_frames::camera_between`).
  **Done 2026-12-12:** dark view of the document alongside ("Dunkel anzeigen" in its reading menu, `paper::night`). Straightening handwriting exists ("Handschrift
  ausrichten" in the selection bar). **Done 2026-12-12:** a held angle with two long legs becomes an angle, close to
  90° a right angle (not in math mode, where it is the sign ∠).
- Make the continuous page view easier to discover when adding paper pages ("Blättern oder Scrollen"). **Done
  2026-12-12:** for eight seconds after "Neue Seite" in the flip view a pill "Seiten untereinander scrollen" above it
  switches to scrolling.
- **Done 2026-12-12:** all settings export to a `.kritzel-settings` file and import back ("Ablage und Sicherung" ›
  "Einstellungen übertragen"), without open tabs, folders and accounts. Undo goes on across page switches (the history
  was cleared on every switch, in the continuous view while scrolling), at most 1000 steps.
- Mixed-language settings chips: a test now fails for every fixed text without an English entry (four were missing).
- Pen style quirks: the dots and dashes of a patterned pen crawled along the line while writing (pattern from the mean
  pressure); fixed 2026-12-12.
- Open: read Android's own palm verdict in the patched winit (`MotionEvent.FLAG_CANCELED` on `ACTION_POINTER_UP`,
  `TOOL_TYPE_PALM`); needs an Android build to verify.

## 2026-12-12: Review of the tablet fixes (v0.4.3)

Checked on the tablet reports again; four reported problems were still open in v0.4.3:

- **Held lines:** the resting pen trembles for the whole hold time (about 2 pt at the S7 FE's density are 0.4 mm). The
  tremor added path length, so a straight stroke looked bent (`len >= 1.3 * gap`); short lines never became lines,
  circles and rectangles did not care. The hold now knows where the rest began and leaves those points out.
- **Tick → root:** a quick tick that swings out to the right passed the overbar rule; a root's overbar must now be
  nearly level.
- **Palm before the pen:** a hand landing before the pen came into hover still moved the view and collected the
  swipe towards the next page; the view is put back.
- **PDF alongside:** with "move up and down only" a narrower or wider window kept the old horizontal position, and the
  lock kept the page cut off; the view now scales with the width (centered with the zoom locked).

## 2026-12-11: One look for menus and dialogs

- Menus and dialogs of newer features kept coming out in egui's default look (small, very round buttons, plain text
  choices, combo boxes), because nothing told a session which helpers to use. Now `docs/UI_STYLE.md` lists the helper for
  each need, `AGENTS.md` makes it mandatory, and `kritzel-desktop/tests/ui_style.rs` fails when a file gains default
  widgets.
- Restyled with the new `widgets.rs` controls: the snippet gallery (name field, category dropdown, "Auswahl speichern",
  category chips, "Mehrere wählen", icon buttons for enlarge and close, the card's right-click menu with icons, and the
  rename, category, connection point and new category dialogs as cards), the selection's "Grösse …" dialog, the wire
  "Markierung" menu (captions and chips) and the fill menu (menu rows, a switch for "Deckend", tool row swatches).

## 2026-12-11: Tape and study mode workflow

- **One header button** for tape and study mode (classic view): it shows the tape, while the study mode is on the study
  mode (tapping it ends that mode); after leaving either mode it shows the tape again. The separate "Lernmodus" button
  is gone (`toolbar::TOOLS` has no `study` key any more). The ribbon keeps both commands in its "Lernen" section.
- **Tape bar**: "Farbe" opens the tape's palette choice ("Wie Stift" or any palette, plus "Farbpalette bearbeiten"). The
  tape has its own palette like marker, text boxes and folders (setting `tapePalette`, also under Einstellungen ›
  Farben › Paletten).
- **Study bar**: no "Schreiben" button (it was a second writing mode without controls). "Seite zu" / "Seite auf" is one
  toggle and "Heft zu" / "Heft auf" (notebooks with several pages) another; both show the state and switch icon and
  label. "Stil" only in the tape bar. A new "Abdeckband" button before "Beenden" goes back to the tape.

## 2026-12-12: Tape and study mode, second round

- **Study bar**: the "Aufdecken" button is gone; its icon stands left of the count ("0 von 1 aufgedeckt") and shows the
  mode.
- **Tape on another page**: a chosen tape keeps its page current while the pointer passes over other pages (the pen on
  its way to the tape bar used to let go of it, so its color could not be changed).
- **Finger**: a tap beside the tapes lets go of the chosen one; a swipe still pans.
- **Fingers that draw** ("Nur der Stift zeichnet" off): a second finger soon after the first turns the stroke into a
  pinch that zooms and moves the page (the bit drawn before is dropped).
- **Keyboard**: Delete and Backspace remove the chosen tape.
- **Dotted tape**: a fourth tape look "Gepunktet" (white polka dots) in the tape bar's style menu.
- **Lasso takes tape**: the lasso filter has "Abdeckband" (setting `selectTape`, on by default, like the eraser's).
  Tape in a lasso selection moves, scales and takes the color with the ink, goes with Delete and Cut, and comes along
  when duplicating, copying and pasting (the core clipboard carries `covers`); each action is one undo step. Tape stays
  upright: turning the selection only turns its center. The ribbon has no lasso filter menu; the setting applies there
  too.
- **Bar at the chosen tape** (tape tool): Duplizieren, Kopieren, Ausschneiden, Löschen, in the look of the selection
  bar. Copy, cut and paste (also Ctrl+C/X/V) work on the chosen tape and keep the tape tool.

## 2026-12-12: Comment palette

- **Comments get a palette of their own** like pens, marker, text boxes, tape and folders: with "Verschiedene
  Paletten" on, Einstellungen › Farben › Paletten has a "Kommentare" row (setting `commentPalette`). Everyone starts with
  "Kommentarfarben (Standard)", the eight built-in comment colors; with the switch off comments keep them too. A
  comment's color menu then offers the chosen palette's colors (up to 16, eight per row), and each of them can be named
  there like before (the names are categories in every notebook). Stored comment colors never change.

## 2026-12-12: The comment sheet works like a small page

- **Stays open**: picking another pen or color, scrolling, a press beside the sheet or in the other half no longer
  closes it. Only "Fertig", Enter, Esc and the back button save and close it.
- **Zoom**: pinch or Ctrl + wheel on the sheet zooms it between 100 % and 800 % (the page behind stays). A badge at the
  bottom right shows the zoom with a button back to 100 %. Resizing a zoomed sheet shows more of it at the same zoom;
  at its right or bottom edge the sheet itself grows, and back at 100 % the box takes that size. A comment always
  opens at 100 %.
- **All tools**: lasso (with its selection bar, Delete, Ctrl+C/X/V and Ctrl+Z on the sheet), text, shapes, hand,
  eraser and laser act on the sheet as on the page. The clipboard is shared with the page.
- **Background**: the header's "Hintergrund" button, the ribbon's backgrounds and paper color open or change the page
  background dialog for the sheet: every template, spacing and paper color, kept with the comment.
- **Screen clip** lands on the open sheet; images on the sheet are saved with the notebook.
- **Header**: "Erledigt" is a small check toggle left of the trash.
- Fixed: the sheet showed only blank paper while being resized; hover dot and tool preview on the sheet follow the
  settings.

## 2026-12-12: Comment sheet, second round

- **Page behind**: with a comment open, the page can still be panned, scrolled and zoomed (pen, finger, mouse,
  wheel); nothing is drawn on it. Once the comment's marker has left the window, the comment is saved and closes;
  switching pages closes it too.
- **Pen button**: a lasso (or shape, eraser) held on the pen button works on the sheet and returns to the pen.
- **Clip frame**: works on the sheet and on the page behind; the clip lands on the shared clipboard and can be pasted
  into the comment.
- **Sheet menu**: long press or right click on the sheet opens its menu (paste, clip, screen clip, …). It used to stay
  invisible and block the sheet.
- **Header**: the "⋯" menu is gone ("Verschieben" is no longer needed); a cross between the trash and "Fertig" closes
  without the changes of this edit.
- No comment inside a comment: the sheet's bars and menu offer no "Kommentar"/"Kommentieren".

## 2026-12-12: Hovering pen and Nextcloud files on demand on Linux

- **Only the dot while hovering:** since the tool icon came to the PC stylus (2026-12-11) a pen icon hovered next to
  the ink dot. On the PC the icon is off by default again (stored as `hoverToolIcon`; the old `hoverMarker` is no longer
  read, so existing installations lose it once); "Werkzeugsymbol an der Stiftspitze" turns it back on. The tablet keeps it.
- **Nextcloud client as Flatpak** was not detected: its settings live in
  `~/.var/app/com.nextcloud.desktopclient.nextcloud/config/Nextcloud/`. Kritzel now looks there too.
- **Files on demand in the `xattr` mode** of the Linux client (real file name, attribute `user.nextcloud.hydrate_exec`)
  are recognized as "Nur in der Nextcloud" instead of being opened as an empty notebook; tapping asks the client to
  download them. `suffix` placeholders are now requested by both names (with and without `.nextcloud`).
- **Nextcloud storage locations:** `.geloescht/` keeps deleted files for 30 days, then removes them at the end of a sync.
- Not checked yet with a running client in `xattr` mode (this machine syncs with files on demand off).
- **Review of v0.4.4:** settings files no longer carry `systemFrame` (a window frame chosen against trouble with one
  desktop). The canvas menu test of the screen clip pointed one row too low after the merge of two branches.
- **Looked at, not done in this round:** dragging tools from "Weitere Befehle" into the ribbon. (The dark display of
  PDF pages alongside was looked at here too, but is done since 2026-12-12: see "Dunkel anzeigen" below.)
- **Missing Xournal++ background PDF** (FORMATS.md open item): done 2026-12-12, see below.

### Markdown notes: where they live (question 2026-12-12)

A note is a plain `.md` file next to the notebooks; Kritzel writes nothing into it (folder, favorite and trash state
stand in `_markdown.json`), so other editors (Obsidian, VS Code, …) keep working on it, and Kritzel notices their
changes and never overwrites them without asking. Only a **card** placed in a notebook keeps a copy of the text in the
notebook's ZIP: either as the card's own text (no file) or, for a linked card, as the last state read from the file
(so the card still shows on a device without that file; changes from the file replace it, changes on the card are
written back). Cards are limited to 512 KB.

## 2026-12-12: More wishes, second round

- **Missing Xournal++ background PDF:** importing one `.xopp`/`.xoj` whose PDF is neither inside nor beside it opens
  "Hintergrund-PDF fehlt" with "PDF wählen …" (the import runs again in the background with the chosen file for that
  name) and "Ohne Hintergrund". Core: `interchange::Report::missing`.
- **Classic tabs, drag a whole group:** the group label is a drag handle; the group moves as one block and never
  splits another group (a gap inside one moves behind it). Click still collapses/expands.
- **Reading position with zoom and scroll:** see the entry under the wish list above (`reading_views.rs`).
- **Markdown footnotes:** `[^name]` becomes a small raised number in the order of the first reference (a link within
  the note), the definitions stand numbered at the end below a rule (`markdown_doc`, `Block::anchor`). A card ignores
  links within its text instead of handing `#…` to the browser.
- **Ribbon view header, look "H4"** (user choice among sketches, 2026-12-12): the open notebook is a pill tinted in
  its color (text in ink drawn toward that color) instead of a solid blue pill; the chosen section (Zeichnen, …) is a
  light pill in the ribbon's color instead of an underline; ▾ and + stand without a circle; the full-width line in
  the notebook color stays. Rounded rectangles (radius 9) instead of capsules. `notebook_tabs.rs` (`tab_tint`,
  `tab_text`, `PILL_R`); a test keeps the text on every tint at 4.5:1 or better.
- **Sorting the ribbon tabs:** besides dragging, the tab menu offers "Tabs sortieren" (by name, last changed,
  last created); it writes the own order once (`library::sort_tabs`), pinned tabs stay first.
- **No ⋮ on the open Ribbon tab** (2026-12-12): its menu opens with a right-click, a click on the open tab itself or a
  long touch (tablet); the tooltip says so. Not on hover, so a gliding pen cannot open it. The tab is narrower, so
  more tabs fit.

## 2026-12-13: Android feedback on v0.5.0

- **PDF alongside:** consider a resizable floating reading pane that stays at the chosen spot while scrolling.
  Offer to restore an individual notebook's linked PDF after restarting, subject to the device's file access.
- **Geometry:** editable angle values, angle marks (arc, right-angle square and a semicircle for a straight angle),
  and an optional custom color for shapes from draw-and-hold, possibly per shape family. **Done 2026-12-13:** a
  held angle is one object (shape `ANGLE`, `kritzel_core::angle_shape`) with its mark and value; a tap on the value
  (pen, mouse, finger) or "Winkel …" in the selection bar opens a dialog to type the value (also reflex, straight
  180° with a half circle), choose the mark (automatic, arc, none) and hide the value. After the hold the pen keeps
  turning the second leg; leg handles snap the value. In circuits a held angle stays two wires. "Formen einfärben"
  (Settings › Modi, `shapeColors`): held shapes in their own color, one for all or one per family (lines, angles,
  closed shapes, curves and waves, math signs); highlighters keep theirs.
- **Laser pointer:** offer color and effect presets alongside pen presets for online teaching. The Draw ribbon already
  lets users keep the existing laser pointer visible by dragging it out of More commands. **Done 2026-12-13
  (colors):** six laser colors (red, green, blue, orange, violet, pink, setting `laserColor`) in the classic tool
  row's laser options and in Settings › Laserpointer (with "Spur als Linie"), so the Ribbon view reaches them too.
  Still open: several laser presets side by side with the pen presets, and other effects.
- **Handwriting:** preview aligning words or letters individually to a baseline. The current lasso action rotates
  the whole selection. **Done 2026-12-13 (words):** "Handschrift ausrichten" has "Wörter auf eine Linie setzen" (on
  when the line has several words): after the turn each word moves up or down onto the common baseline, unturned
  (`ink_alignment::word_shifts`). Letters one by one are still open (descenders and cursive joins make it risky).
- **Paper:** add an engineering blueprint template with a white grid on a blue background. **Done 2026-12-13:**
  template "Blaupause" (`BLUEPRINT`, Mathe und Technik): fine grid, every fifth line stronger, a drawing frame;
  chosen on white paper it brings the blueprint blue (also a paper color of its own), leaving it takes the blue away.
- **Tracing practice:** import and crop an image or generate a handwriting example from a font and sample text. Draw
  separate attempts over it with optional viewport lock, progressively reduce the reference opacity, and compare attempts.

## 2026-12-13: Periodic signals for electrical engineering

- **Extend a selected wave:** offer a quarter, half or full period at either end, keeping wavelength, amplitude,
  phase and vertical offset. The existing Sinus tool's repetition setting changes the number of waves inside its frame.
- **Insert signals into coordinate systems:** enter the function and domain or use editable sine and cosine presets
  with amplitude, period or frequency, phase, and x/y offsets. Keep numeric translations such as x + 2 in axis units.
  Consider piecewise and other signals from signals and systems courses after defining the expression and axis model.
- **A wave is its own kind of object** (user wish 2026-12-13): a wave from draw and hold or the Sinus tool is handled as
  a wave everywhere, not as a generic curve. Tap it to lengthen it by ¼, ½ or a whole period at either end, or to type
  amplitude, period (or frequency), phase and offset like in a small solver; the drawing updates at once.
- **Carry a wave into a coordinate system:** from the selected wave, "In ein Koordinatensystem" puts it into a compact
  2D axis frame whose numbers (amplitude, period time, phase shift, offset) can be typed and stay linked to the curve.
  Fits the signal plots above; one axis model for both.
- **Hand-drawn look for clean shapes:** recognized shapes (waves, lines, circles, angles …) can be shown slightly
  uneven so they match the handwriting around them instead of looking too perfect. A switch per shape ("handschriftlich")
  and a default in the settings. Builds on F09 (sketchy shapes with a stored seed, so zoom and reload do not re-roll
  the wobble); the clean numbers stay underneath for editing. **Done 2026-12-13** (user wish: "like Excalidraw"):
  `kritzel_core::sketch` ports rough.js (Excalidraw's renderer, MIT): straight pieces drawn twice as slightly bowed
  curves, ellipses as an overlapping jittered loop, smooth runs (waves, arcs, rounded corners) with a gentle wobble of
  our own (rough.js's point jitter put kinks into tight wave crests). Looks "Glatt", "Handgezeichnet" (Excalidraw's
  Artist: corners kept) and "Skizze" (Cartoonist: ends overshoot); small shapes wobble less, dashed shapes get one
  stroke. Chosen in the shape menu ("Aussehen", both views) or Settings › Modi; applies to new shapes from holding and
  the shape tool; "Handgezeichnet" in the selection bar switches existing shapes (one undo step). Stored per shape as
  `sketch: {seed, rough}`; screen, PDF, SVG and the other exporters draw it, older versions draw the clean shape.
  Not hand-drawn: highlighters, typeset math signs, circuit wires. **Fills (2026-12-13):** a filled hand-drawn shape is
  hatched by default like Excalidraw (lines four line widths apart at -41°, half the line width, each a short sketchy
  double line), or cross-hatched or solid ("Muster" in the fill menu of the selection bar); hatch lines are at least
  75 % opaque. After the first comparison with rough.js (`target/sketch-compare/`, research note in `RESEARCH.md`)
  straight lines and arrow shafts are two unbent strokes between slightly shifted ends, and arrow heads stay at
  hand-drawn roughness even on "Skizze", as in Excalidraw.
- **Prepared (2026-12-13):** `kritzel_core::wave::Wave` holds start, end, middle line (also sloping), amplitude, period
  and phase. `Wave::from_curve` recovers it exactly from any stored wave polyline (Sinus tool, draw and hold) without a
  file format change, `Wave::extended` lengthens or shortens by partial periods, and both wave recognizers build their
  curve from a `Wave`. Still missing: the UI (tap menu, typed values), the coordinate-system object and the
  hand-drawn rendering. **Done 2026-12-13:** a selected wave (one curve that `Wave::from_curve` recognizes, cached per
  curve) shows "Welle …" in the selection bar: lengthen or shorten by ¼, ½ or a whole period at the left or right
  end, and type amplitude and period (mm), phase (as in mathematics, 0° sine, 90° cosine; chips for ±sine and
  ±cosine) and the number of periods, one undo step each (`Wave::left_to_right`, `with_values`, `store`). Still open:
  the coordinate-system object, the vertical offset in axis units and the hand-drawn rendering.

## 2026-12-14: One coordinate system, drawn signals, direct handles

- User wish: "draw a Dirac or a rectangle into a coordinate system and it is taken over; tap a signal and change it
  by dragging (shift, period, height), no pop-ups; one coordinate system instead of several; hand-drawn look".
  **Done 2026-12-14** (plan and UX in `docs/COORDINATE_SYSTEMS.md`): "Koordinatensystem" inserts at once (no digit
  recording, no dialog; built-in handwritten digits and axis names t, x(t)); a stroke drawn into it becomes a Dirac
  impulse, step, rectangle or square wave, triangle (wave), sawtooth, ramp, exponential decay or sine with snapped
  values (undo gives the ink back); a pen tap selects a signal; handles for height, width, period, "+" to repeat,
  range ends and the line itself (shift), with the value and guide lines while dragging; the axis ends lengthen the
  axes; presets, grid and "Signal einfügen" in the selection bar; "In Koordinatensystem" for free waves; hand-drawn
  axes. The floating diagram bar of the legacy Android app is gone.
- User wish 2026-12-14 (follow-up): helper lines (grid) in the background switched on and off with one tap, no
  pop-ups; values must be taken over as drawn (1.5 stays 1.5, not 1). **Done 2026-12-14:** "Hilfslinien" and
  "Periodisch" are direct buttons in the selection bar; recognition snaps to half steps (finer when zoomed in).
- **Implemented 2026-12-14.** Type a formula such as `x(t) = 2·rect((t−1)/2)` in the selection bar to plot it.
  Select the graph to edit the formula. For periodic signals, tap A, T or the phase anchor to enter a value.
- Open work includes showing the formula of a hand-drawn signal, symbolic parameters in equations, sum and
  cross-correlation, convolution with a mirrored operand, discrete-time stem plots and editing axis names in place.

## 2026-12-14: Markdown without Markdown (slash menu, writing in the rendered view)

User wish: non-technical users do not want to write Markdown code and look at the result on another page. They want to
write right in the rendered view (a new mode that does not show the Markdown), and to reach headings, lines, tables and
check boxes by typing `/`, which opens a small menu of all options (like Goodnotes' text mode or Notion).

Plan, in this order:
1. **Slash menu.** **Done 2026-12-14:** typing `/` at the start of a line or after a space opens a menu at the
   cursor (headings 1–3, list, numbered list, tasks, table, divider, quote, code block, link). Typing on filters it
   (German and English words, `/tab`, `/h2`, `/todo`); arrow keys choose, Enter or Tab takes the entry, Escape closes
   it until that `/` is gone, a click works like Enter. The typed `/word` is replaced, one undo brings it back. Never
   inside code, so paths and `a/b` stay text. Works on the note page and on cards in a notebook. Core:
   `markdown::slash`, `slash_matches`, `slash_apply`, `SLASH_COMMANDS`; UI: `markdown.rs` (`SlashMenu`).
2. **Source ranges in the core:** **Done 2026-12-14:** every block of `markdown_doc` knows where its text stands in the
   file (`Block::content`), a table every cell (`Block::cells`); empty headings, entries and quotes are blocks too.
   Rules for writing in place in `markdown.rs`: `split`, `join`, `insert_paragraph`, `insert_format`, `put`,
   `add_table_row`, `inline_spans`.
3. **Writing mode in the rendered view.** **Done 2026-12-14:** the view "Schreiben" (`markdown_write.rs`); the source
   view is now called "Markdown" (Schreiben · Markdown · Beides · Lesen). The page looks like the reading view; the
   block with the cursor is a text field with only its text, a window onto its part of the file, so only that part
   changes. A click puts the cursor where it was clicked. Enter: next list entry, split a block, or an empty line
   after it (what is typed there becomes a paragraph; Markdown has no empty paragraphs, so one at a time); an empty
   entry ends the list. Backspace at the start: a nested entry moves out, a heading, entry or quote becomes text, a
   paragraph joins the one above, a divider above goes away. Arrow keys at the edges go to the neighboring block.
   Markdown typed at the start (`# `, `- `) becomes the format at once. Toolbar, slash menu, search and undo work as
   in the source view and share its history. Pictures and HTML blocks show their source while written in; code
   blocks are written in monospace on their grey ground.
4. **Tables and inline formats.** **Done 2026-12-14:** cells are written one by one (Tab and Shift+Tab move, Enter
   goes down, Tab or Enter after the last row adds a row; a typed `|` is escaped); bold, italic, code and links show
   their markers only next to the cursor. Still open: the view on Markdown cards in notebooks, selecting part of a
   block together with other blocks (a selection over the edge of a block takes whole blocks).
5. **Second round of feedback.** **Done 2026-12-14:** spaces stay as typed; `#`, `-`, `1.`, `>` become their format
   only with the space after them; Enter on an empty line keeps it (a paragraph of a no-break space, `BLANK`); Tab and
   Shift+Tab nest list entries (`markdown::nest`); Delete at the end of a block joins the next one
   (`markdown::join_next`); a selection over the edge of a block selects whole blocks, as in Notion (Shift+arrows, a
   drag from block to block, Shift+click, Ctrl+A twice): copy and cut give their Markdown, Delete removes them,
   typing replaces them (`markdown::remove_lines`); right click or long press on a table cell opens a menu for rows
   and columns and deleting the table (`markdown::edit_table`), Backspace in an empty row removes it; Enter continues a
   quote, and Enter on an empty quote paragraph, an empty last code line or an empty last table row leaves the block,
   as does the down arrow below the last block.
6. **Third round of feedback.** **Done 2026-12-15:** bold, italic and strikethrough switch like in a word processor
   (`markdown/emphasis.rs`): a selection that holds the format anywhere loses it there, the parts outside keep it, the
   next press formats the whole selection and joins it with formatted text right beside it; the selection stays, and
   new markers never cross those of other formats. Enter in a quote goes on with a line break (two spaces at the
   end of the line, shown by every Markdown reader) instead of a new paragraph with `>` between; each line after a
   line break is a block of its own (`Block::line`), and Backspace at the start of one joins the line above. A quote
   is drawn with one bar from its first to its last block, so its lines and paragraphs no longer look like several
   quotes.

### 2026-12-14 · Editing coordinate systems with the pen

The requested interaction covers picking a signal under the pen, editing any cycle without losing the endpoints,
pinning the phase, changing line styles and colors, handwritten digits, equations, adaptive ramps and optional
two-second suggestions. See [Coordinate systems and signals](COORDINATE_SYSTEMS.md) for the controls and tests.

## 2026-12-16: Pomodoro cycle and to-do app interface

Implemented:
- The focus timer is a real Pomodoro cycle (`kritzel-core/src/focus_cycle.rs`): focus, short break, focus, … and a long
  break after a set number of rounds. Lengths, rounds and "start the next phase automatically" are set in the timer menu
  under "Timer-Einstellungen …" (`focus.json` beside the configuration). Without auto-start the next phase waits for a click.
- **Kritzel Tasks Protocol v1** (`docs/TASK_PROTOCOL.md`, `kritzel-core/src/task_protocol.rs`, `tasks_host.rs`): an open
  REST/JSON interface, so every to-do app can be connected (tasks, tags, timer entries, tick off). The user enters the
  server address and a token; the app announces what it can do in `GET /kritzel/v1/info`.
- Choosing a task starts a focus phase with its estimate; phase start and end are reported as timer entries, and the task
  can be ticked off from the timer menu (only on the user's click).

Tracked for later: sound at the phase change, focus statistics per day, adapters for Todoist, Microsoft To Do and
Nextcloud Tasks onto the same `Task` type, a folder variant of the protocol (JSON files) for the browser and Android,
and a switch for the `tasks` query by tag in the menu.

**2026-12-16 (later):** the to-do app can pause, resume and stop the running timer (`timer_control` in the Kritzel Tasks
Protocol: `state` of the open timer entry, Kritzel reports its own pause/resume and polls every 5 seconds).

**2026-12-17:** Todoist adapter for the focus timer (`kritzel-core/src/todoist.rs`, `tasks_host.rs`): choose the service
in the timer settings, paste the personal API token; today's, overdue and undated tasks appear in the timer menu with
their durations, and a task can be ticked off. Still open: Microsoft To Do and Nextcloud Tasks adapters, a free filter
text for Todoist, and time tracking for Todoist (it has no timer entries; a comment per phase would be one way).

## 2026-12-16: Navigation tree, importer and version restore

Goal: refine navigation, imports and version history in Kritzel's own "Ruhiges Papier" look (`widgets.rs`,
`material::card`, `new_menu.rs`) without rewriting Kritzel's architecture or hurting drawing speed.

- **Navigation tree & page list polish (first pass in `notebook_navigation.rs`):**
  - **Choose page kind on "Seite hinzufügen":** split button in the page column (`+ Seite hinzufügen | ▾`, plus right
    click / long press) so a quick click still inserts a matching page immediately while `▾` lets the user choose the
    background template (`Leer`, `Liniert`, `Kariert`, `Gepunktet` for both paper and endless pages), "Weitere Vorlagen …"
    and custom saved templates (paper notebooks), "Unterseite hinzufügen" (nested under the active page) or "Aktuelle
    Seite duplizieren".
  - **Colored group rails:** expanded section groups draw a 2 pt vertical line in the group's color alongside their
    children so nested groups stay unambiguous at a glance.
  - **Subpage hierarchy in the page list:** `↳` marker for nested pages, fold/unfold carets for parent pages with
    subpages, "Als Unterseite einrücken" / "Eine Ebene höher" / "Unterseite hinzufügen" in the page menu, and drag-onto-middle
    nesting (edges reorder with a horizontal line; middle nests as a subpage with a framed highlight and pill badge).
  - **Instant double-click inline rename:** clicking a row selects immediately while a second click within 300 ms starts
    inline renaming (no single-click delay).
  - **Resizable columns (desktop):** drag handles between the section and page columns and on the navigation's right
    edge, persisted in settings (`navigationSectionsWidth`, `navigationPagesWidth`).
- **Navigation tree, next stage:**
  - **Two-step collapse to a slim section rail:** first click collapses the section column (leaving pages), second click
    collapses to a ~44 pt icon rail with colored section dots/rings for one-click section switching.
  - **Inline quick search & footer places:** compact search field at the top of the navigation (title hits first, cached
    content snippets below, zero per-frame work while writing), plus quick jumps to Recent/Favorites and Trash.
- **Calm 2-step import dialog & non-modal progress (`folder_import.rs`):**
  - Reuse `widgets::option_card` for clear one-question-at-a-time screens (e.g., source choice → picked items with
    structure choice cards) instead of crowding all options onto one screen.
  - Show long imports in a non-modal floating progress card so users can keep reading or open already-imported notebooks
    while the rest finishes in the background.
- **OneNote `.onepkg` & Microsoft Graph cloud import with InkML (`kritzel_core::onenote`):**
  - **`.onepkg` packages:** single-pass Microsoft Cabinet (LZX) extraction in Rust with bounded decompression budgets,
    parallel `.one` parsing and explicit reporting of failed sections instead of silently omitting them.
  - **Microsoft account import with real handwriting & pressure:** reuse Kritzel's existing OneDrive/Graph OAuth
    (`onedrive.rs`) and InkML reader (`interchange/inkml`) via `includeinkML=true` (multipart `application/inkml+xml`
    carries X/Y/pressure, color, width and opacity). Persist resumable progress (`donePageIds`, cross-page `linkMap`)
    across Graph `429` throttling or disconnects without overwriting user-edited pages and without auto-restarting a
    user-stopped import.
  - **`.one` parser refinements:** ink pressure channel (`DIM_P`), Office equations (`PID_MATH_OBJECTS` `0x3499`),
    superscript/subscript runs, table column widths (`0x1D66`), note tags and GUID-based `PageMetadata` matching
    (`PID_PAGE_GUID`) so reordered pages never swap titles.
- **Element-level visual restore in Version History (`versions_ui.rs`):**
  - Add an "Änderungen zeigen" switch, per-element "Geändert / Gelöscht" badges with one-click "Wiederherstellen" /
    "Kopieren" for a single box or stroke group, and "Als Kopie wiederherstellen" alongside full version restore.
- **Onboarding & notebook merge:**
  - Lightweight code-drawn first-run hints (theme-aware, never stale) that also detect existing synced folders on a second
    device; merging notebooks into groups with single-step Ctrl+Z undo.

## 2026-12-17: Paper of new notebooks as a general setting

- **New notebooks take the paper of the last one:** a new notebook copies the paper (size and template) of the most
  recently used notebook in the same folder, then of the storage location, instead of the fixed default. It came with the
  iPad Workspace view (removed again, see `AGENTS.md`, "One app, not one per developer"), where it only applied to that
  view. Wanted later as an ordinary setting next to "Neue Hefte" that every view respects, not as a mode branch.

## 2026-12-18: Coordinate systems with the pen, picture menus, phasors and control engineering

User feedback: "With the pen I cannot reliably lengthen, resize and drag the coordinate system. The menu of a selected
coordinate system is not intuitive and not pretty. With two sine curves I want to say: make me a transfer function,
show it in polar form and in the complex plane. Make the coordinate system the universal tool for higher mathematics
and electrical engineering: complex plane, transfer functions, phase shift, Fourier, z- and s-transform, signals and
systems, control engineering, with perfect UX." Design and state in `docs/COORDINATE_SYSTEMS.md`, section 3.9.

Done:
- Pen grips for charts: move (top left), resize width and height on their own (bottom right), axis ends as pills
  grabbed short of the arrow tip, half steps, a ghost line while dragging, grips visible on hover.
- Picture menus: chart kinds and signal forms as tiles with small pictures; bar buttons with picture or icon and a short
  name; "Ansicht" with a segmented grid row and switches; short hints.
- Two sines → `H(jω) = Y/X` at their frequency: polar, exponential and cartesian form, dB, lead/lag and `Δt`, phasor
  diagram in the complex plane (phasors as arrows, `H` dashed, `Δφ` as an arc); fundamental for other periodic forms.
- H(s) → Nyquist plot with phase and gain margin and closed-loop stability, step response with final value,
  overshoot, rise and settling time, closed loop `T = H/(1 + H)` as a new s-plane.

Derived wishes (open, roughly in order of value per effort):
- **Root locus** over a gain K for an s-plane (poles of `den + K·num` while K runs), with K readable by dragging along
  the locus.
- **Phasor arithmetic and impedances:** add two phasors in the diagram (parallelogram), `Z = R + jωL + 1/(jωC)` typed or
  from drawn components, current and voltage phasors of a series/parallel circuit, power triangle (P, Q, S, cos φ).
- **Convolution and correlation** of two signals beside them (`rect ∗ rect = triangle`, discrete `y = x ∗ h`),
  with the mirrored, shifted operand shown while dragging τ.
- **Bode markers:** corner frequencies, −3 dB point, phase and gain margin drawn into a Bode pair, asymptotes on demand.
- **PID and standard blocks:** pick P, PI, PD, PID, PT1, PT2, IT1, dead time (Padé) with sliders; writes `H(s)` and
  updates Bode, Nyquist and step response beside it.
- **Lead/lag between curves on the time chart:** drag a measuring bracket between two zero crossings, it shows `Δt`
  and `Δφ` (the inverse of the phasor view).
- **Fourier series:** coefficients aₙ, bₙ or cₙ of a periodic signal as stems beside it, partial sums with a slider
  (Gibbs).
- **Laplace/z table lookup in the formula box:** the transform of a recognized signal (`e^(−at)·ε(t) ○—● 1/(s + a)`)
  as a row.
- **Sampling and aliasing:** x(t) → x[k] with a chosen Ts, the periodic spectrum, reconstruction.
- **State space:** `ẋ = Ax + Bu` typed as a small matrix, poles = eigenvalues, step response.
- **Complex numbers on their own:** a point drawn into the complex plane shows `a + jb`, `r∠φ`, `r·e^{jφ}`; conjugate,
  sum and product of two points with arrows.

Second round, same day ("I often hit the function when I wanted to resize the chart; a drawn sine must ask whether it
is y or which time range; with two sines it should guess H(jω) or Bode; with three sines show their phase shifts").
Design in `docs/COORDINATE_SYSTEMS.md`, section 3.10.

Done:
- First the whole, then the part: the first tap on anything in a chart selects the chart, the second tap on a curve
  selects that curve; dragging on a curve that is not selected moves the whole chart; the chart's visible handles win
  over a selected curve's line; hidden handles no longer catch the pen.
- A drawn wave asks for its kind and then its axis (ωt in π, t in ms at 50 Hz, t in s, without unit; y(x) with x in
  π); "In Koordinatensystem ▾" offers the same choices.
- Proposals in the bar (wand icon): two sines → `H(jω) = x₂/x₁` and phasors, three → phasor diagram first, input and
  response → Bode, one sine → phasor, otherwise the spectrum; s-plane → Bode and step response.
- Phasor diagram of any number of sines: shifts against the first as arcs, the sum phasor (superposition), a zero
  sum and the symmetric three-phase system named.

Derived wishes (open):
- **Units through the transforms:** a time axis `t/ms` gives a spectrum in `f/kHz`, `t/µs` → `f/MHz`; the Bode plot of
  two signals in Hz of that unit.
- **Line-to-line voltages:** for three phasors, `U₁₂ = U₁ − U₂` (√3 and +30°) and the star/delta picture on request.
- **Propose without selecting:** after drawing the second sine of one frequency into a chart, a short offer bubble
  (like the one after a sketch) with `H(jω)` and `Zeiger`, ignorable.
- **Drag a phasor:** dragging a phasor tip in the diagram changes amplitude and phase of its sine in the time chart
  (two-way link), the sum and arcs follow.
- **Measured point in Bode:** two sines give one point of H(jω); place it into a Bode pair and fit a PT1/PT2 through
  it on request.

Third round, same evening (screen recording of a user test, findings with timestamps and causes in
`docs/COORDINATE_SYSTEMS.md`, section 3.11). Next, in this order:
- **Live link between source and derived charts** (most wanted): a phasor plane, spectrum, Bode plot or s-plane made
  from a chart follows every change of its source signals (drag, typed formula, new or deleted signal), keeps its
  own colours and line styles, shows "↔ aus x(t)" and can be frozen; recomputed only on a change of the linked
  chart, at most every 100 ms while dragging, never during a stroke. Later two-way (drag a phasor, the sine follows).
- **One look for all charts:** the complex, s-, z- and phasor plane are transparent like signal charts and follow
  theme and paper (today a white box from the legacy default); grid, numbers, background and hand-drawn are the same
  "Ansicht" switches for every kind.
- **No pop-ups:** replace the modal "Achsen & Darstellung" dialog with direct work on the chart (axis ends, tick
  numbers as inline fields) and the "Ansicht" dropdown that applies at once.
- **A phasor plane is not an s-plane:** its own role, bar and hint; arrows named "Zeiger X₁" without "Fläche"; an
  empty phasor plane keeps its role.
- **Segment rows that fit their words:** measured cell widths instead of a fixed 54 pt; "Nur Achsen" and the number
  switches agree.
- **Placement:** results, formula boxes and menus stay in the visible area beside the source, never over another
  chart; the "ƒ(x) Formeln" tab never covers the bar; the kind menu flips up or scrolls at the screen edge.
- **Offer for plain ink:** a freehand ink wave gets the chart offer like a snapped one; two crossing strokes become a
  coordinate system.
- **Stable areas:** a hatched area keeps the curves it was drawn between when a new curve is drawn into the chart.
- **Grips on light paper** as outlined icons, not grey blobs; English entries for "x-Achse", "y-Achse", "von",
  "Spektrum frei".

**Done 2026-12-19** (details in `docs/COORDINATE_SYSTEMS.md`, section 3.12): live links with "↔ x(t) ▾" (show the
source, unlink), recomputed once per change and in the same undo step as the source change; transparent planes and
Bode charts; one "Ansicht ▾" with grid, numbers, white background, hand-drawn, axes fields, scales and digit height
instead of the "Achsen" dialog; the phasor plane as its own kind with named phasors and no "Fläche"; measured segment
rows; results, formula boxes and tabs placed beside the source inside the view; plain ink waves and an ink axis
cross (also T or L shaped, with drawn arrowheads) become one chart with its signals; filled areas keep their curves;
grips drawn on the paper with an accent that stands out; English entries for the new and the four listed texts.
Still open: a tapped tick number as an inline field, arrowheads drawn as separate strokes, the two-way link (drag a
phasor, the sine follows).

**Done 2026-12-19, second round** (every scenario played through, `docs/COORDINATE_SYSTEMS.md`, section 3.13): words,
digits and helper lines written into a chart stay ink; a curve drawn past the arrow grows the axis; names written at
the arrow tips go with the tips (drag, move, copy, delete) and replace the chart's own names; hand-drawn axes as an L
in one stroke, with separate arrowheads, ticks (they set the unit), names and numbers become one chart that keeps the
user's labels; a new coordinate system goes beside the writing, not on it; a tapped tick number becomes a field and
relabels its axis without moving the drawing. Still open: partly erased signals keep their full range, a "1" just
below the axis can become an impulse, the two-way phasor link.

**Done 2026-12-19, third round** (`docs/COORDINATE_SYSTEMS.md`, section 3.14): erasing part of a signal shortens it
or splits it into two signals (combs and sequences lose the erased impulses and stems), so spectrum and formula box
see what is drawn; a "1" written under the time axis stays a number; dragging a phasor's tip steers its sine
(amplitude and phase, one undo step); the number field follows its chart, relabels both axes of a complex plane and
leaves the k of a sequence alone. Still open: hiding the chart's own axis name when a name is written at the tip of
an inserted chart.

**Done 2026-12-19, fourth round** (`docs/COORDINATE_SYSTEMS.md`, section 3.15): a name written at the tip of an
inserted chart replaces the chart's own name (one undo step, erasing it brings the name back); the pieces of an
erased-apart sine are one phasor and follow its tip together, and a spectrum of that signal sees every piece; time
axes with a unit (`t/ms`) read as time everywhere. From the derived wishes above: units through the transforms
(`f/kHz`, `ω/(1/ms)`, `Δt = 0,25 ms`), the Laplace/Fourier/z pair of each signal as a formula box row, the
line-to-line phasors of a balanced three-phase system, the offer of H(jω) and phasors right after drawing a second
sine (no selecting), and the −3 dB points of a Bode magnitude. Still open from that list: root locus, phasor
arithmetic and impedances, convolution and correlation, PID blocks, a measuring bracket for Δt on the time chart,
Fourier series with partial sums, sampling and aliasing, state space, complex numbers as points, phase and gain margin
drawn into a Bode pair, star/delta picture, a measured point placed in a Bode pair.

**Done 2026-12-19, fifth round** (`docs/COORDINATE_SYSTEMS.md`, section 3.16): the phase and gain margin drawn into
the Bode pair of an s-plane, the root locus over K (asymptotes, breakaway points, K_krit, the poles for K = 1),
convolution, cross- and autocorrelation of the signals of a chart (impulses and sequences included, impossible
integrals not offered), the Fourier series with partial sums S₁ and S₉, coefficients as fractions of π, the general
term and the line spectrum, and sampling with aliasing (the alias sine through the samples, the sequence x[k]). All
linked to their source. Edge case fixed on the way: a result chart no longer lands half off a fixed page when there
is room elsewhere on it. Still open: phasor arithmetic and impedances, PID blocks, a measuring bracket for Δt, state
space, complex numbers as points, star/delta picture, a measured point placed in a Bode pair, a freely chosen T_s
and order of the partial sum.

## 2026-12-20 · Coordinate system interaction plan

1. Replay lasso, finger, pen and cancellation around the same chart. Keep a whole graph together without taking
   surrounding notes. Respect explicit selection, locks and strict enclosure.
2. Check constants in both directions, including pen lift jitter, against short marks and slopes. Grow fills with
   unbounded lines, preserve deliberate segments and vertical borders, and check undo and integral values.
3. Check transform eligibility against actual operands and distinguish exact line spectra from finite windows.
   Make sampling interval and Fourier order editable without losing the link to the source.
4. Extend the existing handwriting editor to chart letters, Greek symbols and operators. Check contrast and
   hierarchy on transparent and opaque plots, including Bode and complex axes.
5. Follow up with independent model and rendering tests for double integrals, oriented boundaries and 3D surface
   patches (including spherical coordinates, normals and area elements). Keep these distinct from planar fills.

Implemented in this round (details in section 8 of COORDINATE_SYSTEMS.md): lasso geometry and signal selection,
finger guard, constant recognition and preset, area refitting and copy references, DC and finite sine spectra,
Bode input filtering, adjustable sampling interval and partial sum order, handwriting groups and adaptive pen guides.
Remaining tasks include the 3D work above, a draggable Δt bracket, complex point input, phasor arithmetic and
impedances, star/delta diagrams, PID blocks, state space and measured Bode points.

## 2026-12-20 · Interactive 3D and remaining signal tasks

Plan and checks in COORDINATE_SYSTEMS.md section 9. Added parameterized teaching models for double, surface,
spherical and boundary integrals, signed flux and circulation. Added the Δt bracket, complex measurements,
phasor operations, series RLC and parallel impedances, balanced star/delta vectors, PID and a two-state SISO
transfer function, grouped Bode measurements, cross-chart Bode, two reconstruction choices, signal sum,
a sliding convolution product and smaller result placement. General fields and surfaces, physical wiring
schematics, a controller block editor, higher-dimensional state spaces and fully occupied pages remain open.

## 2026-12-21 · Free functions, drawn bounds and chart stability

1. Extend shared plot expressions to x and y without changing one-variable equations.
2. Draw an outer boundary, holes or islands in a temporary top view. Check closure, intersections, cancellation
   and undo. Support rectangles, snap and numeric limits between curves.
3. Verify signed volume, surface area, flux and circulation against known examples and inspect the example notebook.
4. Fix the linked-chart crash and stale tint during resize, then replay the s-plane and z-plane interactions.

Implemented in COORDINATE_SYSTEMS.md section 10. Follow-up work includes parametric surfaces, custom vector
fields and physical stylus checks. The current mesh and integral are bounded numerical approximations.

## 2026-12-21 · Chart interaction audit

1. Check pen proposals with circuit tools enabled and distinguish actual components, free axes and waves.
   Compare drift, lift hooks and held lines against genuine periodic signals at several zoom levels.
2. Exercise the full fill lifecycle, including re-marking a face, switching scope, crossing a curve with
   scratch-out enabled, changing sign, deleting the source, undo and reopening the notebook.
3. Enter a constant beyond the visible scale. Move from the chart to its formula tab, edit a formula,
   resize the legend and check the saved size. Make the time measurement directly editable.
4. Compare the chart across a page boundary, on light and dark paper, with an opaque backing and over images.
5. Write a one-line formula directly beside the chart and update the graph after a pause. The recognizer supports
   separate symbols and saved handwriting samples.

## 2026-12-22 · Coordinate systems without pop-ups

The formula window, the footer and the choice boxes of the previous round were replaced after user feedback ("I want to
draw or write right in there").

1. Formulas are part of the page, in the user's handwriting or in print (`Aa`), and zoom, print and export with it.
2. One reader for hatching, whether scribbled or drawn as parallel lines. Letters beside a curve stay writing.
3. One quiet strip at the lower edge for questions. In doubt the stroke stays as drawn.
4. Numbers step aside for curves, and all lettering stays readable on every paper.
5. Menus open below the bar in the size of their content, in both views and in small windows.

Shared editor and model changes are documented in COORDINATE_SYSTEMS.md section 11.
Physical pen checks on each platform, connected handwriting and stacked fractions remain open.

## 2026-12-23 · Handwritten charts and solutions

1. Charts look drawn by hand as a whole: axes, ticks, curves and fills, not only the numbers.
2. An area and its integral share a color and a letter.
3. A wave on empty paper offers pictures of the result instead of questions.
4. Impulses of one color stand in one equation.
5. Transforms can write the steps of the solution beside the result.
6. `H(z) = Y/X`, a line of best fit through drawn points and probabilities under a normal density.

Details are in COORDINATE_SYSTEMS.md section 12. Open: steps for typed equations that are no signal form, partial
fractions of higher order, hypothesis tests with other distributions, and vector fields and surfaces drawn by pen.
