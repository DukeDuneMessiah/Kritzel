//! Shared point geometry from the legacy Android Geometry.kt: thinning, length, simplification and pixel eraser.
use crate::{geom, model::Stroke};
fn valid(points: &[f64]) -> bool {
    points.len().is_multiple_of(3) && points.iter().all(|v| v.is_finite())
}
/// Legacy Android addLivePoint / appendRawEnd; small fixed state, no allocation per point.
#[derive(Clone, Debug)]
pub struct LiveSmoother {
    level: u8,
    last: Option<[f64; 3]>,
    raw: Option<[f64; 3]>,
}
impl LiveSmoother {
    pub fn new(level: u8) -> Self {
        Self {
            level: level.min(3),
            last: None,
            raw: None,
        }
    }
    pub fn push(&mut self, x: f64, y: f64, pressure: f64) -> Option<[f64; 3]> {
        if ![x, y, pressure].iter().all(|v| v.is_finite()) {
            return None;
        }
        self.raw = Some([x, y, pressure]);
        let mut next = [x, y, pressure];
        if let Some(last) = self.last {
            let k = match self.level {
                1 => 0.45,
                2 => 0.7,
                3 => 0.85,
                _ => 0.0,
            };
            next[0] = last[0] + (x - last[0]) * (1. - k);
            next[1] = last[1] + (y - last[1]) * (1. - k);
            if (next[0] - last[0]).hypot(next[1] - last[1]) < 0.3 {
                return None;
            }
        }
        self.last = Some(next);
        Some(next)
    }
    pub fn finish(&mut self) -> Option<[f64; 3]> {
        let last = self.last.take()?;
        let raw = self.raw.take()?;
        if self.level > 0 && (raw[0] - last[0]).hypot(raw[1] - last[1]) >= 0.3 {
            Some(raw)
        } else {
            None
        }
    }
}
/// From this angle (60° change of direction) on, a point counts as a corner and is not moved when smoothing.
const CORNER_COS: f64 = 0.5;

/// Legacy Android postSmooth: two passes per level; end points and pressure stay unchanged.
pub fn post_smooth(points: &mut [f64], level: u8) -> Result<(), String> {
    if !valid(points) {
        return Err("Ungültige Strichpunkte.".into());
    }
    let n = points.len() / 3;
    if level == 0 || n < 5 {
        return Ok(());
    }
    // Sharp direction changes (foot of h, m, n, zigzag tips) stay in place: otherwise the average over neighboring
    // points pulls them inward and shortens the letter ("handwriting looks choppy", 2026-11-12). Detection on the
    // original points, over two neighbors, so jitter from a slow hand does not produce a corner.
    let at = |i: usize| (points[i * 3], points[i * 3 + 1]);
    let mut keep = vec![false; n];
    for i in 1..n - 1 {
        let (lo, hi) = (i.saturating_sub(2), (i + 2).min(n - 1));
        let (p, a, b) = (at(i), at(lo), at(hi));
        let (ux, uy, vx, vy) = (p.0 - a.0, p.1 - a.1, b.0 - p.0, b.1 - p.1);
        let (lu, lv) = (ux.hypot(uy), vx.hypot(vy));
        if lu > 1e-9 && lv > 1e-9 && (ux * vx + uy * vy) / (lu * lv) < CORNER_COS {
            keep[i.saturating_sub(1)..=(i + 1).min(n - 1)].fill(true);
        }
    }
    let mut next = points.to_vec();
    for _ in 0..level.min(3) * 2 {
        for (i, &kept) in keep.iter().enumerate().take(n - 1).skip(1) {
            if kept {
                continue;
            }
            for axis in 0..2 {
                let j = i * 3 + axis;
                next[j] = 0.25 * points[j - 3] + 0.5 * points[j] + 0.25 * points[j + 3];
            }
        }
        points.copy_from_slice(&next);
    }
    Ok(())
}

