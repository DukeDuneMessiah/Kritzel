//! Offline recognition of separated mathematical handwriting on one baseline.
//! Match the geometry in both directions so pen direction, order and sampling
//! rate do not decide whether e.g. the two strokes of an x belong together.
use crate::diagram::Glyphs;
use crate::plot_expression::Expression;

pub type Point = [f32; 2];
pub const MAX_STROKES: usize = 80;
pub const MAX_POINTS: usize = 512;
const SYMBOLS: &str = "0123456789xytfsincoaeplgrqubjPJYhmπω+-/()=";

#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    /// Keep the transcription available for inline corrections, even on failure.
    pub text: String,
    pub valid: bool,
}

#[derive(Clone, Copy)]
struct Bounds {
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
}

impl Bounds {
    fn of(points: impl Iterator<Item = Point>) -> Self {
        let mut b = Self {
            left: f32::INFINITY,
            right: f32::NEG_INFINITY,
            top: f32::INFINITY,
            bottom: f32::NEG_INFINITY,
        };
        for [x, y] in points {
            b.left = b.left.min(x);
            b.right = b.right.max(x);
            b.top = b.top.min(y);
            b.bottom = b.bottom.max(y);
        }
        b
    }
    fn w(self) -> f32 {
        self.right - self.left
    }
    fn h(self) -> f32 {
        self.bottom - self.top
    }
    fn mid(self) -> f32 {
        (self.top + self.bottom) * 0.5
    }
    fn span(self) -> f32 {
        self.w().max(self.h())
    }
}

struct Pattern {
    points: Vec<Point>,
    aspect: f32,
    length: f32,
}

impl Pattern {
    fn new(strokes: &[&[Point]], b: Bounds) -> Self {
        let side = b.span().max(1e-5);
        let mut points = Vec::new();
        let mut length = 0.;
        let norm = |[x, y]: Point| {
            [
                (x - b.left) / b.w().max(side * 0.30),
                (y - b.top) / b.h().max(side * 0.30),
            ]
        };
        for line in strokes {
            if let Some(&p) = line.first() {
                points.push(norm(p));
            }
            for pair in line.windows(2) {
                let [x, y] = norm(pair[0]);
                let [u, v] = norm(pair[1]);
                let dist = (u - x).hypot(v - y);
                length += dist;
                // A point cloud is independent of pauses and duplicate samples.
                let steps = (dist * 14.).ceil() as usize;
                for step in 1..=steps {
                    let t = step as f32 / steps as f32;
                    let p = [x + t * (u - x), y + t * (v - y)];
                    if points
                        .last()
                        .is_none_or(|q| (q[0] - p[0]).abs() + (q[1] - p[1]).abs() > 0.045)
                    {
                        points.push(p);
                    }
                }
                if points.len() > 160 {
                    break;
                }
            }
        }
        Self {
            points,
            aspect: (b.w() - b.h()) / side,
            length,
        }
    }
    fn distance(&self, other: &Self) -> f32 {
        fn directed(a: &[Point], b: &[Point]) -> f32 {
            a.iter()
                .map(|p| {
                    b.iter()
                        .map(|q| (p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2))
                        .fold(f32::INFINITY, f32::min)
                        .sqrt()
                })
                .sum::<f32>()
                / a.len().max(1) as f32
        }
        (directed(&self.points, &other.points) + directed(&other.points, &self.points)) * 0.5
            + (self.aspect - other.aspect).abs() * 0.068
            + (self.length - other.length).abs().min(4.) * 0.017
    }
}

fn patterns(g: &Glyphs, own: bool) -> Vec<(char, Pattern)> {
    SYMBOLS
        .chars()
        .filter_map(|ch| {
            let glyph = if own {
                std::borrow::Cow::Borrowed(g.recorded().get(&ch)?)
            } else {
                g.letter(ch)?
            };
            let strokes: Vec<Vec<Point>> = glyph
                .strokes
                .iter()
                .take(10)
                .map(|s| {
                    s.as_chunks::<2>()
                        .0
                        .iter()
                        .take(MAX_POINTS)
                        .map(|p| [p[0] as f32, p[1] as f32])
                        .collect()
                })
                .collect();
            let refs: Vec<_> = strokes.iter().map(Vec::as_slice).collect();
            let b = Bounds::of(strokes.iter().flatten().copied());
            (b.span() > 0.).then(|| (ch, Pattern::new(&refs, b)))
        })
        .collect()
}

