//! Recognized shapes in a color of their own (GitHub #2, feedback on v0.5.0): what draw and hold turns into a shape can
//! take another color than the pen, so shapes and handwriting stand apart at a glance. One color for all shapes, or one
//! per family (lines, angles, closed shapes, curves and waves, math signs).

use serde::{Deserialize, Serialize};

/// Kinds of recognized shapes that can each have their own color.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    /// Lines and arrows.
    Lines,
    /// Angles (`angle_shape`).
    Angles,
    /// Rectangles, triangles, polygons, ellipses and circles.
    Closed,
    /// Arcs, curves and waves.
    Curves,
    /// Math signs and symbols (∫, Σ, √, brackets, ✓ …).
    Math,
}

impl Family {
    pub const ALL: [Self; 5] = [
        Self::Lines,
        Self::Angles,
        Self::Closed,
        Self::Curves,
        Self::Math,
    ];

    /// The family of a stored shape kind.
    pub fn of(kind: &str) -> Self {
        match kind {
            "LINE" | "ARROW" | "DOUBLE_ARROW" | "CURVE_ARROW" => Self::Lines,
            crate::angle_shape::KIND => Self::Angles,
            k if crate::geom::is_math_shape(k) => Self::Math,
            k if crate::curve_shapes::is_curve(k) => Self::Curves,
            _ => Self::Closed,
        }
    }

    /// Key in the stored settings.
    pub fn key(self) -> &'static str {
        match self {
            Self::Lines => "lines",
            Self::Angles => "angles",
            Self::Closed => "closed",
            Self::Curves => "curves",
            Self::Math => "math",
        }
    }
}

/// Default color of recognized shapes: a clear red that reads apart from black and blue handwriting.
pub const DEFAULT_COLOR: u32 = 0xFFE5_3935;

/// Setting `shapeColors`: off by default (shapes keep the pen's color).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShapeColors {
    pub on: bool,
    /// ARGB color of every family without its own.
    pub all: u32,
    /// Families with their own ARGB color, by [`Family::key`].
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub families: std::collections::BTreeMap<String, u32>,
}

impl Default for ShapeColors {
    fn default() -> Self {
        Self {
            on: false,
            all: DEFAULT_COLOR,
            families: Default::default(),
        }
    }
}

impl ShapeColors {
    /// The color of a family: its own, else the one for all.
    pub fn family_color(&self, family: Family) -> u32 {
        self.families.get(family.key()).copied().unwrap_or(self.all)
    }

    /// Gives a family its own color, or (`None`) lets it follow the color for all.
    pub fn set_family(&mut self, family: Family, color: Option<u32>) {
        match color {
            Some(color) => {
                self.families.insert(family.key().to_owned(), color);
            }
            None => {
                self.families.remove(family.key());
            }
        }
    }

    /// The color a held shape of `kind` gets, drawn with a pen of color `pen` (signed ARGB as stored in elements).
    /// Off, or for highlighters (`marker`), the pen's color stays.
    pub fn color_for(&self, kind: &str, pen: i64, marker: bool) -> i64 {
        if !self.on || marker {
            return pen;
        }
        i64::from(self.family_color(Family::of(kind)) as i32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_or_for_highlighters_shapes_keep_the_pen_color() {
        let pen = 0xFF11_2233_u32 as i32 as i64;
        let colors = ShapeColors::default();
        assert_eq!(colors.color_for("LINE", pen, false), pen);
        let on = ShapeColors {
            on: true,
            ..Default::default()
        };
        assert_eq!(on.color_for("RECT", pen, true), pen);
        assert_eq!(
            on.color_for("RECT", pen, false),
            i64::from(DEFAULT_COLOR as i32)
        );
    }

    #[test]
    fn each_family_can_have_its_own_color() {
        let mut colors = ShapeColors {
            on: true,
            all: 0xFF00_00FF,
            ..Default::default()
        };
        colors.set_family(Family::Angles, Some(0xFF00_FF00));
        colors.set_family(Family::Math, Some(0xFFFF_0000));
        let of = |kind: &str| colors.color_for(kind, 0, false) as i32 as u32;
        assert_eq!(of("ANGLE"), 0xFF00_FF00);
        assert_eq!(of("LINE"), 0xFF00_00FF);
        assert_eq!(of("ELLIPSE"), 0xFF00_00FF);
        assert_eq!(of("CURVE"), 0xFF00_00FF);
        assert_eq!(Family::of("CURVE"), Family::Curves);
        assert_eq!(Family::of("ARROW"), Family::Lines);
        colors.set_family(Family::Math, None);
        assert_eq!(colors.family_color(Family::Math), 0xFF00_00FF);
    }

    #[test]
    fn the_setting_round_trips_and_older_files_start_off() {
        let mut colors = ShapeColors {
            on: true,
            ..Default::default()
        };
        colors.set_family(Family::Lines, Some(0xFF12_3456));
        let text = serde_json::to_string(&colors).unwrap();
        assert_eq!(serde_json::from_str::<ShapeColors>(&text).unwrap(), colors);
        let settings: crate::settings::Settings = serde_json::from_str("{}").unwrap();
        assert!(!settings.shape_colors.on);
    }
}
