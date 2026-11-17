//! Optional, bounded button comparison. No position or pressure data.
use std::sync::{
    OnceLock,
    atomic::{AtomicUsize, Ordering},
};

pub fn log(message: std::fmt::Arguments<'_>) {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    if *ENABLED.get_or_init(|| std::env::var("KRITZEL_PEN_BUTTON_DIAG").as_deref() == Ok("1"))
        && COUNT.fetch_add(1, Ordering::Relaxed) < 120
    {
        eprintln!("Stifttasten: {message}");
    }
}
