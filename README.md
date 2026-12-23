<div align="center">

<img src="kritzel-desktop/assets/icon.png" width="112" alt="Kritzl icon">

# Kritzl

*(formerly known as Kritzel)*

**[kritzl.org](https://kritzl.org)** · [Download](https://github.com/DukeDuneMessiah/Kritzel/releases) · [Switch from OneNote or Goodnotes](https://kritzl.org/switch)

**Handwritten notes, exercise sheets and endless whiteboards — made by students, for students.**<br>
*Von Studierenden für Studierende: dein Heft für Vorlesung, Übungsblatt und Lernplan.*

![Rust](https://img.shields.io/badge/Rust-one%20codebase-B7410E?logo=rust&logoColor=white)
![Windows](https://img.shields.io/badge/Windows-native-0A60EE?logo=windows&logoColor=white)
![Linux](https://img.shields.io/badge/Linux-native%20%C2%B7%20Wayland-0A60EE?logo=linux&logoColor=white)
![Android](https://img.shields.io/badge/Android-tablet-16934F?logo=android&logoColor=white)
![Browser](https://img.shields.io/badge/Browser-WebAssembly-6A2FD0?logo=webassembly&logoColor=white)
![English and German](https://img.shields.io/badge/UI-English%20%C2%B7%20Deutsch-555)

<img src="docs/media/hero.gif" width="860" alt="A tour through Kritzl: writing on a PDF problem set, a mind map on an endless canvas, an Excel table with a live chart, math that tidies itself up, then all four side by side">

</div>

Kritzl is a free, open-source OneNote and Goodnotes alternative: a pen-first handwriting app for laptops with a pen, convertibles and tablets. Open the exercise sheet as a PDF and write
the solution right onto it, keep your lecture notes on lined or squared pages, plan the semester on an endless canvas — and
the stroke appears under the pen as fast as the hardware allows. No account, no cloud lock-in: your notebooks are files in a
folder you choose, synced with your own Nextcloud or OneDrive if you like.

> The project is being renamed from **Kritzel** to **Kritzl**. The app, file names (`.kritzel`), packages and this
> repository still carry the former name.

## The best of OneNote and GoodNotes

| From OneNote | From GoodNotes | Only in Kritzl |
|---|---|---|
| Notebooks as tabs, a ribbon with Draw · Insert · Page · Study | Real pages: lined, squared, dotted, A4/A5, flip or scroll | **Speed first:** the stroke under the pen, measured on every change |
| Endless canvas for mind maps and long derivations — in the same notebook as paper pages | PDFs to write on, highlighter *behind* the text | **PDFs stay PDFs** — your notes go into the same file |
| Pages and subpages in a navigation tree | Floating pen bar and a calm, full-screen page | **Files in your folder**, synced with Nextcloud, OneDrive or Git |
| Excel and CSV tables right on the page, with charts | Study mode: tape over the answers | **[Coordinate systems](#engineering-and-math-draw-it-and-read-off-the-answer)** that turn your sketch into curve, formula and integral; math mode that learns your handwriting |
| **OneNote importer** for sections and whole notebooks | **Goodnotes importer** for notebooks and whole folders | Markdown notes, a focus timer, print frames for the endless canvas, Linux and Wayland |

## Engineering and math: draw it and read off the answer

Problem sets are full of sketches: a signal, the area under a curve, a spectrum, poles and zeros, a fit through measured
points. In Kritzl the sketch **is** the calculation. Draw it with the pen, and the clean curve, its formula and the result
stand on the page in your handwriting. No dialogs, no typing, and every number stays linked to the drawing.

**Sketch a wave on an empty sheet.** Small pictures below it show what it could be: seconds, angles in π, 50 Hz mains, a
function or a sequence. Tap one and the axes, numbers and formula are there; another tap changes your mind.

<img src="docs/media/chart-sketch.gif" width="860" alt="A hand-drawn wave on an empty sheet gets a row of pictures below it; tapping one adds axes in multiples of pi and the formula, tapping another changes them to milliseconds">

**Scribble into an area to get its integral.** A few strokes fill the face between the curve and the axis, or between two
curves, and write the integral in the same color, lettered A₁, A₂ … as on paper. One tap fills all arches at once. Drag the
curve and the areas and integrals follow; the eraser takes an area away and leaves the curve.

<img src="docs/media/chart-area.gif" width="860" alt="A hand-drawn sine gets its formula; two scribbles fill an area above and one below the axis with their integrals A1 and A2; dragging the sine flatter updates both values">

**Transforms with the steps written out.** Impulses of one color become one equation; one tap gives its z-transform with poles
and zeros in the unit circle, and *Write down the steps* adds the solution line by line.

<img src="docs/media/chart-ztransform.gif" width="860" alt="Three hand-drawn impulses become one equation, a tap on X(z) shows poles and zeros in the unit circle, another tap writes down the whole solution">

**Spectra that stay linked.** The spectrum of a drawn pulse stands below it. Make the pulse wider and watch the spectrum get
narrower while you drag.

<img src="docs/media/chart-spectrum.gif" width="860" alt="A hand-drawn rectangular pulse and its magnitude spectrum; dragging the pulse wider makes the spectrum narrower and higher">

**Statistics.** Dot in your measured points and get the line of best fit with means, slope, intercept and correlation, or put in
a normal distribution whose filled area is the probability.

<img src="docs/media/chart-fit.gif" width="860" alt="Five hand-drawn points, the line of best fit chosen from the insert menu, and the calculation of slope, intercept and correlation written beside it">

Also there: steps, ramps, triangles, sawtooth and exponential signals, Dirac impulses, transfer functions `H(s)` and `H(z)` with
Bode plot and impulse response, phasors, and double and surface integrals. Formulas can be handwritten or printed, and every
automatic step can be undone with one tap. More in [docs/COORDINATE_SYSTEMS.md](docs/COORDINATE_SYSTEMS.md).

## Two views — pick yours

The **Ribbon view** keeps every notebook one click away as a tab, with a ribbon on top. The **classic view** gives the
page more room with floating bars, like GoodNotes. Switch any time in the settings.

<img src="docs/media/views.gif" width="860" alt="The same notebook in the Ribbon view with tabs and ribbon, then in the classic view with floating bars">

Everything sits where you would look for it — pens, shapes and the paint bucket under *Draw*; PDFs, images, tables,
charts, coordinate systems, screen clips and the OneNote import under *Insert*; paper, templates and the page list under
*Page*; the tape and the focus timer under *Study*:

<img src="docs/media/ribbon.gif" width="860" alt="Clicking through the ribbon sections Draw, Insert, Page and Study">

## Pages, OneNote page, endless canvas or PDF

<img src="docs/media/modes.gif" width="860" alt="Squared pages scrolling by, a OneNote-style page that stays pinned to the top left when zooming out, an endless mind map zooming out and moving in every direction, a PDF problem set">

| 📒 Pages | 🗒️ OneNote page | ♾️ Endless canvas | 📄 PDF |
|---|---|---|---|
| Lined, squared, dotted, Cornell, music staff and more paper templates, A4/A5, portrait or landscape. Flip page by page or scroll through the whole notebook. | Starts at the top left and grows to the right and down as you write — with a firm edge, exactly like a OneNote page. | Room in every direction — mind maps, derivations that don't fit on a page, sticky notes, linked Excel tables with charts. Zoom out for the big picture. | Open a PDF directly or take it over as a notebook. Highlighter goes *behind* the text, ink on top. |

An endless notebook is a OneNote page or a free canvas — chosen once in the settings or per notebook under *Page*. One
notebook can **mix both kinds**: add a squared paper page after an endless brainstorming page, or the other way round. The
page list (a click on the `1 / 4` pill, or *Page › Pages*) shows every page with its subpages; with the navigation open,
pages and subpages form a tree you can fold, indent and reorder by dragging.

## Showcase

### PDF side by side — clip what you need

Open the problem set or the lecture slides next to your notes. Drag a frame over the PDF with the **clip tool** (also on a
pen button) and paste the part into your notes — with a transparent background, ready to be solved right underneath.

<img src="docs/media/split-clip.gif" width="860" alt="Problem set PDF opened next to the notes, a frame drawn over problem 2, pasted into the notes and solved by hand">

### Select PDF text with the mouse, write with the pen

Drag the mouse over the text of a PDF and it is selected and copied, like in a PDF viewer — no tool switch. The pen keeps
writing. Comment the selection with one click.

<img src="docs/media/pdf-text.gif" width="860" alt="Mouse selects a sentence of the PDF, the text is copied and can be commented">

### Excel, CSV and charts on the page

Drop an `.xlsx` or `.csv` onto the page: it becomes a live table. Edit a cell right there — the file is updated and every
chart made from it redraws. Line, column, point and pie charts, also on the endless canvas.

<img src="docs/media/tables.gif" width="860" alt="A lab table on an endless canvas; a missing value is typed in and the line chart extends">

### Paint bucket

Draw a closed shape by hand and tap inside it: the bucket fills exactly the area your ink encloses, below the ink —
also the overlap of two circles, a notch or a ring with a hole. Opaque or tinted, hatched, cross-hatched or solid; tap
again to recolor, or switch to *clear* to take a fill away. Fills export to PDF and SVG with their holes.

<img src="docs/media/bucket.gif" width="860" alt="Two overlapping hand-drawn circles and a house; the bucket fills the left set blue, the right one red, the overlap purple and the house yellow">

### Markdown notes, on their own or on the page

For everything you would rather type: a Markdown note is an ordinary `.md` file next to your notebooks. Write the source
and read the result side by side, or **write right in the rendered note** without seeing any Markdown, like in Notion:
Enter continues lists, Tab nests them, tables fill cell by cell, and `/` opens a menu for headings, lists, tables and
quotes. Tick off tasks, search, jump by the outline. Put a note — or one section of it — as a card onto any page or
endless canvas; a linked card follows its file, and editing the card writes back.

<img src="docs/media/markdown.gif" width="860" alt="A Markdown note with tasks and a table, first as source and preview side by side, then in the Write view">

### Math mode

Write naturally; Kritzl tidies up as you go: a crooked fraction bar turns straight as soon as the denominator is there
and **grows with the numerator**, two strokes become an equals sign, a root sign wraps around what is under it, and a double
underline marks the result. If your root or integral sign looks different from the textbook, **teach it**: write a few
examples under *Math › Teach signs* and Kritzl recognizes your own handwriting from then on.

<img src="docs/media/math.gif" width="860" alt="Writing x²+1 over 2x: the crooked bar straightens and grows, then an equals sign, a root around x and a double underline get tidied">

### Study mode

Cover the answers with tape, quiz yourself, and reveal them one by one, page by page or all at once. A **focus timer**
runs Pomodoro rounds (focus, short and long breaks) and can take its tasks from Todoist or from any to-do app that speaks
the open [Kritzel Tasks Protocol](docs/TASK_PROTOCOL.md).

<img src="docs/media/study.gif" width="860" alt="Green tape over the solutions of an exercise, then revealed">

### Print the endless canvas the smart way

Exporting an endless canvas first shows the PDF pages as frames on the canvas: choose A5, A4, A3 or Letter, portrait or
landscape, fitted to the width, real size or everything on one page. Page breaks fall **between your lines**, not through
your handwriting; empty pages are left out. Drag frames, resize them at the corners, add or remove pages.

<img src="docs/media/print-preview.gif" width="860" alt="Print preview of an endless mind map with A4 portrait, landscape, real size and one page">

### Present the endless canvas

The output frames of an endless canvas (*Share › print preview*) double as slides: present the canvas frame by frame,
like Prezi — the view glides from one frame to the next and zooms out on the way between distant ones.

### Full view, four looks, dark or light

Hide everything but the page — the pens float at the top edge, Esc brings the ribbon back. Pick a look under *Settings ›
Appearance*: **Atelier** (the default: soft slate and warm ivory), **Sage**, **Sunset** or the plain **Classic** — each
dark, light or following the system.

<img src="docs/media/full-view.gif" width="860" alt="Full view: header and ribbon disappear, a floating pen bar remains">

<img src="docs/media/theme.gif" width="860" alt="The start page in the looks Atelier, Sage, Sunset and Classic, dark and light">

### Settings that show what they do

Pick the color scheme and the layout from pictures; writing aids like *draw and hold*, math mode, smoothing and pen
prediction play a short preview of what they change. Kritzl speaks **English and German** and follows your system.

<img src="docs/media/settings.gif" width="860" alt="Settings: switching dark and light from picture tiles, animated previews of the writing aids">

## Coming from OneNote or Goodnotes?

Bring your notes with you: the importers keep handwriting editable and never change your originals
([step by step](https://kritzl.org/switch)).

- **OneNote importer:** takes single sections (`.one`) or whole notebook folders — handwriting stays editable ink, printouts
  become sharp PDF pages again (redrawn from the original PDF), images, text, links and Excel tables come along, and section
  groups become folders. Your OneNote files stay untouched.
- **Goodnotes importer:** reads Goodnotes notebooks (`.goodnotes`) directly — single files or a whole exported folder tree,
  whose folders become Kritzl folders. Handwriting, highlighter, shapes, pictures and text boxes become editable, the PDF
  pages and paper templates stay as background, and infinite whiteboards become endless notebooks.
- **PDFs from Goodnotes, browsers and other apps:** *Open PDF* keeps handwriting, notes and text boxes stored as
  annotations (editable Goodnotes PDF export, Firefox, Edge, Acrobat) editable on top of the clean background PDF;
  Goodnotes *Infinite Space* exports open as an endless canvas. *Import PDF folder* takes a whole folder tree of PDFs.
- **Xournal++ importer and exporter:** opens `.xopp` and `.xoj` files with their PDF background, pressure-sensitive
  handwriting, highlighter, text and images, and writes notebooks back as `.xopp` (*Share → Export as …*). Shapes,
  charts, comments and other things Xournal++ cannot hold are converted or left out, as you choose in the dialog.
- **Excalidraw importer and exporter:** opens `.excalidraw` scenes and Obsidian `.excalidraw.md` notes as an endless
  canvas (free-hand with pressure, shapes, arrows, text, images, frames as print frames) and exports notebooks back.
- **More exports:** SVG (one vector file per page), PNG (one picture per page, exactly as on screen) and InkML
  (the W3C handwriting format, also importable).
  More formats are planned; how to add one is in [docs/FORMATS.md](docs/FORMATS.md).

<img src="docs/media/notebook-import.png" width="760" alt="OneNote import dialog: drop sections or a notebook folder, choose the subject and folder">

Start the importers from the library's *New → Import other file types* menu, next to notebooks, endless notebooks and PDFs
(formats that are planned but not ready yet are shown greyed out there):

<img src="docs/media/library-new.png" width="640" alt="Library with the New menu: notebook with the app default, with paper pages, endless notebook, open PDF, import other file types, new folder">

## Your files, your cloud

- **Nextcloud** built in: sign in through the browser (also with your university account and two-factor), Kritzl gets its
  own app password that you can revoke at any time. Or point a subject at a folder your Nextcloud client already syncs.
- **OneDrive** built in, or any sync client (Nextcloud, OneDrive, Syncthing) on a plain folder.
- **Git** as a storage location (desktop): closing a notebook commits, pulls and pushes. *History* shows on the pages
  what changed between versions — new strokes green, changed ones amber, removed ones as red ghosts — and *Earlier
  versions* brings an older state back beside the current one. Set up without the command line.
- Conflicts are merged **per stroke**, not per file: write on the laptop and the tablet, both versions survive. A
  conflict copy can be compared in the notebook and merged with one click.
- Every notebook is a file (`.kritzel`, an open ZIP with JSON pages); export to PDF as vectors or images.

<img src="docs/media/cloud.png" width="760" alt="Backup and cloud window with OneDrive and Nextcloud, Nextcloud chosen, address and folder">

## Built for speed

A pen app lives or dies by how close the ink stays to the pen tip. Kritzl treats latency as the most important feature:

- **The stroke is drawn in the frame in which the pen moves** — own ink layer, raw pen input (Wayland tablet protocol,
  Windows Ink with its native point history), no WebView, no Electron.
- **No waiting for the display by default:** frames go out immediately (a tear-free mode is one setting away).
- **Nothing blocks while you write:** saving, PDF rendering and sync run in the background, never between two strokes.
- **Work per frame does not grow with the notebook:** nothing in the pen path depends on how many pages or strokes there
  are — a rule every change is checked against.
- **Optional stroke prediction**, trained on real pen recordings, covers the last few milliseconds (off for new
  installations; one switch in the settings).
- **Measured, not guessed:** while writing, the app needs a fraction of a millisecond of CPU per frame (`app_write_bench`,
  median). Every change is benchmarked before it goes in, and a feature that slows the stroke counts as a bug
  ([performance rules](docs/stift-latenz/PERFORMANCE_RULES.md)).

## Everything else

**Writing**
- Fountain pen, ballpoint, pencil, brush, calligraphy nib, colored pencil and highlighter, with pressure; pen sets and palettes
  (GIMP/Xournal++ `.gpl` import).
- *Draw and hold* turns a rough circle, semicircle, straight or curved arrow, rectangle, angle or sine wave into a clean
  shape; ruler; snapping to lines and corners.
- Shapes clean, **hand-drawn** or sketchy, filled shapes hatched or cross-hatched; angles and waves with values you can
  type; blueprint paper.
- Text boxes (also in a handwriting font), lists, links; comments with margin cards — like in Word.
- Lasso with a context bar: move, scale, rotate, straighten handwriting, copy between notebooks.

**Studying**
- Insert tasks from an exercise sheet, clip parts of PDFs, extract PDF text.
- Screen clip from any other program (lecture slides in the browser, a video …) straight into the notebook — also on a pen
  button.
- Bookmarks and the PDF's table of contents in the page sidebar, search (also inside PDFs placed on an endless canvas),
  tab groups per subject, notebooks as tabs that you sort by dragging.
- The start page lists your notebooks in tab order with real page previews, recently opened ones on top.
- Pages handled like files in an explorer: select several, then change their background or paper color, export, move
  them to a new notebook or delete them at once.

**Files**
- Notes on a PDF are written into the same file as an incremental update; untouched PDFs stay byte for byte unchanged.
- PDF export as vector or image: all pages, odd or even ones, or ranges like on a printer (`1-4, 6-8, 12`), with or
  without comments, templates and comment pages.
- Subjects as folders on your disk (e.g. `Math/`), with the notebooks in a subfolder next to your PDFs.

## Get Kritzl

**Ready-made programs:** download the Windows installer (or portable executable), the Linux AppImage, Flatpak bundle or
archive, or the Android ARM64 APK from [GitHub Releases](https://github.com/DukeDuneMessiah/Kritzel/releases). Open the
APK on your tablet to install it. On Arch Linux, install `kritzel` or `kritzel-git` from the AUR
([packaging](packaging/README.md)).

**Build it yourself** (Rust stable):

```bash
cargo run --release -p kritzel-desktop                      # Windows / Linux app
kritzel-desktop/linux/install-desktop-entry.sh              # Linux: start menu entry + icon
bash kritzel-android/build-apk.sh                           # Android tablet app, see docs/ANDROID.md
node kritzel-desktop/web/build.mjs                          # browser version, see kritzel-desktop/web/README.md
```

Pen diagnostics (F12), WSL and Windows builds from WSL: [kritzel-desktop/README.md](kritzel-desktop/README.md).

| Platform | Status |
|---|---|
| Windows 10/11 | native, Windows Ink pen with pressure, eraser end and pen buttons |
| Linux | native, Wayland tablet protocol and X11; optional direct hidraw path; AppImage, Flatpak and AUR |
| Android tablets | native app "Kritzel Neu" from the same Rust code |
| iPad | experimental native build with Apple Pencil from the same Rust code ([install](docs/IPAD_INSTALLATION.md)) |
| Browser | the same app as WebAssembly |

**iPad / iOS:** the app already runs on the iPad. It is not in the App Store yet, because that is expensive for a free
student project; we are working on it. Until then you can build and install it yourself
([guide](docs/IPAD_INSTALLATION.md)).

## For developers

Kritzl is **one Rust codebase**: a shared core (`kritzel-core`: format, geometry, PDF, sync, prediction) and one shared UI
(`kritzel-desktop`, egui + wgpu) for every platform. Anyone working on the code (human or AI agent) reads
[AGENTS.md](AGENTS.md) and [ARCHITECTURE.md](ARCHITECTURE.md) first.

| Folder | Contents |
|---|---|
| `kritzel-core/` | Rust core without UI: format `.kritzel` v1, geometry, selection, clip, merge/conflicts, sync rules (OneDrive, Nextcloud), PDF, print frames, pen prediction |
| `kritzel-desktop/` | Shared UI `kritzel_ui`: native app (`src/main.rs`), browser host (`src/web.rs`, `web/`), Android host; English catalog in `i18n/en.tsv`. Patched `winit`, `egui-wgpu`, `octotablet` under `vendor/` |
| `kritzel-android/` | Android app: launcher for the shared UI, APK build without Gradle |
| `kritzel-ffi/` | UniFFI bindings of the core for Kotlin and Swift |
| `kritzel-ios/` | iPad app bundle settings; the host code is in `kritzel-desktop/src/ios.rs`, the build in `codemagic.yaml` ([Apple platforms](docs/APPLE_PLATFORMS.md)) |
| `packaging/` | AUR packages and Flatpak manifest |
| `docs/` | Documentation; README pictures in `docs/media/` |
| `tools/`, `trainingsdaten/` | Measurement, training and README recording tools; pen recordings stay local |
| `claude/` | Example notebooks for every visible feature (`beispiele/`) |

```bash
cargo test -p kritzel-core && cargo test -p kritzel-desktop
cargo clippy -p kritzel-core -p kritzel-ffi -p kritzel-desktop --all-targets -- -D warnings
```

The pictures and animations in this README are recorded from the real app without a window, with made-up notebooks and an
empty configuration (`tools/readme/record.sh`, see [tools/readme](tools/readme/README.md)).

**Documentation:** [architecture](ARCHITECTURE.md) · [Android](docs/ANDROID.md) ·
[platform differences](docs/PLATFORM_DIFFERENCES.md) · [UI style](docs/UI_STYLE.md) · [feature wishes](docs/FEATURE_WISHES.md) ·
[product plan](docs/PRODUCT_PLAN.md) · [Nextcloud](docs/NEXTCLOUD.md) · [OneNote import](docs/NOTEBOOK_IMPORT.md) ·
[file formats](docs/FORMATS.md) · [coordinate systems](docs/COORDINATE_SYSTEMS.md) ·
[tasks protocol](docs/TASK_PROTOCOL.md) · [iPad](docs/APPLE_PLATFORMS.md) · [pen latency](docs/stift-latenz/README.md) ·
[example notebooks](claude/beispiele/README.md) · [changelog](CHANGELOG.md)

## License

Kritzl is licensed under the [GNU General Public License v3.0](LICENSE) (GPL-3.0-only). Vendored third-party code keeps its own license:
`kritzel-desktop/vendor/` (`winit`, `egui-wgpu`, `octotablet`) and `kritzel-core/vendor/hayro`, see the license files there.
