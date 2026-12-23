//! Region fill ("paint bucket"): finds the closed area around a tapped point and turns it into a fill shape.
//!
//! The outlines on the page (strokes and shapes) are drawn into a small raster around the tap, thickened by half the
//! gap tolerance so that small gaps in a hand-drawn outline close. A flood fill from the tap then either stays inside
//! (a closed area) or reaches the edge of the raster (open: the raster grows, up to a limit). The area is traced back
//! into a polygon in page points, with holes for large islands (a nested circle) but not for handwriting inside.
//!
//! Speed: this runs once per tap and only reads the elements near the tap, never per frame. The raster has a fixed
//! number of cells, so the cost does not depend on the size of the page beyond one pass over its elements.

use crate::geom::{self, Bounds};
use crate::model::{Element, Extra, Shape};
use std::collections::HashMap;
use std::fmt;

/// Key of a fill shape made here (`true`): it has no outline of its own and is never an outline for another fill.
pub const REGION_KEY: &str = "region";
/// Key holding the holes of a fill shape: a list of polygons, each as x, y, x, y, …
pub const HOLES_KEY: &str = "holes";

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    /// Widest gap in an outline that still counts as closed, in page points.
    pub gap: f64,
    /// Half the side of the first raster around the tap, in page points. It grows until `max_reach`.
    pub start_reach: f64,
    /// Largest half side of the raster. A bigger area counts as open.
    pub max_reach: f64,
    /// Most cells along one side of the raster. The cell size is a third of `gap`, so this also caps the reach
    /// (1024 cells and a gap of 5 points: about 850 points from the tap, enough for a whole page).
    pub resolution: usize,
    /// An island in the area becomes a hole only if its smaller side is at least this long (page points), so that
    /// handwriting inside a shape is filled underneath, while a nested circle stays unfilled.
    pub min_hole: f64,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            gap: 5.0,
            start_reach: 120.0,
            max_reach: 2400.0,
            resolution: 1024,
            min_hole: 24.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegionError {
    /// The tap point is not a finite number.
    InvalidPoint,
    /// The tap lies on an outline (or within the gap tolerance of one).
    OnOutline,
    /// The area around the tap is not closed, or larger than the limit.
    NotClosed,
}

impl fmt::Display for RegionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidPoint => "Ungültiger Punkt.",
            Self::OnOutline => "Auf die Linie getippt, bitte daneben tippen.",
            Self::NotClosed => "Bereich nicht geschlossen.",
        })
    }
}

impl std::error::Error for RegionError {}

/// The closed area around a tap.
#[derive(Clone, Debug, PartialEq)]
pub struct Region {
    /// Outer boundary, x, y, x, y, … in page points (not closed again at the end).
    pub outer: Vec<f64>,
    /// Boundaries of large islands inside, same layout.
    pub holes: Vec<Vec<f64>>,
    pub bounds: Bounds,
    /// Area inside the outer boundary minus the holes, in square page points.
    pub area: f64,
    /// Indexes (into the elements given) of the outlines that touch the area.
    pub bounding: Vec<usize>,
}

/// An outline on the page that can enclose an area.
struct Barrier {
    index: usize,
    paths: Vec<Vec<[f64; 2]>>,
    half: f64,
    bounds: Bounds,
}

fn visible(color: i64) -> bool {
    (color >> 24) & 0xff != 0
}

fn barriers(elements: &[Element]) -> Vec<Barrier> {
    let mut out = Vec::new();
    for (index, e) in elements.iter().enumerate() {
        let (paths, half) = match e {
            Element::Stroke(s) if s.pen != "HIGHLIGHTER" && visible(s.c) => {
                let line: Vec<[f64; 2]> =
                    s.p.as_chunks::<3>()
                        .0
                        .iter()
                        .map(|p| [p[0], p[1]])
                        .collect();
                (vec![line], s.w / 2.0)
            }
            Element::Shape(s)
                if s.pen != "HIGHLIGHTER"
                    && visible(s.c)
                    && s.extra.get(REGION_KEY).and_then(serde_json::Value::as_bool)
                        != Some(true) =>
            {
                let paths = geom::visible_paths(s).unwrap_or_else(|| geom::base_paths(s));
                (paths, s.w / 2.0)
            }
            _ => continue,
        };
        let mut bounds: Option<Bounds> = None;
        for p in paths.iter().flatten() {
            if !p[0].is_finite() || !p[1].is_finite() {
                continue;
            }
            let pt = Bounds {
                l: p[0],
                t: p[1],
                r: p[0],
                b: p[1],
            };
            bounds = Some(bounds.map_or(pt, |b| b.union(pt)));
        }
        let half = if half.is_finite() { half.max(0.0) } else { 0.0 };
        if let Some(b) = bounds {
            out.push(Barrier {
                index,
                paths,
                half,
                bounds: b.expanded(half),
            });
        }
    }
    out
}

struct Grid {
    n: usize,
    x0: f64,
    y0: f64,
    cell: f64,
}

impl Grid {
    fn cell_of(&self, x: f64, y: f64) -> Option<(usize, usize)> {
        let (i, j) = (
            ((x - self.x0) / self.cell).floor(),
            ((y - self.y0) / self.cell).floor(),
        );
        (i >= 0.0 && j >= 0.0 && (i as usize) < self.n && (j as usize) < self.n)
            .then_some((i as usize, j as usize))
    }
}

