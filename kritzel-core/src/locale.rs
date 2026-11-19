//! Language-dependent formatting of numbers and dates shown to the user (table cells, chart axes, file sizes,
//! dates in the library).
//!
//! German by default: decimal comma and `03.11.2025`. The UI switches to English with `set_german(false)`:
//! decimal point and `3 Nov 2025`. Files, formulas, file names and the clipboard never depend on it; reading
//! numbers accepts both separators.

use std::sync::atomic::{AtomicBool, Ordering};

static GERMAN: AtomicBool = AtomicBool::new(true);

pub fn set_german(german: bool) {
    GERMAN.store(german, Ordering::Relaxed);
}

/// Swaps the decimal point of an already formatted number (`format!("{v:.2}")`) for the separator of the language.
pub fn decimal(text: &str) -> String {
    if GERMAN.load(Ordering::Relaxed) {
        text.replace('.', ",")
    } else {
        text.to_owned()
    }
}

/// Calendar date (UTC) of milliseconds in the language: `03.11.2025` or `3 Nov 2025`.
pub fn date(ms: i64) -> String {
    if GERMAN.load(Ordering::Relaxed) {
        crate::library::date_de(ms)
    } else {
        date_en(ms)
    }
}

fn date_en(ms: i64) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let (y, m, d) = crate::library::civil_date(ms);
    format!("{d} {} {y}", MONTHS[(m - 1).clamp(0, 11) as usize])
}

#[cfg(test)]
mod tests {
    /// Both date forms without touching the global language (tests run in parallel).
    #[test]
    fn dates_in_both_languages() {
        let ms = 1_762_128_000_000; // 3 Nov 2025, 00:00 UTC
        assert_eq!(crate::library::date_de(ms), "03.11.2025");
        assert_eq!(super::date_en(ms), "3 Nov 2025");
        assert_eq!(super::date_en(1_704_067_200_000), "1 Jan 2024");
    }
}
