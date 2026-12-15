# Testing the native Kritzel app

The native app uses egui and wgpu, without a browser or WebView. Where logic belongs is defined in
[`ARCHITECTURE.md`](../ARCHITECTURE.md).

## Windows and Linux

In the checked-out repository with Rust installed:

```sh
cargo run --release -p kritzel-desktop
```

Open a notebook or a synchronized Kritzel folder directly:

```sh
cargo run --release -p kritzel-desktop -- /path/to/notebook.kritzel
```

**WSL2 (WSLg):** start with `kritzel-desktop/wsl-start.sh [--release] [notebook.kritzel]`. The script uses X11 instead of
Wayland, because under WSLg + Wayland a click on "maximize" quits the app (`Broken pipe`). The light window frame comes from
WSLg. Pen input does not arrive under WSLg: check the pen directly under Windows. `kritzel-desktop/wsl-build-windows.sh
[target folder]` builds a Windows `.exe` directly from WSL (MinGW, target `x86_64-pc-windows-gnu`) and copies it to Windows, by
default to `C:\dev\Git\Krizel\distribution` (override with the argument or `KRITZEL_WIN_DIST`).

Under Windows use a Windows path accordingly. The default everywhere is no frame synchronization (lowest latency). Settings →
Schreiben und Radieren → "Bildwechsel" (frame presentation) or `--mailbox` (without tearing, e.g. against short black frames in
full screen) and `--vsync` change this; see `docs/stift-latenz/PERFORMANCE_RULES.md`. The workflow **Native Rust-App**
(`.github/workflows/desktop.yml`) also produces ready-made programs in GitHub Actions. After a successful run on `main`,
download and unpack the matching artifact for Windows or Linux. On every push to `main`, the **Windows release** workflow also builds the Windows program and publishes `kritzel-desktop.exe` on the GitHub Releases page. Its tag combines the package major/minor version with the unique GitHub Actions run ID. The programs are called `kritzel-desktop.exe` and
`kritzel-desktop`.

## Installing on Linux from a package

- **Arch, CachyOS, Manjaro (AUR):** `kritzel` (release) or `kritzel-git` (`dev`). Native build including the udev rule for the
  shortest pen path.
- **Flatpak (Flathub):** works everywhere, but the sandbox blocks the direct pen device, so the stroke follows the pen
  slightly later. The settings say so.

Build files and publishing steps: [`packaging/README.md`](../packaging/README.md).

## Start menu, icon and screen clip (Linux)

`kritzel-desktop/linux/install-desktop-entry.sh` (after `cargo build --release -p kritzel-desktop`) installs Kritzel for the
current user: start menu entry, icon (`assets/icon.png`) and the window icon in the task bar (under Wayland the compositor finds
it through the app ID `io.github.DukeDuneMessiah.Kritzel`). `--remove` takes it out again.

**Screen clip from another program:** `kritzel-desktop --bildschirmausschnitt` asks a running Kritzel (local socket
`$XDG_RUNTIME_DIR/kritzel.sock`) to clip, otherwise Kritzel starts and clips. The desktop's screenshot tool draws the frame
(KDE: Spectacle in region mode); the image lands in the open notebook at the insertion mark, without an open notebook on the
clipboard. With the pen from any app: KDE System Settings › Shortcuts › add the application Kritzel and give the action
"Bildschirmausschnitt in Kritzel" a key, then Drawing Tablet › pen button › that key combination. Inside Kritzel: Einfügen ›
screen clip icon, the canvas menu or the pen button action "Bildschirmausschnitt aus anderem Programm"; Kritzel minimizes itself
first. Another tool: `KRITZEL_SCREENSHOT_CMD='grim -g "$(slurp)" {out}'`.

**Screen clip on Windows:** Kritzel takes the screenshot of all monitors itself and shows it frozen; drag the
frame with the pen (Esc or "Abbrechen" cancels). The clip goes into the open notebook at the size it had on screen, with
"remove background" available right away. Triggers: Einfügen › screen clip, the pen button actions, **Ctrl+Alt+K** from every
program (Settings › Pen › Bildschirmausschnitt), `kritzel-desktop.exe --screen-clip` (a running Kritzel takes it over, e.g.
for a pen button in the Wacom driver), and side buttons bound to "Ausschnitt" or "Bildschirmausschnitt" while another program
is in front.

