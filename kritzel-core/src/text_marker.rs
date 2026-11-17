//! Highlights PDF text like the legacy Android `TextMarker.kt`: from the pen's path and the rectangles of a page's text
//! pieces, one highlight bar is created per line that was hit.

use crate::geom::Bounds;

/// Samples the path (x/y pairs) at even intervals so no text piece is skipped.
fn sample(path: &[f64], step: f64) -> Vec<(f64, f64)> {
    let mut out = vec![(path[0], path[1])];
    for w in path.windows(4).step_by(2) {
        let (x0, y0, x1, y1) = (w[0], w[1], w[2], w[3]);
        let n = (((x1 - x0).hypot(y1 - y0) / step) as usize).max(1);
        for k in 1..=n {
            let f = k as f64 / n as f64;
            out.push((x0 + (x1 - x0) * f, y0 + (y1 - y0) * f));
        }
    }
    out
}

/// `glyphs`: rectangles of the text pieces in page points, `path`: x/y pairs of the pen path.
/// Returns one rectangle per line that was hit, from top to bottom.
pub fn lines(glyphs: &[Bounds], path: &[f64]) -> Vec<Bounds> {
    if glyphs.is_empty() || path.len() < 2 || path.iter().any(|v| !v.is_finite()) {
        return Vec::new();
    }
    let samples = sample(path, 2.0);
    let mut rows: Vec<(f64, f64, Bounds)> = Vec::new(); // center, height, frame
    for g in glyphs {
        let h = g.b - g.t;
        if !(h >= 1.0 && g.r - g.l >= 0.5) {
            continue;
        }
        let pad = h * 0.25;
        let hit = samples
            .iter()
            .any(|&(x, y)| x >= g.l && x <= g.r && y >= g.t - pad && y <= g.b + pad);
        if !hit {
            continue;
        }
        let cy = (g.t + g.b) / 2.0;
        match rows
            .iter_mut()
            .find(|(c, rh, _)| (c - cy).abs() < 0.6 * h.max(*rh))
        {
            Some((_, _, rect)) => *rect = rect.union(*g),
            None => rows.push((cy, h, *g)),
        }
    }
    let mut out: Vec<Bounds> = rows.into_iter().map(|(_, _, r)| r).collect();
    out.sort_by(|a, b| a.t.total_cmp(&b.t));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b(l: f64, t: f64, r: f64, bt: f64) -> Bounds {
        Bounds { l, t, r, b: bt }
    }

    #[test]
    fn one_bar_per_hit_line_sorted_from_the_top() {
        let glyphs = [
            b(0.0, 50.0, 10.0, 62.0),
            b(12.0, 50.0, 22.0, 62.0),
            b(0.0, 10.0, 10.0, 22.0),
            b(12.0, 10.0, 22.0, 22.0),
            b(0.0, 90.0, 10.0, 102.0), // not touched
        ];
        // Path over the second line (top), then over the first one (y = 56).
        let path = [0.0, 16.0, 22.0, 16.0, 22.0, 56.0, 0.0, 56.0];
        let bars = lines(&glyphs, &path);
        assert_eq!(
            bars,
            vec![b(0.0, 10.0, 22.0, 22.0), b(0.0, 50.0, 22.0, 62.0)]
        );
    }

    #[test]
    fn a_near_miss_within_a_quarter_height_hits() {
        let glyphs = [b(0.0, 10.0, 10.0, 22.0)];
        assert_eq!(lines(&glyphs, &[0.0, 24.0, 10.0, 24.0]).len(), 1);
        assert!(lines(&glyphs, &[0.0, 30.0, 10.0, 30.0]).is_empty());
    }

    #[test]
    fn degenerate_input_gives_nothing_and_tiny_glyphs_are_ignored() {
        assert!(lines(&[], &[0.0, 0.0]).is_empty());
        assert!(lines(&[b(0.0, 0.0, 5.0, 5.0)], &[1.0]).is_empty());
        assert!(lines(&[b(0.0, 0.0, 5.0, 0.5)], &[1.0, 0.2, 2.0, 0.2]).is_empty());
        assert!(lines(&[b(0.0, 0.0, 5.0, 5.0)], &[f64::NAN, 1.0]).is_empty());
        // A single point hits.
        assert_eq!(lines(&[b(0.0, 0.0, 5.0, 5.0)], &[1.0, 1.0]).len(), 1);
    }
}
