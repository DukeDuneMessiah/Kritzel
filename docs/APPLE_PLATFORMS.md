# Plan: macOS and iPad/iPhone (as of 2026-12-10)

Goal: Kritzel runs natively on macOS and iPadOS/iOS from the **same codebase** as Windows, Linux, Android and the browser.
Status: planned, not started.

## Guiding decision: one codebase, thin hosts

- The core (`kritzel-core`) and the UI (`kritzel_ui` in `kritzel-desktop`) are used unchanged. egui + wgpu draw through Metal on
  macOS and iOS; PDF rendering is pure Rust (`hayro`), so no native library has to be built for Apple.
- macOS uses the existing native host (`kritzel-desktop/src/main.rs`, `run_native`).
- iOS gets a thin host crate `kritzel-ios` like `kritzel-android`: a start function `run_ios` in `kritzel_ui` plus a minimal
  Xcode project. Swift/Objective-C only where the system requires it (document picker, share sheet, Pencil interactions).
- **No SwiftUI app on top of `kritzel-ffi`.** That would be a second UI codebase. `kritzel-ffi` stays for small helpers
  (e.g. a widget or share extension later).
- Platform behaviour goes behind `cfg` with a comment and into [PLATFORM_DIFFERENCES.md](PLATFORM_DIFFERENCES.md), as for
  Android.

## Prerequisites

- [ ] A Mac (Apple Silicon recommended): iOS can only be built there, and macOS must be tested on it.
- [ ] An iPad with Apple Pencil, ideally a 120 Hz model (ProMotion; hover needs an M2 iPad Pro or newer).
- [ ] Apple Developer Program (99 USD/year): signing, notarization, TestFlight, App Store.
- [ ] Decide the bundle IDs (see the open name question in [PRODUCT_PLAN.md](PRODUCT_PLAN.md)).

## Phase 1: macOS (about 4–5 weeks)

**1.1 Build and start (2–4 days)**
- [ ] `cargo build --release -p kritzel-desktop` on macOS (aarch64 and x86_64).
- [ ] Audit `cfg(not(windows))` / `cfg(unix)` branches that really mean "Linux" (about 200 places in `kritzel-desktop/src`);
      Linux-only code (Wayland, hidraw, `native_present_linux`) must not be compiled for macOS.
- [ ] `octotablet` has no macOS backend: exclude it from the macOS dependencies or make sure it fails cleanly.
- [ ] Core and desktop tests pass on macOS; add `macos-latest` to the matrix in `.github/workflows/core.yml` and `desktop.yml`.

**1.2 Pen input (1–1.5 weeks)**
- [ ] winit on macOS delivers a graphics tablet only as a mouse. Patch `kritzel-desktop/vendor/winit` (`KRITZEL_PATCH`, as for
      Windows/Android): read `NSEvent` tablet point/proximity events for pressure, tilt, device type (pen/eraser) and pen buttons.
- [ ] Wire this into `pen.rs` like the Windows path; F12 diagnostics show the macOS backend.
- [ ] Test with a Wacom/XP-Pen tablet and with Sidecar (iPad as Mac tablet).

**1.3 Mac behaviour (about 1 week)**
- [ ] Window frame: native title bar with traffic lights (or full-size content view with our header bar), check `title_bar.rs`
      and `custom_frame`.
- [ ] Shortcuts: Cmd instead of Ctrl (use egui `Modifiers::command`, find hard-coded `ctrl`), key hints in `theme::key_hint`.
- [ ] Minimal app menu (About, Settings, Quit).
- [ ] Open `.kritzel`/PDF from Finder (macOS open-file events; winit does not deliver them, needs a small handler).
- [ ] Check existing `cfg!(target_os = "macos")` branches (`host.rs`, `nextcloud_*`, `screen_clip.rs`).

**1.4 Speed (about 1 week)**
- [ ] Present mode without vsync on Metal (`Immediate`, i.e. `displaySyncEnabled = false`), present thread and wet ink.
- [ ] Measure `write_bench` / `app_write_bench` before and after; record results in `docs/stift-latenz/`.

**1.5 Packaging and release (3–5 days)**
- [ ] `.app` bundle: `Info.plist`, `.icns` icon, document types for `.kritzel`, universal binary.
- [ ] Code signing (hardened runtime) and notarization; DMG.
- [ ] macOS job in the release workflow (`.github/workflows/windows-release.yml`), signing secrets in GitHub.

**Done when:** the Mac app installs from the DMG without warnings, draws with pressure and eraser, opens files from Finder, and
latency is measured and documented.

