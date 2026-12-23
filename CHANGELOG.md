# Changelog

What changed in each release, in plain words. The release workflow takes the section of the pushed tag as the text of
the GitHub release, so add a section `## vX.Y.Z` here before tagging (see `AGENTS.md`, section "Releases").

## v0.8.0

### New

- **Start page for new users:** an empty library now offers what you can begin with: a notebook, an infinite canvas, a
  PDF or a quick note, and below that connecting a cloud or linking a folder you already have.
- **Formulas belong to the drawing:** the formulas of a coordinate system stand beside it on the page, handwritten or in
  print, instead of in a window. Move and resize them, tap them to change a number, or write on them with the pen.
- **Draw a wave, get the picture you need:** sketch a wave or impulses on empty paper, and Kritzel offers the matching
  coordinate systems in one strip.
- **Solutions step by step:** transforms and integrals can write their steps beside the result.
- **More for signals and control engineering:** convolution and correlation, Fourier series, sampling with aliasing,
  root locus, gain and phase margin in Bode plots, H(z) = Y/X, phasors, and measuring brackets for durations. Linked
  charts follow when you change the original.
- **Areas you hatch by hand:** scribble below a curve and Kritzel fills the area and writes its integral in the same
  color and with the same letter. The integral, its limits and its integrand can be changed afterwards.
- **Statistics:** a line of best fit through points you draw, with means, slope, intercept and correlation, and
  probabilities below a normal curve.
- **3D integrals:** surfaces z(x, y), volumes and paths you can turn and change with the pen.

### Improved

- **Library header:** one row instead of three. The name no longer appears twice, neither with Kritzel's own window
  frame nor with that of the system. "New" and "Quick note" are in the filter row instead of floating over the page.
- **Cloud sign-in:** the window stays in place when you switch between Nextcloud and OneDrive and explains each step.
  A subject from Nextcloud is now set up within "Subjects and storages", without a second window.
- **One set of icons:** the settings have the same gear everywhere, and the library uses the same line icons as the
  Ribbon view.
- **English:** texts that were still German are translated, among them the names of exported settings files.
- **Components** in circuits can be turned freely again.

### Fixed

- **PDF export:** Greek letters, arrows, indices and roots in text boxes no longer come out as question marks.
- **Tabs:** the way back to the folder no longer runs into the tab beside it in English.
- **Git:** an empty `.git` folder above the library no longer causes an error message on every start.
- **Selection bar** of the library: the close button shows its cross again.

## v0.7.1

### New

- **Paint bucket** (Draw): tap inside a closed area and it is filled with the pen color, below the ink. It finds the
  area your strokes and shapes enclose, also the overlap of two circles, a notch or a ring with a hole; tapping a
  shape fills the shape itself, tapping a fill again recolors it. Its tool row switches between opaque and tinted,
  the pattern (hatched, crossed, solid) and a clear mode that takes fills away. Fills come along into PDF and SVG
  exports with their holes. It replaces "Fill shape" in the selection bar and is in the classic view too.
- **Four looks:** Settings › Appearance offers Atelier, Sage, Sunset and Classic, each light and dark, shown as
  small window pictures. New installations start in Atelier; existing installations keep the Classic look.
- **Coordinate systems, more of them:** the selection bar shows clearly whether the whole chart or one signal is
  selected and offers only what fits. Every number and formula is typed on a pen keypad, a formula box beside
  each chart lists its curves, and a scribble between curves shades the area and shows its integral. Type a
  transfer function H(s) or H(z) to get poles and zeros, a Bode plot or the impulse response; there are presets
  for the unit circle, spectra and discrete signals x[k], and one-tap transforms between time and frequency.
  Straight lines and constants are recognized anywhere in a chart (as a segment or a line through the whole
  chart), and shaded areas and their integrals follow when you change a curve or the axes.
- **Teach your handwriting** (Math › Teach signs): write a few examples of a root, integral or other math sign the
  way you write it, and math mode and Draw and Hold recognize it from then on. Counter-examples keep a stroke ink.
- **Focus timer with Pomodoro rounds** (Study): focus, short and long breaks, optional auto-start. It can take its
  tasks from Todoist or from your own to-do app through the open Kritzel Tasks Protocol, uses a task's estimate
  as the focus length, and ticks the task off when you say so. The to-do app can pause, resume and stop it.
- **Paper and endless pages in one notebook:** add a paper page to an endless notebook or an endless page to a
  paper notebook, in the whole Ribbon view.
- **One page menu and a page list everywhere:** "Add page" and "Add subpage" offer the same choice (like this page,
  paper with its backgrounds and templates, or endless). A click on the "1 / 4" pill or Page › Pages lists all
  pages with their subpages.
