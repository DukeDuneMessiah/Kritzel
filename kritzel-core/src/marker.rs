//! Connected marker mesh: shared cross sections and only outer end caps.
//! Neighboring triangles do not paint over each other. [`tessellate_flat`] additionally covers every spot of a stroke
//! exactly once, even where it crosses itself (like Goodnotes); only a second stroke intensifies the color.
#[derive(Clone, Copy, Debug)]
pub struct Point {
    pub x: f32,
    pub y: f32,
    pub opacity: f32,
}
#[derive(Clone, Debug, Default)]
pub struct Mesh {
    pub positions: Vec<[f32; 2]>,
    pub opacities: Vec<f32>,
    pub indices: Vec<u32>,
}
pub const ALPHA: f32 = 0.35;
/// Per-stroke flag (in `extra`, ignored by older apps): overlapping markers with this flag look like one merged area
/// instead of intensifying each other (like one area instead of intensifying). Absent = intensify, as before.
pub const MERGE_KEY: &str = "merge";
/// Does this marker merge with overlapping markers of the same kind?
pub fn merges(extra: &crate::model::Extra) -> bool {
    extra
        .get(MERGE_KEY)
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
}
/// Set or clear the merge flag of a marker.
pub fn set_merge(extra: &mut crate::model::Extra, on: bool) {
    if on {
        extra.insert(MERGE_KEY.to_owned(), true.into());
    } else {
        extra.remove(MERGE_KEY);
    }
}
fn unit(a: Point, b: Point) -> [f32; 2] {
    let (x, y) = (b.x as f64 - a.x as f64, b.y as f64 - a.y as f64);
    let n = x.hypot(y);
    [(x / n) as f32, (y / n) as f32]
}
fn dot(a: [f32; 2], b: [f32; 2]) -> f32 {
    a[0] * b[0] + a[1] * b[1]
}
fn dist(a: Point, b: Point) -> f32 {
    (a.x - b.x).hypot(a.y - b.y)
}
impl Mesh {
    fn vertex(&mut self, x: f32, y: f32, alpha: f32) {
        self.positions.push([x, y]);
        self.opacities.push(alpha.clamp(0., 1.));
    }
    fn triangle(&mut self, a: u32, b: u32, c: u32) {
        self.indices.extend_from_slice(&[a, b, c]);
    }
    fn cap(&mut self, p: Point, r: f32, feather: f32, start: f32, angle: f32) {
        let segments = ((r * 1.5 * angle / std::f32::consts::TAU).ceil() as usize).clamp(8, 32);
        self.cap_n(p, r, feather, start, angle, segments);
    }
    fn cap_n(&mut self, p: Point, r: f32, feather: f32, start: f32, angle: f32, segments: usize) {
        let center = self.positions.len() as u32;
        self.vertex(p.x, p.y, p.opacity);
        for i in 0..=segments {
            let a = start + angle * i as f32 / segments as f32;
            let (s, c) = a.sin_cos();
            self.vertex(p.x + c * r, p.y + s * r, p.opacity);
            self.vertex(p.x + c * (r + feather), p.y + s * (r + feather), 0.);
        }
        for i in 0..segments as u32 {
            let (a, b) = (center + 1 + i * 2, center + 3 + i * 2);
            self.triangle(center, a, b);
            self.triangle(a, a + 1, b + 1);
            self.triangle(a, b + 1, b);
        }
    }
    fn run(&mut self, points: &[Point], r: f32, feather: f32, closed: bool) {
        if points.len() == 1 {
            self.cap(points[0], r, feather, 0., std::f32::consts::TAU);
            return;
        }
        let dirs: Vec<_> = points.windows(2).map(|p| unit(p[0], p[1])).collect();
        let base = self.positions.len() as u32;
        let mut joins: Vec<Point> = Vec::new();
        for (i, p) in points.iter().enumerate() {
            let (before, after) = if closed && (i == 0 || i == points.len() - 1) {
                (dirs[dirs.len() - 1], dirs[0])
            } else {
                (
                    dirs[i.saturating_sub(1).min(dirs.len() - 1)],
                    dirs[i.min(dirs.len() - 1)],
                )
            };
            let normal = [-before[1] - after[1], before[0] + after[0]];
            let length = normal[0].hypot(normal[1]);
            let normalized = [normal[0] / length, normal[1] / length];
            let denominator = dot(normalized, [-after[1], after[0]]);
            // Sharp corner (bug list 2026-11-13: "marker looks choppy"): no miter spike that sticks out as a wedge
            // or a cut-off edge, but a round join with a disc (see below).
            let sharp = dot(before, after) < SHARP_TURN;
            let scale = if sharp {
                normalized
            } else {
                [normalized[0] / denominator, normalized[1] / denominator]
            };
            if sharp && i > 0 && i + 1 < points.len() {
                joins.push(*p);
            }
            for (distance, alpha) in [
                (r + feather, 0.),
                (r, p.opacity),
                (-r, p.opacity),
                (-r - feather, 0.),
            ] {
                self.vertex(p.x + scale[0] * distance, p.y + scale[1] * distance, alpha);
            }
        }
        for i in 0..points.len() as u32 - 1 {
            let (a, b) = (base + i * 4, base + (i + 1) * 4);
            for k in 0..3 {
                self.triangle(a + k, b + k, b + k + 1);
                self.triangle(a + k, b + k + 1, a + k + 1);
            }
        }
        for join in joins {
            // Join disc: coarser than an end cap (smaller and only visible at sharp corners).
            let segments = ((r * 1.0).ceil() as usize).clamp(8, 16);
            self.cap_n(join, r, feather, 0., std::f32::consts::TAU, segments);
        }
        if !closed {
            let first = dirs[0];
            let last = dirs[dirs.len() - 1];
            self.cap(
                points[0],
                r,
                feather,
                first[1].atan2(first[0]) + std::f32::consts::FRAC_PI_2,
                std::f32::consts::PI,
            );
            self.cap(
                points[points.len() - 1],
                r,
                feather,
                last[1].atan2(last[0]) - std::f32::consts::FRAC_PI_2,
                std::f32::consts::PI,
            );
        }
    }
}
/// Cosine of the direction change from which a corner is joined round instead of mitered (about 72°). The discs
/// overlap the strip: whoever draws the mesh with opacity must unite it first (`tessellate_flat`).
const SHARP_TURN: f32 = 0.3;

