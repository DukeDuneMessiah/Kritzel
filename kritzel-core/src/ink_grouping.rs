//! Groups the strokes of a page into text lines for handwriting recognition, ported from the legacy Android
//! `InkGrouping.kt`. The recognition itself (ML Kit, Windows Ink …) is the host's business.
//!
//! A recognizer reads one writing line, not a whole page: strokes are grouped into lines by position, slanted
//! lines are rotated straight before recognition, drawings (very large strokes, multi-line shapes) are left out.

/// One text line: strokes rotated straight for the recognizer and the position on the page.
#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    /// Strokes in writing order, x and y alternating, after straightening.
    pub strokes: Vec<Vec<f32>>,
    /// Size of the writing area after straightening.
    pub width: f32,
    pub height: f32,
    /// Enclosing rectangle on the page (page points).
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    /// Center line of the line on the page: `y = slope * x + icpt`.
    pub slope: f32,
    pub icpt: f32,
    /// Line height (estimate, page points).
    pub lh: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Grouped {
    pub blocks: Vec<Block>,
    pub skipped: usize,
}

struct S<'a> {
    i: usize,
    pts: &'a [f32],
    l: f32,
    t: f32,
    r: f32,
    b: f32,
}

impl<'a> S<'a> {
    fn new(i: usize, pts: &'a [f32]) -> Self {
        let (mut l, mut t, mut r, mut b) = (f32::MAX, f32::MAX, -f32::MAX, -f32::MAX);
        for p in pts.as_chunks::<3>().0 {
            l = l.min(p[0]);
            r = r.max(p[0]);
            t = t.min(p[1]);
            b = b.max(p[1]);
        }
        S { i, pts, l, t, r, b }
    }
    fn w(&self) -> f32 {
        self.r - self.l
    }
    fn h(&self) -> f32 {
        self.b - self.t
    }
    fn cx(&self) -> f32 {
        (self.l + self.r) / 2.0
    }
    fn cy(&self) -> f32 {
        (self.t + self.b) / 2.0
    }
}

/// Checksum of the strokes (position, without pressure, FNV-1a 64 bit, hexadecimal). The same strokes in the same
/// order give the same value; identical to the legacy Android version so an index stays valid across devices.
pub fn fingerprint(strokes: &[Vec<f32>]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut mix = |v: i32| {
        h ^= (v as u32) as u64;
        h = h.wrapping_mul(0x100_0000_01b3);
    };
    mix(strokes.len() as i32);
    for s in strokes {
        mix((s.len() / 3) as i32);
        for p in s.as_chunks::<3>().0 {
            mix((p[0] * 100.0).round() as i32);
            mix((p[1] * 100.0).round() as i32);
        }
    }
    format!("{h:x}")
}

struct Fit<'a, 'b> {
    members: Vec<&'b S<'a>>,
    slope: f32,
    icpt: f32,
    ok: bool,
}

/// Straight line through the centers of the strokes; ok if the strokes lie close to this line.
fn fit<'a, 'b>(g: Vec<&'b S<'a>>, lh: f32) -> Fit<'a, 'b> {
    let n = g.len() as f64;
    let mx = g.iter().map(|s| s.cx() as f64).sum::<f64>() / n;
    let my = g.iter().map(|s| s.cy() as f64).sum::<f64>() / n;
    let (mut sxx, mut sxy) = (0.0f64, 0.0f64);
    for s in &g {
        sxx += (s.cx() as f64 - mx).powi(2);
        sxy += (s.cx() as f64 - mx) * (s.cy() as f64 - my);
    }
    let width = g.iter().map(|s| s.r).fold(f32::MIN, f32::max)
        - g.iter().map(|s| s.l).fold(f32::MAX, f32::min);
    let a = if g.len() >= 5 && width >= 5.0 * lh && sxx > 1e-6 {
        (sxy / sxx) as f32
    } else {
        0.0
    };
    if a.abs() > 0.7 {
        return Fit {
            members: g,
            slope: 0.0,
            icpt: my as f32,
            ok: false,
        };
    }
    let b = (my - a as f64 * mx) as f32;
    let mut res: Vec<f32> = g
        .iter()
        .map(|s| (s.cy() - (a * s.cx() + b)).abs())
        .collect();
    res.sort_by(f32::total_cmp);
    let p90 = res[(res.len() - 1).min((res.len() as f32 * 0.9) as usize)];
    Fit {
        members: g,
        slope: a,
        icpt: b,
        ok: p90 <= 0.8 * lh,
    }
}

