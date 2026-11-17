//! **Kritzel Neu** (Rust, the new Android app), not to be confused with the legacy Kotlin app `Kritzel/` (`ch.kritzel.app`).
//! Thin Android host: `android_main` starts the shared egui UI from `kritzel-desktop`.
//! See docs/ANDROID.md.
#![cfg(target_os = "android")]

#[unsafe(no_mangle)]
fn android_main(app: android_activity::AndroidApp) {
    let _ = kritzel_ui::run_android(app);
}
