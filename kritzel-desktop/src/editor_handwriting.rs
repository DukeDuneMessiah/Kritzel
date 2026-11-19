//! A small handwriting for formulas and short words (single strokes, slightly slanted and uneven), used where Kritzel
//! has to show handwriting by itself: the math mode preview in the settings and the README recordings. The glyphs are
//! drawn by hand for this project; only the characters needed there exist.

use kritzel_core::model::Element;

/// Glyphs of a small handwriting for formulas: advance and strokes, x to the right, y upwards (baseline 0, height 1).
fn glyph(c: char) -> (f32, Vec<Vec<(f32, f32)>>) {
    let two = vec![
        (0.02, 0.72),
        (0.12, 0.93),
        (0.3, 1.0),
        (0.46, 0.86),
        (0.42, 0.6),
        (0.0, 0.0),
        (0.52, 0.03),
    ];
    match c {
        'f' => (
            0.42,
            vec![
                vec![
                    (0.46, 0.95),
                    (0.33, 1.02),
                    (0.22, 0.9),
                    (0.19, 0.55),
                    (0.16, 0.05),
                    (0.1, -0.28),
                    (-0.04, -0.3),
                ],
                vec![(0.02, 0.55), (0.4, 0.58)],
            ],
        ),
        '\'' => (0.16, vec![vec![(0.1, 1.02), (0.03, 0.74)]]),
        '(' => (
            0.3,
            vec![vec![
                (0.27, 1.02),
                (0.1, 0.7),
                (0.05, 0.33),
                (0.1, 0.0),
                (0.26, -0.26),
            ]],
        ),
        ')' => (
            0.3,
            vec![vec![
                (0.04, 1.02),
                (0.21, 0.7),
                (0.25, 0.33),
                (0.2, 0.0),
                (0.04, -0.26),
            ]],
        ),
        'x' => (
            0.46,
            vec![
                vec![(0.0, 0.56), (0.36, 0.0)],
                vec![(0.37, 0.57), (0.0, 0.0)],
            ],
        ),
        '=' => (
            0.62,
            vec![
                vec![(0.02, 0.42), (0.48, 0.43)],
                vec![(0.02, 0.18), (0.48, 0.19)],
            ],
        ),
        '+' => (
            0.6,
            vec![
                vec![(0.0, 0.3), (0.46, 0.31)],
                vec![(0.23, 0.56), (0.22, 0.04)],
            ],
        ),
        '2' => (0.6, vec![two]),
        '²' => (
            0.34,
            vec![
                two.iter()
                    .map(|&(x, y)| (x * 0.5, 0.6 + y * 0.48))
                    .collect(),
            ],
        ),
        '·' => (
            0.28,
            vec![vec![(0.1, 0.3), (0.13, 0.32), (0.12, 0.27), (0.1, 0.3)]],
        ),
        's' => (
            0.44,
            vec![vec![
                (0.36, 0.5),
                (0.2, 0.57),
                (0.05, 0.46),
                (0.12, 0.31),
                (0.3, 0.23),
                (0.36, 0.08),
                (0.18, 0.0),
                (0.0, 0.06),
            ]],
        ),
        'i' => (
            0.22,
            vec![
                vec![(0.09, 0.52), (0.07, 0.0)],
                vec![(0.1, 0.76), (0.11, 0.78)],
            ],
        ),
        'n' => (
            0.48,
            vec![vec![
                (0.0, 0.0),
                (0.02, 0.52),
                (0.06, 0.36),
                (0.2, 0.56),
                (0.36, 0.46),
                (0.37, 0.0),
            ]],
        ),
        'c' => (
            0.44,
            vec![vec![
                (0.37, 0.46),
                (0.21, 0.56),
                (0.05, 0.41),
                (0.03, 0.15),
                (0.16, 0.0),
                (0.37, 0.08),
            ]],
        ),
        'o' => (
            0.48,
            vec![vec![
                (0.21, 0.56),
                (0.05, 0.41),
                (0.05, 0.12),
                (0.21, 0.0),
                (0.37, 0.12),
                (0.38, 0.42),
                (0.23, 0.56),
                (0.15, 0.52),
            ]],
        ),
        '✓' => (0.7, vec![vec![(0.0, 0.45), (0.2, 0.15), (0.65, 1.0)]]),
        'a' => (
            0.5,
            vec![vec![
                (0.36, 0.45),
                (0.2, 0.56),
                (0.05, 0.4),
                (0.05, 0.12),
                (0.18, 0.0),
                (0.33, 0.12),
                (0.37, 0.55),
                (0.38, 0.1),
                (0.46, 0.0),
            ]],
        ),
        't' => (
            0.38,
            vec![
                vec![(0.15, 0.92), (0.12, 0.1), (0.2, 0.0), (0.3, 0.05)],
                vec![(0.0, 0.55), (0.3, 0.57)],
            ],
        ),
        'v' => (0.46, vec![vec![(0.0, 0.56), (0.17, 0.0), (0.37, 0.57)]]),
        'm' => (
            0.6,
            vec![vec![
                (0.0, 0.0),
                (0.02, 0.52),
                (0.05, 0.36),
                (0.15, 0.55),
                (0.25, 0.45),
                (0.26, 0.05),
                (0.27, 0.4),
                (0.37, 0.55),
                (0.48, 0.45),
                (0.5, 0.0),
            ]],
        ),
        'e' => (
            0.46,
            vec![vec![
                (0.05, 0.28),
                (0.35, 0.3),
                (0.33, 0.47),
                (0.2, 0.56),
                (0.05, 0.42),
                (0.04, 0.15),
                (0.17, 0.0),
                (0.36, 0.07),
            ]],
        ),
        'r' => (
            0.38,
            vec![
                vec![(0.02, 0.53), (0.0, 0.0)],
                vec![(0.02, 0.3), (0.1, 0.5), (0.25, 0.56), (0.33, 0.5)],
            ],
        ),
        'd' => (
            0.48,
            vec![
                vec![
                    (0.33, 0.45),
                    (0.18, 0.56),
                    (0.04, 0.4),
                    (0.05, 0.12),
                    (0.18, 0.0),
                    (0.33, 0.15),
                ],
                vec![(0.38, 1.02), (0.35, 0.0)],
            ],
        ),
        'h' => (
            0.46,
            vec![
                vec![(0.03, 1.02), (0.0, 0.0)],
                vec![
                    (0.02, 0.3),
                    (0.12, 0.5),
                    (0.26, 0.55),
                    (0.35, 0.4),
                    (0.36, 0.0),
                ],
            ],
        ),
        'l' => (0.26, vec![vec![(0.1, 1.02), (0.07, 0.1), (0.15, 0.0)]]),
        'u' => (
            0.46,
            vec![vec![
                (0.0, 0.55),
                (0.02, 0.12),
                (0.15, 0.0),
                (0.32, 0.1),
                (0.35, 0.56),
                (0.36, 0.0),
            ]],
        ),
        'p' => (
            0.46,
            vec![
                vec![(0.02, 0.56), (0.0, -0.32)],
                vec![
                    (0.03, 0.45),
                    (0.2, 0.56),
                    (0.36, 0.4),
                    (0.33, 0.1),
                    (0.17, 0.0),
                    (0.03, 0.1),
                ],
            ],
        ),
        'F' => (
            0.52,
            vec![
                vec![(0.05, 1.0), (0.02, 0.0)],
                vec![(0.05, 1.0), (0.45, 1.02)],
                vec![(0.04, 0.52), (0.33, 0.53)],
            ],
        ),
        '0' => (
            0.52,
            vec![vec![
                (0.22, 1.0),
                (0.05, 0.75),
                (0.03, 0.25),
                (0.2, 0.0),
                (0.37, 0.25),
                (0.38, 0.75),
                (0.22, 1.0),
            ]],
        ),
        '1' => (0.4, vec![vec![(0.05, 0.8), (0.22, 1.0), (0.2, 0.0)]]),
        '3' => (
            0.52,
            vec![vec![
                (0.03, 0.9),
                (0.2, 1.0),
                (0.38, 0.88),
                (0.36, 0.65),
                (0.18, 0.55),
                (0.38, 0.42),
                (0.4, 0.15),
                (0.22, 0.0),
                (0.02, 0.08),
            ]],
        ),
        '-' => (0.46, vec![vec![(0.03, 0.3), (0.35, 0.31)]]),
        '/' => (0.42, vec![vec![(0.32, 0.98), (0.02, -0.12)]]),
        '→' => (
            0.8,
            vec![
                vec![(0.0, 0.3), (0.62, 0.31)],
                vec![(0.46, 0.44), (0.62, 0.31), (0.46, 0.18)],
            ],
        ),
        _ => (0.36, Vec::new()),
    }
}

