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

/// How digits and letters are written besides the shapes of the lettering (`Glyphs::default`): a 1 with a long
/// upstroke, a 7 with a bar, a 5 whose top is a stroke of its own (user test 2026-12-23: none of these were read).
/// Each entry is a list of pen strokes in a unit box, `x y` pairs.
const WRITTEN: &[(char, &[&[f32]])] = &[
    ('1', &[&[0., 0., 0., 1.]]),
    ('1', &[&[0., 0.35, 0.5, 0., 0.5, 1.]]),
    ('1', &[&[0., 0.5, 0.45, 0.25, 0.62, 0., 0.62, 1.]]),
    ('1', &[&[0., 0.8, 0.45, 0.35, 0.75, 0., 0.85, 1.]]),
    ('1', &[&[0., 0.55, 0.5, 0.35, 0.9, 0., 0.8, 1.]]),
    ('1', &[&[0., 0.3, 0.35, 0., 0.35, 1.], &[0., 1., 0.7, 1.]]),
    (
        '2',
        &[&[
            0., 0.2, 0.24, 0., 0.48, 0., 0.6, 0.2, 0.55, 0.38, 0., 1., 0.65, 1.,
        ]],
    ),
    (
        '2',
        &[&[
            0., 0.2, 0.3, 0., 0.6, 0.15, 0.5, 0.5, 0.1, 0.95, 0.05, 0.8, 0.25, 0.85, 0.7, 1.,
        ]],
    ),
    (
        '3',
        &[&[
            0., 0., 0.6, 0., 0.25, 0.4, 0.6, 0.6, 0.55, 0.9, 0.25, 1., 0., 0.9,
        ]],
    ),
    ('4', &[&[0., 0., 0., 0.56, 0.57, 0.56, 0.57, 0., 0.57, 1.]]),
    (
        '4',
        &[&[0.4, 0., 0., 0.62, 0.7, 0.62], &[0.45, 0.35, 0.45, 1.]],
    ),
    ('4', &[&[0., 0., 0., 0.5, 0.65, 0.5], &[0.5, 0.1, 0.5, 1.]]),
    (
        '5',
        &[
            &[
                0., 0., 0., 0.48, 0.45, 0.45, 0.68, 0.65, 0.6, 0.9, 0.3, 1., 0., 0.9,
            ],
            &[0., 0., 0.7, 0.],
        ],
    ),
    (
        '5',
        &[
            &[
                0., 0., 0., 0.52, 0.6, 0.5, 0.9, 0.65, 0.8, 0.9, 0.4, 1., 0.05, 0.8, 0.02, 0.55,
            ],
            &[0., 0.05, 0.95, 0.05],
        ],
    ),
    (
        '6',
        &[&[
            0.5, 0., 0.15, 0.35, 0., 0.7, 0.15, 1., 0.5, 0.95, 0.55, 0.65, 0.3, 0.55, 0., 0.7,
        ]],
    ),
    ('7', &[&[0., 0., 0.65, 0., 0.09, 1.]]),
    (
        '7',
        &[&[0., 0., 0.65, 0., 0.15, 1.], &[0.05, 0.5, 0.65, 0.5]],
    ),
    (
        '7',
        &[&[0., 0., 0.8, 0., 0., 0.75, 0., 1.], &[0., 0.7, 0.8, 0.65]],
    ),
    ('7', &[&[0., 0.18, 0., 0., 0.6, 0., 0.25, 1.]]),
    (
        '8',
        &[&[
            0.05, 0., 0.7, 0.05, 0.65, 0.25, 0., 0.75, 0., 1., 0.5, 1., 0.8, 0.8, 0.7, 0.65, 0.2,
            0.35, 0.2, 0.15, 0.7, 0.05,
        ]],
    ),
    (
        '9',
        &[&[
            0.6, 0.2, 0.35, 0., 0.05, 0.15, 0.1, 0.45, 0.4, 0.5, 0.6, 0.2, 0.55, 0.7, 0.3, 1.,
        ]],
    ),
    (
        '9',
        &[&[
            0.6, 0.1, 0.25, 0., 0., 0.25, 0.25, 0.5, 0.6, 0.3, 0.6, 0., 0.6, 1.,
        ]],
    ),
    ('/', &[&[1., 0., 0., 1.]]),
    ('t', &[&[0.5, 0., 0.5, 1., 0.5, 0.25, 0., 0.25, 1., 0.25]]),
    (
        't',
        &[
            &[0.45, 0., 0.4, 0.8, 0.55, 1., 0.8, 0.9],
            &[0., 0.3, 0.85, 0.3],
        ],
    ),
    (
        'x',
        &[
            &[0., 0., 0.35, 0.3, 0.75, 1.],
            &[0.05, 0.95, 0.3, 0.8, 0.6, 0.2, 1., 0.],
        ],
    ),
    (
        'x',
        &[
            &[0., 0.15, 0.7, 0.35, 1.4, 0.9],
            &[0.05, 0.95, 0.5, 0.85, 1., 0.3, 1.8, 0.1, 2.1, 0.],
        ],
    ),
    (
        'x',
        &[
            &[0., 0.1, 0.25, 0., 0.5, 0.5, 0.75, 1., 1., 0.9],
            &[0.95, 0., 0.5, 0.5, 0., 1.],
        ],
    ),
];