- **Navigation tree:** fold and unfold groups, nest pages as subpages by dragging or indenting, rename with a
  double-click, and resize the columns.
- **Tool row at the top:** Settings › Appearance › Layout has a third tile, "Top tool row": the classic view with
  its tool row along the top edge. **Quick setup** (Settings › General) chooses between it and the Ribbon view.
- **Three erasers:** the standard eraser removes the touched piece of a stroke, the precision eraser cuts exactly
  under the tip, and the stroke eraser removes whole strokes. Cut shapes update while you erase.
- **Favorites bar on any side** of the classic view: left, right or bottom (Settings › Favourite pens).
- **Search in PDFs on an endless canvas:** search now also finds text in PDF pages and clips placed on a canvas,
  marks the words and moves there.
- **iPad (experimental):** a native iPad build from the same code, see `docs/IPAD_INSTALLATION.md`.

### Improved

- **Start page:** notebooks are listed in the same order as the tabs, "Recently opened" is at the top, and page
  previews load in the background. Switching subjects no longer flashes the library and opens the notebook you
  used last there.
- **Calmer defaults for new installations:** pen prediction, scribble-to-erase, finger gestures and double taps
  with the pen tip start switched off. Existing settings stay as they are.
- **Draw and Hold:** a long, flat frame drawn around one line of handwriting now becomes a rectangle.
- The axes dialog of a chart has the look of the other dialogs, and a chart's formula box keeps its size when you
  zoom.
- Notebooks that appear twice on the start page share one preview.

### Fixed

- **Own digits:** writing into the field of "Own digits" no longer draws on the page behind the dialog.
- **Search results** on an endless canvas jump to the right place in an inserted PDF, and the result list keeps
  its height.
- **Paper picker:** after choosing blueprint paper, the other tiles show their own paper color again.

## v0.7.0

### New

- **Write right in the rendered Markdown note:** the new view "Write" looks like the reading view, and the
  paragraph you click into turns into a text field with only its text, no Markdown symbols. Enter continues lists,
  Tab and Shift+Tab nest and un-nest entries, tables are filled cell by cell (right-click or long-press a cell to
  add or delete rows and columns), and selecting across paragraphs selects whole blocks, as in Notion. The source
  view is now called "Markdown" (Write, Markdown, Both, Read).
- **Slash menu in Markdown notes:** type `/` at the start of a line to insert a heading, list, numbered list,
  tasks, table, divider, quote, code block or link. Typing on filters the list.
- **One coordinate system for signals:** Insert › "Coordinate system" places axes at once, without a dialog. Draw
  a Dirac impulse, step, pulse, square wave, triangle, sawtooth, ramp, decay or sine into it and it is taken over
  as a clean signal; drag its handles to change height, width or position. Charts with signals from earlier
  builds are converted when the notebook is opened.
- **Hand-drawn shapes:** choose "Clean", "Hand-drawn" or "Sketchy" in the shape menu (and Settings › Modes).
  Filled hand-drawn shapes are hatched, cross-hatched or solid ("Pattern"). "Hand-drawn" in the selection bar
  switches existing shapes.
- **Angles you can edit** (GitHub #2): hold a corner to get an angle with its arc and value. Tap the value (or
  "Angle …" in the selection bar) to type an exact value, pick a preset or hide it.
- **Waves you can edit:** "Wave …" on a selected wave lengthens or shortens it, and takes typed amplitude, period,
  phase and number of periods.
- **Color shapes** (Settings › Modes): held shapes get a color of their own, one for all or one per kind of
  shape.
- **Blueprint paper:** a white grid on blueprint blue, as a paper template and as a paper color.
- **Put the words on one line:** "Straighten handwriting" can now also move each word onto a common baseline.
- **Laser pointer colors** in the classic tool row and in Settings › Laser pointer.
- **Linux packages:** an AppImage and a Flatpak bundle come with each release, and there are AUR packages
  (`kritzel`, `kritzel-git`). Inside the Flatpak, the stroke follows the pen slightly later than in the other
  packages; Settings says so.

### Improved

- **Smooth scrolling everywhere:** the mouse wheel glides instead of stepping and stopping, touchpad swipes follow
  the fingers at once and carry on with momentum after they lift, and two-finger swipes on the screen carry on too.
  This works the same in the continuous view, on a single page, on an endless canvas, in Markdown notes and in the
  library, settings and side lists. The page no longer jumps from Windows' own late momentum message.
