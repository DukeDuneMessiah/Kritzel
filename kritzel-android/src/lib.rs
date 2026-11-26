//! **Kritzel Neu** (Rust, the new Android app), not to be confused with the legacy Kotlin app `Kritzel/` (`ch.kritzel.app`).
//! Thin Android host: `android_main` starts the shared egui UI from `kritzel-desktop`.
//! See docs/ANDROID.md.
#![cfg(target_os = "android")]

#[unsafe(no_mangle)]
fn android_main(app: android_activity::AndroidApp) {
    let _ = kritzel_ui::run_android(app);
    // The activity is gone and everything is saved. End the process too: winit cannot create a second event loop,
    // so a new activity in the same process would close again right away. `_exit` skips the destructors of
    // native libraries, whose threads may still be running.
    unsafe extern "C" {
        fn _exit(status: i32) -> !;
    }
    unsafe { _exit(0) }
}