/// Marks every cell whose center is within `r` page points of the segment a–b.
fn stamp(grid: &Grid, mask: &mut [bool], a: [f64; 2], b: [f64; 2], r: f64) {
    let to_cells = |p: [f64; 2]| [(p[0] - grid.x0) / grid.cell, (p[1] - grid.y0) / grid.cell];
    let (a, b, rc) = (to_cells(a), to_cells(b), r / grid.cell);
    let n = grid.n as f64;
    let lo = |v: f64| (v - rc - 1.0).floor().clamp(0.0, n - 1.0) as usize;
    let hi = |v: f64| (v + rc + 1.0).ceil().clamp(0.0, n - 1.0) as usize;
    if a[0].max(b[0]) + rc < 0.0
        || a[1].max(b[1]) + rc < 0.0
        || a[0].min(b[0]) - rc > n
        || a[1].min(b[1]) - rc > n
    {
        return;
    }
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dy * dy;
    for j in lo(a[1].min(b[1]))..=hi(a[1].max(b[1])) {
        for i in lo(a[0].min(b[0]))..=hi(a[0].max(b[0])) {
            let (px, py) = (i as f64 + 0.5, j as f64 + 0.5);
            let t = if len2 > 0.0 {
                (((px - a[0]) * dx + (py - a[1]) * dy) / len2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let (qx, qy) = (a[0] + t * dx, a[1] + t * dy);
            if (px - qx).hypot(py - qy) <= rc {
                mask[j * grid.n + i] = true;
            }
        }
    }
}

/// Fills the cells reachable from `start` over free cells (4-neighborhood, so a diagonal line is a wall).
/// Returns the cells and whether the fill reached the edge of the raster.
fn flood(n: usize, wall: &[bool], start: (usize, usize)) -> (Vec<bool>, bool) {
    let mut reached = vec![false; n * n];
    let mut stack = vec![start];
    reached[start.1 * n + start.0] = true;
    let mut open = false;
    while let Some((i, j)) = stack.pop() {
        if i == 0 || j == 0 || i + 1 == n || j + 1 == n {
            open = true;
        }
        let mut visit = |a: usize, b: usize| {
            let k = b * n + a;
            if !wall[k] && !reached[k] {
                reached[k] = true;
                stack.push((a, b));
            }
        };
        if i > 0 {
            visit(i - 1, j);
        }
        if j > 0 {
            visit(i, j - 1);
        }
        if i + 1 < n {
            visit(i + 1, j);
        }
        if j + 1 < n {
            visit(i, j + 1);
        }
    }
    (reached, open)
}

/// Grows the area by `k` cells (disc), so that it reaches from the thickened outline back to the outline's center.
fn grow(n: usize, area: &[bool], k: i32) -> Vec<bool> {
    if k <= 0 {
        return area.to_vec();
    }
    let mut out = area.to_vec();
    let offsets: Vec<(i32, i32)> = (-k..=k)
        .flat_map(|dy| (-k..=k).map(move |dx| (dx, dy)))
        .filter(|(dx, dy)| dx * dx + dy * dy <= k * k)
        .collect();
    let at = |i: i32, j: i32| {
        i >= 0
            && j >= 0
            && (i as usize) < n
            && (j as usize) < n
            && area[j as usize * n + i as usize]
    };
    for j in 0..n as i32 {
        for i in 0..n as i32 {
            if !at(i, j) || (at(i - 1, j) && at(i + 1, j) && at(i, j - 1) && at(i, j + 1)) {
                continue;
            }
            for (dx, dy) in &offsets {
                let (a, b) = (i + dx, j + dy);
                if a >= 0 && b >= 0 && (a as usize) < n && (b as usize) < n {
                    out[b as usize * n + a as usize] = true;
                }
            }
        }
    }
    out
}

/// All boundary loops of the area as polygons of grid corners. The area is on the right of each edge (clockwise on
/// screen for an outer boundary, counter-clockwise for a hole). At a corner where two cells only touch diagonally the
/// loop turns toward the area, so the 4-connected area stays one piece.
fn loops(n: usize, area: &[bool]) -> Vec<Vec<(i32, i32)>> {
    let inside = |i: i32, j: i32| {
        i >= 0
            && j >= 0
            && (i as usize) < n
            && (j as usize) < n
            && area[j as usize * n + i as usize]
    };
    let mut edges: Vec<((i32, i32), (i32, i32))> = Vec::new();
    for j in 0..n as i32 {
        for i in 0..n as i32 {
            if !inside(i, j) {
                continue;
            }
            if !inside(i, j - 1) {
                edges.push(((i, j), (i + 1, j)));
            }
            if !inside(i + 1, j) {
                edges.push(((i + 1, j), (i + 1, j + 1)));
            }
            if !inside(i, j + 1) {
                edges.push(((i + 1, j + 1), (i, j + 1)));
            }
            if !inside(i - 1, j) {
                edges.push(((i, j + 1), (i, j)));
            }
        }
    }
    let mut from: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
    for (k, e) in edges.iter().enumerate() {
        from.entry(e.0).or_default().push(k);
    }
    let mut used = vec![false; edges.len()];
    let mut out = Vec::new();
    for first in 0..edges.len() {
        if used[first] {
            continue;
        }
        let start = edges[first].0;
        let mut ring = vec![start];
        let mut cur = first;
        for _ in 0..=edges.len() {
            let (a, b) = edges[cur];
            let dir = (b.0 - a.0, b.1 - a.1);
            if b != start {
                used[cur] = true;
                ring.push(b);
            }
            let prefer = [(-dir.1, dir.0), dir, (dir.1, -dir.0)];
            let next = prefer.iter().find_map(|d| {
                from.get(&b)?.iter().copied().find(|&k| {
                    let e = edges[k];
                    (e.1 .0 - e.0 .0, e.1 .1 - e.0 .1) == *d && (!used[k] || k == first)
                })
            });
            match next {
                Some(k) if k != first => cur = k,
                _ => break,
            }
        }
        used[first] = true;
        out.push(ring);
    }
    out
}

fn signed_area(ring: &[[f64; 2]]) -> f64 {
    let n = ring.len();
    (0..n)
        .map(|i| ring[i][0] * ring[(i + 1) % n][1] - ring[(i + 1) % n][0] * ring[i][1])
        .sum::<f64>()
        / 2.0
}

/// Douglas–Peucker on a closed ring (cut at the two points farthest apart).
fn simplify(ring: &[[f64; 2]], eps: f64) -> Vec<[f64; 2]> {
    if ring.len() < 4 {
        return ring.to_vec();
    }
    let far = (1..ring.len())
        .max_by(|&a, &b| {
            let d = |i: usize| (ring[i][0] - ring[0][0]).hypot(ring[i][1] - ring[0][1]);
            d(a).total_cmp(&d(b))
        })
        .unwrap_or(1);
    let mut keep = vec![false; ring.len()];
    keep[0] = true;
    keep[far] = true;
    let mut stack = vec![(0, far), (far, ring.len())];
    while let Some((lo, hi)) = stack.pop() {
        let (a, b) = (ring[lo], ring[hi % ring.len()]);
        let worst = (lo + 1..hi)
            .map(|i| {
                (
                    i,
                    geom::seg_dist(ring[i][0], ring[i][1], a[0], a[1], b[0], b[1]),
                )
            })
            .max_by(|x, y| x.1.total_cmp(&y.1));
        if let Some((i, d)) = worst {
            if d > eps {
                keep[i] = true;
                stack.push((lo, i));
                stack.push((i, hi));
            }
        }
    }
    ring.iter()
        .zip(&keep)
        .filter(|(_, k)| **k)
        .map(|(p, _)| *p)
        .collect()
}

fn flat(ring: &[[f64; 2]]) -> Vec<f64> {
    ring.iter().flat_map(|p| [p[0], p[1]]).collect()
}

/// Finds the closed area around the tap `(x, y)` (page points).
pub fn find_region(
    elements: &[Element],
    x: f64,
    y: f64,
    opts: &Options,
) -> Result<Region, RegionError> {
    if !x.is_finite() || !y.is_finite() {
        return Err(RegionError::InvalidPoint);
    }
    let all = barriers(elements);
    // The cell size follows the gap tolerance (three cells per gap) and stays the same in every window, so that
    // growing the raster never widens the gap that counts as closed. The raster has at most `resolution` cells per
    // side, which limits how far it can grow.
    let cell = (opts.gap / 3.0).max(0.05);
    let max_cells = opts.resolution.clamp(64, 2048);
    let cap = opts.max_reach.min(max_cells as f64 * cell / 2.0);
    let mut reach = opts.start_reach.max(8.0).min(cap);
    loop {
        let n = ((2.0 * reach / cell).ceil() as usize).clamp(8, max_cells);
        let window = Bounds {
            l: x - reach,
            t: y - reach,
            r: x + reach,
            b: y + reach,
        };
        let near: Vec<&Barrier> = all
            .iter()
            .filter(|b| b.bounds.intersects(&window))
            .collect();
        let grid = Grid {
            n,
            x0: x - reach,
            y0: y - reach,
            cell: 2.0 * reach / n as f64,
        };
        let inflate = opts.gap / 2.0;
        let mut wall = vec![false; n * n];
        for b in &near {
            for path in &b.paths {
                if path.len() == 1 {
                    stamp(&grid, &mut wall, path[0], path[0], b.half + inflate);
                }
                for w in path.windows(2) {
                    stamp(&grid, &mut wall, w[0], w[1], b.half + inflate);
                }
            }
        }
        let start = grid.cell_of(x, y).ok_or(RegionError::InvalidPoint)?;
        if wall[start.1 * n + start.0] {
            return Err(RegionError::OnOutline);
        }
        let (area, open) = flood(n, &wall, start);
        if !open {
            let mut halves: Vec<f64> = near.iter().map(|b| b.half).collect();
            halves.sort_by(f64::total_cmp);
            let typical = halves.get(halves.len() / 2).copied().unwrap_or(0.0);
            let k = ((inflate + typical) / grid.cell).floor() as i32;
            return Ok(build(
                elements,
                &near,
                &grid,
                &grow(n, &area, k),
                &wall,
                opts,
            ));
        }
        if reach >= cap {
            return Err(RegionError::NotClosed);
        }
        reach = (reach * 2.5).min(cap);
    }
}

fn build(
    _elements: &[Element],
    near: &[&Barrier],
    grid: &Grid,
    area: &[bool],
    wall: &[bool],
    opts: &Options,
) -> Region {
    let n = grid.n;
    let to_page = |c: &(i32, i32)| {
        [
            grid.x0 + c.0 as f64 * grid.cell,
            grid.y0 + c.1 as f64 * grid.cell,
        ]
    };
    let eps = 0.7 * grid.cell;
    let mut outer: Option<(f64, Vec<[f64; 2]>)> = None;
    let mut holes: Vec<Vec<[f64; 2]>> = Vec::new();
    for ring in loops(n, area) {
        let pts = simplify(&ring.iter().map(to_page).collect::<Vec<_>>(), eps);
        let a = signed_area(&pts);
        if a > 0.0 {
            if outer.as_ref().is_none_or(|(best, _)| a > *best) {
                outer = Some((a, pts));
            }
        } else if a < 0.0 {
            holes.push(pts);
        }
    }
    let (outer_area, outer) = outer.unwrap_or_default();
    let outer_flat = flat(&outer);
    // An island is a hole when it is big enough and has free space inside (a nested circle), not when it is solid ink
    // (handwriting, a scribble): those are filled underneath.
    let free_inside = |h: &Vec<[f64; 2]>| {
        let flat_h = flat(h);
        let b = ring_bounds(h);
        let (mut free, mut y) = (0.0, b.t + grid.cell / 2.0);
        while y < b.b {
            let mut x = b.l + grid.cell / 2.0;
            while x < b.r {
                let open = grid.cell_of(x, y).is_some_and(|(i, j)| !wall[j * n + i]);
                if open && geom::in_poly(x, y, &flat_h) {
                    free += grid.cell * grid.cell;
                }
                x += grid.cell;
            }
            y += grid.cell;
        }
        free
    };
    holes.retain(|h| {
        let b = ring_bounds(h);
        (b.r - b.l).min(b.b - b.t) >= opts.min_hole
            && h.iter().all(|p| geom::in_poly(p[0], p[1], &outer_flat))
            && free_inside(h) >= opts.min_hole * opts.min_hole / 4.0
    });
    let area_left = outer_area + holes.iter().map(|h| signed_area(h)).sum::<f64>();
    let bounds = ring_bounds(&outer);
    // Outlines whose centerline runs through the grown area (the area reaches the center of the line).
    // A point counts when its cell or one of the eight around it is in the area; long segments are sampled once per
    // cell so that a rectangle given by its corners is found as well.
    let in_area = |p: [f64; 2]| {
        grid.cell_of(p[0], p[1]).is_some_and(|(i, j)| {
            (j.saturating_sub(1)..=(j + 1).min(n - 1))
                .any(|b| (i.saturating_sub(1)..=(i + 1).min(n - 1)).any(|a| area[b * n + a]))
        })
    };
    let touches = |path: &Vec<[f64; 2]>| {
        path.iter().any(|&p| in_area(p))
            || path.windows(2).any(|w| {
                let steps = (w[0][0] - w[1][0]).hypot(w[0][1] - w[1][1]) / grid.cell;
                let steps = (steps.ceil() as usize).min(4096);
                (1..steps).any(|s| {
                    let t = s as f64 / steps as f64;
                    in_area([
                        w[0][0] + (w[1][0] - w[0][0]) * t,
                        w[0][1] + (w[1][1] - w[0][1]) * t,
                    ])
                })
            })
    };
    let mut bounding: Vec<usize> = near
        .iter()
        .filter(|b| b.bounds.intersects(&bounds.expanded(grid.cell)) && b.paths.iter().any(touches))
        .map(|b| b.index)
        .collect();
    bounding.sort_unstable();
    Region {
        outer: outer_flat,
        holes: holes.iter().map(|h| flat(h)).collect(),
        bounds,
        area: area_left,
        bounding,
    }
}

fn ring_bounds(ring: &[[f64; 2]]) -> Bounds {
    let mut b = Bounds {
        l: f64::MAX,
        t: f64::MAX,
        r: f64::MIN,
        b: f64::MIN,
    };
    for p in ring {
        b = Bounds {
            l: b.l.min(p[0]),
            t: b.t.min(p[1]),
            r: b.r.max(p[0]),
            b: b.b.max(p[1]),
        };
    }
    b
}

/// Finds the area around `(x, y)` and inserts a fill shape for it, below the outlines that bound it (so the ink stays
/// on top). The shape is a `POLY` without an outline of its own (invisible color, marked with [`REGION_KEY`]); its
/// holes are kept under [`HOLES_KEY`]. `solid` fills opaque, otherwise with the light tint of "Form füllen".
pub fn fill_region(
    elements: &[Element],
    x: f64,
    y: f64,
    color: i64,
    solid: bool,
    id: String,
    opts: &Options,
) -> Result<Vec<Element>, RegionError> {
    let region = find_region(elements, x, y, opts)?;
    let rgb = color & 0x00ff_ffff;
    let mut extra = Extra::new();
    extra.insert(REGION_KEY.into(), true.into());
    if !region.holes.is_empty() {
        extra.insert(HOLES_KEY.into(), serde_json::json!(region.holes));
    }
    let shape = Shape {
        id,
        k: "POLY".into(),
        pen: "BALLPOINT".into(),
        c: rgb,
        w: 1.0,
        p: region.outer,
        d: None,
        f: Some(rgb | if solid { 0xFF00_0000 } else { 0x5900_0000 }),
        extra,
    };
    let at = region
        .bounding
        .first()
        .copied()
        .unwrap_or(0)
        .min(elements.len());
    let mut out = elements.to_vec();
    out.insert(at, Element::Shape(shape));
    Ok(out)
}

/// Is this shape a fill made by [`fill_region`]?
pub fn is_region(s: &Shape) -> bool {
    s.k == "POLY" && s.extra.get(REGION_KEY).and_then(serde_json::Value::as_bool) == Some(true)
}

/// The holes of a fill made by [`fill_region`] (each as x, y, x, y, …).
pub fn holes_of(s: &Shape) -> Vec<Vec<f64>> {
    s.extra
        .get(HOLES_KEY)
        .and_then(serde_json::Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|h| h.as_array())
                .map(|h| {
                    h.iter()
                        .filter_map(serde_json::Value::as_f64)
                        .collect::<Vec<f64>>()
                })
                .filter(|h| h.len() >= 6)
                .collect()
        })
        .unwrap_or_default()
}