## Phase 2: iPad (about 10–13 weeks)

**2.1 iOS host (about 1 week)**
- [ ] Crate `kritzel-ios` (staticlib) and `run_ios` in `kritzel_ui`, analogous to `run_android`.
- [ ] Minimal Xcode project (generated, e.g. with XcodeGen, so it stays small and reviewable) that links the Rust library.
- [ ] egui + wgpu run on the iPad simulator and the device.

**2.2 Apple Pencil (2–3 weeks, the most important step)**
- [ ] Patch `vendor/winit` for iOS: `UITouch.type` (Pencil vs. finger), **coalesced touches** (the Pencil samples at 240 Hz;
      without them the strokes are jagged), azimuth and altitude, hover (`UIHoverGestureRecognizer`), double-tap and squeeze
      (`UIPencilInteraction`) as pen signals.
- [ ] Palm rejection: finger touches do not draw while the Pencil is in use (reuse the Android tool-type logic).
- [ ] Our own predictor stays the only one; Apple's predicted touches are not mixed in.

**2.3 Tablet behaviour (2–3 weeks)**
- [ ] Replace the about 190 `cfg!(target_os = "android")` tablet branches with one shared helper (e.g. `platform::TABLET`),
      so the iPad gets the same touch layout; Android-only parts (widget, JNI, back button) stay Android-only.
- [ ] No back button on iOS: every place that relies on it needs a visible close/back action.
- [ ] Safe areas (rounded corners, home indicator, camera), split view and Stage Manager window sizes.
- [ ] On-screen keyboard and text input (IME): winit is weak here on iOS. **Biggest technical risk**; plan a spike early.
- [ ] Lifecycle: save when the app goes to the background (`beginBackgroundTask`), because iOS suspends the app quickly.

**2.4 Files, sharing and sync (2–3 weeks)**
- [ ] Notebooks in the app's documents folder, visible in the Files app (`UIFileSharingEnabled`,
      `LSSupportsOpeningDocumentsInPlace`).
- [ ] Import/export via `UIDocumentPickerViewController`, sharing via `UIActivityViewController` (port of `dialoge.rs` paths).
- [ ] Open `.kritzel` and PDF from Files and other apps (document types / UTI).
- [ ] Linked folders from iCloud Drive / Nextcloud / OneDrive file providers via security-scoped bookmarks.
- [ ] The built-in OneDrive and Nextcloud sync (ureq + rustls) should work unchanged: test it.

**2.5 Speed (1–2 weeks)**
- [ ] iOS cannot present without vsync. Latency comes from 120 Hz (ProMotion), the predictor, at most two drawables in flight
      and presenting right after the Pencil input. Measure and record it as a platform difference.

**2.6 Distribution (about 1 week plus review)**
- [ ] Signing, TestFlight beta, privacy manifest and App Store information, App Store review.
- [ ] Purchase model per [PRODUCT_PLAN.md](PRODUCT_PLAN.md) (in-app purchase is mandatory in the App Store).

**Done when:** the iPad app runs from TestFlight, Pencil strokes are smooth with pressure and tilt, files round-trip with the PC
via sync, and latency is measured.

## Phase 3: iPhone (about 1–2 weeks)

- [ ] Layout for small screens (ribbon, dialogs, page sidebar), portrait orientation.
- [ ] Finger drawing without Pencil (as on Android phones).

## Rules to update when this starts

- [ ] `docs/PLATFORM_DIFFERENCES.md`: columns or sections for macOS and iPad.
- [ ] `AGENTS.md`: the "Tablet: …" check in commit messages also covers the iPad; mention the iOS host.
- [ ] `ARCHITECTURE.md` and `README.md`: hosts table, build table and platform status.
- [ ] `docs/stift-latenz/PERFORMANCE_RULES.md`: the iOS vsync exception.

## Risks

| Risk | Mitigation |
|---|---|
| Text input / on-screen keyboard in egui on iOS | Spike in week 1 of phase 2; fall back to a native text field bridged for editing if needed |
| Pencil latency with forced vsync | Measure early on the device; predictor tuned with iPad recordings (training workflow) |
| winit iOS patches grow large | Keep them marked `KRITZEL_PATCH`, consider upstreaming coalesced touches/Pencil type |
| App Store review (file access, purchases) | Follow the guidelines from the start; TestFlight early |

## Total effort

About 3½–4½ months for one developer with AI assistance: macOS 4–5 weeks, iPad 10–13 weeks, iPhone 1–2 weeks.
The limit is testing on real devices (pen feel, latency), not writing code.