pub fn densify(points: &[f64], max_gap: f64) -> Result<Vec<f64>, String> {
    if !valid(points) || !max_gap.is_finite() || max_gap <= 0.0 {
        return Err("Ungültige Strichpunkte oder Punktabstände.".into());
    }
    let pts = points.as_chunks::<3>().0;
    if pts.len() < 2 {
        return Ok(points.to_vec());
    }
    let mut out = Vec::with_capacity(points.len());
    for pair in pts.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let steps = ((b[0] - a[0]).hypot(b[1] - a[1]) / max_gap).floor();
        if !steps.is_finite() || steps > 1_000_000.0 || out.len() / 3 + steps as usize > 1_000_000 {
            return Err("Strich kann nicht weiter verdichtet werden.".into());
        }
        out.extend_from_slice(&a);
        for k in 1..=steps as usize {
            let t = k as f64 / (steps + 1.0);
            out.extend((0..3).map(|i| a[i] + (b[i] - a[i]) * t));
        }
    }
    out.extend_from_slice(&pts[pts.len() - 1]);
    Ok(out)
}
pub fn path_length(points: &[f64]) -> Result<f64, String> {
    if !valid(points) {
        return Err("Ungültige Strichpunkte.".into());
    }
    Ok(points
        .as_chunks::<3>()
        .0
        .windows(2)
        .map(|p| (p[1][0] - p[0][0]).hypot(p[1][1] - p[0][1]))
        .sum())
}
pub fn simplify_indices(xy: &[f64], epsilon: f64) -> Result<Vec<usize>, String> {
    if !xy.len().is_multiple_of(2)
        || xy.iter().any(|v| !v.is_finite())
        || !epsilon.is_finite()
        || epsilon < 0.0
    {
        return Err("Ungültige Vereinfachungsparameter.".into());
    }
    let n = xy.len() / 2;
    if n < 3 {
        return Ok((0..n).collect());
    }
    let mut keep = vec![false; n];
    keep[0] = true;
    keep[n - 1] = true;
    let mut stack = vec![(0, n - 1)];
    while let Some((a, b)) = stack.pop() {
        let mut best = epsilon;
        let mut index = None;
        for i in a + 1..b {
            let d = geom::seg_dist(
                xy[i * 2],
                xy[i * 2 + 1],
                xy[a * 2],
                xy[a * 2 + 1],
                xy[b * 2],
                xy[b * 2 + 1],
            );
            if d > best {
                best = d;
                index = Some(i);
            }
        }
        if let Some(i) = index {
            keep[i] = true;
            stack.push((a, i));
            stack.push((i, b));
        }
    }
    Ok((0..n).filter(|&i| keep[i]).collect())
}
pub fn hits_circle(stroke: &Stroke, x: f64, y: f64, radius: f64) -> bool {
    if !valid(&stroke.p)
        || ![x, y, radius, stroke.w].iter().all(|v| v.is_finite())
        || radius < 0.0
        || stroke.w < 0.0
    {
        return false;
    }
    let pts = stroke.p.as_chunks::<3>().0;
    let reach = radius + stroke.w / 2.0;
    if pts.len() == 1 {
        return (pts[0][0] - x).hypot(pts[0][1] - y) <= reach;
    }
    pts.windows(2)
        .any(|p| geom::seg_dist(x, y, p[0][0], p[0][1], p[1][0], p[1][1]) <= reach)
}
/// None = no hit; Some([]) = completely erased; other results are partial strokes with unchanged style data.
pub fn erase_stroke(stroke: &Stroke, x: f64, y: f64, radius: f64) -> Option<Vec<Stroke>> {
    if !hits_circle(stroke, x, y, radius) {
        return None;
    }
    let pts = stroke.p.as_chunks::<3>().0;
    let reach = radius + stroke.w / 2.0;
    let n = pts.len();
    let mut erased: Vec<_> = pts
        .iter()
        .map(|p| (p[0] - x).hypot(p[1] - y) <= reach)
        .collect();
    for i in 0..n.saturating_sub(1) {
        if !erased[i]
            && !erased[i + 1]
            && geom::seg_dist(x, y, pts[i][0], pts[i][1], pts[i + 1][0], pts[i + 1][1]) <= reach
        {
            let index = if (pts[i][0] - x).hypot(pts[i][1] - y)
                <= (pts[i + 1][0] - x).hypot(pts[i + 1][1] - y)
            {
                i
            } else {
                i + 1
            };
            erased[index] = true;
        }
    }
    if erased.iter().all(|e| !*e) {
        return None;
    }
    let boundary = |a: usize, b: usize| -> Option<[f64; 3]> {
        let pa = pts[a];
        let pb = pts[b];
        let (dx, dy) = (pb[0] - pa[0], pb[1] - pa[1]);
        let (fx, fy) = (pa[0] - x, pa[1] - y);
        let qa = dx * dx + dy * dy;
        if qa < 1e-9 {
            return None;
        }
        let qb = 2.0 * (fx * dx + fy * dy);
        let qc = fx * fx + fy * fy - reach * reach;
        let disc = qb * qb - 4.0 * qa * qc;
        if disc < 0.0 {
            return None;
        }
        let t = (-qb - disc.sqrt()) / (2.0 * qa);
        if !(0.0..=1.0).contains(&t) {
            return None;
        }
        Some([pa[0] + dx * t, pa[1] + dy * t, pa[2] + (pb[2] - pa[2]) * t])
    };
    let mut result = vec![];
    let mut start = None;
    for i in 0..=n {
        let keep = i < n && !erased[i];
        if keep && start.is_none() {
            start = Some(i);
        }
        if !keep {
            if let Some(a) = start.take() {
                let b = i - 1;
                let mut points = vec![];
                if a > 0 && erased[a - 1] {
                    if let Some(p) = boundary(a, a - 1) {
                        points.extend_from_slice(&p);
                    }
                }
                for p in &pts[a..=b] {
                    points.extend_from_slice(p);
                }
                if b + 1 < n && erased[b + 1] {
                    if let Some(p) = boundary(b, b + 1) {
                        points.extend_from_slice(&p);
                    }
                }
                if points.len() >= 6 {
                    let mut piece = stroke.clone();
                    piece.p = points;
                    result.push(piece);
                }
            }
        }
    }
    Some(result)
}

