<div align="center">

<img src="kritzel-desktop/assets/icon.svg" width="112" alt="Kritzel icon">

# Kritzel

**Handwritten notes, exercise sheets and endless whiteboards — made by students, for students.**<br>
*Von Studierenden für Studierende: dein Heft für Vorlesung, Übungsblatt und Lernplan.*

![Rust](https://img.shields.io/badge/Rust-one%20codebase-B7410E?logo=rust&logoColor=white)
![Windows](https://img.shields.io/badge/Windows-native-0A60EE?logo=windows&logoColor=white)
![Linux](https://img.shields.io/badge/Linux-native%20%C2%B7%20Wayland-0A60EE?logo=linux&logoColor=white)
![Android](https://img.shields.io/badge/Android-tablet-16934F?logo=android&logoColor=white)
![Browser](https://img.shields.io/badge/Browser-WebAssembly-6A2FD0?logo=webassembly&logoColor=white)

<img src="docs/media/hero.gif" width="860" alt="Writing the solution of an exercise sheet in Kritzel: highlighter, blue ink, red check mark">

</div>

Kritzel is a pen-first note app for laptops with a pen, convertibles and tablets. Open the exercise sheet as a PDF and write
the solution right onto it, keep your lecture notes on lined or squared pages, plan the semester on an endless canvas — and
the stroke appears under the pen as fast as the hardware allows. No account, no cloud lock-in: your notebooks are files in a
folder you choose.

> The app speaks German (Deutsch); the code and documentation are in English.

## Why Kritzel

| | |
|---|---|
| ✍️ **Feels like paper** | The stroke is drawn in the same screen frame in which the pen moves: direct ink layer, stroke prediction, no WebView. Speed has priority over every other feature ([performance rules](docs/stift-latenz/PERFORMANCE_RULES.md)). |
| 📄 **PDFs stay PDFs** | Open a script or exercise sheet directly — no import copy. Your notes are stored inside the same PDF, so every PDF viewer shows them, and Kritzel can edit them again later. |
| 🗂️ **Organized like your studies** | Subjects with their own folders (e.g. `Mathe/`), notebooks as tabs, tab groups, page sidebar, bookmarks, search. |
| 🔁 **Coming from OneNote?** | The **OneNote importer** brings sections and whole notebooks along: ink stays editable, printouts become sharp PDF pages, tables become linked tables, attachments come with them. |
| ☁️ **Your files, your sync** | Sync via any folder (Nextcloud, OneDrive, Syncthing clients) or directly with OneDrive and Nextcloud. Conflicts are merged per stroke, not per file. |
| 💻 **Laptop and tablet** | Native on Windows and Linux (Wayland tablets included), as the Android tablet app, and as the same app in the browser (WebAssembly) — the way onto the iPad until a native iPad app exists (not tested on the iPad yet). |

## Three kinds of notebooks

<img src="docs/media/modes.gif" width="860" alt="Switching tabs between a squared notebook, an endless mind map and a PDF exercise sheet">

| 📒 Pages | ♾️ Endless canvas | 📄 PDF |
|---|---|---|
| Lined, squared, dotted and 13 more paper templates, A4/A5, portrait or landscape. Flip page by page or scroll through the whole notebook. | Unlimited space in every direction — mind maps, derivations that don't fit on a page, sticky notes, linked Excel tables with charts. | Open a PDF directly or take it over as a notebook. Highlighter goes *behind* the text, ink on top. |

Start any of them from the library — including **OneNote import**:

<img src="docs/media/library-new.png" width="640" alt="Library with the New menu: notebook, paper pages, endless notebook, template, open PDF, OneNote import">

## Showcase

### Select PDF text with the mouse, write with the pen

Drag the mouse over the text of a PDF and it is selected and copied, like in a PDF viewer — no tool switch. The pen keeps
writing. Comment the selection with one click.

<img src="docs/media/pdf-text.gif" width="860" alt="Mouse selects a sentence of the PDF, the text is copied and can be commented">

### Print the endless canvas the smart way

Exporting an endless canvas first shows the PDF pages as frames on the canvas: choose A5, A4, A3 or Letter, portrait or
landscape, fitted to the width, real size or everything on one page. Page breaks fall **between your lines**, not through
your handwriting; empty pages are left out. Drag frames, resize them at the corners, add or remove pages.

<img src="docs/media/print-preview.gif" width="860" alt="Print preview of an endless mind map with A4 portrait, landscape, real size and one page">

### Full view

Hide everything but the page — the pens float at the top edge, Esc brings the ribbon back. In full screen the frame can even
bypass the compositor, so the ink gets faster still.

<img src="docs/media/full-view.gif" width="860" alt="Full view: header and ribbon disappear, a floating pen bar remains">

### Dark or light

Late-night study session or bright lecture hall: switch between dark and light (or follow the system) in the settings.

<img src="docs/media/theme.gif" width="860" alt="The same page fading between dark and light theme">

### Settings that show what they do

Pick the color scheme and the layout from pictures; writing aids like *draw and hold*, math mode, smoothing and pen
prediction play a short preview of what they change.

<img src="docs/media/settings.gif" width="860" alt="Settings: switching dark and light from picture tiles, animated previews of the writing aids">

## Everything else

**Writing**
- Fountain pen, ballpoint, pencil, brush, calligraphy nib, colored pencil and highlighter, with pressure; pen sets and palettes
  (GIMP/Xournal++ `.gpl` import).
- *Draw and hold* turns a rough circle, arrow or rectangle into a clean shape; ruler; snapping to lines and corners.
- Math mode: handwritten fraction bars, roots and double underlines become tidy math.
- Text boxes (also in a handwriting font), lists, links; comments with margin cards — like in Word.
- Lasso with a context bar: move, scale, rotate, straighten handwriting, copy between notebooks.

**Studying**
- Study mode: cover answers with tape and reveal them page by page or all at once.
- Insert tasks from an exercise sheet, clip parts of PDFs (with transparent background), extract PDF text.
- Screen clip from any other program (lecture slides in the browser, a video …) straight into the notebook — also on a pen
  button.
- Second notebook or PDF side by side.

**Files and sync**
- Own open format `.kritzel` (ZIP with JSON pages); export as vector or image PDF.
- Notes on a PDF are written into the same file as an incremental update; untouched PDFs stay byte for byte unchanged.
- Folder sync, OneDrive and Nextcloud (WebDAV) built in; per-element three-way merge instead of conflict copies.

## Get Kritzel

**Ready-made programs:** the workflow *Native Rust-App* (`.github/workflows/desktop.yml`) builds Windows and Linux programs;
download the artifact of the latest successful run.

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
| Linux | native, Wayland tablet protocol and X11; optional direct hidraw path |
| Android tablets | native app "Kritzel Neu" from the same Rust code |
| Browser | the same app as WebAssembly; on the iPad the interim way until a native iPad app exists (not tested there yet) |

## For developers

Kritzel is **one Rust codebase**: a shared core (`kritzel-core`: format, geometry, PDF, sync, prediction) and one shared UI
(`kritzel-desktop`, egui + wgpu) for every platform. Anyone working on the code (human or AI agent) reads
[AGENTS.md](AGENTS.md) and [ARCHITECTURE.md](ARCHITECTURE.md) first.

| Folder | Contents |
|---|---|
| `kritzel-core/` | Rust core without UI: format `.kritzel` v1, geometry, selection, clip, merge/conflicts, sync rules (OneDrive, Nextcloud), PDF, print frames, pen prediction |
| `kritzel-desktop/` | Shared UI `kritzel_ui`: native app (`src/main.rs`), browser host (`src/web.rs`, `web/`), Android host. Patched `winit`, `egui-wgpu`, `octotablet` under `vendor/` |
| `kritzel-android/` | Android app: launcher for the shared UI, APK build without Gradle |
| `kritzel-ffi/` | UniFFI bindings of the core for Kotlin and Swift (iOS prepared) |
| `docs/` | Documentation; README pictures in `docs/media/` |
| `tools/`, `trainingsdaten/` | Measurement and training tools; recordings stay local |
| `claude/` | Example notebooks for every visible feature (`beispiele/`) |

```bash
cargo test -p kritzel-core && cargo test -p kritzel-desktop
cargo clippy -p kritzel-core -p kritzel-ffi -p kritzel-desktop --all-targets -- -D warnings
```

The pictures and animations in this README are recorded from the real app without a window
(`cargo test -p kritzel-desktop --lib readme_media -- --ignored --test-threads=1`, then
`tools/readme/make_media.sh`); all notebooks in them are made up.

**Documentation:** [architecture](ARCHITECTURE.md) · [Android](docs/ANDROID.md) ·
[platform differences](docs/PLATFORM_DIFFERENCES.md) · [feature wishes](docs/FEATURE_WISHES.md) ·
[product plan](docs/PRODUCT_PLAN.md) · [Nextcloud](docs/NEXTCLOUD.md) · [OneNote import](docs/ONENOTE_IMPORT.md) ·
[pen latency](docs/stift-latenz/README.md) · [example notebooks](claude/beispiele/README.md)

## License

The repository does not contain a project license file yet. Vendored third-party code keeps its own license:
`kritzel-desktop/vendor/` (`winit`, `egui-wgpu`, `octotablet`) and `kritzel-core/vendor/hayro`, see the license files there.