pub fn tessellate(points: &[Point], half_width: f32, feather: f32) -> Mesh {
    let mut mesh = Mesh::default();
    if !half_width.is_finite()
        || half_width <= 0.
        || !feather.is_finite()
        || feather < 0.
        || points
            .iter()
            .any(|p| ![p.x, p.y, p.opacity].iter().all(|v| v.is_finite()))
    {
        return mesh;
    }
    let mut filtered: Vec<Point> = Vec::with_capacity(points.len());
    for p in points {
        if let Some(last) = filtered.last_mut() {
            if dist(*last, *p) < 1e-5 {
                last.opacity = last.opacity.max(p.opacity);
                continue;
            }
        }
        filtered.push(*p);
    }
    if filtered.is_empty() {
        return mesh;
    }
    let mut start = 0;
    for i in 1..filtered.len().saturating_sub(1) {
        if dot(
            unit(filtered[i - 1], filtered[i]),
            unit(filtered[i], filtered[i + 1]),
        ) < -0.875
        {
            mesh.run(&filtered[start..=i], half_width, feather, false);
            start = i;
        }
    }
    let run = &filtered[start..];
    let closed = start == 0
        && run.len() > 3
        && dist(run[0], run[run.len() - 1]) < 1e-5
        && dot(
            unit(run[run.len() - 2], run[run.len() - 1]),
            unit(run[0], run[1]),
        ) > -0.875;
    mesh.run(run, half_width, feather, closed);
    if mesh
        .positions
        .iter()
        .all(|p| p.iter().all(|v| v.is_finite()))
    {
        mesh
    } else {
        Mesh::default()
    }
}