/// A polygon cut into triangles: `indices` are triples into `points` (a point may appear twice where a hole is
/// joined to the outer boundary).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Triangles {
    pub points: Vec<[f64; 2]>,
    pub indices: Vec<u32>,
}

/// The rings of a fill made by [`fill_region`]: the outer outline first, then the holes; fill them with the
/// even-odd rule. `None` for any other shape.
pub fn rings_of(s: &Shape) -> Option<Vec<Vec<[f64; 2]>>> {
    if !is_region(s) {
        return None;
    }
    let mut rings = vec![pairs(&s.p)];
    rings.extend(holes_of(s).iter().map(|h| pairs(h)));
    rings.retain(|r| r.len() >= 3);
    // The area under a hand-drawn curve ends at the curve as it is drawn.
    if let Some(hand) = crate::hand_line::Hand::of(s) {
        rings = rings.iter().map(|r| hand.ring(r)).collect();
    }
    Some(rings)
}

/// The triangles of the fill of a shape made by [`fill_region`]; `None` for any other shape.
pub fn triangles_of(s: &Shape) -> Option<Triangles> {
    if crate::hand_line::Hand::of(s).is_some() {
        let rings = rings_of(s)?;
        let flat = |r: &Vec<[f64; 2]>| r.iter().flatten().copied().collect::<Vec<f64>>();
        let (outline, holes) = rings.split_first()?;
        return Some(triangulate(
            &flat(outline),
            &holes.iter().map(flat).collect::<Vec<_>>(),
        ));
    }
    is_region(s).then(|| triangulate(&s.p, &holes_of(s)))
}