- **Single page:** turning the page by scrolling keeps the zoom, and the page can no longer be dragged out of
  view. Momentum stops gently at the edge of the page and never turns it by itself.
- **Escape** now leaves the selection or the current tool (back to the last pen) instead of closing the notebook.
- **Text boxes** stay on their page and can no longer be dragged off it. A box that runs over onto the next page
  can be tapped and selected from that page too.
- **Comments** on words of a text box follow those words while you edit. Comment numbers run through the whole
  notebook, page by page, without gaps.
- **Markdown editing:** bold, italic and strikethrough switch on and off like in a word processor (Ctrl+B,
  Ctrl+I, Ctrl+Shift+X). Enter in a quote continues it line by line, and a quote is drawn with one bar.
- **"Open alongside"** shows folders and notebook cards with real page previews like the start page, and opens in
  the folder of the notebook you are working in. The files tab is called "Files".
- **Classic view with something alongside:** the tool row stays over the notebook's half instead of covering the
  other one.
- **Curved arrows** with small heads are recognized, and are no longer taken for an integral sign.
- **Ribbon pens** keep their places when not all of them fit and you choose another one.
- **Start page in cards mode:** "Recently opened" now comes below your notebooks instead of between the folders
  and the notebooks. If you don't need it, switch it off in Settings › "Show recently opened".

### Fixed