## Second notebook and settings

**Zweites Heft daneben** (second notebook alongside) opens the notebook picker on the right. Both notebooks use the same tools;
pages, zoom and undo stay separate. At the top right you can switch or close the second notebook; this saves. Mark a selection
with the lasso; **copy/cut** in the selection bar or **Ctrl+C/X**, tap the canvas in the other notebook and **Ctrl+V**. Images
are carried along. This clipboard applies within the app. The settings are reachable via the gear icon: color scheme,
performance display, smoothing as well as background and A4/A5 format of quick notes already work. Further Android settings are
still open.

## Checking the pen

As of 2026-11-05: adaptive prediction in the shared Rust core, also for Linux. F7/F8 change its **upper limit** (default 70 ms,
0 = off); the algorithm decides the actual horizon depending on movement/errors. `KRITZEL_PREDICT_MS=0` is the direct comparison
without look-ahead. Under Linux tablet frame times are used; Windows/egui does not deliver device times yet.
[Replays, limits and wet/dry ink](../docs/stift-latenz/ADAPTIVE_PREDICTION.md).

Insert images via the image icon. Under **Mehr (⋮)** (more) there are **PDF-Seiten einfügen** (insert PDF pages), **Bild
einfügen** (insert image) and **Seitenübersicht** (page overview). PDF pages are rendered natively in the background; the
original PDF stays stored in the notebook. PDF text is selected with **PDF-Text markieren** (select PDF text);
above a selection, **Kommentieren** comments it, **Markieren** highlights it in the current marker color and **Kopieren**
(or Ctrl+C) copies it; selecting alone copies nothing. With the switch
**PDF-Text markieren, wenn vorhanden** in the marker menu (classic view) or the pen dialog (ribbon), a marker stroke over PDF
text highlights the text line by line instead of staying a free stroke (off by default; no OCR for scans). The page overview
is also reachable via the grid icon. The ruler icon shows the ruler: move it in the middle, rotate it at the right handle, draw near an
edge.

## Selection, text, pages and export (as of 2026-11-09)

- **Selection bar:** the same order for every selection, on the left what fits the selection (width and color for ink, fill
  for shapes, align handwriting, while writing the text formats), on the right always duplicate, copy, cut, delete and **Mehr**
  (more: paste, lock, order). A mixed selection only shows what applies to all. Scaling via the corner handles. Setting
  "Auswahlleiste oben in der Mitte" (selection bar at top center): frosted glass at the top, otherwise compact dark directly at
  the selection.
- **Finger:** swiping on something not selected pans the page, tapping selects, swiping inside the selection moves it. Only the
  pen selects handwriting. A single stroke drags within the whole selection frame.
- **Lasso:** setting "Lasso wählt aus" (lasso selects): whole, half (default like Android) or touched.
- **Text boxes:** selecting (hand, lasso, frame, text tool) and writing are the same selection with the text bar; tapping again
  sets the caret. **Kommentieren** in the text bar comments the selected words (without a selection the whole box); the comment
  stays with the words when the box moves. A marked word can be formatted several times in a row via the buttons. Corners enlarge the whole box,
  left/right change the width, top/bottom make room below the text.
- **Eraser:** setting "Radiert Textfelder" (erases text boxes; default on, like Android).
- **Page sidebar:** scroll previews with the wheel or by dragging, with fling after a finger swipe; the scroll bar on the right
  shows the visible portion and can be dragged (with a page indicator). Hold for 0.4 s and drag to reorder a page.
- **Library:** notebook cards of PDF notebooks show the first PDF page. Setting "Vorschau der Hefte" (notebook preview): same size
  (default) or document format (whole first page in its format, e.g. A4 portrait, wide slide). The sort button at the right of
  the filter chips orders notebooks by name, creation date, last change (default) or file format, each ascending or descending;
  folders stay on top. **Neu › Neuer Ordner** picks the folder's color and its level (shade) like the folder's own color menu.