fn find(parent: &mut [usize], a: usize) -> usize {
    let mut x = a;
    while parent[x] != x {
        parent[x] = parent[parent[x]];
        x = parent[x];
    }
    x
}

/// `strokes`: x, y, pressure (triples) in page points, in file order. `page_w`: page width
/// (strokes wider than half the page count as a drawing).
pub fn group(strokes: &[Vec<f32>], page_w: f32) -> Grouped {
    let all: Vec<S> = strokes
        .iter()
        .enumerate()
        .filter(|(_, p)| p.len() >= 3)
        .map(|(i, p)| S::new(i, p))
        .filter(|s| [s.l, s.t, s.r, s.b].iter().all(|v| v.is_finite()))
        .collect();
    if all.is_empty() {
        return Grouped {
            blocks: vec![],
            skipped: 0,
        };
    }
    let mut hs: Vec<f32> = all.iter().map(S::h).filter(|h| *h >= 3.0).collect();
    hs.sort_by(f32::total_cmp);
    let med = if hs.is_empty() { 6.0 } else { hs[hs.len() / 2] };
    let lh = (med * 1.8).clamp(8.0, 45.0);

    let mut skipped = 0;
    let (mut normal, mut small): (Vec<&S>, Vec<&S>) = (vec![], vec![]);
    for s in &all {
        if s.w() > 0.5 * page_w || s.h() > 4.0 * lh {
            skipped += 1;
        } else if s.h() < 0.3 * lh && s.w() < 0.6 * lh {
            small.push(s);
        } else {
            normal.push(s);
        }
    }

    let n = normal.len();
    let mut parent: Vec<usize> = (0..n).collect();
    for i in 0..n {
        for j in i + 1..n {
            let (a, b) = (normal[i], normal[j]);
            if (a.cy() - b.cy()).abs() > 0.75 * lh {
                continue;
            }
            if (b.l - a.r).max(a.l - b.r) > 1.6 * lh {
                continue;
            }
            let (ra, rb) = (find(&mut parent, i), find(&mut parent, j));
            if ra != rb {
                parent[ra] = rb;
            }
        }
    }
    let mut groups: Vec<(usize, Vec<&S>)> = Vec::new();
    for (i, s) in normal.iter().enumerate() {
        let root = find(&mut parent, i);
        match groups.iter_mut().find(|(r, _)| *r == root) {
            Some((_, g)) => g.push(s),
            None => groups.push((root, vec![s])),
        }
    }

    let mut lines: Vec<Fit> = Vec::new();
    for (_, g) in groups {
        let f = fit(g.clone(), lh);
        if f.ok {
            lines.push(f);
            continue;
        }
        if g.len() >= 6 {
            let mut sorted = g.clone();
            sorted.sort_by(|a, b| a.cy().total_cmp(&b.cy()));
            let mut split: Vec<Vec<&S>> = Vec::new();
            let mut cur: Vec<&S> = Vec::new();
            for s in sorted {
                if cur.last().is_some_and(|l| s.cy() - l.cy() > 0.5 * lh) {
                    split.push(std::mem::take(&mut cur));
                }
                cur.push(s);
            }
            if !cur.is_empty() {
                split.push(cur);
            }
            if split.len() > 1 {
                for sg in split {
                    let count = sg.len();
                    let f2 = fit(sg, lh);
                    if f2.ok {
                        lines.push(f2);
                    } else {
                        skipped += count;
                    }
                }
                continue;
            }
        }
        skipped += g.len();
    }

    // Assign small strokes (dots, commas) to the nearest line.
    let mut extra: Vec<Vec<&S>> = vec![Vec::new(); lines.len()];
    for s in &small {
        let mut best: Option<usize> = None;
        let mut best_d = f32::MAX;
        for (li, f) in lines.iter().enumerate() {
            for m in &f.members {
                let dx = 0f32.max((m.l - s.cx()).max(s.cx() - m.r));
                let dy = 0f32.max((m.t - s.cy()).max(s.cy() - m.b));
                if dx <= 0.6 * lh && dy <= lh && dx + dy < best_d {
                    best_d = dx + dy;
                    best = Some(li);
                }
            }
        }
        if let Some(li) = best {
            extra[li].push(s);
        }
    }

    let mut blocks = Vec::new();
    for (li, f) in lines.iter().enumerate() {
        let mut members: Vec<&S> = f.members.clone();
        members.extend(extra[li].iter().copied());
        if members.len() == 1 && members[0].h() < 0.4 * lh {
            skipped += 1;
            continue;
        }
        members.sort_by_key(|s| s.i);
        let ok = (1..members.len())
            .filter(|&k| members[k].l >= members[k - 1].l - 0.5 * lh)
            .count();
        if members.len() > 2 && (ok as f32) / ((members.len() - 1) as f32) < 0.85 {
            members.sort_by(|a, b| a.l.total_cmp(&b.l));
        }
        blocks.push(block(&members, f.slope, f.icpt, lh));
    }
    Grouped { blocks, skipped }
}

