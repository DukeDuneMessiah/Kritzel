# Android app

The Android app is a thin host of the shared egui UI from `kritzel-desktop` (see [ARCHITECTURE.md](../ARCHITECTURE.md)):
`kritzel-android/` contains only the launcher (`android_main`, via `android-activity`) and a small Java helper for system
dialogs. All features, rules and drawing come from the same Rust code as on the desktop.

| | |
|---|---|
| Display name | **Kritzel Neu** (beta) |
| `applicationId` | `ch.kritzel.rust` |
| Version | 2.0.0-beta.N |
| Release tag | `android-rust-v2.0.0-beta.N` |

Settings › About shows "Kritzel Neu (Rust) 2.0.0-beta.N", the git revision and the core version. Behavior that intentionally
differs on the tablet from the PC is listed in [PLATFORM_DIFFERENCES.md](PLATFORM_DIFFERENCES.md).

## Building

```bash
bash kritzel-android/build-apk.sh          # release build (measurements, beta packages)
FAST=1 bash kritzel-android/build-apk.sh   # profile android-dev, without LTO, incremental about 30 s
```

The APK is built without Gradle (Android SDK/NDK required; javac → d8 → `classes.dex` for the Java helper). The first build
takes long (about two hours on a laptop), incremental builds about six minutes in release. `kritzel-desktop` also checks for
`aarch64-linux-android` and `x86_64-linux-android` with `cargo check`.

## Updates from GitHub Releases

Release tags `vX.Y.Z` set the APK's version name and increasing version code. To install updates over an existing
APK, GitHub Actions must sign every release with the same key. Store the release keystore as
`ANDROID_KEYSTORE_BASE64` in the repository's Actions secrets, with `ANDROID_KEY_ALIAS`,
`ANDROID_KEYSTORE_PASS` and `ANDROID_KEY_PASS`; `kritzel-android/setup-release-signing.sh` creates the key with
`openssl` (PKCS12, no Java needed), asks for the password and stores all four secrets with `gh`, and refuses to replace
a key that is already stored. Keep a private backup of that key. Without those settings,
the APK is signed with a temporary debug key and Android can reject it as an update.

Users switching from an APK signed with a different key should export a backup of their notebooks before uninstalling
the older APK. Android does not accept the new signature in place of the installed one.

## Lifecycle

The activity handles all configuration changes itself (`configChanges` in the manifest, including attaching a keyboard,
language, font size and new system colors after a wallpaper change, `assetsPaths`; this one needs platform
`android-37.0` for building), so it is not recreated for them. When Android destroys the activity anyway, the vendored winit
leaves the event loop (`KRITZEL_PATCH`), the app saves, and `android_main` ends the process; the next start is a fresh
process. winit cannot run a second event loop in the same process.

## What works

- egui/wgpu runs on the device (tested on a Lenovo tablet), pressure arrives, pen latency subjectively good.
- **Pen and finger are separated** (palm rejection, the pen switches to drawing): the vendored
  `kritzel-desktop/vendor/winit` (copy of 0.30.13) puts the `MotionEvent` tool type into the upper bits of the touch ID
  (`KRITZEL_PATCH`); `pen.rs` evaluates it. Pen buttons, pressure, pen prediction via the shared UI, finger gestures,
  full-screen page overview, page flipping and "new page".
- **Files:** notebooks live in the app's own folder (`Android/data/ch.kritzel.rust/files/Kritzel`), exchange via archive or
  sync. Import through the system file picker (Java helper `kritzel-android/java/ch/kritzel/rust/KritzelActivity.java`);
  `pick_file` and `save_file` (via a cache file plus `commit_save` in `host::write_linked`). "Open PDF …" also accepts
  `.kritzel` archives; the notebook's own ID is kept, an identical ID creates a copy (`import_archive_notebook`). Export via
  the card menu or selection bar "Save as file (.kritzel)" (`start_archive_export`).
- **Sharing:** opening links (`ACTION_VIEW`) and "Seite als Bild teilen" (share page as image, MediaStore + `ACTION_SEND`)
  purely via JNI (`share_bytes`). PDF export: "save as", then open or share.
- **Clipboard:** copying puts text into the system `ClipboardManager` (`dialoge::clipboard_set`), pasting in the notebook reads
  it (`clipboard_text`, `settle_paste_wait`), purely via JNI.
- **Autosave:** the open notebook is saved immediately on focus loss and otherwise after 5 s of inactivity (`App::autosave`,
  also on desktop).
- **Home screen widget "Zuletzt geöffnet":** `RecentWidgetProvider` (Java, no domain logic) shows the last notebooks from
  `widget_recent.json`, which Rust writes in the background (`Library::write_widget_snapshot`, on open and once at start).
  Tapping a row, "+" (new notebook) puts the request into `KritzelActivity`; Rust takes it once via
  `dialoge::take_open_request` (`App::poll_widget_request`, at most every 250 ms). The look (accent color, background,
  number, "+" button) is set in `WidgetConfigActivity` when placing the widget. Updates on `onPause` and on "refresh", no
  periodic wake-up. Two layouts (horizontal strip by default, or list), the folder color of each notebook as a muted
  bar, time since last open on the right. A second widget "Schnelle Notiz" (`QuickNoteWidgetProvider`) opens a new quick
  note with one tap (request `QUICK`); it shares accent and background with the notebook widget.
- **Sync:** upload/download notebooks via `onedrive_host::sync_all` (device code sign-in, `sync_plan`, `sync_state.json`);
  real conflicts are left untouched.

## Open

- Device checks for file picker, save, clipboard and autosave.
- Clipboard images, pasting into text fields from outside, sharing files, on-screen keyboard details, rotation, multi-window,
  "share with covers".
- Pen path: `MotionEvent` history (intermediate points) and hover not yet connected to `PenPredictor`; objective frame time
  measurement and frame pacing (Choreographer, possibly `SurfaceControl`). Recordings go under
  `trainingsdaten/vergleich/android/` (local-only).
- Sync: PDFs, folders, deletion, snippets, backup, conflict copies, automatic sync.
- Minimum requirement Vulkan/GLES (check a GLES fallback on older tablets); IME/text fields in egui.