/// Like [`tessellate`], but a stroke covers every spot only once: if it crosses itself, the color stays equally
/// strong. The area is the union of all triangles (nonzero fill rule, `i_triangle`), re-triangulated,
/// with a soft edge of width `feather` outward. A faint prediction remainder (opacity < 1) at the end
/// is appended as before.
pub fn tessellate_flat(points: &[Point], half_width: f32, feather: f32) -> Mesh {
    let solid = points
        .iter()
        .position(|p| p.opacity < 0.999)
        .unwrap_or(points.len());
    if solid < 2 {
        return tessellate(points, half_width, feather);
    }
    // At reversals (e.g. jitter while holding) `tessellate` splits the stroke and the end caps overlap:
    // unite in that case too, not only when the stroke comes back far enough.
    if !has_reversal(&points[..solid])
        && !has_sharp_turn(&points[..solid])
        && !folds_inward(&points[..solid], half_width + feather)
        && !overlaps_itself(&points[..solid], half_width)
    {
        return tessellate(points, half_width, feather);
    }
    let coverage = tessellate(&points[..solid], half_width, 0.0);
    let Some(mut mesh) = flatten(&coverage, feather) else {
        return tessellate(points, half_width, feather);
    };
    if solid < points.len() {
        let tail = tessellate(&points[solid - 1..], half_width, feather);
        let base = mesh.positions.len() as u32;
        mesh.positions.extend(tail.positions);
        mesh.opacities.extend(tail.opacities);
        mesh.indices.extend(tail.indices.iter().map(|i| i + base));
    }
    mesh
}

/// Does the stroke come closer than its width to an earlier spot that lies more than two widths back along the
/// stroke? Only then does the mesh overlap and need to be united. Sample points half a width apart in a grid with
/// cells of stroke width, so long strokes stay fast.
/// Does the stroke reverse anywhere (as `tessellate` detects it, angle above about 150°)?
fn has_reversal(points: &[Point]) -> bool {
    let mut filtered: Vec<Point> = Vec::with_capacity(points.len());
    for p in points {
        if filtered.last().is_none_or(|last| dist(*last, *p) >= 1e-5) {
            filtered.push(*p);
        }
    }
    filtered
        .windows(3)
        .any(|w| dot(unit(w[0], w[1]), unit(w[1], w[2])) < -0.875)
}

/// Is there a corner that `tessellate` joins round with a disc (overlap, so unite)?
fn has_sharp_turn(points: &[Point]) -> bool {
    let mut filtered: Vec<Point> = Vec::with_capacity(points.len());
    for p in points {
        if filtered.last().is_none_or(|last| dist(*last, *p) >= 1e-5) {
            filtered.push(*p);
        }
    }
    filtered
        .windows(3)
        .any(|w| dot(unit(w[0], w[1]), unit(w[1], w[2])) < SHARP_TURN)
}

/// Does the mesh fold in tight curves? The miter offsets the edge points; if the sample points are closer
/// together than the stroke is wide, the inner edge runs backwards and triangles overlap (dark fans).
fn folds_inward(points: &[Point], r: f32) -> bool {
    let mut p: Vec<Point> = Vec::with_capacity(points.len());
    for q in points {
        if p.last().is_none_or(|last| dist(*last, *q) >= 1e-5) {
            p.push(*q);
        }
    }
    if p.len() < 3 {
        return false;
    }
    let dirs: Vec<[f32; 2]> = p.windows(2).map(|w| unit(w[0], w[1])).collect();
    let offset = |i: usize| -> [f32; 2] {
        let before = dirs[i.saturating_sub(1).min(dirs.len() - 1)];
        let after = dirs[i.min(dirs.len() - 1)];
        let n = [-before[1] - after[1], before[0] + after[0]];
        let len = n[0].hypot(n[1]);
        if len < 1e-6 {
            return [0.0, 0.0];
        }
        let n = [n[0] / len, n[1] / len];
        let d = dot(n, [-after[1], after[0]]);
        if d.abs() < 1e-6 {
            return [0.0, 0.0];
        }
        [n[0] / d, n[1] / d]
    };
    let mut prev = offset(0);
    for i in 0..dirs.len() {
        let next = offset(i + 1);
        for side in [r, -r] {
            let e = [
                p[i + 1].x + next[0] * side - p[i].x - prev[0] * side,
                p[i + 1].y + next[1] * side - p[i].y - prev[1] * side,
            ];
            if dot(e, dirs[i]) <= 0.0 {
                return true;
            }
        }
        prev = next;
    }
    false
}