/// Letters that stand in few formulas: a digit or variable that fits as well is meant.
const RARE: &str = "lqjJPYbuhmegra";

/// What a sign can be, the likeliest first, each with its distance. Empty when nothing is close.
fn classify(lines: &[&[Point]], b: Bounds, own: &[(char, Pattern)]) -> Vec<(char, f32)> {
    static PRINT: std::sync::LazyLock<Vec<(char, Pattern)>> = std::sync::LazyLock::new(|| {
        let mut set = patterns(&Glyphs::default(), false);
        for (ch, strokes) in WRITTEN {
            let strokes: Vec<Vec<Point>> = strokes
                .iter()
                .map(|s| s.as_chunks::<2>().0.to_vec())
                .collect();
            let refs: Vec<&[Point]> = strokes.iter().map(Vec::as_slice).collect();
            let b = Bounds::of(strokes.iter().flatten().copied());
            set.push((*ch, Pattern::new(&refs, b)));
        }
        set
    });
    let sure = |c: char| vec![(c, 0.0)];
    // Signs told by their build before their outline.
    if let [line] = lines {
        let (from, to) = (line[0], line[line.len() - 1]);
        let way: f32 = line.windows(2).map(|w| far(w[0], w[1])).sum();
        let (dx, dy) = ((to[0] - from[0]).abs(), (to[1] - from[1]).abs());
        let straight = way < 1.09 * dx.hypot(dy);
        if b.h() < 0.18 * b.w() || (straight && dy < 0.45 * dx) {
            return sure('-');
        }
        if b.w() < 0.15 * b.h() || (straight && dx < 0.24 * dy) {
            let others = [')', '(', '/', 'l', 'i'].map(|c| (c, 0.05));
            return [('1', 0.0)].into_iter().chain(others).collect();
        }
        if straight && (to[0] - from[0]) * (to[1] - from[1]) < 0.0 {
            return vec![('/', 0.0), ('1', 0.04)];
        }
    }
    if let [a, c] = lines {
        let [a, c] = [a, c].map(|l| Bounds::of(l.iter().copied()));
        if [a, c].iter().all(|s| s.h() < s.w() * 0.20) && b.h() > 0.12 * b.w() {
            return sure('=');
        }
        let bar = [a, c]
            .into_iter()
            .find(|s| s.h() < 0.24 * b.h() && s.w() > 0.64 * b.w());
        let stem = [a, c]
            .iter()
            .any(|s| s.h() > 0.85 * b.h() && s.w() < b.w() * 0.38);
        if let Some(bar) = bar.filter(|_| stem) {
            let high = (bar.mid() - b.top) / b.h();
            return match high {
                ..0.30 => sure('t'),
                ..0.36 => vec![('t', 0.0), ('+', 0.02)],
                ..0.42 => vec![('+', 0.0), ('t', 0.02)],
                _ => sure('+'),
            };
        }
    }
    let mut found: Vec<(char, f32)> = Vec::new();
    // Some write upright, some lean: the same shape set a little straighter or further over fits as well.
    for lean in [0.0, -0.22, 0.22] {
        let leaned: Vec<Vec<Point>> = lines
            .iter()
            .map(|l| {
                l.iter()
                    .map(|[x, y]| [x + lean * (y - b.top), *y])
                    .collect()
            })
            .collect();
        let refs: Vec<&[Point]> = leaned.iter().map(Vec::as_slice).collect();
        let input = Pattern::new(&refs, Bounds::of(leaned.iter().flatten().copied()));
        for (ch, pattern) in own.iter().chain(PRINT.iter()) {
            // The loop of an o and a zero is identical. Resolve it in the word, below.
            let ch = if *ch == 'o' { '0' } else { *ch };
            let d = input.distance(pattern)
                + if lean == 0.0 { 0.0 } else { 0.006 }
                + if RARE.contains(ch) { 0.008 } else { 0.0 };
            match found.iter_mut().find(|f| f.0 == ch) {
                Some(f) => f.1 = f.1.min(d),
                None => found.push((ch, d)),
            }
        }
    }
    found.sort_by(|a, b| a.1.total_cmp(&b.1));
    let best = found.first().map_or(1.0, |f| f.1);
    if best > FAR {
        return Vec::new();
    }
    found
}