fn classify(lines: &[&[Point]], b: Bounds, own: &[(char, Pattern)]) -> Option<char> {
    static PRINT: std::sync::LazyLock<Vec<(char, Pattern)>> = std::sync::LazyLock::new(|| {
        let mut set = patterns(&Glyphs::default(), false);
        for (ch, points) in [
            ('1', &[[0., 0.], [0., 1.]][..]),
            (
                '2',
                &[
                    [0., 0.2],
                    [0.24, 0.],
                    [0.48, 0.],
                    [0.6, 0.2],
                    [0.55, 0.38],
                    [0., 1.],
                    [0.65, 1.],
                ],
            ),
            (
                '4',
                &[[0., 0.], [0., 0.56], [0.57, 0.56], [0.57, 0.], [0.57, 1.]],
            ),
            ('7', &[[0., 0.], [0.65, 0.], [0.09, 1.]]),
            ('^', &[[0., 1.], [0.5, 0.], [1., 1.]]),
            ('/', &[[1., 0.], [0., 1.]]),
            (
                't',
                &[[0.5, 0.], [0.5, 1.], [0.5, 0.25], [0., 0.25], [1., 0.25]],
            ),
        ] {
            set.push((
                ch,
                Pattern::new(&[points], Bounds::of(points.iter().copied())),
            ));
        }
        set
    });
    let input = Pattern::new(lines, b);
    let mut best = (f32::INFINITY, '?');
    let mut runner = f32::INFINITY;
    for (ch, pattern) in own.iter().chain(PRINT.iter()) {
        let d = input.distance(pattern);
        if d < best.0 {
            if best.1 != *ch {
                runner = best.0;
            }
            best = (d, *ch);
        } else if *ch != best.1 {
            runner = runner.min(d);
        }
    }
    if best.0 < 0.022 {
        return Some(best.1);
    }
    if lines.len() == 1 {
        if b.h() < 0.18 * b.w() {
            return Some('-');
        }
        if b.w() < 0.15 * b.h() {
            return Some('1');
        }
    }
    if lines.len() == 2 {
        let [a, c] = [0, 1].map(|i| Bounds::of(lines[i].iter().copied()));
        if [a, c].iter().all(|s| s.h() < s.w() * 0.20) && b.h() > 0.12 * b.w() {
            return Some('=');
        }
        if let Some(bar) = [a, c]
            .iter()
            .find(|s| s.h() < 0.24 * b.h() && s.w() > 0.64 * b.w())
        {
            if [a, c]
                .iter()
                .any(|s| s.h() > 0.85 * b.h() && s.w() < b.w() * 0.38)
            {
                return Some(if (bar.mid() - b.top) / b.h() < 0.36 {
                    't'
                } else {
                    '+'
                });
            }
        }
    }
    // The loop of an o and a zero is identical. Resolve it in the word, below.
    if matches!(best.1, 'o' | '0') && best.0 < 0.087 {
        return Some('0');
    }
    if best.0 > 0.116 || (runner - best.0 < 0.006 && best.0 > 0.061) {
        return None;
    }
    Some(best.1)
}

