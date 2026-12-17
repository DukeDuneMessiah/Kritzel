# Notes for AI agents (Claude, Codex, …)

**Before any work, read and follow [`ARCHITECTURE.md`](ARCHITECTURE.md).** It defines where each piece of logic belongs:
computation in `kritzel-core`, presentation and interaction once in `kritzel-desktop` (`kritzel_ui`), platform adaptation only
in the thin hosts. Everything is Rust; there is no Kotlin or TypeScript app to keep in sync.

The dated [repository map](docs/REPOSITORY_MAP.md) locates existing features,
historical regression fixes, test entry points and platform gaps. Consult it
alongside the current code and branch history when extending existing behavior.

For requested improvements, first check the existing settings and reproduce the current behavior when practical. Determine whether
the request needs a settings correction, a bug fix or a missing feature, then make and verify the appropriate change
unless the user explicitly asks for a different approach.

## Repository hygiene (mandatory, check before any git command)

Use vendor-neutral names for public files and directories, including examples and media. Keep format extensions and saved keys that existing imports and documents depend on.

This repository is public and starts from a single clean commit. Old local checkouts of Kritzel may still contain private
history, other branches, tags, remotes and local-only data (recordings, notes). Nothing of that may ever reach this repository.

- **Work only in a fresh clone.** If you (or the machine) worked on Kritzel before, do not reuse that folder: create a new work
  folder and clone this repository into it (`git clone <this repository's URL> <new folder>`). Never push from an older
  checkout, never add the old repository as a remote and never merge, cherry-pick or rebase anything from it.
- **Commit identity (mandatory).** Every contributor commits under their **own** GitHub login with that account's anonymous
  `noreply` address, so each commit shows who made it. Before the first commit set it repo-locally (not globally) and verify
  it: `git config user.name <github-login>` and `git config user.email <id>+<github-login>@users.noreply.github.com`
  (the address is shown under GitHub › Settings › Emails; `gh api user -q '"\(.id)+\(.login)@users.noreply.github.com"'`
  prints it). An AI agent uses the login of the person it works for, never the repository owner's or another person's.
  Never use a real name or a real e-mail address, also not in `Co-Authored-By` lines. Preserve existing commit authors and
  never rewrite history to change their attribution.
- **Branches: `dev` for work, `main` for releases.** New features and fixes are committed and pushed to `dev` first (directly
  or via feature branches merged into `dev`). Every few days `dev` is merged into `main` as an official release (then tag
  `vX.Y.Z` and push that single tag by name). Commit directly to `main` only for release/hygiene fixes.