fn pairs(flat: &[f64]) -> Vec<[f64; 2]> {
    flat.as_chunks::<2>()
        .0
        .iter()
        .map(|p| [p[0], p[1]])
        .collect()
}

fn cross(o: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
}

/// Do the segments a–b and c–d cross in a point inside both (touching ends do not count)?
fn crosses(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> bool {
    let (d1, d2) = (cross(a, b, c), cross(a, b, d));
    let (d3, d4) = (cross(c, d, a), cross(c, d, b));
    ((d1 > 0.0 && d2 < 0.0) || (d1 < 0.0 && d2 > 0.0))
        && ((d3 > 0.0 && d4 < 0.0) || (d3 < 0.0 && d4 > 0.0))
}

/// Joins every hole to the outer boundary by a bridge, giving one polygon without holes (the bridge is walked twice).
fn bridge_holes(mut poly: Vec<[f64; 2]>, mut holes: Vec<Vec<[f64; 2]>>) -> Vec<[f64; 2]> {
    // The hole farthest to the right first, as in the usual ear-cutting method.
    holes.sort_by(|a, b| {
        let right = |h: &Vec<[f64; 2]>| h.iter().map(|p| p[0]).fold(f64::MIN, f64::max);
        right(b).total_cmp(&right(a))
    });
    for k in 0..holes.len() {
        let hole = &holes[k];
        let m = (0..hole.len())
            .max_by(|&a, &b| hole[a][0].total_cmp(&hole[b][0]))
            .unwrap_or(0);
        let from = hole[m];
        let mut order: Vec<usize> = (0..poly.len()).collect();
        order.sort_by(|&a, &b| {
            let d = |i: usize| (poly[i][0] - from[0]).hypot(poly[i][1] - from[1]);
            d(a).total_cmp(&d(b))
        });
        let blocked = |to: [f64; 2]| {
            let ring_hits = |ring: &[[f64; 2]]| {
                (0..ring.len()).any(|i| crosses(from, to, ring[i], ring[(i + 1) % ring.len()]))
            };
            ring_hits(&poly) || holes[k..].iter().any(|h| ring_hits(h))
        };
        let Some(&at) = order.iter().find(|&&i| !blocked(poly[i])) else {
            continue;
        };
        let mut merged: Vec<[f64; 2]> = poly[..=at].to_vec();
        merged.extend((0..=hole.len()).map(|i| hole[(m + i) % hole.len()]));
        merged.extend_from_slice(&poly[at..]);
        poly = merged;
    }
    poly
}

/// Cuts the polygon `outer` minus `holes` (each x, y, x, y, …) into triangles by ear clipping.
pub fn triangulate(outer: &[f64], holes: &[Vec<f64>]) -> Triangles {
    let mut outer = pairs(outer);
    if outer.len() < 3 {
        return Triangles::default();
    }
    // Outer boundary one way around, holes the other (positive area is clockwise on screen, as in `loops`).
    if signed_area(&outer) < 0.0 {
        outer.reverse();
    }
    let holes: Vec<Vec<[f64; 2]>> = holes
        .iter()
        .map(|h| pairs(h))
        .filter(|h| h.len() >= 3)
        .map(|mut h| {
            if signed_area(&h) > 0.0 {
                h.reverse();
            }
            h
        })
        .collect();
    let points = bridge_holes(outer, holes);
    let n = points.len();
    let mut left: Vec<usize> = (0..n).collect();
    let mut indices = Vec::with_capacity(3 * n.saturating_sub(2));
    let inside = |p: [f64; 2], a: [f64; 2], b: [f64; 2], c: [f64; 2]| {
        cross(a, b, p) >= 0.0 && cross(b, c, p) >= 0.0 && cross(c, a, p) >= 0.0
    };
    while left.len() > 3 {
        let m = left.len();
        let ear = (0..m).find(|&i| {
            let (a, b, c) = (
                points[left[(i + m - 1) % m]],
                points[left[i]],
                points[left[(i + 1) % m]],
            );
            cross(a, b, c) > 1.0e-9
                && !left.iter().any(|&j| {
                    let p = points[j];
                    p != a && p != b && p != c && inside(p, a, b, c)
                })
        });
        // No ear (a degenerate sliver): cut off the sharpest corner anyway, so that the loop always ends.
        let i = ear.unwrap_or_else(|| {
            (0..m)
                .max_by(|&x, &y| {
                    let c = |i: usize| {
                        cross(
                            points[left[(i + m - 1) % m]],
                            points[left[i]],
                            points[left[(i + 1) % m]],
                        )
                    };
                    c(x).total_cmp(&c(y))
                })
                .unwrap_or(0)
        });
        let (a, b, c) = (left[(i + m - 1) % m], left[i], left[(i + 1) % m]);
        if cross(points[a], points[b], points[c]).abs() > 1.0e-9 {
            indices.extend([a as u32, b as u32, c as u32]);
        }
        left.remove(i);
    }
    if left.len() == 3 && cross(points[left[0]], points[left[1]], points[left[2]]).abs() > 1.0e-9 {
        indices.extend(left.iter().map(|&i| i as u32));
    }
    Triangles { points, indices }
}

#[cfg(test)]
mod triangle_tests {
    use super::*;

    fn area(t: &Triangles) -> f64 {
        t.indices
            .chunks(3)
            .map(|c| {
                cross(
                    t.points[c[0] as usize],
                    t.points[c[1] as usize],
                    t.points[c[2] as usize],
                )
                .abs()
                    / 2.0
            })
            .sum()
    }

    fn covers(t: &Triangles, p: [f64; 2]) -> bool {
        t.indices.chunks(3).any(|c| {
            let [a, b, d] = [0, 1, 2].map(|k| t.points[c[k] as usize]);
            let (s1, s2, s3) = (cross(a, b, p), cross(b, d, p), cross(d, a, p));
            !((s1 < 0.0 || s2 < 0.0 || s3 < 0.0) && (s1 > 0.0 || s2 > 0.0 || s3 > 0.0))
        })
    }

    #[test]
    fn a_square_is_two_triangles() {
        let t = triangulate(&[0.0, 0.0, 100.0, 0.0, 100.0, 100.0, 0.0, 100.0], &[]);
        assert_eq!(t.indices.len(), 6);
        assert!((area(&t) - 10000.0).abs() < 1e-6);
    }

    #[test]
    fn a_concave_l_shape_is_covered_exactly_and_not_beyond() {
        let l = [
            0.0, 0.0, 100.0, 0.0, 100.0, 40.0, 40.0, 40.0, 40.0, 100.0, 0.0, 100.0,
        ];
        let t = triangulate(&l, &[]);
        assert!(
            (area(&t) - (10000.0 - 60.0 * 60.0)).abs() < 1e-6,
            "area {}",
            area(&t)
        );
        assert!(covers(&t, [20.0, 80.0]) && covers(&t, [80.0, 20.0]));
        assert!(
            !covers(&t, [80.0, 80.0]),
            "the notch of the L is not covered"
        );
    }

    #[test]
    fn a_square_with_a_square_hole_leaves_the_hole_empty() {
        let outer = [0.0, 0.0, 100.0, 0.0, 100.0, 100.0, 0.0, 100.0];
        let hole = vec![30.0, 30.0, 70.0, 30.0, 70.0, 70.0, 30.0, 70.0];
        let t = triangulate(&outer, &[hole]);
        assert!(
            (area(&t) - (10000.0 - 1600.0)).abs() < 1e-6,
            "area {}",
            area(&t)
        );
        assert!(!covers(&t, [50.0, 50.0]));
        assert!(
            covers(&t, [10.0, 50.0])
                && covers(&t, [90.0, 50.0])
                && covers(&t, [50.0, 10.0])
                && covers(&t, [50.0, 90.0])
        );
    }

    #[test]
    fn two_holes_and_either_orientation_work() {
        let outer = [0.0, 100.0, 100.0, 100.0, 100.0, 0.0, 0.0, 0.0];
        let a = vec![10.0, 10.0, 30.0, 10.0, 30.0, 30.0, 10.0, 30.0];
        let b = vec![60.0, 60.0, 60.0, 80.0, 80.0, 80.0, 80.0, 60.0];
        let t = triangulate(&outer, &[a, b]);
        assert!(
            (area(&t) - (10000.0 - 400.0 - 400.0)).abs() < 1e-6,
            "area {}",
            area(&t)
        );
        assert!(!covers(&t, [20.0, 20.0]) && !covers(&t, [70.0, 70.0]));
        assert!(covers(&t, [50.0, 50.0]) && covers(&t, [45.0, 20.0]));
    }

    #[test]
    fn the_triangles_of_a_traced_ring_match_its_area() {
        use crate::model::{Element, Extra, Stroke};
        let circle = |id: &str, r: f64| {
            let pts: Vec<f64> = (0..=120)
                .flat_map(|i| {
                    let a = std::f64::consts::TAU * f64::from(i) / 120.0;
                    [200.0 + r * a.cos(), 200.0 + r * a.sin(), 0.5]
                })
                .collect();
            Element::Stroke(Stroke {
                id: id.into(),
                pen: "BALLPOINT".into(),
                c: 0xFF00_0000,
                w: 2.0,
                p: pts,
                d: None,
                extra: Extra::new(),
            })
        };
        let page = vec![circle("o", 80.0), circle("i", 40.0)];
        let out = fill_region(
            &page,
            200.0,
            135.0,
            0xFF00_8800,
            false,
            "f".into(),
            &Options::default(),
        )
        .unwrap();
        let Element::Shape(s) = &out[0] else {
            panic!("not a shape")
        };
        let t = triangles_of(s).unwrap();
        let ring = std::f64::consts::PI * (6400.0 - 1600.0);
        assert!(
            (area(&t) - ring).abs() < ring * 0.06,
            "area {} vs {}",
            area(&t),
            ring
        );
        assert!(!covers(&t, [200.0, 200.0]) && covers(&t, [200.0, 135.0]));
    }

    #[test]
    fn other_shapes_have_no_region_triangles() {
        let s = Shape {
            id: "r".into(),
            k: "RECT".into(),
            pen: "BALLPOINT".into(),
            c: 0,
            w: 1.0,
            p: vec![0.0, 0.0, 10.0, 10.0],
            d: None,
            f: None,
            extra: Extra::new(),
        };
        assert!(triangles_of(&s).is_none());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Stroke;
    use std::f64::consts::TAU;

    fn stroke(id: &str, points: &[[f64; 2]], w: f64) -> Element {
        Element::Stroke(Stroke {
            id: id.into(),
            pen: "BALLPOINT".into(),
            c: 0xFF00_0000,
            w,
            p: points.iter().flat_map(|p| [p[0], p[1], 0.5]).collect(),
            d: None,
            extra: Extra::new(),
        })
    }

    /// A hand-drawn circle as a stroke; `skip` leaves out an arc of that many degrees at the right.
    fn circle(id: &str, cx: f64, cy: f64, r: f64, skip: f64) -> Element {
        let from = skip.to_radians() / 2.0;
        let steps = 120;
        let pts: Vec<[f64; 2]> = (0..=steps)
            .map(|i| {
                let a = from + (TAU - 2.0 * from) * i as f64 / steps as f64;
                [cx + r * a.cos(), cy + r * a.sin()]
            })
            .collect();
        stroke(id, &pts, 2.0)
    }

    fn rect(id: &str, l: f64, t: f64, r: f64, b: f64) -> Element {
        Element::Shape(Shape {
            id: id.into(),
            k: "RECT".into(),
            pen: "BALLPOINT".into(),
            c: 0xFF00_0000,
            w: 2.0,
            p: vec![l, t, r, b],
            d: None,
            f: None,
            extra: Extra::new(),
        })
    }

    fn ring_area(flat: &[f64]) -> f64 {
        let pts: Vec<[f64; 2]> = flat
            .as_chunks::<2>()
            .0
            .iter()
            .map(|p| [p[0], p[1]])
            .collect();
        signed_area(&pts).abs()
    }

    fn near(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol
    }

    #[test]
    fn a_closed_circle_gives_its_inside() {
        let page = vec![circle("c", 200.0, 200.0, 50.0, 0.0)];
        let r = find_region(&page, 200.0, 200.0, &Options::default()).unwrap();
        let disc = std::f64::consts::PI * 50.0 * 50.0;
        assert!(
            near(r.area, disc, disc * 0.06),
            "area {} vs {}",
            r.area,
            disc
        );
        assert!(r.holes.is_empty());
        assert!(near(r.bounds.l, 150.0, 2.5) && near(r.bounds.r, 250.0, 2.5));
        assert_eq!(r.bounding, vec![0]);
    }

    #[test]
    fn the_area_reaches_the_center_of_the_line() {
        let page = vec![rect("r", 100.0, 100.0, 300.0, 250.0)];
        let r = find_region(&page, 200.0, 170.0, &Options::default()).unwrap();
        assert!(
            near(r.area, 200.0 * 150.0, 200.0 * 150.0 * 0.03),
            "area {}",
            r.area
        );
        assert!(
            near(r.bounds.l, 100.0, 1.5) && near(r.bounds.b, 250.0, 1.5),
            "{:?}",
            r.bounds
        );
    }

    #[test]
    fn a_small_gap_in_the_outline_is_bridged() {
        // Gap of about 3.5 points (4 degrees on r = 50), below the tolerance of 5.
        let page = vec![circle("c", 200.0, 200.0, 50.0, 4.0)];
        let r = find_region(&page, 200.0, 200.0, &Options::default()).unwrap();
        assert!(r.area > 7000.0 && r.area < 8400.0, "area {}", r.area);
    }

    #[test]
    fn a_wide_gap_is_open() {
        let page = vec![circle("c", 200.0, 200.0, 50.0, 40.0)];
        assert_eq!(
            find_region(&page, 200.0, 200.0, &Options::default()),
            Err(RegionError::NotClosed)
        );
    }

    #[test]
    fn an_open_arc_and_an_empty_page_are_open() {
        let arc = vec![stroke(
            "a",
            &[[100.0, 100.0], [200.0, 80.0], [300.0, 100.0]],
            2.0,
        )];
        assert_eq!(
            find_region(&arc, 200.0, 150.0, &Options::default()),
            Err(RegionError::NotClosed)
        );
        assert_eq!(
            find_region(&[], 10.0, 10.0, &Options::default()),
            Err(RegionError::NotClosed)
        );
    }

    #[test]
    fn a_tap_on_the_line_is_refused() {
        let page = vec![circle("c", 200.0, 200.0, 50.0, 0.0)];
        assert_eq!(
            find_region(&page, 250.0, 200.0, &Options::default()),
            Err(RegionError::OnOutline)
        );
        assert_eq!(
            find_region(&page, f64::NAN, 0.0, &Options::default()),
            Err(RegionError::InvalidPoint)
        );
    }

    #[test]
    fn a_tap_outside_a_closed_circle_is_open() {
        let page = vec![circle("c", 200.0, 200.0, 50.0, 0.0)];
        assert_eq!(
            find_region(&page, 400.0, 400.0, &Options::default()),
            Err(RegionError::NotClosed)
        );
    }

    #[test]
    fn a_nested_circle_is_a_hole_in_the_ring() {
        let page = vec![
            circle("o", 200.0, 200.0, 80.0, 0.0),
            circle("i", 200.0, 200.0, 40.0, 0.0),
        ];
        let ring = find_region(&page, 200.0, 135.0, &Options::default()).unwrap();
        assert_eq!(ring.holes.len(), 1);
        let (big, small) = (std::f64::consts::PI * 6400.0, std::f64::consts::PI * 1600.0);
        assert!(
            near(ring.area, big - small, big * 0.06),
            "area {}",
            ring.area
        );
        assert!(near(ring_area(&ring.holes[0]), small, small * 0.1));
        assert_eq!(ring.bounding, vec![0, 1]);
        // The inside of the inner circle is its own area without a hole.
        let core = find_region(&page, 200.0, 200.0, &Options::default()).unwrap();
        assert!(
            core.holes.is_empty() && near(core.area, small, small * 0.1),
            "area {}",
            core.area
        );
    }

    #[test]
    fn handwriting_inside_is_filled_underneath_and_no_hole() {
        let mut page = vec![rect("r", 100.0, 100.0, 300.0, 250.0)];
        page.push(stroke(
            "w",
            &[
                [150.0, 170.0],
                [160.0, 190.0],
                [170.0, 170.0],
                [180.0, 190.0],
                [190.0, 170.0],
            ],
            2.0,
        ));
        let r = find_region(&page, 250.0, 120.0, &Options::default()).unwrap();
        assert!(r.holes.is_empty(), "{} holes", r.holes.len());
        assert!(
            near(r.area, 200.0 * 150.0, 200.0 * 150.0 * 0.04),
            "area {}",
            r.area
        );
    }

    #[test]
    fn two_rectangles_that_overlap_split_into_three_areas() {
        let page = vec![
            rect("a", 100.0, 100.0, 220.0, 220.0),
            rect("b", 180.0, 140.0, 300.0, 260.0),
        ];
        let both = find_region(&page, 200.0, 180.0, &Options::default()).unwrap();
        assert!(
            near(both.area, 40.0 * 80.0, 40.0 * 80.0 * 0.12),
            "area {}",
            both.area
        );
        let only_a = find_region(&page, 120.0, 120.0, &Options::default()).unwrap();
        assert!(
            only_a.area > 120.0 * 120.0 - 40.0 * 80.0 - 700.0 && only_a.area < 120.0 * 120.0,
            "area {}",
            only_a.area
        );
    }

    #[test]
    fn a_large_area_grows_the_raster_until_it_is_closed() {
        let page = vec![rect("big", -500.0, -400.0, 900.0, 700.0)];
        let r = find_region(&page, 200.0, 100.0, &Options::default()).unwrap();
        let full = 1400.0 * 1100.0;
        assert!(near(r.area, full, full * 0.03), "area {}", r.area);
        let tight = Options {
            max_reach: 300.0,
            ..Options::default()
        };
        assert_eq!(
            find_region(&page, 200.0, 100.0, &tight),
            Err(RegionError::NotClosed)
        );
    }

    #[test]
    fn highlighters_text_free_fills_and_invisible_lines_do_not_enclose() {
        let mut marker = circle("m", 200.0, 200.0, 50.0, 0.0);
        if let Element::Stroke(s) = &mut marker {
            s.pen = "HIGHLIGHTER".into();
        }
        assert_eq!(
            find_region(&[marker], 200.0, 200.0, &Options::default()),
            Err(RegionError::NotClosed)
        );
        let mut ghost = circle("g", 200.0, 200.0, 50.0, 0.0);
        if let Element::Stroke(s) = &mut ghost {
            s.c = 0x00FF_0000;
        }
        assert_eq!(
            find_region(&[ghost], 200.0, 200.0, &Options::default()),
            Err(RegionError::NotClosed)
        );
    }

    #[test]
    fn a_diagonal_wall_does_not_leak() {
        let page = vec![
            stroke("d", &[[100.0, 100.0], [200.0, 200.0]], 1.0),
            stroke("e", &[[200.0, 200.0], [100.0, 300.0]], 1.0),
            stroke("f", &[[100.0, 300.0], [100.0, 100.0]], 1.0),
        ];
        let r = find_region(&page, 130.0, 200.0, &Options::default()).unwrap();
        assert!(r.area > 8500.0 && r.area < 10500.0, "area {}", r.area);
    }

    #[test]
    fn fill_region_inserts_a_marked_polygon_below_its_outline() {
        let page = vec![
            stroke("early", &[[10.0, 10.0], [20.0, 10.0]], 2.0),
            circle("c", 200.0, 200.0, 50.0, 0.0),
            stroke("late", &[[400.0, 400.0], [420.0, 400.0]], 2.0),
        ];
        let out = fill_region(
            &page,
            200.0,
            200.0,
            0xFF12_3456,
            false,
            "fill-1".into(),
            &Options::default(),
        )
        .unwrap();
        assert_eq!(out.len(), 4);
        let ids: Vec<&str> = out.iter().filter_map(Element::id).collect();
        assert_eq!(ids, ["early", "fill-1", "c", "late"]);
        let Element::Shape(s) = &out[1] else {
            panic!("not a shape")
        };
        assert_eq!((s.k.as_str(), s.f), ("POLY", Some(0x5912_3456)));
        assert!(s.p.len() >= 6 && s.extra.get(REGION_KEY) == Some(&true.into()));
        assert!(!visible(s.c));
        let solid = fill_region(
            &page,
            200.0,
            200.0,
            0xFF12_3456,
            true,
            "fill-2".into(),
            &Options::default(),
        )
        .unwrap();
        assert!(matches!(&solid[1], Element::Shape(s) if s.f == Some(0xFF12_3456)));
    }

    #[test]
    fn a_made_fill_is_no_outline_for_the_next_one() {
        let page = vec![circle("c", 200.0, 200.0, 50.0, 0.0)];
        let once = fill_region(
            &page,
            200.0,
            200.0,
            0xFF00_00FF,
            false,
            "f1".into(),
            &Options::default(),
        )
        .unwrap();
        // Tapping the same inside again still finds the whole circle, not the fill's polygon edge.
        let again = find_region(&once, 200.0, 200.0, &Options::default()).unwrap();
        let first = find_region(&page, 200.0, 200.0, &Options::default()).unwrap();
        assert!(near(again.area, first.area, 1.0));
        assert_eq!(again.bounding, vec![1]);
    }

    /// Page of the example notebook: the areas the bucket is made for, each with a caption.
    fn example_elements() -> Vec<Element> {
        use serde_json::{from_value, json};
        let text = |id: &str, t: &str, x: f64, y: f64, size: f64| -> Element {
            from_value(json!({"t": "x", "id": id, "text": t, "x": x, "y": y, "size": size, "c": -14540254}))
                .unwrap()
        };
        let mut v = vec![
            text("title", "Farbeimer", 44.0, 36.0, 24.0),
            text(
                "how",
                "Den Farbeimer in „Zeichnen“ wählen, eine Farbe nehmen und in eine Fläche tippen.\nLange drücken (Rechtsklick) öffnet seine Optionen: Deckend, Füllung entfernen, Muster.\nEin zweiter Tipp in dieselbe Fläche ändert die Farbe.",
                44.0,
                84.0,
                12.0,
            ),
            // Row 1: small gap (closes), closed, wide gap (stays open).
            circle("gap", 120.0, 250.0, 50.0, 4.0),
            text("gap-l", "kleine Lücke: wird gefüllt", 52.0, 312.0, 11.0),
            circle("closed", 300.0, 250.0, 50.0, 0.0),
            text("closed-l", "geschlossen", 262.0, 312.0, 11.0),
            circle("open", 480.0, 250.0, 50.0, 40.0),
            text("open-l", "große Lücke: bleibt offen", 416.0, 312.0, 11.0),
            // Row 2: a ring with a hole, two overlapping circles (three areas).
            circle("outer", 140.0, 440.0, 70.0, 0.0),
            circle("inner", 140.0, 440.0, 35.0, 0.0),
            text("ring-l", "Ring: der innere Kreis bleibt frei", 60.0, 522.0, 11.0),
            circle("left", 360.0, 440.0, 55.0, 0.0),
            circle("right", 420.0, 440.0, 55.0, 0.0),
            text("lens-l", "drei Flächen: links, Mitte, rechts", 330.0, 522.0, 11.0),
        ];
        // Row 3: a rectangle shape with handwriting inside (filled underneath), and a triangle of three lines.
        v.push(
            from_value(json!({
                "t": "f", "id": "box", "k": "RECT", "pen": "BALLPOINT", "c": -14540254, "w": 2,
                "p": [60, 570, 250, 690]
            }))
            .unwrap(),
        );
        v.push(stroke(
            "note",
            &[
                [90.0, 640.0],
                [110.0, 610.0],
                [130.0, 640.0],
                [150.0, 610.0],
                [170.0, 640.0],
                [190.0, 610.0],
            ],
            2.0,
        ));
        v.push(text(
            "box-l",
            "Form mit Schrift: die Schrift bleibt oben",
            60.0,
            702.0,
            11.0,
        ));
        for (id, a, b) in [
            ("t1", [330.0, 690.0], [430.0, 570.0]),
            ("t2", [430.0, 570.0], [530.0, 690.0]),
            ("t3", [530.0, 690.0], [330.0, 690.0]),
        ] {
            v.push(stroke(id, &[a, b], 2.0));
        }
        v.push(text(
            "tri-l",
            "Dreieck aus drei Strichen",
            350.0,
            702.0,
            11.0,
        ));
        v
    }

    #[test]
    fn the_areas_of_the_example_notebook_fill_as_described() {
        let page = example_elements();
        let opts = Options::default();
        let area = |x: f64, y: f64| find_region(&page, x, y, &opts);
        assert!(area(120.0, 250.0).is_ok(), "small gap");
        assert!(area(300.0, 250.0).is_ok(), "closed");
        assert_eq!(area(480.0, 250.0), Err(RegionError::NotClosed), "wide gap");
        let ring = area(140.0, 440.0 - 55.0).unwrap();
        assert_eq!(ring.holes.len(), 1);
        let (left, middle, right) = (area(330.0, 440.0), area(390.0, 440.0), area(450.0, 440.0));
        let areas: Vec<f64> = [left, middle, right]
            .into_iter()
            .map(|r| r.unwrap().area)
            .collect();
        assert!(areas[1] < areas[0] && areas[1] < areas[2], "{areas:?}");
        assert!(
            area(80.0, 590.0).unwrap().holes.is_empty(),
            "the note is no hole"
        );
        assert!(area(430.0, 650.0).is_ok(), "triangle");
    }

    #[test]
    #[ignore = "writes the example notebook"]
    fn example_notebook_paint_bucket() {
        use crate::archive::KritzelFile;
        use std::{fs, path::Path};
        let meta = serde_json::from_value(serde_json::json!({
            "id": "beispiel-farbeimer",
            "title": "Beispiel: Farbeimer",
            "pages": [{"id": "p1", "w": 595, "h": 842, "tpl": "BLANK"}]
        }))
        .unwrap();
        let mut book = KritzelFile::new(meta);
        book.pages
            .get_mut("p1")
            .unwrap()
            .elements
            .extend(example_elements());
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../claude/beispiele/farbeimer");
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("Beispiel Farbeimer.kritzel"),
            book.write().unwrap(),
        )
        .unwrap();
    }

    #[test]
    fn the_fill_keeps_its_holes_in_the_extra_fields() {
        let page = vec![
            circle("o", 200.0, 200.0, 80.0, 0.0),
            circle("i", 200.0, 200.0, 40.0, 0.0),
        ];
        let out = fill_region(
            &page,
            200.0,
            135.0,
            0xFF00_8800,
            false,
            "f".into(),
            &Options::default(),
        )
        .unwrap();
        let Element::Shape(s) = &out[0] else {
            panic!("not a shape")
        };
        let holes = s
            .extra
            .get(HOLES_KEY)
            .and_then(serde_json::Value::as_array)
            .unwrap();
        assert_eq!(holes.len(), 1);
    }
}