/// The caller passes local writing coordinates. Only separated letters
/// are expected. A late dot or crossbar is sorted back with its letter.
pub fn read(strokes: &[Vec<Point>], glyphs: &Glyphs) -> Reading {
    let invalid = || Reading {
        text: String::new(),
        valid: false,
    };
    if strokes.is_empty()
        || strokes.len() > MAX_STROKES
        || strokes.iter().any(|s| {
            s.is_empty()
                || s.len() > MAX_POINTS
                || s.iter().flatten().any(|v| !v.is_finite() || v.abs() > 1e5)
        })
    {
        return invalid();
    }
    let mut parts: Vec<_> = strokes
        .iter()
        .map(|s| (Bounds::of(s.iter().copied()), s.as_slice()))
        .collect();
    parts.sort_by(|(a, _), (b, _)| a.left.total_cmp(&b.left));
    let mut groups: Vec<(Bounds, Vec<&[Point]>)> = Vec::new();
    for (b, line) in parts {
        if let Some((prev, lines)) = groups.last_mut() {
            let overlap = prev.right.min(b.right) - prev.left.max(b.left);
            let gap = 0.11 * prev.h().max(b.h());
            let dot = b.span().min(prev.span()) < gap * 1.6;
            // A fork such as Y has almost no horizontal overlap. Join it
            // only where one endpoint actually meets the other stroke.
            let radius = 0.055 * prev.h().max(b.h());
            let junction = overlap >= -radius
                && lines.len() == 1
                && !dot
                && radius > 0.
                && [line, lines[0]].iter().enumerate().any(|(i, path)| {
                    let other = if i == 0 { lines[0] } else { line };
                    [path[0], path[path.len() - 1]].iter().any(|p| {
                        other
                            .iter()
                            .any(|q| (p[0] - q[0]).hypot(p[1] - q[1]) < radius)
                    })
                });
            if junction
                || overlap >= 0.27 * prev.w().min(b.w())
                || (overlap >= -0.7 && prev.w().min(b.w()) < gap)
                || (dot && overlap >= -gap && (b.mid() - prev.mid()).abs() > gap * 4.)
            {
                lines.push(line);
                prev.right = prev.right.max(b.right);
                prev.top = prev.top.min(b.top);
                prev.bottom = prev.bottom.max(b.bottom);
                continue;
            }
        }
        groups.push((b, vec![line]));
    }
    let height = groups.iter().map(|(b, _)| b.h()).fold(0., f32::max);
    let bottom = groups
        .iter()
        .map(|(b, _)| b.bottom)
        .fold(f32::NEG_INFINITY, f32::max);
    if height < 6. {
        return invalid();
    }
    let own = patterns(glyphs, true);
    let mut text = String::new();
    let mut raised = false;
    for (b, lines) in groups {
        let ch = if b.span() < height * 0.205 {
            if bottom - b.mid() < height * 0.24 {
                '.'
            } else {
                '·'
            }
        } else if b.h() < height * 0.32 && b.bottom > bottom - height * 0.08 && b.w() < b.h() {
            '.'
        } else {
            classify(&lines, b, &own).unwrap_or('?')
        };
        let high =
            ch.is_ascii_digit() && b.h() < height * 0.77 && bottom - b.bottom > height * 0.29;
        if high && !raised && text.ends_with(|c: char| c.is_ascii_digit() || "xt)".contains(c)) {
            text.push('^');
        }
        raised = high;
        text.push(ch);
    }
    text = text
        .replace('o', "0")
        .replace("l0g", "log")
        .replace("c0s", "cos")
        .replace("c05", "cos")
        .replace("s1n", "sin")
        .replace("5in", "sin")
        .replace("51n", "sin");
    // A function name needs an argument. Do not auto-close incomplete expressions.
    let valid = !text.contains('?')
        && !text.ends_with('.')
        && !text.starts_with('=')
        && Expression::parse(&text).is_some();
    Reading { text, valid }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagram::Glyph;

    fn line(text: &str) -> Vec<Vec<Point>> {
        let glyphs = Glyphs::default();
        let mut x = 0.;
        let mut out = vec![];
        for ch in text.chars() {
            let g = glyphs.letter(ch).unwrap();
            for s in &g.strokes {
                out.push(
                    s.as_chunks::<2>()
                        .0
                        .iter()
                        .map(|p| [x + p[0] as f32 * 36., p[1] as f32 * 36.])
                        .collect(),
                );
            }
            x += g.width as f32 * 36. + 5.;
        }
        out
    }

    #[test]
    fn graph_notation_and_reversed_strokes() {
        for src in [
            "0123456789",
            "2x+1",
            "-3/2",
            "sin(π·t)",
            "cos(x)",
            "log(x)",
            "P(t)=2t",
            "j(t)=1",
            "J(t)=5",
            "Y(t)=t",
            "y(t)=t",
            "π/2",
            "f(x)=2x-3",
            "y=5",
            "x+t",
            "1,25",
        ] {
            let mut ink = line(src);
            ink.reverse();
            for path in &mut ink {
                path.reverse();
            }
            let got = read(&ink, &Glyphs::default());
            assert_eq!(got.text, src.replace(',', "."), "{src}");
            assert!(got.valid, "{src}");
        }
    }

    #[test]
    fn independent_samples_and_exponents() {
        let mut ink = vec![
            vec![[1., 0.], [22., 33.]],
            vec![[21., 1.], [2., 32.]],
            vec![
                [30., 10.],
                [33., 6.],
                [39., 6.],
                [41., 10.],
                [30., 21.],
                [42., 21.],
            ],
        ];
        assert_eq!(
            read(&ink, &Glyphs::default()),
            Reading {
                text: "x^2".into(),
                valid: true
            }
        );
        ink.extend([
            vec![[48., 19.], [64., 20.]],
            vec![[56., 10.], [56., 29.]],
            vec![[74., 4.], [74., 33.]],
        ]);
        assert_eq!(read(&ink, &Glyphs::default()).text, "x^2+1");
    }

    #[test]
    fn personal_shapes_are_used_without_network_or_training() {
        let samples = vec![vec![0., 0., 0.7, 0., 0., 0.7, 0.7, 1.]];
        let g = Glyphs::new(
            [(
                '7',
                Glyph {
                    width: 1.,
                    strokes: samples,
                },
            )]
            .into(),
        );
        let ink = vec![vec![[0., 0.], [21., 0.], [0., 21.], [21., 30.]]];
        assert_eq!(read(&ink, &g).text, "7");
    }

    #[test]
    fn handwritten_level_and_time_variable() {
        let mut paths = vec![vec![
            [21., 6.],
            [5., 5.],
            [4., 18.],
            [11., 16.],
            [19., 19.],
            [22., 25.],
            [20., 32.],
            [14., 36.],
            [7., 36.],
            [2., 33.],
        ]];
        let glyphs = Glyphs::default();
        assert_eq!(read(&paths, &glyphs).text, "5");
        paths.extend([
            vec![[39., 6.], [38., 31.], [40., 36.], [46., 34.]],
            vec![[30., 15.], [46., 14.]],
        ]);
        assert_eq!(
            read(&paths, &glyphs),
            Reading {
                text: "5t".into(),
                valid: true
            }
        );
    }

    #[test]
    fn incomplete_or_accidental_marks_do_not_apply() {
        for ink in [
            line("2+"),
            line("=1"),
            line("sin("),
            vec![vec![[0., 0.]]],
            vec![vec![[0., 0.], [30., 1.]]],
            vec![vec![[f32::NAN, 0.]]],
            vec![vec![[0., 0.]; MAX_POINTS + 1]],
        ] {
            assert!(!read(&ink, &Glyphs::default()).valid);
        }
    }
}
