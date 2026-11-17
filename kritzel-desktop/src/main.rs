//! Thin native host. UI and domain rules are shared with the browser.
// Release build on Windows as a GUI program: no console window at startup.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

fn main() -> eframe::Result {
    kritzel_ui::run_native()
}