/// Fast hasher for grid cells (two integers); the standard variant is needlessly slow here.
#[derive(Default)]
struct CellHasher(u64);

impl std::hash::Hasher for CellHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0.rotate_left(5) ^ u64::from(b)).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
        }
    }
    fn write_i64(&mut self, v: i64) {
        self.0 = (self.0.rotate_left(5) ^ v as u64).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
    }
}

fn overlaps_itself(points: &[Point], half_width: f32) -> bool {
    use std::collections::HashMap;
    let reach = 2.0 * half_width;
    if points.len() < 3 || reach.is_nan() || reach <= 0.0 {
        return false;
    }
    let step = half_width.max(0.25);
    let mut samples: Vec<(f32, f32, f32)> = vec![(points[0].x, points[0].y, 0.0)];
    let mut along = 0.0;
    for w in points.windows(2) {
        let len = dist(w[0], w[1]);
        let n = (len / step).ceil().max(1.0) as usize;
        if n > 100_000 {
            return true;
        }
        for k in 1..=n {
            let t = k as f32 / n as f32;
            samples.push((
                w[0].x + (w[1].x - w[0].x) * t,
                w[0].y + (w[1].y - w[0].y) * t,
                along + len * t,
            ));
        }
        along += len;
    }
    let key = |x: f32, y: f32| ((x / reach).floor() as i64, (y / reach).floor() as i64);
    let mut grid: HashMap<(i64, i64), Vec<u32>, std::hash::BuildHasherDefault<CellHasher>> =
        HashMap::with_capacity_and_hasher(samples.len(), Default::default());
    let mut pending = 0usize;
    for i in 0..samples.len() {
        // Only enter what lies far enough back along the stroke.
        while pending < i && samples[i].2 - samples[pending].2 > 2.0 * reach {
            let (x, y, _) = samples[pending];
            grid.entry(key(x, y)).or_default().push(pending as u32);
            pending += 1;
        }
        let (x, y, _) = samples[i];
        let (cx, cy) = key(x, y);
        for gx in cx - 1..=cx + 1 {
            for gy in cy - 1..=cy + 1 {
                if let Some(list) = grid.get(&(gx, gy)) {
                    if list.iter().any(|&j| {
                        let (px, py, _) = samples[j as usize];
                        (px - x).hypot(py - y) < reach
                    }) {
                        return true;
                    }
                }
            }
        }
    }
    false
}

/// Several polylines of a marker (e.g. arrow shaft and head) as one area: where they touch, the color does
/// not get darker.
pub fn tessellate_flat_paths(paths: &[Vec<Point>], half_width: f32, feather: f32) -> Mesh {
    let mut coverage = Mesh::default();
    for path in paths {
        let part = tessellate(path, half_width, 0.0);
        let base = coverage.positions.len() as u32;
        coverage.positions.extend(part.positions);
        coverage.opacities.extend(part.opacities);
        coverage
            .indices
            .extend(part.indices.iter().map(|i| i + base));
    }
    flatten(&coverage, feather).unwrap_or_else(|| {
        let mut mesh = Mesh::default();
        for path in paths {
            let part = tessellate(path, half_width, feather);
            let base = mesh.positions.len() as u32;
            mesh.positions.extend(part.positions);
            mesh.opacities.extend(part.opacities);
            mesh.indices.extend(part.indices.iter().map(|i| i + base));
        }
        mesh
    })
}