- **Releases get notes.** Before tagging, add a section `## vX.Y.Z` to `CHANGELOG.md` with what is new, improved and
  fixed, in plain words for users. The release workflow publishes that section as the text of the GitHub release
  (without a section it falls back to GitHub's list of commits).
- **CI runs for releases only.** Pushes to `dev` start no workflow. Before a release, start the checks and a test build
  on `dev` by hand (`gh workflow run core.yml --ref dev`, the same for `desktop.yml` and `windows-release.yml`; the
  latter publishes nothing without a tag). They run again on `main`, and the tag builds and publishes the release. The
  iOS check is paused (start by hand only) until it passes.
- Check before every push: `git remote -v` shows only this repository, `git log --oneline` builds on its `origin/main` or
  `origin/dev`, `git status` shows nothing from `privat/`, `trainingsdaten/`, `.claude/` or raw recordings,
  `git log --format='%an <%ae> %cn <%ce>' origin/dev..HEAD | sort -u` shows only your own `noreply` identity, and
  `git grep -nIiE 'C:/Users/[^<]|/home/[a-z]'` finds only placeholders. Stage files by name, never `git add -A`.
- Push only `dev`, `main` (release) or a feature branch you created yourself. **Never** `git push --all`, `--mirror` or
  `--tags`, and **never force-push `main`** (nor `dev` once others build on it): rewritten commits stay reachable on GitHub and
  show up in the repository activity.
- Personal data never goes into commits: no real names, e-mail addresses (use the GitHub `noreply` address), personal paths
  (`C:/Users/<name>`, `/home/<name>`), real notebook or course names, or pen recordings. Linked files in example notebooks store
  an absolute path: check it after regenerating an example.
- Recordings and training data stay local (gitignored, see `trainingsdaten/README.md`); local-only notes go into `privat/`.

## Language: development in English (mandatory)

Everything about development is written in English: commit messages, branch and tag names, code identifiers, code comments,
test names, log/diagnostic output, documentation under `docs/` and READMEs, issue and PR texts. Only what users see in the app
stays in the user's language: UI strings are written once in German in the code and translated through the language tables
(`kritzel-desktop/i18n/*.tsv`); every new string gets its English entry there. Example notebooks may contain German sample text.
Older commits with German messages stay as they are (history is never rewritten).

## Speed always takes priority (mandatory)

Kritzel is a pen app: the stroke must appear under the pen as fast as possible on Windows and Linux (Wayland).
**With every change, no matter to which feature, check the effect on speed.** A feature that makes the stroke slower is a bug,
even if it otherwise works correctly. Saving on the UI thread, vsync as the default and per-frame computation have in the past
let the stroke fall up to 2 cm behind the pen.

- **Before changing the editor, canvas, saving, header bar, settings that affect drawing, or window options, read and follow
  `docs/stift-latenz/PERFORMANCE_RULES.md`.**
- Nothing blocking on the UI thread: no saving, loading, `fsync`, PDF rendering, network or library scan inside a frame.
  Save only in the background (`Editor::save_in_background`), never between two strokes.
- No vsync by default. No work per frame or on pen down/up that grows with the size of the notebook.
  No busy loops (`request_repaint` only while something is moving).
- Anything meant only for the Android app goes behind `cfg!(target_os = "android")` so it does not slow down the desktop.
- Change the pen path (present thread, wet ink, raw path, Wayland reader, `vendor/egui-wgpu`) only with measurements
  before/after; change the predictor only through the training workflow.
- Measure before/after with `write_bench`/`app_write_bench` (also with real recordings, `KRITZEL_BENCH_LOG`). The commit
  message gets a line **"Tempo: …"** (measured, unchanged, or why it is not critical).

**Priorities:** drawing latency/prediction first, then features, appearance last. New wishes and sources go to
`docs/FEATURE_WISHES.md` and `docs/RESEARCH.md`.

**Prediction training:** the workflow is in `trainingsdaten/README.md`. Recordings under `trainingsdaten/predict/` are
local-only and never committed (contributors can add their own there). Train every shipped model on **all** usable recordings;
first test new data against the current state, then record/train/retest. Do not present retests on known data as independent
holdouts. Shape/symbol classes are prepared, but there are no training examples yet without targeted labels. One production
predictor, in the shared Rust core.

**Device comparison:** Linux and Windows recordings go under `trainingsdaten/vergleich/{linux,windows}/` (local-only), workflow
in the README there. They are not part of the training corpus.

**Two views; a new installation starts in the Ribbon view** (existing settings keep their view). The Ribbon view: header bar with pill tabs and a ribbon with the sections Draw, Insert, Page,
Learn (`notebook_tabs.rs`, `editor_ribbon.rs`), and the classic view with floating bars; the classic view can put the
tool row at the top instead (Settings › Darstellung › Anordnung, third tile "Werkzeugzeile oben", stored as
`goodnotesStyle`). Wire every feature into **both** views, in the Ribbon view logically in the matching ribbon section.
Show what is still missing there greyed out.

## One app, not one per developer (mandatory)

Kritzel stays one project with one editor, one header bar per view, one tool row and one library, however many people work
on it. Every extra mode doubles the places where a future bug must be fixed and tested.

- **No new views, workspaces or parallel UIs.** Do not add another layout, header bar, tool row variant or library next to
  the existing ones, and do not branch shared code on a new mode flag. If an existing view needs to look or behave
  differently, change it there (for everyone) or add an ordinary setting that every view respects.
- **New features are built for the whole app.** A new feature (for example stickers, an AI assistant, spell checking of
  handwriting, mirroring to an external display) goes into the shared code once and is wired into both views, never
  into one mode only. Computation goes into `kritzel-core`, as `ARCHITECTURE.md` says.
- **Extend what exists instead of building it twice.** Check first whether the app already has the feature. Stickers, for
  example, already exist: the snippet gallery ("Bausteine", `editor_blocks.rs`, snippets stored under `_blocks/`)
  saves any selection (drawings, pictures, text) with categories and inserts it again anywhere. Anything more (a sticker library, GIFs, a picker of recent photos)
  is built as an improvement of the snippet gallery, not as a separate sticker feature.
- **Platforms adapt, they do not fork.** iPad, Android and the browser use the same views; platform differences stay in
  the thin hosts or behind `cfg!` with an entry in `docs/PLATFORM_DIFFERENCES.md`.
- Unsure whether something is a new mode? Ask in an issue before building it.

**Example notebooks:** new visible features get an example notebook under `claude/beispiele/` (with an entry in the README
there and, where possible, a generator test), committed together with the feature.

**Platform differences (mandatory):** where the Android app (tablet) behaves differently from the PC is documented in
`docs/PLATFORM_DIFFERENCES.md` (code: `cfg!(target_os = "android")` with a comment). **When something is built or changed on the
PC or in the browser, check whether it needs to be adapted for Android** (touch instead of mouse/keyboard, 48 dp targets,
dialogs via `material::card` or `material::modal`, back button, on-screen keyboard). Write the result into the commit message ("Tablet: adapted" /
"Tablet: nothing needed, because …") and add new deviations to the table.

## One look for all UI (mandatory)

Menus, dialogs and controls are built from the shared helpers in [`docs/UI_STYLE.md`](docs/UI_STYLE.md): app menus with
`pointer::menu_row`/`menu_choice`/`menu_toggle`, dialogs with `material::card`, and `crate::widgets` (`chip`, `button`,
`icon_button`, `dropdown`, `switch_row`, `text_field`) for everything else. **Never use egui's default widgets** (`ui.button`,
`selectable_label`, `ComboBox`, `checkbox`, `ui.heading`, unstyled `egui::Button`) in new or changed UI: they look small and
very round next to the rest of the app, and each feature built with them had to be restyled by hand afterwards. If no helper
fits, add one to `widgets.rs`. `cargo test -p kritzel-desktop --test ui_style` fails when a file gains such widgets; after
restyling old code, lower the record as the test message says.

