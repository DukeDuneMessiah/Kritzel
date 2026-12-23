//! The built-in handwriting for everything the axis titles never needed: Greek, umlauts, relations, arrows. Formulas
//! are written on the page (`chart_legend`), so a sign without strokes would leave a hole or fall back to a printed
//! font in the middle of a handwritten line.
//!
//! One sign per line: the sign, its width, its strokes separated by `|`, each a list of `x,y` in digit heights
//! (y = 0 top of a digit, y = 1 the baseline; small letters start at 0.4, descenders reach 1.3). The points are few;
//! [`smooth`] turns them into a pen line and keeps real corners.

use crate::diagram::Glyph;
use std::collections::BTreeMap;
use std::sync::LazyLock;

const SIGNS: &str = "\
Q 0.62 0.30,0.02 0.10,0.16 0.04,0.50 0.10,0.84 0.30,0.99 0.50,0.84 0.56,0.50 0.50,0.16 0.30,0.02|0.36,0.76 0.60,1.06
π 0.66 0.02,0.52 0.10,0.44 0.26,0.43 0.62,0.42|0.22,0.44 0.20,0.72 0.10,0.99|0.47,0.43 0.45,0.72 0.48,0.94 0.60,0.96
α 0.60 0.56,0.42 0.46,0.70 0.30,0.95 0.14,0.96 0.04,0.76 0.12,0.50 0.27,0.42 0.38,0.56 0.46,0.86 0.58,0.98
β 0.50 0.03,1.30 0.07,0.70 0.09,0.22 0.20,0.03 0.36,0.08 0.40,0.24 0.30,0.42 0.18,0.46|0.18,0.46 0.38,0.50 0.46,0.70 0.38,0.92 0.22,0.99 0.07,0.88
γ 0.52 0.02,0.46 0.12,0.44 0.22,0.66 0.27,0.95|0.50,0.42 0.38,0.72 0.26,1.00 0.18,1.24 0.24,1.32 0.31,1.22 0.27,0.95
δ 0.50 0.44,0.10 0.30,0.02 0.16,0.10 0.20,0.28 0.38,0.48 0.45,0.72 0.36,0.93 0.20,0.98 0.06,0.84 0.06,0.60 0.18,0.44 0.32,0.42
ε 0.42 0.38,0.50 0.26,0.41 0.10,0.46 0.09,0.60 0.26,0.68|0.26,0.68 0.08,0.72 0.05,0.88 0.18,0.99 0.39,0.92
ζ 0.44 0.08,0.04 0.24,0.08 0.40,0.03|0.40,0.03 0.16,0.32 0.05,0.66 0.12,0.90 0.34,0.96 0.38,1.12 0.24,1.24
η 0.50 0.03,0.48 0.10,0.44 0.11,0.98|0.11,0.62 0.24,0.44 0.38,0.44 0.43,0.62 0.42,1.30
θ 0.50 0.25,0.02 0.10,0.16 0.05,0.50 0.10,0.84 0.25,0.99 0.40,0.84 0.45,0.50 0.40,0.16 0.25,0.02|0.06,0.51 0.44,0.50
ι 0.24 0.08,0.43 0.07,0.86 0.13,0.98 0.22,0.94
λ 0.54 0.06,0.06 0.16,0.03 0.24,0.22 0.40,0.78 0.52,0.99|0.29,0.40 0.16,0.74 0.04,0.99
ν 0.48 0.03,0.43 0.12,0.48 0.21,0.98|0.21,0.98 0.38,0.72 0.44,0.42
ξ 0.44 0.10,0.03 0.38,0.02|0.32,0.03 0.12,0.14 0.10,0.32 0.36,0.40|0.30,0.40 0.08,0.52 0.05,0.80 0.20,0.95 0.37,1.02 0.38,1.16 0.24,1.26
ο 0.50 0.25,0.42 0.09,0.50 0.05,0.72 0.13,0.93 0.27,0.98 0.42,0.88 0.45,0.66 0.38,0.48 0.25,0.42
ρ 0.50 0.03,1.32 0.06,0.80 0.12,0.54 0.27,0.42 0.42,0.52 0.45,0.72 0.38,0.91 0.24,0.98 0.08,0.88
ς 0.42 0.38,0.48 0.24,0.41 0.09,0.52 0.06,0.76 0.18,0.94 0.34,1.02 0.33,1.18 0.22,1.24
υ 0.48 0.03,0.46 0.10,0.44 0.08,0.76 0.14,0.95 0.28,0.97 0.41,0.80 0.43,0.43
χ 0.52 0.05,0.44 0.15,0.44 0.36,1.22 0.48,1.28|0.48,0.42 0.24,0.88 0.03,1.28
ψ 0.62 0.03,0.46 0.09,0.44 0.09,0.76 0.20,0.95 0.38,0.94 0.52,0.76 0.55,0.43|0.33,0.16 0.31,0.70 0.28,1.30
Γ 0.48 0.06,1.00 0.07,0.02 0.46,0.02
Θ 0.64 0.32,0.02 0.11,0.15 0.04,0.50 0.11,0.85 0.32,0.99 0.53,0.85 0.60,0.50 0.53,0.15 0.32,0.02|0.20,0.51 0.45,0.50
Λ 0.62 0.03,1.00 0.31,0.02 0.59,1.00
Ξ 0.56 0.05,0.03 0.52,0.02|0.13,0.50 0.44,0.49|0.04,0.98 0.53,0.98
Π 0.62 0.02,0.03 0.60,0.02|0.12,0.03 0.11,1.00|0.50,0.03 0.51,1.00
Σ 0.58 0.52,0.14 0.52,0.02 0.06,0.02 0.34,0.48 0.05,0.98 0.54,0.98 0.55,0.84
Φ 0.64 0.32,0.00 0.32,1.00|0.32,0.22 0.12,0.30 0.04,0.50 0.12,0.72 0.32,0.80 0.52,0.72 0.60,0.50 0.52,0.30 0.32,0.22
Ψ 0.66 0.04,0.10 0.07,0.36 0.18,0.58 0.33,0.64 0.48,0.58 0.59,0.36 0.62,0.09|0.33,0.00 0.33,1.00
* 0.40 0.20,0.34 0.20,0.74|0.03,0.44 0.37,0.64|0.37,0.44 0.03,0.64
≈ 0.62 0.03,0.50 0.15,0.34 0.31,0.44 0.46,0.53 0.59,0.36|0.03,0.80 0.15,0.64 0.31,0.74 0.46,0.83 0.59,0.66
~ 0.62 0.03,0.66 0.15,0.48 0.31,0.58 0.46,0.68 0.59,0.50
≠ 0.52 0.04,0.46 0.48,0.45|0.04,0.68 0.48,0.67|0.38,0.26 0.14,0.88
< 0.50 0.45,0.30 0.05,0.57 0.45,0.84
> 0.50 0.05,0.30 0.45,0.57 0.05,0.84
≤ 0.50 0.45,0.20 0.05,0.45 0.45,0.70|0.05,0.90 0.45,0.89
≥ 0.50 0.05,0.20 0.45,0.45 0.05,0.70|0.05,0.90 0.45,0.89
{ 0.34 0.30,-0.02 0.18,0.04 0.18,0.32 0.15,0.45 0.04,0.51|0.04,0.51 0.15,0.57 0.18,0.72 0.18,1.00 0.30,1.08
} 0.34 0.04,-0.02 0.16,0.04 0.16,0.32 0.19,0.45 0.30,0.51|0.30,0.51 0.19,0.57 0.16,0.72 0.16,1.00 0.04,1.08
; 0.18 0.09,0.50 0.10,0.54 0.08,0.55 0.09,0.50|0.10,0.92 0.09,1.05 0.03,1.18
: 0.16 0.08,0.50 0.09,0.54 0.07,0.55 0.08,0.50|0.08,0.92 0.09,0.96 0.07,0.97 0.08,0.92
! 0.16 0.08,0.02 0.08,0.70|0.08,0.94 0.09,0.98 0.07,0.98 0.08,0.94
? 0.44 0.04,0.20 0.10,0.06 0.24,0.00 0.38,0.10 0.38,0.28 0.24,0.46 0.21,0.70|0.21,0.94 0.22,0.98 0.20,0.98 0.21,0.94
… 0.62 0.07,0.94 0.08,0.98 0.06,0.98 0.07,0.94|0.30,0.94 0.31,0.98 0.29,0.98 0.30,0.94|0.53,0.94 0.54,0.98 0.52,0.98 0.53,0.94
∠ 0.60 0.50,0.18 0.05,0.98 0.58,0.98
∞ 0.80 0.40,0.66 0.24,0.50 0.08,0.52 0.03,0.68 0.10,0.84 0.25,0.82 0.40,0.66 0.55,0.50 0.71,0.50 0.77,0.66 0.70,0.82 0.55,0.82 0.40,0.66
∂ 0.50 0.10,0.10 0.24,0.02 0.38,0.14 0.45,0.44 0.42,0.76 0.30,0.96 0.14,0.96 0.05,0.80 0.10,0.60 0.26,0.50 0.44,0.62
∇ 0.62 0.03,0.04 0.59,0.03 0.31,0.98 0.03,0.04
√ 0.60 0.02,0.62 0.10,0.55 0.24,0.98 0.56,0.02
± 0.50 0.25,0.20 0.25,0.70|0.03,0.45 0.47,0.45|0.03,0.90 0.47,0.90
∓ 0.50 0.03,0.22 0.47,0.22|0.25,0.42 0.25,0.92|0.03,0.67 0.47,0.67
× 0.46 0.05,0.38 0.41,0.78|0.41,0.38 0.05,0.78
÷ 0.50 0.03,0.58 0.47,0.57|0.25,0.32 0.26,0.36 0.24,0.36 0.25,0.32|0.25,0.79 0.26,0.83 0.24,0.83 0.25,0.79
' 0.12 0.08,-0.02 0.04,0.24
′ 0.14 0.10,-0.02 0.04,0.26
″ 0.26 0.10,-0.02 0.04,0.26|0.22,-0.02 0.16,0.26
% 0.66 0.56,0.03 0.10,0.98|0.16,0.06 0.05,0.18 0.12,0.36 0.25,0.32 0.27,0.14 0.16,0.06|0.50,0.62 0.39,0.74 0.45,0.94 0.58,0.90 0.61,0.70 0.50,0.62
→ 0.78 0.03,0.58 0.73,0.57|0.54,0.40 0.74,0.57 0.54,0.75
← 0.78 0.75,0.58 0.05,0.57|0.24,0.40 0.04,0.57 0.24,0.75
↔ 0.86 0.05,0.57 0.81,0.57|0.22,0.41 0.04,0.57 0.22,0.74|0.64,0.41 0.82,0.57 0.64,0.74
⇒ 0.78 0.03,0.48 0.62,0.48|0.03,0.68 0.62,0.68|0.52,0.32 0.75,0.58 0.52,0.84
∈ 0.48 0.44,0.32 0.20,0.34 0.05,0.50 0.05,0.68 0.20,0.84 0.44,0.86|0.05,0.59 0.40,0.59
∝ 0.66 0.62,0.42 0.44,0.52 0.30,0.74 0.16,0.82 0.05,0.70 0.08,0.52 0.22,0.46 0.36,0.62 0.48,0.78 0.62,0.82
∫ 0.52 0.49,0.02 0.40,-0.10 0.30,0.02 0.26,0.40 0.22,0.94 0.14,1.12 0.03,1.02
∮ 0.52 0.49,0.02 0.40,-0.10 0.30,0.02 0.26,0.40 0.22,0.94 0.14,1.12 0.03,1.02|0.26,0.36 0.12,0.42 0.11,0.58 0.25,0.64 0.39,0.56 0.38,0.42 0.26,0.36
∬ 0.78 0.49,0.02 0.40,-0.10 0.30,0.02 0.26,0.40 0.22,0.94 0.14,1.12 0.03,1.02|0.75,0.02 0.66,-0.10 0.56,0.02 0.52,0.40 0.48,0.94 0.40,1.12 0.29,1.02
∭ 1.04 0.49,0.02 0.40,-0.10 0.30,0.02 0.26,0.40 0.22,0.94 0.14,1.12 0.03,1.02|0.75,0.02 0.66,-0.10 0.56,0.02 0.52,0.40 0.48,0.94 0.40,1.12 0.29,1.02|1.01,0.02 0.92,-0.10 0.82,0.02 0.78,0.40 0.74,0.94 0.66,1.12 0.55,1.02
∯ 0.78 0.49,0.02 0.40,-0.10 0.30,0.02 0.26,0.40 0.22,0.94 0.14,1.12 0.03,1.02|0.75,0.02 0.66,-0.10 0.56,0.02 0.52,0.40 0.48,0.94 0.40,1.12 0.29,1.02|0.39,0.36 0.12,0.42 0.11,0.58 0.39,0.64 0.66,0.56 0.65,0.42 0.39,0.36
∰ 1.04 0.49,0.02 0.40,-0.10 0.30,0.02 0.26,0.40 0.22,0.94 0.14,1.12 0.03,1.02|0.75,0.02 0.66,-0.10 0.56,0.02 0.52,0.40 0.48,0.94 0.40,1.12 0.29,1.02|1.01,0.02 0.92,-0.10 0.82,0.02 0.78,0.40 0.74,0.94 0.66,1.12 0.55,1.02|0.52,0.34 0.14,0.41 0.13,0.59 0.52,0.66 0.90,0.58 0.90,0.42 0.52,0.34
∑ 0.62 0.56,0.10 0.56,-0.04 0.05,-0.04 0.36,0.50 0.04,1.04 0.58,1.04 0.59,0.90
∏ 0.68 0.02,-0.03 0.66,-0.04|0.14,-0.03 0.13,1.04|0.54,-0.03 0.55,1.04
∉ 0.48 0.44,0.32 0.20,0.34 0.05,0.50 0.05,0.68 0.20,0.84 0.44,0.86|0.05,0.59 0.40,0.59|0.38,0.16 0.12,1.02
& 0.66 0.62,0.98 0.20,0.36 0.16,0.14 0.28,0.02 0.40,0.12 0.34,0.32 0.10,0.58 0.05,0.80 0.18,0.98 0.38,0.92 0.60,0.60
# 0.62 0.24,0.10 0.16,0.94|0.46,0.10 0.38,0.94|0.08,0.38 0.58,0.37|0.04,0.68 0.54,0.67
★ 0.66 0.33,0.12 0.50,0.72 0.06,0.36 0.60,0.35 0.16,0.72 0.33,0.12
€ 0.60 0.56,0.12 0.36,0.02 0.16,0.24 0.13,0.56 0.22,0.88 0.40,0.99 0.57,0.90|0.02,0.42 0.44,0.41|0.02,0.62 0.40,0.61
\" 0.26 0.08,-0.02 0.06,0.22|0.20,-0.02 0.18,0.22
ß 0.50 0.05,1.00 0.06,0.30 0.14,0.06 0.30,0.02 0.38,0.16 0.30,0.36 0.24,0.46 0.42,0.62 0.44,0.84 0.32,0.98 0.18,0.95
– 0.60 0.04,0.58 0.56,0.57
— 0.80 0.04,0.58 0.76,0.57
² 0.40 0.05,0.12 0.14,0.02 0.27,0.06 0.27,0.20 0.05,0.50 0.34,0.49
³ 0.40 0.06,0.06 0.20,0.01 0.30,0.10 0.18,0.23|0.18,0.23 0.32,0.32 0.26,0.48 0.06,0.47
";

