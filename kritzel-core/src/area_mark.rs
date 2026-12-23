//! Which integral belongs to which area (user wish 2026-12-22: a grey area beside a black integral told nobody): an
//! area and its integral share a color of their own, and several areas are lettered A₁, A₂ … in the drawing and
//! before their integrals, as on paper.

type Point = [f64; 2];

/// Colors that stand out from ink and from each other, also as a light fill.
const PALETTE: [i64; 7] = [
    0xE0_6A00, // orange
    0x7B_3FB5, // violet
    0x1E_8A3C, // green
    0xC2_1F6B, // magenta
    0x00_7F93, // teal
    0x9A_5B12, // brown
    0x1F_5FBF, // blue
];

fn channels(c: i64) -> [f64; 3] {
    [16, 8, 0].map(|s| f64::from(((c >> s) & 0xff) as u8))
}

/// Black, grey or white: the color one writes with.
fn neutral(c: i64) -> bool {
    let c = channels(c);
    let (lo, hi) = (c[0].min(c[1]).min(c[2]), c[0].max(c[1]).max(c[2]));
    hi - lo < 48.0
}

/// How different two colors look, weighted like the eye does.
fn distance(a: i64, b: i64) -> f64 {
    let (a, b) = (channels(a), channels(b));
    let d = |i: usize| a[i] - b[i];
    (2.0 * d(0) * d(0) + 4.0 * d(1) * d(1) + 3.0 * d(2) * d(2)).sqrt()
}

/// The color (`0xRRGGBB`) of a new area drawn with a pen of color `pen` among `curves` and other `areas`. A color
/// picked for the hatching stays. Black, or the pen the curve was drawn with, says nothing about the area: it gets the
/// first color not used in this chart.
pub fn color(pen: i64, curves: &[i64], areas: &[i64]) -> i64 {
    const NEAR: f64 = 130.0;
    let pen = pen & 0xff_ffff;
    let taken = |c: i64, list: &[i64]| list.iter().any(|o| distance(c, *o) < NEAR);
    if !neutral(pen) && !taken(pen, curves) {
        return pen;
    }
    let free = |c: &&i64| !taken(**c, curves) && !taken(**c, areas);
    let color = PALETTE.iter().find(free).copied();
    color.unwrap_or(PALETTE[areas.len() % PALETTE.len()])
}

/// How far inside a polygon a point lies: the distance to its outline, 0 outside.
pub fn depth(outline: &[Point], [x, y]: Point) -> f64 {
    if !crate::geom::polygon_contains(outline, [x, y]) {
        return 0.0;
    }
    (0..outline.len())
        .map(|i| (outline[i], outline[(i + 1) % outline.len()]))
        .map(|([ax, ay], [bx, by])| crate::geom::seg_dist(x, y, ax, ay, bx, by))
        .fold(f64::MAX, f64::min)
}

/// Enough corners to know the outline (a computed curve brings hundreds): the points where it bends. Leaving out every
/// other one instead cut the edges of pulses off, and the letter landed on the curve.
fn corners(polygon: &[Point]) -> Vec<Point> {
    let mut out: Vec<Point> = Vec::new();
    let mut from = 0;
    for i in 0..polygon.len() {
        let next = polygon[(i + 1) % polygon.len()];
        let start = out.last().copied().unwrap_or(polygon[0]);
        let straight = i > 0
            && polygon[from..=i].iter().all(|p| {
                crate::geom::seg_dist(p[0], p[1], start[0], start[1], next[0], next[1]) < 0.4
            });
        if !straight {
            out.push(polygon[i]);
            from = i;
        }
    }
    out
}

/// A point well inside a polygon, for a letter, and its distance to the outline.
pub fn inside(polygon: &[Point]) -> Option<(Point, f64)> {
    const GRID: usize = 14;
    if polygon.len() < 3 {
        return None;
    }
    let (mut l, mut t, mut r, mut b) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for &[x, y] in polygon {
        (l, t, r, b) = (l.min(x), t.min(y), r.max(x), b.max(y));
    }
    if ![l, t, r, b].iter().all(|v| v.is_finite()) {
        return None;
    }
    let outline = corners(polygon);
    let depth = |p: Point| depth(&outline, p);
    let mut best = ([0.0, 0.0], 0.0);
    let mut look = |cx: f64, cy: f64, w: f64, h: f64, n: usize| {
        for i in 0..n {
            for j in 0..n {
                let p = [
                    cx + w * ((i as f64 + 0.5) / n as f64 - 0.5),
                    cy + h * ((j as f64 + 0.5) / n as f64 - 0.5),
                ];
                let d = depth(p);
                if d > best.1 {
                    best = (p, d);
                }
            }
        }
        best
    };
    let (w, h) = (r - l, b - t);
    let ([x, y], _) = look((l + r) / 2.0, (t + b) / 2.0, w, h, GRID);
    let step = 2.0 / GRID as f64;
    let best = look(x, y, w * step, h * step, 5);
    (best.1 > 0.0).then_some(best)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chosen_color_stays_and_ink_gets_one_of_its_own() {
        let (black, blue, green) = (0x1A1A1A, 0x1F5FBF, 0x2E7D32);
        assert_eq!(color(green, &[blue], &[]), green);
        let first = color(black, &[blue], &[]);
        assert!(!neutral(first) && distance(first, blue) > 130.0);
        // The pen of the curve itself.
        assert_eq!(color(blue, &[blue], &[]), first);
        let mut areas = vec![first];
        for _ in 0..4 {
            let next = color(black, &[blue], &areas);
            assert!(
                areas.iter().all(|a| distance(*a, next) > 100.0),
                "{areas:x?} {next:x}"
            );
            areas.push(next);
        }
    }

    #[test]
    fn the_letter_stands_well_inside() {
        // Under half a sine, 60 wide and 40 high.
        let mut p = vec![[0.0, 0.0]];
        for i in 0..=200 {
            let u = f64::from(i) / 200.0;
            p.push([60.0 * u, -40.0 * (u * std::f64::consts::PI).sin()]);
        }
        let ([x, y], room) = inside(&p).unwrap();
        assert!(
            (x - 30.0).abs() < 4.0 && (-26.0..=-12.0).contains(&y),
            "{x} {y}"
        );
        assert!(room > 14.0, "{room}");
        assert!(inside(&[[0.0, 0.0], [1.0, 1.0]]).is_none());
    }
}