- **Goodnotes style (classic view):** setting in Allgemein › Darstellung. Pen, Marker and Eraser stay in the header; a
  second row below it changes with the tool: pen kinds, three thickness presets and colors (pen, color and thickness are
  chosen separately), marker widths, eraser mode/filter/sizes, shapes with one thickness and color menu, lasso shape,
  filter and mode, text defaults for new boxes ("Neue Textfelder" menu), laser dot or line. Tap the chosen preset for
  its slider and stroke type. "Leistenstil" chooses a classic light row or a modern translucent bar with labels.
- **Laser pointer:** tool in the classic header and in the ribbon's Draw section: a red line that fades after lifting,
  or only a dot. Nothing is saved.
- **Arrows:** besides line, arrow and double arrow the shape menus offer "Winkelpfeil" (right angle with a rounded
  corner) and "Freihandpfeil" (the drawn path, smoothed).
- **Tabs (classic view):** drag a tab to move it; drop it onto the middle of another tab to make a group (like Firefox). A
  group's colored label collapses or expands it; its right-click menu renames, recolors, ungroups or closes all its tabs.
  Right-click on a tab: close others / to the right, groups, **Nach Ordner gruppieren** (top folder or exact folder), show in
  folder. Ctrl+Tab / Ctrl+Shift+Tab switch tabs, Ctrl+W closes one. Tabs and groups come back after a restart.
- **PDF export:** **Teilen › Als PDF exportieren …** (share › export as PDF; classic view: PDF button at the top) opens a dialog in
  the style of the settings: pages, vector or image (100/200/300 dpi), which contents come along (study covers not by default),
  file name, open afterwards. The location comes from the file dialog. Paper pages stay vector; only pages with a PDF background
  and endless surfaces go out as images. A notebook that is exactly one PDF goes onto the original (all vector, editable again in
  Kritzel). **Seite als Bild teilen** (share page as image) puts the page as an image into the clipboard. In the browser, vector
  and original PDF are available as downloads.
- Format **several text boxes** together; a selected **diagram** and **table** have their own tools in the bar; under **Mehr**
  also cover, stroke style and snippet.

- **F12** shows the input source, pressure and measurements. Under Windows the backend is **Windows Pointer**.
- Draw slow and fast strokes with varying pressure. Lifting must not create a second stroke.
- Draw out all eight shapes; then check undo/redo and save/reopen.
- With the text tool, tap on the page and type directly. The text bar (or the popup of the color/size pill) offers formats,
  done and delete. A page change or saving takes over the text in progress.
- Switch windows during a stroke: input must not get stuck afterwards.

Windows uses the pointer API available in winit including pressure. The additional octotablet Windows Ink driver is not
initialized because of its panicking error path. Tilt and the eraser end are currently not delivered via this Windows path; these
device features and the actual pen latency must be checked on the laptop. Linux uses octotablet as far as the window system
driver supports it, otherwise winit/mouse. The shortest path is with the [udev rule](tools/70-kritzel-stift.rules) for the Wacom
digitizer, see [Linux pen path](../docs/stift-latenz/LINUX_PATH_2026-11-07.md).

On a Rust panic or an error at start, the app writes a local diagnostic to `%APPDATA%\kritzel-desktop\crash.log` (Windows), or
`$XDG_CONFIG_HOME/kritzel-desktop/crash.log` or `~/.config/kritzel-desktop/crash.log` (Linux). The log is not uploaded. A process
killed by the operating system does not necessarily produce an entry.

## Shared UI and new browser host

`src/lib.rs` and the editor/settings/library modules form the shared Rust library `kritzel_ui`. The native start in
`src/main.rs` and the browser start in `src/web.rs` use the same code. Changes to these modules apply to both hosts after
rebuilding. Android/iOS are to connect the same library later; their mobile core bindings are already prepared.

The new browser version is initially a separate preview. Structure and known limits: [web/README.md](web/README.md). The old
TypeScript UI is only used as a reference (project decision).

Pen mode under **Einstellungen → Zeichnen** (settings → drawing): fingers navigate, pen/mouse draw. **Stift und Tasten** (pen and
buttons) offers learning, action choice and hold. Favorites: three sets via star/dots, plus saves the current pen, long
press/right-click replaces, removes or reorders.