/// The built-in signs of this file, smoothed.
pub(crate) static LETTERS: LazyLock<BTreeMap<char, Glyph>> = LazyLock::new(|| {
    SIGNS
        .lines()
        .filter_map(|line| {
            let mut chars = line.chars();
            let c = chars.next()?;
            let (width, strokes) = chars.as_str().trim_start().split_once(' ')?;
            let strokes = strokes
                .split('|')
                .map(|s| {
                    let points: Vec<[f64; 2]> = s
                        .split_whitespace()
                        .filter_map(|p| {
                            let (x, y) = p.split_once(',')?;
                            Some([x.parse().ok()?, y.parse().ok()?])
                        })
                        .collect();
                    smooth(&points).into_iter().flatten().collect()
                })
                .collect();
            Some((
                c,
                Glyph {
                    width: width.parse().ok()?,
                    strokes,
                },
            ))
        })
        .collect()
});

/// A printed letter: its advance and closed outlines, in digit heights with the baseline at y = 1 like a [`Glyph`].
pub(crate) struct Outline {
    pub advance: f64,
    pub rings: Vec<Vec<[f64; 2]>>,
}

/// The app font (Inter Medium) as outlines, made by `tools/print_letters.py`. What it lacks (Greek, ∫, ≤) is written
/// with the strokes above in a pen as wide as its stems.
pub(crate) static PRINT: LazyLock<BTreeMap<char, Outline>> = LazyLock::new(|| {
    const UNIT: f64 = 400.0;
    include_str!("print_letters.txt")
        .lines()
        .filter_map(|line| {
            let mut chars = line.chars();
            let c = chars.next()?;
            let (advance, rings) = chars.as_str().trim_start().split_once(' ')?;
            let rings = rings
                .split('|')
                .map(|r| {
                    r.split(' ')
                        .filter_map(|p| {
                            let (x, y) = p.split_once(',')?;
                            let (x, y): (f64, f64) = (x.parse().ok()?, y.parse().ok()?);
                            Some([x / UNIT, y / UNIT + 1.0])
                        })
                        .collect()
                })
                .collect();
            Some((
                c,
                Outline {
                    advance: advance.parse::<f64>().ok()? / UNIT,
                    rings,
                },
            ))
        })
        .collect()
});
/// Pen width of the signs written between printed letters, in digit heights.
pub(crate) const PRINT_PEN: f64 = 0.14;