/// Unites the triangles of a mesh into an overlap-free area with a soft outer edge.
fn flatten(coverage: &Mesh, feather: f32) -> Option<Mesh> {
    use i_triangle::float::triangulatable::Triangulatable;
    let p = &coverage.positions;
    let mut contours: Vec<Vec<[f32; 2]>> = Vec::with_capacity(coverage.indices.len() / 3);
    for t in coverage.indices.as_chunks::<3>().0 {
        let (a, b, c) = (p[t[0] as usize], p[t[1] as usize], p[t[2] as usize]);
        let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        if area.abs() < 1e-6 {
            continue;
        }
        // All triangles with the same winding, so "nonzero" yields the union.
        contours.push(if area > 0.0 {
            vec![a, b, c]
        } else {
            vec![a, c, b]
        });
    }
    if contours.is_empty() {
        return None;
    }
    let tri = contours.triangulate().to_triangulation::<u32>();
    if tri.indices.is_empty()
        || tri
            .points
            .iter()
            .any(|q| !q[0].is_finite() || !q[1].is_finite())
    {
        return None;
    }
    let mut mesh = Mesh::default();
    for q in &tri.points {
        mesh.vertex(q[0], q[1], 1.0);
    }
    mesh.indices.extend_from_slice(&tri.indices);
    if feather > 0.0 {
        add_feather(&mut mesh, feather);
    }
    Some(mesh)
}

/// A filled area from finished triangles, opaque with the soft edge of the ink.
pub fn soft_fill(positions: Vec<[f32; 2]>, indices: Vec<u32>, feather: f32) -> Mesh {
    let mut mesh = Mesh {
        opacities: vec![1.0; positions.len()],
        positions,
        indices,
    };
    if feather > 0.0 {
        add_feather(&mut mesh, feather);
    }
    mesh
}

/// Soft edge: every outer edge (used by only one triangle) gets a strip outward,
/// fully opaque inside, transparent outside.
pub(crate) fn add_feather(mesh: &mut Mesh, feather: f32) {
    use std::collections::HashMap;
    let mut edges: HashMap<(u32, u32), (u32, u32)> = HashMap::new();
    let triangles: Vec<[u32; 3]> = mesh.indices.as_chunks::<3>().0.to_vec();
    for t in &triangles {
        for k in 0..3 {
            let (a, b, c) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
            let key = (a.min(b), a.max(b));
            edges
                .entry(key)
                .and_modify(|e| e.1 = u32::MAX)
                .or_insert((c, 0));
        }
    }
    let pos = mesh.positions.clone();
    let mut normals: HashMap<u32, [f32; 2]> = HashMap::new();
    let mut outline = vec![];
    for (&(a, b), &(inner, shared)) in &edges {
        if shared == u32::MAX {
            continue;
        }
        let (pa, pb, pc) = (pos[a as usize], pos[b as usize], pos[inner as usize]);
        let (dx, dy) = (pb[0] - pa[0], pb[1] - pa[1]);
        let len = dx.hypot(dy);
        if len < 1e-6 {
            continue;
        }
        let mut n = [dy / len, -dx / len];
        // Outward: away from the triangle's third point.
        if (pc[0] - pa[0]) * n[0] + (pc[1] - pa[1]) * n[1] > 0.0 {
            n = [-n[0], -n[1]];
        }
        for v in [a, b] {
            let e = normals.entry(v).or_insert([0.0, 0.0]);
            e[0] += n[0];
            e[1] += n[1];
        }
        outline.push((a, b));
    }
    let mut outer: HashMap<u32, u32> = HashMap::new();
    for (&v, n) in &normals {
        let len = n[0].hypot(n[1]);
        let n = if len > 1e-6 {
            [n[0] / len, n[1] / len]
        } else {
            [0.0, 0.0]
        };
        let p = pos[v as usize];
        let id = mesh.positions.len() as u32;
        mesh.vertex(p[0] + n[0] * feather, p[1] + n[1] * feather, 0.0);
        outer.insert(v, id);
    }
    for (a, b) in outline {
        let (oa, ob) = (outer[&a], outer[&b]);
        mesh.triangle(a, b, ob);
        mesh.triangle(a, ob, oa);
    }
}