fn far(a: Point, b: Point) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// Further from every known shape than this, a mark is no sign.
const FAR: f32 = 0.15;

/// The caller passes local writing coordinates. Only separated letters
/// are expected. A late dot or crossbar is sorted back with its letter.
pub fn read(strokes: &[Vec<Point>], glyphs: &Glyphs) -> Reading {
    read_as(strokes, glyphs, &|text| Expression::parse(text).is_some())
}

/// [`read`] where `formula` says which texts make sense: beside an integral also the names of the curves.
pub fn read_as(strokes: &[Vec<Point>], glyphs: &Glyphs, formula: &dyn Fn(&str) -> bool) -> Reading {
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
                || (dot && overlap >= -2.4 * gap && above(b, *prev))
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
    let mut signs = Vec::new();
    for (b, lines) in groups {
        let list = if b.span() < height * 0.205 {
            let dot = bottom - b.mid() < height * 0.24;
            vec![(if dot { '.' } else { '·' }, 0.0)]
        } else if b.h() < height * 0.32 && b.bottom > bottom - height * 0.08 && b.w() < b.h() {
            vec![('.', 0.0)]
        } else {
            classify(&lines, b, &own)
        };
        let high = b.h() < height * 0.77 && bottom - b.bottom > height * 0.29;
        signs.push((list, high));
    }
    words(&mut signs);
    // The likeliest reading that is a formula; without one the likeliest, for correcting it by hand.
    let mut best = write(&signs, &vec![0; signs.len()]);
    let complete = |text: &str| complete(text) && formula(text);
    let mut valid = complete(&best);
    if !valid && signs.iter().all(|(list, _)| !list.is_empty()) {
        // A clear sign has no other reading; only when nothing else makes sense the search goes further.
        let read = [0.035, 0.07].into_iter().find_map(|widest| {
            let texts = choices(&signs, widest);
            (texts.iter().map(|c| write(&signs, c))).find(|t| complete(t))
        });
        if let Some(text) = read {
            (best, valid) = (text, true);
        }
    }
    Reading { text: best, valid }
}

/// The signs as one line of text.
fn write(signs: &[(Vec<(char, f32)>, bool)], choice: &[usize]) -> String {
    let mut text = String::new();
    let mut raised = false;
    for ((list, high), at) in signs.iter().zip(choice) {
        let ch = list.get(*at).map_or('?', |c| c.0);
        let high = *high && ch.is_ascii_digit();
        if high && !raised && text.ends_with(|c: char| c.is_ascii_digit() || "xt)".contains(c)) {
            text.push('^');
        }
        raised = high;
        text.push(ch);
    }
    text.replace("l0g", "log")
        .replace("10g", "log")
        .replace("c0s", "cos")
        .replace("c05", "cos")
        .replace("s1n", "sin")
        .replace("5in", "sin")
        .replace("51n", "sin")
}

/// A function name needs an argument. Do not auto-close incomplete expressions.
fn complete(text: &str) -> bool {
    !text.contains('?') && !text.ends_with('.') && !text.starts_with('=')
}

/// A dot over the stroke of an i.
fn above(a: Bounds, b: Bounds) -> bool {
    let (dot, stem) = if a.span() < b.span() { (a, b) } else { (b, a) };
    dot.bottom < stem.top + 0.12 * stem.h()
}

/// Function names are read as a whole: alone, the i of a hasty sin looks like a slash and the n like nothing.
fn words(signs: &mut [(Vec<(char, f32)>, bool)]) {
    const NAMES: [&str; 5] = ["sin", "cos", "tan", "exp", "log"];
    let like = |list: &[(char, f32)], c: char| {
        // The o was taken for a zero.
        let c = if c == 'o' { '0' } else { c };
        let best = list.first().map_or(1.0, |f| f.1);
        let own = list.iter().find(|f| f.0 == c).map_or(1.0, |f| f.1);
        (own - best).max(0.0)
    };
    for at in 0..signs.len().saturating_sub(3) {
        if like(&signs[at + 3].0, '(') > 0.06 {
            continue;
        }
        let off = |name: &str| -> f32 {
            let letters = name.chars().zip(&signs[at..at + 3]);
            letters.map(|(c, (list, _))| like(list, c).powi(2)).sum()
        };
        let name = NAMES.into_iter().min_by(|a, b| off(a).total_cmp(&off(b)));
        if let Some(name) = name.filter(|n| off(n) < 0.012) {
            for (c, (list, _)) in name.chars().chain(['(']).zip(&mut signs[at..]) {
                *list = vec![(c, 0.0)];
            }
        }
    }
}