/// The letter an umlaut is written on.
pub(crate) fn umlaut_base(c: char) -> Option<char> {
    Some(match c {
        'ä' => 'a',
        'ö' => 'o',
        'ü' => 'u',
        'Ä' => 'A',
        'Ö' => 'O',
        'Ü' => 'U',
        _ => return None,
    })
}

/// `base` with two dots above it.
pub(crate) fn umlaut(base: &Glyph) -> Glyph {
    let top = base
        .strokes
        .iter()
        .flat_map(|s| s.as_chunks::<2>().0)
        .map(|p| p[1])
        .fold(1.0, f64::min);
    let y = top - 0.2;
    let mut strokes = base.strokes.clone();
    for x in [0.32, 0.68] {
        let x = base.width * x;
        strokes.push(vec![x, y, x + 0.012, y + 0.05]);
    }
    Glyph {
        width: base.width,
        strokes,
    }
}

/// How one written letter differs from the next: nobody writes the same 1 twice. All in digit heights.
pub(crate) struct Quirk {
    seed: u32,
    /// How far the hand strays: 0 in print, less in a recorded handwriting, which has its own irregularities.
    k: f64,
    grow: f64,
    narrow: f64,
    lift: f64,
    slant: f64,
    turn: f64,
}

impl Quirk {
    /// The next letter of the hand `state`.
    pub fn next(state: &mut u32, g: &crate::diagram::Glyphs, c: char) -> Quirk {
        let k = match () {
            _ if g.is_printed() => 0.0,
            _ if g.has(c) => 0.6,
            _ => 1.0,
        };
        // A minus or a dot must not turn into something else.
        let flat = if matches!(
            c,
            '-' | '−' | '–' | '=' | '.' | ',' | '·' | ':' | '(' | ')' | '[' | ']' | '|'
        ) {
            0.55
        } else {
            1.0
        };
        let mut roll = |size: f64| size * k * wobble(state);
        Quirk {
            grow: 1.0 + roll(0.055),
            narrow: 1.0 + roll(0.06),
            lift: roll(0.04),
            slant: if g.has(c) { 0.0 } else { 0.07 * k } + roll(0.035),
            turn: roll(0.05) * flat,
            seed: *state,
            k: k * flat,
        }
    }