fn block(members: &[&S], slope: f32, icpt: f32, lh: f32) -> Block {
    let x0 = members.iter().map(|s| s.l).fold(f32::MAX, f32::min);
    let x1 = members.iter().map(|s| s.r).fold(f32::MIN, f32::max);
    let y0 = members.iter().map(|s| s.t).fold(f32::MAX, f32::min);
    let y1 = members.iter().map(|s| s.b).fold(f32::MIN, f32::max);
    let ang = (slope as f64).atan();
    let rotate = ang.abs() > 0.035; // from about 2 degrees
    let (c, sn) = (ang.cos() as f32, ang.sin() as f32);
    let px = (x0 + x1) / 2.0;
    let py = slope * px + icpt;
    let (mut u0, mut u1, mut v0, mut v1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
    let mut out = Vec::with_capacity(members.len());
    for m in members {
        let mut tmp = Vec::with_capacity(m.pts.len() / 3 * 2);
        let mut last_kept: Option<(f32, f32)> = None;
        let count = m.pts.len() / 3;
        for (k, p) in m.pts.as_chunks::<3>().0.iter().enumerate() {
            let (x, y) = (p[0], p[1]);
            let last = k + 1 >= count;
            // Drop points that lie almost on top of each other; start and end stay.
            if let Some((lx, ly)) = last_kept {
                if !last && (x - lx).abs() < 0.25 && (y - ly).abs() < 0.25 {
                    continue;
                }
            }
            last_kept = Some((x, y));
            let (dx, dy) = (x - px, y - py);
            let u = if rotate { dx * c + dy * sn } else { dx };
            let v = if rotate { -dx * sn + dy * c } else { dy };
            tmp.push(u);
            tmp.push(v);
            u0 = u0.min(u);
            u1 = u1.max(u);
            v0 = v0.min(v);
            v1 = v1.max(v);
        }
        out.push(tmp);
    }
    Block {
        strokes: out,
        width: (u1 - u0).max(1.0),
        height: (v1 - v0).max(1.0),
        x0,
        y0,
        x1,
        y1,
        slope,
        icpt,
        lh,
    }
}

/// Rough position of a word in the line: fraction `[from, to]` of the line width → rectangle (left, top, right,
/// bottom).
pub fn word_rect(x0: f32, x1: f32, slope: f32, icpt: f32, lh: f32, from: f32, to: f32) -> [f32; 4] {
    let pad = 0.2 * lh;
    let xa = x0 + (x1 - x0) * from - pad;
    let xb = x0 + (x1 - x0) * to + pad;
    let yc = slope * (xa + xb) / 2.0 + icpt;
    let hh = 0.85 * lh;
    [xa, yc - hh, xb, yc + hh]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small letter stroke (rectangle polyline) with center (cx, cy), height 10, width 6.
    fn letter(cx: f32, cy: f32) -> Vec<f32> {
        let (l, r, t, b) = (cx - 3.0, cx + 3.0, cy - 5.0, cy + 5.0);
        vec![l, t, 0.5, r, t, 0.5, r, b, 0.5, l, b, 0.5]
    }

    fn line(y: f32, slope: f32, count: usize) -> Vec<Vec<f32>> {
        (0..count)
            .map(|k| letter(20.0 + k as f32 * 12.0, y + slope * k as f32 * 12.0))
            .collect()
    }

    #[test]
    fn two_text_lines_become_two_blocks_in_reading_order() {
        let mut strokes = line(50.0, 0.0, 8);
        strokes.extend(line(120.0, 0.0, 8));
        let g = group(&strokes, 600.0);
        assert_eq!(g.skipped, 0);
        assert_eq!(g.blocks.len(), 2);
        assert!((g.blocks[0].icpt - 50.0).abs() < 1.0 && (g.blocks[1].icpt - 120.0).abs() < 1.0);
        assert_eq!(g.blocks[0].strokes.len(), 8);
        assert!(g.blocks[0].lh >= 8.0);
    }

    #[test]
    fn sloped_lines_are_straightened() {
        let g = group(&line(50.0, 0.15, 10), 600.0);
        assert_eq!(g.blocks.len(), 1);
        let b = &g.blocks[0];
        assert!((b.slope - 0.15).abs() < 0.01);
        // After rotating, all strokes lie at about the same height: the height stays small.
        assert!(b.height < 14.0, "{}", b.height);
    }

    #[test]
    fn drawings_and_lone_dots_are_skipped_and_commas_join_their_line() {
        let mut strokes = line(50.0, 0.0, 8);
        strokes.push(vec![0.0, 300.0, 0.5, 400.0, 300.0, 0.5]); // wider than half the page
        strokes.push(vec![110.0, 56.0, 0.5, 111.0, 57.0, 0.5]); // comma close to the line
        strokes.push(vec![500.0, 500.0, 0.5, 500.5, 500.5, 0.5]); // dot alone
        let g = group(&strokes, 600.0);
        assert_eq!(g.blocks.len(), 1);
        assert_eq!(g.blocks[0].strokes.len(), 9, "Komma gehört zur Zeile");
        assert_eq!(g.skipped, 1, "nur die Zeichnung zählt als ausgelassen");
        assert_eq!(
            group(&[], 600.0),
            Grouped {
                blocks: vec![],
                skipped: 0
            }
        );
        assert_eq!(group(&[vec![1.0]], 600.0).blocks.len(), 0);
    }

    #[test]
    fn fingerprint_is_stable_and_position_sensitive() {
        let a = line(50.0, 0.0, 3);
        assert_eq!(fingerprint(&a), fingerprint(&a.clone()));
        let mut b = a.clone();
        b[1][0] += 0.02;
        assert_ne!(fingerprint(&a), fingerprint(&b));
        let mut c = a.clone();
        c[1][2] = 0.9; // pressure does not count
        assert_eq!(fingerprint(&a), fingerprint(&c));
        assert_eq!(fingerprint(&[]), "af63bd4c8601b7df");
    }

    #[test]
    fn word_rect_maps_a_share_of_the_line() {
        let r = word_rect(100.0, 300.0, 0.0, 50.0, 20.0, 0.25, 0.5);
        assert_eq!(r, [146.0, 33.0, 204.0, 67.0]);
    }
}