/// Other readings of the same signs, the likeliest first. A sign may be up to `widest` further off than its best.
fn choices(signs: &[(Vec<(char, f32)>, bool)], widest: f32) -> Vec<Vec<usize>> {
    const MOST: usize = 160;
    let mut all = vec![(0.0, Vec::with_capacity(signs.len()))];
    for (list, _) in signs {
        let mut next: Vec<(f32, Vec<usize>)> = (all.iter())
            .flat_map(|(cost, choice)| {
                let first = list[0].1;
                let reach = if widest > 0.05 {
                    first + widest
                } else {
                    first + (0.6 * first).clamp(0.004, widest)
                };
                let near = list.iter().take(6).enumerate();
                near.filter(move |(_, f)| f.1 <= reach)
                    .map(move |(i, (_, d))| {
                        let mut longer = choice.clone();
                        longer.push(i);
                        (cost + d - first, longer)
                    })
            })
            .collect();
        next.sort_by(|a, b| a.0.total_cmp(&b.0));
        next.truncate(MOST);
        all = next;
    }
    all.into_iter().map(|(_, choice)| choice).collect()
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

    /// A writer of its own for every seed: slant, width, a swing in the line, uneven letters.
    fn by_hand(text: &str, seed: u32) -> Vec<Vec<Point>> {
        let dice = |n: u32| {
            let h = (n ^ seed.wrapping_mul(0x9e37_79b9)).wrapping_mul(0x85eb_ca6b);
            let h = (h ^ (h >> 13)).wrapping_mul(0xc2b2_ae35);
            ((h ^ (h >> 16)) % 2001) as f32 / 1000. - 1.
        };
        let glyphs = Glyphs::default();
        let (mut x, mut out) = (0., vec![]);
        for (n, ch) in (0..).zip(text.chars()) {
            let forms: Vec<_> = WRITTEN.iter().filter(|w| w.0 == ch).collect();
            let pick = ((dice(n + 900) + 1.) * 0.5 * (forms.len() as f32 + 0.99)) as usize;
            let strokes: Vec<Vec<Point>> = match forms.get(pick) {
                Some((_, strokes)) => {
                    let own = strokes.iter().map(|s| s.as_chunks::<2>().0.to_vec());
                    own.collect()
                }
                None => (glyphs.letter(ch).unwrap().strokes.iter())
                    .map(|s| s.as_chunks::<2>().0.iter())
                    .map(|s| s.map(|p| [p[0] as f32, p[1] as f32]).collect())
                    .collect(),
            };
            let (wide, high) = (1. + 0.22 * dice(n + 30), 1. + 0.1 * dice(n + 60));
            let lean = 0.14 * dice(7) + 0.08 * dice(n + 90);
            let mut right = 0_f32;
            for (k, stroke) in (0..).zip(strokes) {
                let mut line: Vec<Point> = vec![];
                for w in stroke.windows(2) {
                    for i in 0..6 {
                        let t = i as f32 / 6.;
                        line.push([0, 1].map(|c| w[0][c] + t * (w[1][c] - w[0][c])));
                    }
                }
                line.push(stroke[stroke.len() - 1]);
                let (a, b) = (dice(n * 40 + k * 7 + 200), dice(n * 40 + k * 7 + 300));
                let line: Vec<Point> = (line.into_iter())
                    .map(|[u, v]| {
                        let swing = 0.035 * (5. * v + 3. * a).sin();
                        let u = (u + lean * (0.5 - v) + swing) * wide;
                        [36. * u, 36. * high * (v + 0.035 * (4. * u + 3. * b).cos())]
                    })
                    .collect();
                right = line.iter().fold(right, |r, p| r.max(p[0]));
                out.push(line.into_iter().map(|p| [p[0] + x, p[1]]).collect());
            }
            x += right + 8. + 3. * dice(n + 120);
        }
        out
    }

    /// User test 2026-12-23: 1, 15, 17, 18 and x, all with the usual shapes, were "not readable".
    #[test]
    fn usual_handwriting_is_read_by_and_large() {
        let glyphs = Glyphs::default();
        for (texts, least) in [
            (&["1", "15", "17", "18", "x", "2", "0", "7"][..], 0.97),
            (
                &[
                    "2t", "3x+1", "1.5", "4-t", "1/2", "sin(t)", "2x-3", "9", "36",
                ],
                0.93,
            ),
        ] {
            let mut missed = Vec::new();
            let runs = 14;
            for text in texts {
                for seed in 0..runs {
                    let got = read(&by_hand(text, seed), &glyphs);
                    if got.text != *text || !got.valid {
                        missed.push(format!("{text}→{}", got.text));
                    }
                }
            }
            let all = texts.len() * runs as usize;
            let share = 1. - missed.len() as f32 / all as f32;
            assert!(share >= least, "{share}: {missed:?}");
        }
    }
}