/// Catmull-Rom through the points of a stroke, so that the corners of the glyphs become round like handwriting.
fn smooth(points: &[(f32, f32)]) -> Vec<(f32, f32)> {
    if points.len() < 3 {
        let (a, b) = (points[0], *points.last().unwrap());
        return (0..=8)
            .map(|i| {
                let t = i as f32 / 8.0;
                (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
            })
            .collect();
    }
    let mut out = Vec::new();
    for i in 0..points.len() - 1 {
        let p0 = points[i.saturating_sub(1)];
        let (p1, p2) = (points[i], points[i + 1]);
        let p3 = points[(i + 2).min(points.len() - 1)];
        for k in 0..6 {
            let t = k as f32 / 6.0;
            let (t2, t3) = (t * t, t * t * t);
            let f = |a: f32, b: f32, c: f32, d: f32| {
                0.5 * (2.0 * b
                    + (c - a) * t
                    + (2.0 * a - 5.0 * b + 4.0 * c - d) * t2
                    + (3.0 * b - a - 3.0 * c + d) * t3)
            };
            out.push((f(p0.0, p1.0, p2.0, p3.0), f(p0.1, p1.1, p2.1, p3.1)));
        }
    }
    out.push(*points.last().unwrap());
    out
}

/// A line of handwritten formula in page points: one stroke per pen down, slightly slanted and uneven.
pub(crate) fn script(text: &str, x0: f32, base: f32, size: f32) -> Vec<Vec<(f32, f32)>> {
    let mut x = x0;
    let mut out = Vec::new();
    for (n, c) in text.chars().enumerate() {
        let (advance, strokes) = glyph(c);
        let jitter = (
            (n as f32 * 1.7).sin() * 0.03,
            (n as f32 * 2.3).cos() * 0.025,
        );
        for stroke in strokes {
            let page: Vec<(f32, f32)> = stroke
                .iter()
                .map(|&(gx, gy)| {
                    let (gx, gy) = (gx + jitter.0, gy + jitter.1);
                    (x + (gx + gy * 0.16) * size, base - gy * size)
                })
                .collect();
            out.push(smooth(&page));
        }
        x += advance * size;
    }
    out
}

/// Finished handwriting as ink elements (for notebooks that already contain notes).
pub(crate) fn ink(id: &str, text: &str, x: f32, base: f32, size: f32, color: u32) -> Vec<Element> {
    script(text, x, base, size)
        .into_iter()
        .enumerate()
        .map(|(i, stroke)| {
            let p: Vec<f64> = stroke
                .iter()
                .flat_map(|&(x, y)| [x as f64, y as f64, 0.55])
                .collect();
            serde_json::from_value(serde_json::json!({
                "t":"s","id":format!("{id}-{i}"),"pen":"FOUNTAIN","c":color as i32,"w":1.2,"p":p
            }))
            .unwrap()
        })
        .collect()
}