/// Marker strokes that highlight text, one straight stroke per line rectangle (page points, as `pdf_select`
/// gives them): through the middle of the line, as thick as the line is high, so the color covers the line like
/// a highlighter pulled along it. The round ends reach a little past the text. Returns the stroke points
/// (`[x, y, pressure]` twice) and the width for each line; empty or invalid rectangles are skipped.
pub fn text_highlights(lines: &[crate::geom::Bounds]) -> Vec<(Vec<f64>, f64)> {
    lines
        .iter()
        .filter(|b| [b.l, b.t, b.r, b.b].iter().all(|v| v.is_finite()) && b.r > b.l && b.b > b.t)
        .map(|b| {
            let width = b.b - b.t;
            let y = (b.t + b.b) / 2.0;
            // The round end (radius width / 2) overhangs the text by 15 % of the width on each side.
            let inset = (width * 0.35).min((b.r - b.l) / 2.0);
            let (x0, x1) = (b.l + inset, (b.r - inset).max(b.l + inset + 0.5));
            (vec![x0, y, 0.5, x1, y, 0.5], width)
        })
        .collect()
}

#[cfg(test)]
mod text_highlight_tests {
    use super::*;
    use crate::geom::Bounds;

    #[test]
    fn one_straight_stroke_per_line_as_high_as_the_line() {
        let lines = [
            Bounds {
                l: 100.0,
                t: 200.0,
                r: 300.0,
                b: 212.0,
            },
            Bounds {
                l: 100.0,
                t: 216.0,
                r: 104.0,
                b: 228.0,
            },
            Bounds {
                l: f64::NAN,
                t: 0.0,
                r: 1.0,
                b: 1.0,
            },
        ];
        let strokes = text_highlights(&lines);
        assert_eq!(strokes.len(), 2, "the invalid rectangle is skipped");
        let (points, width) = &strokes[0];
        assert_eq!(*width, 12.0);
        assert_eq!(points[1], 206.0, "through the middle of the line");
        assert_eq!(points[4], 206.0);
        // With the round ends (radius 6) the color reaches 1.8 past the text on both sides.
        assert!((points[0] - 6.0 - 98.2).abs() < 1e-9);
        assert!((points[3] + 6.0 - 301.8).abs() < 1e-9);
        // A very short word still gets a stroke with two distinct points.
        let (short, _) = &strokes[1];
        assert!(short[3] > short[0]);
    }
}

#[cfg(test)]
mod flat_tests {
    use super::*;

    fn area(mesh: &Mesh, solid_only: bool) -> f32 {
        mesh.indices
            .as_chunks::<3>()
            .0
            .iter()
            .filter(|t| !solid_only || t.iter().all(|&i| mesh.opacities[i as usize] >= 0.999))
            .map(|t| {
                let (a, b, c) = (
                    mesh.positions[t[0] as usize],
                    mesh.positions[t[1] as usize],
                    mesh.positions[t[2] as usize],
                );
                ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs() / 2.0
            })
            .sum()
    }

    fn line(points: &[[f32; 2]]) -> Vec<Point> {
        points
            .iter()
            .map(|p| Point {
                x: p[0],
                y: p[1],
                opacity: 1.0,
            })
            .collect()
    }

    #[test]
    fn a_stroke_crossing_itself_covers_the_crossing_only_once() {
        // Loop: horizontal, then vertically back through its own line.
        let pts = line(&[[0., 50.], [100., 50.], [100., 0.], [50., 0.], [50., 100.]]);
        let overlapping = tessellate(&pts, 5.0, 0.0);
        let flat = tessellate_flat(&pts, 5.0, 0.0);
        let (a, b) = (area(&overlapping, false), area(&flat, true));
        // The crossing at (50, 50) is 10 × 10 in size: the old mesh counts it twice, plus the join discs
        // of the three right angles (each about half a disc over the strip).
        assert!(a - b > 80.0 && a - b < 300.0, "alt {a}, flach {b}");
        assert!(!flat.indices.is_empty());
    }

