//! Pen symbols of the Kritzel UI (design `stift-entwuerfe.zip`, `symbole/*.svg`, `kacheln.html`): paths on a
//! 40 × 40 grid, rotated by 40°, filled with the current pen color. Pure functions without egui; the host
//! rasterizes the SVG once per kind, color and theme and caches it.
//!
//! Legibility (`symbol_colors`): the outline and all fixed dark parts follow the background; a thin
//! outer edge in the opposite color is added when pen color and background are too similar.

/// Outline on a light background and on a dark one.
pub const OUTLINE_ON_LIGHT: [u8; 3] = [0x1a, 0x1a, 0x1a];
pub const OUTLINE_ON_DARK: [u8; 3] = [0xf2, 0xf2, 0xf2];
/// Below this contrast (WCAG ratio) between pen color and background there is an outer edge.
pub const MIN_CONTRAST: f32 = 3.0;

/// Outer edge: color and opacity (the more similar pen and background, the stronger).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ring {
    pub color: [u8; 3],
    pub alpha: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SymbolColors {
    /// Outline and all fixed dark parts (collar, hole, tip, lead).
    pub outline: [u8; 3],
    pub ring: Option<Ring>,
}

fn channel(v: u8) -> f32 {
    let v = f32::from(v) / 255.0;
    if v <= 0.03928 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

/// Relative luminance according to WCAG.
pub fn luminance(rgb: [u8; 3]) -> f32 {
    0.2126 * channel(rgb[0]) + 0.7152 * channel(rgb[1]) + 0.0722 * channel(rgb[2])
}

/// Contrast ratio 1 … 21 between two colors.
pub fn contrast(a: [u8; 3], b: [u8; 3]) -> f32 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// Colors for a symbol of pen color `fill` on the background `background`.
pub fn symbol_colors(fill: [u8; 3], background: [u8; 3]) -> SymbolColors {
    let dark_bg = luminance(background) < 0.3;
    let outline = if dark_bg {
        OUTLINE_ON_DARK
    } else {
        OUTLINE_ON_LIGHT
    };
    let ratio = contrast(fill, background);
    let ring = (ratio < MIN_CONTRAST).then(|| Ring {
        color: outline,
        // Just below the limit only a hint (green on light gray was too conspicuous), full with the same color.
        alpha: (0.2 + 0.6 * ((MIN_CONTRAST - ratio) / (MIN_CONTRAST - 1.0)).powi(2))
            .clamp(0.2, 0.8),
    });
    SymbolColors { outline, ring }
}

/// Pen kinds with a symbol.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SymbolKind {
    Fountain,
    Ballpoint,
    Pencil,
    Highlighter,
    /// Further pens (2026-11-16), drawn in the style of the design: hair tuft, flat nib, thick lead, fine ballpoint.
    Brush,
    Calligraphy,
    Crayon,
    RealBallpoint,
}

impl SymbolKind {
    pub const ALL: [Self; 8] = [
        Self::Fountain,
        Self::Ballpoint,
        Self::Pencil,
        Self::Highlighter,
        Self::Brush,
        Self::Calligraphy,
        Self::Crayon,
        Self::RealBallpoint,
    ];
    pub fn from_pen(pen: &str) -> Self {
        match pen {
            "BALLPOINT" => Self::Ballpoint,
            "PENCIL" => Self::Pencil,
            "HIGHLIGHTER" => Self::Highlighter,
            "BRUSH" => Self::Brush,
            "CALLIGRAPHY" => Self::Calligraphy,
            "CRAYON" => Self::Crayon,
            "REAL_BALLPOINT" => Self::RealBallpoint,
            _ => Self::Fountain,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Fountain => "Füllhalter",
            Self::Ballpoint => "Kugelschreiber",
            Self::Pencil => "Bleistift",
            Self::Highlighter => "Marker",
            Self::Brush => "Pinsel",
            Self::Calligraphy => "Kalligrafiefeder",
            Self::Crayon => "Buntstift",
            Self::RealBallpoint => "Kugelschreiber (echt)",
        }
    }
}

fn hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