/// Cut an already hit stroke, extending each cut a little along the path. Only actual
/// contacts start a cut, so a nearby parallel stroke or a separate loop is left alone.
pub(crate) fn erase_segment(
    mut stroke: Stroke,
    x: f64,
    y: f64,
    radius: f64,
) -> Option<Vec<Stroke>> {
    let samples = std::mem::take(&mut stroke.p);
    let points = samples.as_chunks::<3>().0;
    let reach = radius + stroke.w / 2.0;
    let margin = (radius * 0.3).clamp(1.0, 4.0);
    let mut distances = Vec::with_capacity(points.len());
    distances.push(0.0);
    let mut cuts: Vec<(f64, f64)> = Vec::new();
    let mut walked = 0.0;
    for pair in points.windows(2) {
        let ([ax, ay, _], [bx, by, _]) = (pair[0], pair[1]);
        let len = (bx - ax).hypot(by - ay);
        if let Some((start, end)) = geom::circle_segment_interval([ax, ay], [bx, by], [x, y], reach)
        {
            let start = (walked + start * len - margin).max(0.0);
            let end = walked + end * len + margin;
            if let Some(last) = cuts.last_mut().filter(|last| start <= last.1) {
                last.1 = last.1.max(end);
            } else {
                cuts.push((start, end));
            }
        }
        walked += len;
        distances.push(walked);
    }
    // A hit stroke with no length is a dot.
    if walked == 0.0 {
        return Some(Vec::new());
    }
    if cuts.is_empty() {
        return None;
    }

    let point_at = |distance: f64| {
        let next = distances.partition_point(|&at| at <= distance);
        if next == points.len() {
            return points[next - 1];
        }
        let t = (distance - distances[next - 1]) / (distances[next] - distances[next - 1]);
        let (from, to) = (points[next - 1], points[next]);
        std::array::from_fn(|axis| from[axis] + (to[axis] - from[axis]) * t)
    };
    let mut from = 0.0;
    let mut pieces = Vec::new();
    for (start, end) in cuts.into_iter().chain([(walked, walked)]) {
        if start > from {
            let first = distances.partition_point(|&at| at <= from);
            let last = distances.partition_point(|&at| at < start);
            let mut p = Vec::with_capacity(3 * (last - first + 2));
            p.extend(point_at(from));
            p.extend(points[first..last].iter().flatten().copied());
            p.extend(point_at(start));
            pieces.push(Stroke {
                p,
                ..stroke.clone()
            });
        }
        from = end;
    }
    Some(pieces)
}

#[cfg(test)]
mod corner_tests {
    use super::*;

    /// "h" foot: up, sharp turn, up again. The tip must not shrink inward.
    #[test]
    fn sharp_turns_keep_their_tip_while_gentle_curves_still_smooth() {
        let mut stem: Vec<f64> = Vec::new();
        for i in 0..10 {
            stem.extend([0.0, i as f64 * 0.8, 0.5]);
        }
        for i in (0..9).rev() {
            stem.extend([1.5, i as f64 * 0.8, 0.5]);
        }
        let tip = stem[9 * 3 + 1];
        let mut smoothed = stem.clone();
        post_smooth(&mut smoothed, 1).unwrap();
        assert!(
            (smoothed[9 * 3 + 1] - tip).abs() < 1e-9,
            "Spitze bewegt sich"
        );
        // A gentle wave is still smoothed.
        let mut wave: Vec<f64> = (0..40)
            .flat_map(|i| [i as f64, if i % 2 == 0 { 0.2 } else { -0.2 }, 0.5])
            .collect();
        post_smooth(&mut wave, 1).unwrap();
        assert!(wave.as_chunks::<3>().0[5..35]
            .iter()
            .all(|p| p[1].abs() < 0.1));
    }
}