**Scrolling** goes through Kritzel's own wheel and touchpad handling, never egui's: show scroll areas with
`wheel_scroll::vertical`/`vertical_rows`/`horizontal` (or a `PaneScroll`), as described in `docs/UI_STYLE.md`, section
"Scrolling". egui's own handling lags behind a Windows touchpad and hops on with Windows' momentum message.
`cargo test -p kritzel-desktop --test scroll_style` fails when a file gains a plain egui scroll area. When scrolling
feels wrong, measure first with `KRITZEL_TRACE` (it also logs every wheel message on Windows), then fix.

## Folders

| Folder | Contents |
|---|---|
| `kritzel-core/` | Rust core: format, geometry, clip, merge, sync rules, prediction; golden files in `tests/golden/` |
| `kritzel-desktop/` | Shared Rust UI `kritzel_ui` (egui + wgpu): native desktop app, browser host in `web/`, Android host |
| `kritzel-android/` | Android app: thin launcher (`android_main`) and APK build without Gradle (`build-apk.sh`) |
| `kritzel-ffi/` | Bridge core → Kotlin/Swift (uniffi), generated bindings in `bindings/` (prepared for iOS) |
| `docs/` | Documentation, entry point in `README.md` in the root folder |
| `tools/`, `trainingsdaten/` | Measurement and training tools, prediction corpus and device comparison (data local-only) |
| `claude/` | Example notebooks (`beispiele/`) and pen designs (`stift-entwuerfe/`) |

## Commands

```bash
cargo fmt && cargo clippy -p kritzel-core -p kritzel-ffi --all-targets -- -D warnings && cargo test -p kritzel-core
cargo clippy -p kritzel-desktop --all-targets -- -D warnings && cargo test -p kritzel-desktop
cd kritzel-desktop && cargo run --release -- ../claude/beispiele/beispiel-endlosblatt-web-v79.kritzel
```

Build the browser host: `node kritzel-desktop/web/build.mjs` (details in `kritzel-desktop/web/README.md`).

**Agent working mode:** verify with compiler, core tests and headless (windowless) tests rather than driving client windows.