/// Lines and body color of the symbols per theme (design `Notizapp-Stift-Symbole.zip`: dark #E8E8EA on #1C1C1E,
/// small version #222327; light correspondingly inverted).
pub fn symbol_theme(dark_ui: bool, small: bool) -> ([u8; 3], [u8; 3]) {
    if dark_ui {
        (
            [0xe8, 0xe8, 0xea],
            if small {
                [0x22, 0x23, 0x27]
            } else {
                [0x1c, 0x1c, 0x1e]
            },
        )
    } else {
        ([0x4a, 0x4e, 0x58], [0xff, 0xff, 0xff])
    }
}

/// SVG of the symbol (64 × 64, rotated by 135°, tip toward the bottom left). Only the tip carries the pen color `tip`.
/// `small` = slightly simplified version for small areas (body color #222327 instead of #1C1C1E). Always `Some`.
pub fn symbol_svg(kind: SymbolKind, tip: [u8; 3], dark_ui: bool, small: bool) -> Option<String> {
    // `Option` stays for future pen kinds without a symbol.
    let (line, body) = symbol_theme(dark_ui, small);
    let (line, body, tip) = (hex(line), hex(body), hex(tip));
    let shape = match kind {
        SymbolKind::Fountain => format!(
            "<defs><clipPath id=\"nib\"><rect x=\"0\" y=\"0\" width=\"64\" height=\"21\"/></clipPath></defs>             <g transform=\"rotate(-135 32 32)\">             <rect x=\"24\" y=\"44\" width=\"16\" height=\"9\" rx=\"1.5\" fill=\"{body}\"/>             <path d=\"M32 6 L42 28 L37 42 L27 42 L22 28 Z\" fill=\"{body}\"/>             <path d=\"M32 6 L42 28 L37 42 L27 42 L22 28 Z\" fill=\"{tip}\" stroke=\"none\" clip-path=\"url(#nib)\"/>             <path d=\"M32 6 L42 28 L37 42 L27 42 L22 28 Z\" fill=\"none\"/>             <line x1=\"32\" y1=\"22\" x2=\"32\" y2=\"25.5\"/>             <circle cx=\"32\" cy=\"29\" r=\"2.6\" fill=\"{body}\"/></g>"
        ),
        // Revised pencil (second zip, 2026-11-12): the small version also has the two longitudinal lines.
        SymbolKind::Pencil => {
            format!(
                "<g transform=\"rotate(-135 32 32)\">                 <rect x=\"22\" y=\"36\" width=\"20\" height=\"22\" fill=\"{body}\"/>                 <line x1=\"28.7\" y1=\"36\" x2=\"28.7\" y2=\"58\"/><line x1=\"35.3\" y1=\"36\" x2=\"35.3\" y2=\"58\"/>                 <path d=\"M22 36 L32 6 L42 36 Z\" fill=\"{body}\"/>                 <path d=\"M27.3 20 L32 6 L36.7 20 Z\" fill=\"{tip}\" stroke=\"none\"/>                 <path d=\"M22 36 L32 6 L42 36 Z\" fill=\"none\"/>                 <path d=\"M27.3 20 L32 6 L36.7 20 Z\" fill=\"none\"/></g>"
            )
        }
        SymbolKind::Ballpoint => format!(
            "<g transform=\"rotate(-135 32 32)\">             <rect x=\"22\" y=\"34\" width=\"20\" height=\"24\" rx=\"2\" fill=\"{body}\"/>             <path d=\"M22 34 L28 18 L36 18 L42 34 Z\" fill=\"{body}\"/>             <path d=\"M28 18 L29.5 10.5 Q30 8 32 8 Q34 8 34.5 10.5 L36 18 Z\" fill=\"{tip}\" stroke=\"none\"/>             <path d=\"M22 34 L28 18 L36 18 L42 34 Z\" fill=\"none\"/>             <path d=\"M28 18 L29.5 10.5 Q30 8 32 8 Q34 8 34.5 10.5 L36 18 Z\" fill=\"none\"/></g>"
        ),
        // Brush: slim handle, ferrule, tapering hair tuft in the pen color.
        SymbolKind::Brush => format!(
            "<g transform=\"rotate(-135 32 32)\">\
             <rect x=\"27\" y=\"38\" width=\"10\" height=\"20\" rx=\"2\" fill=\"{body}\"/>\
             <path d=\"M25 38 L26 28 L38 28 L39 38 Z\" fill=\"{body}\"/>\
             <path d=\"M26 28 Q23 17 32 5 Q41 17 38 28 Z\" fill=\"{tip}\" stroke=\"none\"/>\
             <path d=\"M26 28 Q23 17 32 5 Q41 17 38 28 Z\" fill=\"none\"/>\
             <line x1=\"32\" y1=\"14\" x2=\"32\" y2=\"24\"/></g>"
        ),
        // Calligraphy nib: like the fountain pen, but with a broad, straight-cut nib edge.
        SymbolKind::Calligraphy => format!(
            "<defs><clipPath id=\"flat\"><rect x=\"0\" y=\"0\" width=\"64\" height=\"22\"/></clipPath></defs>\
             <g transform=\"rotate(-135 32 32)\">\
             <rect x=\"24\" y=\"44\" width=\"16\" height=\"9\" rx=\"1.5\" fill=\"{body}\"/>\
             <path d=\"M25 8 L39 8 L43 28 L38 42 L26 42 L21 28 Z\" fill=\"{body}\"/>\
             <path d=\"M25 8 L39 8 L43 28 L38 42 L26 42 L21 28 Z\" fill=\"{tip}\" stroke=\"none\" clip-path=\"url(#flat)\"/>\
             <path d=\"M25 8 L39 8 L43 28 L38 42 L26 42 L21 28 Z\" fill=\"none\"/>\
             <line x1=\"32\" y1=\"8\" x2=\"32\" y2=\"25.5\"/>\
             <circle cx=\"32\" cy=\"29\" r=\"2.6\" fill=\"{body}\"/></g>"
        ),
        // Colored pencil: body with a paper band, short cone, thick blunt lead in the pen color.
        SymbolKind::Crayon => format!(
            "<g transform=\"rotate(-135 32 32)\">\
             <rect x=\"21\" y=\"30\" width=\"22\" height=\"28\" rx=\"2\" fill=\"{body}\"/>\
             <line x1=\"21\" y1=\"38\" x2=\"43\" y2=\"38\"/><line x1=\"21\" y1=\"50\" x2=\"43\" y2=\"50\"/>\
             <path d=\"M21 30 L26 17 L38 17 L43 30 Z\" fill=\"{body}\"/>\
             <path d=\"M26 17 L28 9 Q32 4 36 9 L38 17 Z\" fill=\"{tip}\" stroke=\"none\"/>\
             <path d=\"M21 30 L26 17 L38 17 L43 30 Z\" fill=\"none\"/>\
             <path d=\"M26 17 L28 9 Q32 4 36 9 L38 17 Z\" fill=\"none\"/></g>"
        ),
        // True ballpoint: slim barrel with grip rings, stepped metal cone, fine needle-like ball tip in pen color.
        SymbolKind::RealBallpoint => format!(
            "<g transform=\"rotate(-135 32 32)\">\
             <rect x=\"24\" y=\"34\" width=\"16\" height=\"24\" rx=\"2\" fill=\"{body}\"/>\
             <line x1=\"24\" y1=\"40\" x2=\"40\" y2=\"40\"/><line x1=\"24\" y1=\"45\" x2=\"40\" y2=\"45\"/>\
             <path d=\"M24 34 L28.5 18 L35.5 18 L40 34 Z\" fill=\"{body}\"/>\
             <path d=\"M28.5 18 L30.8 7.5 Q32 5 33.2 7.5 L35.5 18 Z\" fill=\"{tip}\" stroke=\"none\"/>\
             <path d=\"M24 34 L28.5 18 L35.5 18 L40 34 Z\" fill=\"none\"/>\
             <path d=\"M28.5 18 L30.8 7.5 Q32 5 33.2 7.5 L35.5 18 Z\" fill=\"none\"/></g>"
        ),
        // Highlighter (second zip): body with a shoulder and an obliquely cut chisel tip in the pen color.
        SymbolKind::Highlighter => format!(
            "<g transform=\"rotate(-135 32 32)\">             <rect x=\"21\" y=\"36\" width=\"22\" height=\"22\" rx=\"2\" fill=\"{body}\"/>             <path d=\"M21 36 L24 28 L40 28 L43 36 Z\" fill=\"{body}\"/>             <path d=\"M26 28 L26 17 L38 11 L38 28 Z\" fill=\"{tip}\" stroke=\"none\"/>             <path d=\"M26 28 L26 17 L38 11 L38 28 Z\" fill=\"none\"/></g>"
        ),
    };
    Some(format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 64 64\" fill=\"none\" stroke=\"{line}\"          stroke-width=\"1.8\" stroke-linejoin=\"round\" stroke-linecap=\"round\">{shape}</svg>"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHITE: [u8; 3] = [255, 255, 255];
    const BLACK: [u8; 3] = [0, 0, 0];

    #[test]
    fn the_outline_follows_the_background() {
        assert_eq!(
            symbol_colors([0x2f, 0xbf, 0x5a], WHITE).outline,
            OUTLINE_ON_LIGHT
        );
        assert_eq!(
            symbol_colors([0x2f, 0xbf, 0x5a], [0x16, 0x16, 0x1a]).outline,
            OUTLINE_ON_DARK
        );
        assert_eq!(
            symbol_colors(WHITE, [0x3a, 0x3a, 0x42]).outline,
            OUTLINE_ON_DARK
        );
    }

    #[test]
    fn black_on_black_and_white_on_white_get_an_outer_edge_in_the_opposite_colour() {
        let on_black = symbol_colors(BLACK, [0x0a, 0x0a, 0x0a]);
        let ring = on_black
            .ring
            .expect("Schwarz auf Schwarz braucht eine Aussenkante");
        assert_eq!(ring.color, OUTLINE_ON_DARK);
        assert!(ring.alpha > 0.7);
        let on_white = symbol_colors(WHITE, WHITE);
        let ring = on_white
            .ring
            .expect("Weiss auf Weiss braucht eine Aussenkante");
        assert_eq!(ring.color, OUTLINE_ON_LIGHT);
        assert!(ring.alpha > 0.7);
    }

    #[test]
    fn yellow_on_white_gets_an_edge_and_mid_grey_on_white_does_not() {
        assert!(symbol_colors([0xff, 0xe6, 0x00], WHITE).ring.is_some());
        // Medium gray (#808080) has about 4 : 1 on white.
        assert!(contrast([0x80, 0x80, 0x80], WHITE) > MIN_CONTRAST);
        assert_eq!(symbol_colors([0x80, 0x80, 0x80], WHITE).ring, None);
        // On a medium gray background, however, no longer distinguishable.
        assert!(symbol_colors([0x80, 0x80, 0x80], [0x78, 0x78, 0x78])
            .ring
            .is_some());
    }

    #[test]
    fn green_on_light_grey_gets_only_a_hint_of_an_edge() {
        // The case from the design: green on a light gray tile was too conspicuous.
        let hint = symbol_colors([0x2f, 0xbf, 0x5a], [0xe0, 0xe0, 0xe0])
            .ring
            .expect("knapp unter 3 : 1");
        let strong = symbol_colors(WHITE, WHITE).ring.unwrap();
        assert!(hint.alpha < strong.alpha);
        assert!(hint.alpha <= 0.5);
    }

    #[test]
    fn contrast_is_symmetric_and_in_range() {
        assert!((contrast(BLACK, WHITE) - 21.0).abs() < 0.01);
        assert!((contrast(WHITE, BLACK) - contrast(BLACK, WHITE)).abs() < 1e-6);
        assert!((contrast([0x55; 3], [0x55; 3]) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn every_symbol_is_valid_svg_and_only_the_tip_has_the_pen_colour() {
        for kind in SymbolKind::ALL {
            for dark in [false, true] {
                for small in [false, true] {
                    let svg = symbol_svg(kind, [0x2f, 0xbf, 0x5a], dark, small).unwrap();
                    assert!(svg.starts_with("<svg") && svg.ends_with("</svg>"));
                    // The color exactly once as the fill of the tip, nowhere else.
                    assert_eq!(svg.matches("#2fbf5a").count(), 1, "{kind:?}");
                }
            }
            assert!(!kind.label().is_empty());
        }
        // Small and large versions differ in body color.
        let big = symbol_svg(SymbolKind::Pencil, [1, 2, 3], true, false).unwrap();
        let small = symbol_svg(SymbolKind::Pencil, [1, 2, 3], true, true).unwrap();
        assert!(big.contains("#1c1c1e") && small.contains("#222327"));
    }
}