- **"Report a bug"** in Settings › Help did nothing when clicked. It now opens GitHub's form for a new issue.
- **The right-click menu** no longer closes when the pointer moves over the next page to pick an entry.
- **Markdown notes** no longer flicker when you scroll past the top or bottom.
- **Shapes menu in English:** the short names under the tiles were still German (GitHub #2).
- **"Recently opened" in the dark mode:** the scroll bar under the row is thin and muted instead of a wide, almost
  white bar, and it no longer covers the folder paths.
- **Folder paths under "Recently opened"** no longer run into each other: a long path is shortened to
  `Tests › … › Elo`, and a name that still does not fit ends in "…".
- **On Linux** the app now has the ID `io.github.DukeDuneMessiah.Kritzel`. If you use KWin rules for Kritzel's
  window, run their scripts again for the new window class.

## v0.6.0

### New

- **Presenting an infinite canvas frame by frame** (like Prezi): when the canvas has output frames (Share › print
  preview), the presentation shows them one after another in their order. The view glides from frame to frame and
  draws back on the way between distant ones. Arrow keys, space and Page Up/Down or the ‹ › at the bottom step.
- **Git as a storage location** (desktop): if your notebook folder is in a Git repository, Kritzel saves the
  changes as a commit when you close a notebook, pulls and pushes. A notebook changed on two devices is merged
  stroke by stroke; what cannot be merged stays as a conflict copy. Cards show whether a file is saved, pushed or
  changed. Settings › Storage and backup sets up a repository in the notebook folder, syncs now or clones one as a
  new subject, without the command line. Signing in is left to Git (credential helper or SSH key). "Earlier versions …" in a notebook's menu brings an older version from the
  history beside it as a copy that you can keep or drop.
- **See what changed, right in the notebook (desktop, Git):** "History" in the notebook or "View" in "Earlier
  versions" shows a version on its pages: new strokes green, changed ones amber with their earlier shape, removed
  ones as red ghosts. Step from change to change and from version to version; notes show changed lines.
- **New from others (desktop, Git):** after a sync, notebooks that others changed are marked green in the library
  and in the open notebook; "View" shows exactly what the others added since your last state.
- **Compare a conflict copy in the notebook (desktop):** "Compare in the notebook" marks what the other version adds;
  tap to leave something out, then take over the rest into the original.
- **Merge conflict copies:** "Merge" in a conflict copy's menu keeps the strokes and pages of both versions in the
  original; strokes changed on both sides are kept twice, the copy goes to the trash.
- **Drag tools into the Draw ribbon:** drag a tool from "⋯" (More commands) onto the bar to keep it there, or drag
  a tool off the bar to put it back into the menu.
- **Dark view of the PDF or notebook alongside** ("⋯" › "Show dark"): paper and PDF pages turn dark, black text
  and ink turn light, colors keep their hue and highlighters stay bright.
- **Sine and cosine with Draw and Hold:** draw a wave and hold the tip still to make a smooth curve, also in
  Math mode. Uneven hand-drawn waves work too: flat crests, pointed troughs, unequal periods or a sloping middle line.

### Improved

- Calmer header in the Ribbon view: the open notebook is a pill lightly tinted in its color, the chosen section a
  light pill; the line in the notebook color stays. The tab menu can sort the tabs by name or date.
- The open tab no longer shows ⋮: right-click it (or tap it again, or hold it on the tablet) for its menu.
- With the navigation list in the Ribbon view the header starts with the navigation switch, undo, redo and the
  sections Draw, Insert, Page and Study. The subject picker, with the way to the library, sits on top of the list.
- Cloud sync, "Manage storages" and Git open over the settings instead of jumping back into the notebook.
- The cloud sync dialog is clearer: choose Nextcloud or OneDrive as a card, then the few fields it needs. The
  subjects dialog has the look of the other dialogs.
- Git without the command line: Kritzel still finds a repository by itself, and now sets one up in the notebook
  folder too (optionally with the address of an empty repository, which the first sync uploads to).
- The weekly cloud backup can go into a folder of your choice (Settings › Storage and backup).
- The lasso shows **Straighten handwriting** by name. Settings search also finds instructions for it.
- With Kritzel's own window frame, the Settings title and back button share the row with the window buttons.
- Draw and Hold angles snap at 45° as well as 90°. The preview shows the interior angle.

### Fixed

- PDFs opened alongside stay with the notebook that opened them. Switching tabs preserves each pane's page and reading
  options, and a new notebook starts with no companion PDF.
- Pages fit when the PDF pane is narrowed with both reading locks on. Widening it restores the locked zoom as space permits.
- The toolbar of a PDF alongside no longer appears over Settings on Android, and the file picker follows the app language.
- A narrow, open two-leg angle no longer becomes a closed triangle.
- Dotted and dashed lines keep the pen's line thickness when Draw and Hold straightens them.
- Tagged Android releases require the configured release key so they can be installed over the previous signed version.
- The browser version builds again.

## v0.5.0

### New

- **Comments work like a small page.** The comment sheet stays open while you pick another pen or color, zooms
  (pinch or Ctrl + wheel, 100–800 %), and every tool works on it: lasso, text, shapes, eraser, clip frame, screen
  clip, copy and paste, undo. It keeps its own background and paper color. The page behind can still be moved and
  zoomed; a cross next to "Done" discards the changes of this edit.
- **Comments get their own palette** (Settings › Colors › Palettes, with "Different palettes" on).
- **Angles from holding:** draw two straight legs and hold; a corner close to 90° becomes an exact right angle. In
  Math mode an angle stays handwriting (∠).
- **Shape of the ink dot** while the pen hovers: ring (shows the stroke width), dot only or crosshair.
- **Settings to a file and back** under Storage and backup › Transfer settings, for example before reinstalling.
  Open tabs, folders and accounts stay as they are on each device.
- **Background from the right-click menu:** the menu on free space has an icon row (paste, insert image, frame clip,
  select all) and a "Background …" row for the page template and paper color.

### Improved

- **Export as …** chooses pages like the PDF export (all, current, odd, even or a range like 1-4, 6-8, 12) and shows
  a switch for every kind of content on those pages, with what gets converted into what. PNG export offers the same
  content switches as the PDF export.
- **Undo goes on across pages.** Switching pages (or scrolling past one in the continuous view) no longer clears the
  history; undo shows the page it changes. Page operations and ink are undone in the order they happened.
- A notebook opens again with the zoom and scroll position you left it with on this device.
- Classic view: right-clicking a tab renames the notebook, sets its color or closes all tabs of its folder; a tab
  group can be dragged by its label. A notebook you only opened to look at closes its tab again when you leave it
  without changes.
- Classic view: settings sit next to the more menu; the second notebook beside and the presentation moved to the
  view menu.
- Screen clip on Windows covers all monitors.
- Footnotes in Markdown notes are numbered and raised; the notes themselves stand at the end, and tapping a number
  jumps there.
- Importing a Xournal++ file whose background PDF is missing asks for the PDF instead of only saying so.
- After adding a page in the flip view, a button above "New page" switches to scrolling the pages one below the other
  for a few seconds.
- Nextcloud storage locations remove files that were deleted in Nextcloud for good after 30 days.
- Switches in menus look like the ones in the settings.

### Fixed

- Hold to shape: lines are recognized although the resting pen trembles during the hold (circles and rectangles
  already worked, lines often did not).
- A quick tick that swings out to the right no longer becomes a root sign.
- Dotted and dashed pens: dots and dashes no longer crawl along the line while writing.
- A palm that touches before the pen comes close no longer moves the page or flips to the next one.
- PDF alongside: with "move up and down only" the page keeps fitting when the window gets wider or narrower.
- Inserting a chart no longer switches between flipping and scrolling the pages.
- Screen clip from the right-click menu did nothing.
- The study bar's "n of m revealed" is readable in the dark and modern looks.
- Hovering pen on the PC: only the ink dot again, without the tool icon next to it (it can be switched back on under
  Settings › Writing › Hovering pen).
- Nextcloud: the Flatpak desktop client on Linux is detected, and files on demand of its `xattr` mode show as "only in
  Nextcloud" and download when opened.
- Tablet: no tooltips over the tools at all.
- Missing English texts (custom color label and more).

## v0.4.3

### New

- **Search settings** by name or description and jump to the matching group.
- **Study tape** can hide answers on a page. Reveal an answer when you are ready and cover it again for another round.

### Improved

- The empty-page context menu puts media, tables and charts in side menus.
- The Markdown picker searches notes by title and subject in the current library. It can also insert an independent
  copy of a Markdown file selected on the device.

### Fixed

- A resting hand can no longer move the page, send points to a running pen stroke or end that stroke. The tablet's
  subject-button tooltip no longer covers nearby tools.
- Dots and dashes stay in place at lift-off. Math cleanup leaves patterned ink alone, including nearby strokes
  written earlier.
- Hold to shape accepts sparse straight strokes and lines with a small return at the end. In Math mode, long lines
  can become shapes while short formula marks stay handwritten.
- A PDF alongside stays open when switching notebook tabs. Its reading locks are respected when resizing or pinching.
- GitHub release tags supply the Android app version and version code. In-place updates require a consistent signing key.

## v0.4.2

### New

- **Windows setup** with the Kritzel icon, a Start menu shortcut for Windows Search, optional desktop shortcut, and
  installation for the current user. The portable Windows executable is still available.
- **Update notice** in the library on Windows, Linux and Android. Click to open the new release and its downloads.

### Improved

- **Shapes at high zoom:** sine waves and ellipses use finer outlines as you zoom or resize them. This also
  works with existing sine shapes that have retained their original curve.
- **Math shapes:** redesigned sum and product signs, single, double and triple integrals, and contour and double
  contour integrals. The operator outlines remain Bézier paths in PDF and SVG exports.

## v0.4.0

### New

- **Markdown notes:** plain `.md` files next to your notebooks. Write and read side by side, tick off tasks, search,
  jump by the outline. Saved in the background; a change made by another program is never overwritten without asking.
- **Markdown cards on the page:** put a note, or one section of it, onto any page or infinite canvas. Stored in the
  notebook or linked to a file. Write right on the card with floating tools (text, both, rendered) instead of a dialog.
- **One "New" menu everywhere** (library, tab `+`, subject menu, sidebar): infinite canvas, paper notebook, Markdown
  note, quick note, then open and import. A click on `+` creates the default; right click, two-finger tap, long press
  or resting the pointer opens the menu.
- **Goodnotes import:** `.goodnotes` files with PDF pages, paper templates, ink, highlighters, shapes, pictures, text
  boxes and infinite boards. Whole folders of Goodnotes files or PDFs can be imported at once.
- **PDF text boxes** (`/FreeText`) become editable text boxes; browser highlighters (Firefox, Edge) stay highlighters.
- **Reading options for the document alongside:** scroll continuously, lock the zoom, move up and down only, show it
  on the left.
- **Text boxes have their own palette.**
- Release notes like these on every release.

### Improved

- **Sections sidebar:** right click a notebook to rename, recolor, move, duplicate or trash it; drag notebooks and
  pages to sort them; new notebooks, groups and pages are named right in their row, no dialog. The page list can be
  hidden, the notebook's color line runs across the sidebar, and the header no longer repeats the title.
- **Markdown notes in the sidebar** keep the sidebar and reach the settings.
- **Settings:** picture tiles for modes, snapping and gestures; options that only matter while a switch is on sit
  beside it; the tools of the Draw ribbon are chosen as chips with their icons.
- **Naming:** "Infinite canvas" in English everywhere; menus without "…".
- **Deleting a page** in the sidebar asks nothing: Ctrl+Z brings it back.
- **Shapes menu:** shapes, math signs and symbols as tiles with names, all in view without scrolling.
- The version in the settings comes from the release tag.

### Fixed

- "Automatic" language follows the system language on Android (GitHub #2).
- A dotted pen no longer makes every pen dotted: the line style belongs to each pen.
- Scribble to erase leaves cursive handwriting alone.
- Hold to shape works again, and its ring only shows when a shape is coming.
- Pen windows and the pen bar no longer jump on a tap or swipe; labels no longer overlap.
- No blinking cursor after tapping a PDF.
- Tablet: no tooltip popping up over the tools after a tap (it covered the eraser).
- The browser version builds again.