    #[test]
    fn a_straight_stroke_keeps_its_area_and_gets_a_soft_edge() {
        let pts = line(&[[0., 0.], [100., 0.]]);
        let plain = tessellate(&pts, 5.0, 0.0);
        let flat = tessellate_flat(&pts, 5.0, 1.0);
        assert!((area(&plain, false) - area(&flat, true)).abs() < 1.0);
        assert!(flat.opacities.contains(&0.0), "Aussenrand läuft aus");
        assert!(area(&flat, false) > area(&flat, true));
    }

    #[test]
    fn an_arrow_head_touching_its_shaft_adds_no_extra_ink() {
        let shaft = line(&[[0., 0.], [100., 0.]]);
        let head = line(&[[80., -15.], [100., 0.], [80., 15.]]);
        let flat = tessellate_flat_paths(&[shaft.clone(), head.clone()], 4.0, 0.0);
        let separate =
            area(&tessellate(&shaft, 4.0, 0.0), false) + area(&tessellate(&head, 4.0, 0.0), false);
        assert!(
            area(&flat, true) < separate - 20.0,
            "Überlappung an der Spitze zählt einmal"
        );
    }

    #[test]
    fn the_faint_prediction_tail_is_kept() {
        let mut pts = line(&[[0., 0.], [50., 0.], [100., 0.]]);
        pts.push(Point {
            x: 120.,
            y: 0.,
            opacity: 0.5,
        });
        let flat = tessellate_flat(&pts, 5.0, 1.0);
        assert!(flat.opacities.iter().any(|&o| (o - 0.5).abs() < 1e-3));
        assert!(
            !tessellate_flat(&line(&[[0., 0.]]), 5.0, 1.0)
                .indices
                .is_empty(),
            "Punkt"
        );
    }
}

#[cfg(test)]
mod flat_bench {
    /// `cargo test -p kritzel-core --release --lib flat_cost -- --ignored --nocapture`
    #[test]
    #[ignore = "Zeitmessung"]
    fn flat_cost() {
        let pts: Vec<super::Point> = (0..1500)
            .map(|i| {
                let t = i as f32 * 0.02;
                super::Point {
                    x: 300.0 + 200.0 * t.cos() + i as f32 * 0.3,
                    y: 300.0 + 120.0 * (1.7 * t).sin(),
                    opacity: 1.0,
                }
            })
            .collect();
        let wave: Vec<super::Point> = (0..1500)
            .map(|i| super::Point {
                x: i as f32,
                y: 50.0 * (i as f32 * 0.02).sin(),
                opacity: 1.0,
            })
            .collect();
        let start = std::time::Instant::now();
        let flat = super::tessellate_flat(&wave, 9.0, 1.0);
        println!(
            "ohne Kreuzung: flach {:?} ({} Dreiecke)",
            start.elapsed(),
            flat.indices.len() / 3
        );
        for _ in 0..3 {
            let start = std::time::Instant::now();
            let plain = super::tessellate(&pts, 9.0, 1.0);
            let a = start.elapsed();
            let start = std::time::Instant::now();
            let flat = super::tessellate_flat(&pts, 9.0, 1.0);
            let b = start.elapsed();
            println!(
                "alt {a:?} ({} Dreiecke), flach {b:?} ({} Dreiecke)",
                plain.indices.len() / 3,
                flat.indices.len() / 3
            );
        }
    }
}

