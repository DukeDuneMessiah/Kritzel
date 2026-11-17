//! Paper templates from the core (`kritzel_core::paper`) for mobile hosts: selection list and computed pattern per page.

use crate::{err, KritzelError};

/// Selectable templates with group and spacing range (mm) as a JSON list.
#[uniffi::export]
pub fn paper_styles_json() -> String {
    kritzel_core::paper::styles_json()
}

/// Pattern of a paper page in page points with the line colors for the paper color `paper` (0xRRGGBB).
/// `spacing` in points, 0 = template default. The host draws the four older templates itself (error).
#[uniffi::export]
pub fn paper_marks_json(
    template: String,
    width: f64,
    height: f64,
    spacing: f64,
    paper: u32,
) -> Result<String, KritzelError> {
    kritzel_core::paper::marks_json(&template, width, height, spacing, paper).map_err(err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn styles_and_marks_cross_the_bridge() {
        assert!(paper_styles_json().contains("\"MUSIC\""));
        assert!(
            paper_marks_json("MUSIC".into(), 595.0, 842.0, 0.0, 0xFFFFFF)
                .unwrap()
                .contains("\"marks\"")
        );
        assert!(paper_marks_json("DOTS".into(), 595.0, 842.0, 0.0, 0xFFFFFF).is_err());
    }
}