    /// Where a point of the letter goes, from its left edge and the top of a digit.
    pub fn place(&self, [u, v]: [f64; 2]) -> [f64; 2] {
        if self.k == 0.0 {
            return [u, v];
        }
        // Every bow comes out a little different.
        let bend = |salt: u32| {
            0.055 * self.k * crate::hand_line::hills(u * 2.1 + 0.3, v * 2.1 + 0.7, self.seed ^ salt)
        };
        let (x, up) = (
            (u + bend(0x31)) * self.grow * self.narrow,
            (1.0 - v + bend(0x77)) * self.grow,
        );
        [
            x + up * self.slant - up * self.turn,
            1.0 - up - x * self.turn - self.lift,
        ]
    }
}

/// −1 … 1, the next small irregularity of the hand.
pub(crate) fn wobble(state: &mut u32) -> f64 {
    let mut s = *state | 1;
    s ^= s << 13;
    s ^= s >> 17;
    s ^= s << 5;
    *state = s;
    f64::from(s % 2001) / 1000.0 - 1.0
}

/// A stroke of a letter (`x,y` pairs) cut at its real corners. The renderers round a pen line between the middles of
/// its segments, which in small lettering took the tip off an A and made a v of a w. Pieces that end in the corner
/// keep it at every size, joined by their round caps.
pub(crate) fn pieces(stroke: &[f64]) -> Vec<Vec<[f64; 2]>> {
    // Shorter than this (digit heights) a turn is the tremble of a recorded hand.
    pieces_from(stroke, 0.05)
}