#[cfg(test)]
mod overlap_tests {
    use super::*;
    fn line(points: &[[f32; 2]]) -> Vec<Point> {
        points
            .iter()
            .map(|p| Point {
                x: p[0],
                y: p[1],
                opacity: 1.0,
            })
            .collect()
    }
    #[test]
    fn holding_still_with_jitter_does_not_darken_the_spot() {
        let mut pts = line(&[[0., 0.], [40., 0.]]);
        for k in 0..40 {
            let dx = if k % 2 == 0 { 0.4 } else { -0.4 };
            pts.push(Point {
                x: 40. + dx,
                y: 0.1 * (k % 3) as f32,
                opacity: 1.0,
            });
        }
        assert!(has_reversal(&pts));
        let flat = tessellate_flat(&pts, 5.0, 0.0);
        let plain = tessellate(&line(&[[0., 0.], [40.4, 0.]]), 5.0, 0.0);
        let area = |m: &Mesh| -> f32 {
            m.indices
                .as_chunks::<3>()
                .0
                .iter()
                .map(|t| {
                    let (a, b, c) = (
                        m.positions[t[0] as usize],
                        m.positions[t[1] as usize],
                        m.positions[t[2] as usize],
                    );
                    ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs() / 2.0
                })
                .sum()
        };
        // The area roughly matches a simple stroke, no spot painted multiple times.
        assert!(
            (area(&flat) - area(&plain)).abs() < 0.08 * area(&plain),
            "{} vs {}",
            area(&flat),
            area(&plain)
        );
    }

    #[test]
    fn a_tight_curve_with_close_points_has_no_folded_fans() {
        // Semicircle tighter than half the stroke width, dense points: the inner edge folds.
        let curve: Vec<Point> = (0..=24)
            .map(|i| {
                let a = i as f32 / 24.0 * std::f32::consts::PI;
                Point {
                    x: 5.0 * a.cos(),
                    y: 5.0 * a.sin(),
                    opacity: 1.0,
                }
            })
            .collect();
        assert!(folds_inward(&curve, 7.0));
        let wide = tessellate(&curve, 7.0, 0.0);
        let flat = tessellate_flat(&curve, 7.0, 0.0);
        let area = |m: &Mesh| -> f32 {
            m.indices
                .as_chunks::<3>()
                .0
                .iter()
                .map(|t| {
                    let (a, b, c) = (
                        m.positions[t[0] as usize],
                        m.positions[t[1] as usize],
                        m.positions[t[2] as usize],
                    );
                    ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs() / 2.0
                })
                .sum()
        };
        // A folded mesh counts areas twice, the flat one does not.
        assert!(
            area(&flat) < area(&wide),
            "flach {} vs gefaltet {}",
            area(&flat),
            area(&wide)
        );
        // A gentle curve with spacing does not fold.
        let gentle: Vec<Point> = (0..=24)
            .map(|i| {
                let a = i as f32 / 24.0 * std::f32::consts::PI;
                Point {
                    x: 200.0 * a.cos(),
                    y: 200.0 * a.sin(),
                    opacity: 1.0,
                }
            })
            .collect();
        assert!(!folds_inward(&gentle, 7.0));
    }

    #[test]
    fn only_strokes_that_come_back_over_themselves_count_as_overlapping() {
        assert!(!overlaps_itself(
            &line(&[[0., 0.], [50., 0.], [100., 0.], [150., 10.]]),
            5.0
        ));
        let wave: Vec<Point> = (0..400)
            .map(|i| Point {
                x: i as f32,
                y: 30.0 * (i as f32 * 0.05).sin(),
                opacity: 1.0,
            })
            .collect();
        assert!(!overlaps_itself(&wave, 5.0));
        assert!(overlaps_itself(
            &line(&[[0., 50.], [100., 50.], [100., 0.], [50., 0.], [50., 100.]]),
            5.0
        ));
        // Out and back just beside it: overlaps even though the center lines do not intersect.
        assert!(overlaps_itself(
            &line(&[[0., 0.], [100., 0.], [100., 6.], [0., 6.]]),
            5.0
        ));
        assert!(!overlaps_itself(
            &line(&[[0., 0.], [100., 0.], [100., 40.], [0., 40.]]),
            5.0
        ));
    }
}
