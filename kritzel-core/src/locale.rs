//! Language-dependent formatting of numbers and dates shown to the user (table cells, chart axes, file sizes,
//! dates in the library).
//!
//! German by default: decimal comma and `03.11.2025`. The UI sets the [`Locale`] of its language with [`set`]
//! (English: decimal point and `3 Nov 2025`). A new language describes its own: decimal comma or point, numeric date
//! or month names. Files, formulas, file names and the clipboard never depend on it; reading numbers accepts both
//! separators.

use std::sync::RwLock;

/// How one language writes numbers and dates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Locale {
    /// Decimal comma (`0,5`) instead of a point (`0.5`).
    pub decimal_comma: bool,
    /// Short month names for dates like `3 Nov 2025`; `None`: numeric `03.11.2025`.
    pub months: Option<[&'static str; 12]>,
}

impl Locale {
    pub const GERMAN: Self = Self {
        decimal_comma: true,
        months: None,
    };
    pub const ENGLISH: Self = Self {
        decimal_comma: false,
        months: Some([
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ]),
    };

    /// Swaps the decimal point of an already formatted number for the separator of this language.
    pub fn decimal(self, text: &str) -> String {
        if self.decimal_comma {
            text.replace('.', ",")
        } else {
            text.to_owned()
        }
    }

    /// Calendar date (UTC) of milliseconds: `03.11.2025`, or `3 Nov 2025` with month names.
    pub fn date(self, ms: i64) -> String {
        match self.months {
            None => crate::library::date_de(ms),
            Some(months) => {
                let (y, m, d) = crate::library::civil_date(ms);
                format!("{d} {} {y}", months[(m - 1).clamp(0, 11) as usize])
            }
        }
    }
}

static CURRENT: RwLock<Locale> = RwLock::new(Locale::GERMAN);

/// Formatting of the UI language; the next numbers and dates shown use it.
pub fn set(locale: Locale) {
    if let Ok(mut current) = CURRENT.write() {
        *current = locale;
    }
}

fn current() -> Locale {
    CURRENT.read().map_or(Locale::GERMAN, |l| *l)
}

/// Swaps the decimal point of an already formatted number (`format!("{v:.2}")`) for the separator of the language.
pub fn decimal(text: &str) -> String {
    current().decimal(text)
}

/// Calendar date (UTC) of milliseconds in the language: `03.11.2025` or `3 Nov 2025`.
pub fn date(ms: i64) -> String {
    current().date(ms)
}

#[cfg(test)]
mod tests {
    use super::Locale;

    /// Both forms without touching the global language (tests run in parallel).
    #[test]
    fn numbers_and_dates_in_both_languages() {
        let ms = 1_762_128_000_000; // 3 Nov 2025, 00:00 UTC
        assert_eq!(Locale::GERMAN.date(ms), "03.11.2025");
        assert_eq!(Locale::ENGLISH.date(ms), "3 Nov 2025");
        assert_eq!(Locale::ENGLISH.date(1_704_067_200_000), "1 Jan 2024");
        assert_eq!(Locale::GERMAN.decimal("0.25"), "0,25");
        assert_eq!(Locale::ENGLISH.decimal("0.25"), "0.25");
    }
}