/// [`pieces`] for any line; turns with a side shorter than `side` are no corners.
pub(crate) fn pieces_from(stroke: &[f64], side: f64) -> Vec<Vec<[f64; 2]>> {
    let p = stroke.as_chunks::<2>().0;
    let mut out = Vec::new();
    let mut from = 0;
    for i in 1..p.len().saturating_sub(1) {
        let u = [p[i][0] - p[i - 1][0], p[i][1] - p[i - 1][1]];
        let v = [p[i + 1][0] - p[i][0], p[i + 1][1] - p[i][1]];
        let (lu, lv) = (u[0].hypot(u[1]), v[0].hypot(v[1]));
        // More than 60 degrees.
        if lu.min(lv) >= side && u[0] * v[0] + u[1] * v[1] < 0.5 * lu * lv {
            out.push(p[from..=i].to_vec());
            from = i;
        }
    }
    out.push(p[from..].to_vec());
    out
}

/// A pen line through a few points: a Catmull–Rom curve where the line bends gently, straight into and out of real
/// corners (the tip of a Λ, the knee of an L).
pub(crate) fn smooth(p: &[[f64; 2]]) -> Vec<[f64; 2]> {
    const STEPS: usize = 5;
    let n = p.len();
    if n < 3 {
        return p.to_vec();
    }
    let closed = p[0] == p[n - 1];
    let sub = |a: [f64; 2], b: [f64; 2]| [a[0] - b[0], a[1] - b[1]];
    // A corner turns by more than 70 degrees.
    let corner = |i: usize| {
        let (before, after) = match i {
            0 if closed => (p[n - 2], p[1]),
            _ if i == n - 1 && closed => (p[n - 2], p[1]),
            0 => return true,
            _ if i == n - 1 => return true,
            _ => (p[i - 1], p[i + 1]),
        };
        let (u, v) = (sub(p[i], before), sub(after, p[i]));
        let dot = u[0] * v[0] + u[1] * v[1];
        dot < 0.342 * u[0].hypot(u[1]) * v[0].hypot(v[1])
    };
    let tangent = |i: usize| -> Option<[f64; 2]> {
        if corner(i) {
            return None;
        }
        let (before, after) = if i == 0 || i == n - 1 {
            (p[n - 2], p[1])
        } else {
            (p[i - 1], p[i + 1])
        };
        let d = sub(after, before);
        Some([d[0] / 2.0, d[1] / 2.0])
    };
    let mut out = vec![p[0]];
    for i in 0..n - 1 {
        let (a, b) = (p[i], p[i + 1]);
        let chord = sub(b, a);
        let len = chord[0].hypot(chord[1]);
        let (ta, tb) = (tangent(i), tangent(i + 1));
        if ta.is_none() && tb.is_none() {
            out.push(b);
            continue;
        }
        // Never swing out further than the piece is long.
        let limit = |t: [f64; 2]| {
            let l = t[0].hypot(t[1]);
            let k = if l > len { len / l } else { 1.0 };
            [t[0] * k, t[1] * k]
        };
        // At a corner the curve leaves along the piece itself, bent halfway toward the other end's direction.
        let other = |t: Option<[f64; 2]>| {
            let t = limit(t.unwrap_or(chord));
            limit([1.5 * chord[0] - 0.5 * t[0], 1.5 * chord[1] - 0.5 * t[1]])
        };
        let (ma, mb) = (
            ta.map_or_else(|| other(tb), limit),
            tb.map_or_else(|| other(ta), limit),
        );
        for k in 1..=STEPS {
            let t = k as f64 / STEPS as f64;
            let (t2, t3) = (t * t, t * t * t);
            let h = [
                2.0 * t3 - 3.0 * t2 + 1.0,
                t3 - 2.0 * t2 + t,
                3.0 * t2 - 2.0 * t3,
                t3 - t2,
            ];
            out.push([0, 1].map(|j| h[0] * a[j] + h[1] * ma[j] + h[2] * b[j] + h[3] * mb[j]));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_line_of_the_table_is_a_sign_within_its_box() {
        assert_eq!(LETTERS.len(), SIGNS.lines().count());
        for (c, g) in LETTERS.iter() {
            assert!(g.width > 0.05 && !g.strokes.is_empty(), "{c}");
            for p in g.strokes.iter().flat_map(|s| s.as_chunks::<2>().0) {
                assert!(
                    (-0.03..=g.width + 0.03).contains(&p[0]) && (-0.15..=1.4).contains(&p[1]),
                    "{c}: {p:?}"
                );
            }
        }
    }

    #[test]
    fn smoothing_keeps_ends_and_corners() {
        let corner = [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0]];
        assert_eq!(smooth(&corner), corner);
        let flat: Vec<f64> = corner.iter().flatten().copied().collect();
        assert_eq!(
            pieces(&flat),
            corner.windows(2).map(<[_]>::to_vec).collect::<Vec<_>>()
        );
        let bend = smooth(&[[0.0, 0.0], [0.5, 0.2], [1.0, 0.0]]);
        assert!(bend.len() > 8);
        assert_eq!((bend[0], bend[bend.len() - 1]), ([0.0, 0.0], [1.0, 0.0]));
    }

    /// `cargo test -p kritzel-core --lib letters_sheet -- --ignored`: every built-in sign as `target/letters.svg`.
    #[test]
    #[ignore = "writes a picture"]
    fn letters_sheet() {
        use std::fmt::Write;
        let g = crate::diagram::Glyphs::default();
        let mut svg = String::from(
            "<svg xmlns='http://www.w3.org/2000/svg' width='1200' height='1010'><rect width='100%' height='100%' fill='white'/>",
        );
        let all = "0123456789+-·*/=≈≠<>≤≥()[]{}|,.;:…°∠∞∂∇√±×÷'′%!?→∗∈&#_~abcdefghijklmnopqrstuvwxyzäöüß\
                   ABCDEFGHIJKLMNOPQRSTUVWXYZÄÖÜαβγδεζηθικλμνξοπρστυφχψωΓΔΘΛΞΠΣΦΨΩ∫∮∬∑∏∝∉²³₀₁₂₃₄₅₆₇₈₉";
        for (i, c) in all.chars().enumerate() {
            let (x, y) = (
                20.0 + (i % 20) as f64 * 58.0,
                30.0 + (i / 20) as f64 * 100.0,
            );
            for s in g.letter(c).map(|g| g.strokes.clone()).unwrap_or_default() {
                let _ = write!(svg, "<polyline fill='none' stroke='#1a1a1a' stroke-width='4' stroke-linecap='round' stroke-linejoin='round' points='");
                for p in s.as_chunks::<2>().0 {
                    let _ = write!(svg, "{:.1},{:.1} ", x + p[0] * 42.0, y + p[1] * 42.0);
                }
                svg.push_str("'/>");
            }
        }
        svg.push_str("</svg>");
        std::fs::write(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../target/letters.svg"),
            svg,
        )
        .unwrap();
    }
}
