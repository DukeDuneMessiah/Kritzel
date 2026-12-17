//! Circuit diagrams from snippets (user request, 2026-11-30): connection points ("pins") of components, components
//! that stay together, turning by a quarter and mirroring, and sample circuit symbols for tests and the example
//! notebook (the app offers no own category: users keep their symbols as snippets).
//!
//! Both marks are extra fields on elements, so older apps keep and ignore them:
//! - `pins`: indices of the element's connection points ([`crate::snap::element_anchors`]; for an ellipse the index
//!   after the last one is its center). Pins follow every transform because they are points of the geometry.
//! - `part`: elements with the same value form one component: they are selected and moved together.
use crate::{
    blocks::Block,
    geom,
    model::{Element, Extra},
    paper::PT_PER_MM,
    selection::{self, Transform},
    snap,
};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

pub const PINS: &str = "pins";
pub const PART: &str = "part";
/// Marks lines drawn as wires in schematic mode. Only such wires get junction dots, so the drawing inside inserted
/// snippets stays as it is.
pub const WIRE: &str = "wire";
/// Marks junction dots that were set automatically and disappear again when the branch does.
pub const AUTO: &str = "auto";
/// Snippet category of the built-in symbols.
pub const CATEGORY: &str = "Schaltzeichen";
/// Raster of the built-in symbols: 5 mm in page points. All their pins lie on it.
pub const GRID: f64 = 5.0 * PT_PER_MM;

fn extra(e: &Element) -> Option<&Extra> {
    match e {
        Element::Stroke(s) => Some(&s.extra),
        Element::Shape(s) => Some(&s.extra),
        Element::Text(t) => Some(&t.extra),
        Element::Image(i) => Some(&i.extra),
        _ => None,
    }
}

fn extra_mut(e: &mut Element) -> Option<&mut Extra> {
    match e {
        Element::Stroke(s) => Some(&mut s.extra),
        Element::Shape(s) => Some(&mut s.extra),
        Element::Text(t) => Some(&mut t.extra),
        Element::Image(i) => Some(&mut i.extra),
        _ => None,
    }
}

/// Component the element belongs to.
pub fn part_of(e: &Element) -> Option<&str> {
    extra(e)?.get(PART)?.as_str().filter(|p| !p.is_empty())
}

/// Connection points of the element as x/y pairs.
pub fn pin_points(e: &Element) -> Vec<f64> {
    let mut out = Vec::new();
    let segments = outline(e);
    for t in manual_ts(e) {
        if let Some(point) = point_at(&segments, t) {
            out.extend_from_slice(&point);
        }
    }
    let Some(pins) = extra(e).and_then(|x| x.get(PINS)).and_then(Value::as_array) else {
        return out;
    };
    let Some(anchors) = snap::element_anchors(e) else {
        return out;
    };
    let center = match e {
        Element::Shape(s) if s.k == "ELLIPSE" && s.p.len() >= 2 => Some([s.p[0], s.p[1]]),
        _ => None,
    };
    for index in pins.iter().filter_map(Value::as_u64) {
        let index = index as usize;
        if let Some(point) = anchors.as_chunks::<2>().0.get(index) {
            out.extend_from_slice(point);
        } else if let Some(center) = center.filter(|_| index == anchors.len() / 2) {
            out.extend_from_slice(&center);
        }
    }
    out
}

/// Manually added connection points on a line: positions `t` (0 = start, 1 = end) along the line, so they follow
/// the line when it is moved, turned, mirrored or scaled. Older versions and the Android app ignore the field.
pub const XPINS: &str = "xpins";

/// A manual connection point: the line (index in the snippet) and the position along it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ManualPin {
    pub element: usize,
    pub t: f64,
}

/// The outline of a shape as segments: a line has one, a rectangle or diamond four, a polygon one per side.
fn outline(e: &Element) -> Vec<[f64; 4]> {
    let mut segments = snap::element_segments(e);
    // A polygon is closed: its last side runs from the last corner back to the first (the snapping segments leave
    // it out).
    if matches!(e, Element::Shape(s) if s.k == "POLY") && segments.len() >= 2 {
        let (first, last) = (segments[0], segments[segments.len() - 1]);
        segments.push([last[2], last[3], first[0], first[1]]);
    }
    segments
}

/// Point at position `t` of the outline: the integer part is the segment, the rest the way along it (so a line
/// uses 0 to 1 and the position stays valid when the shape is moved, turned, mirrored or scaled).
fn point_at(segments: &[[f64; 4]], t: f64) -> Option<[f64; 2]> {
    let last = segments.len().checked_sub(1)?;
    let i = (t.max(0.0).floor() as usize).min(last);
    let f = (t - i as f64).clamp(0.0, 1.0);
    let [ax, ay, bx, by] = segments[i];
    Some([ax + (bx - ax) * f, ay + (by - ay) * f])
}

fn manual_ts(e: &Element) -> Vec<f64> {
    extra(e)
        .and_then(|x| x.get(XPINS))
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_f64).collect())
        .unwrap_or_default()
}

/// The place of a manual point.
pub fn manual_point(elements: &[Element], pin: ManualPin) -> Option<[f64; 2]> {
    point_at(&outline(elements.get(pin.element)?), pin.t)
}

/// All manual connection points of the snippet.
pub fn manual_pins(elements: &[Element]) -> Vec<ManualPin> {
    elements
        .iter()
        .enumerate()
        .flat_map(|(element, e)| {
            manual_ts(e)
                .into_iter()
                .map(move |t| ManualPin { element, t })
        })
        .collect()
}

/// Stores the manual points (replacing the old ones) on their shapes.
pub fn set_manual_pins(elements: &mut [Element], pins: &[ManualPin]) {
    for (i, e) in elements.iter_mut().enumerate() {
        let count = outline(e).len();
        if count == 0 {
            continue;
        }
        let mut ts: Vec<f64> = pins
            .iter()
            .filter(|p| p.element == i)
            .map(|p| (p.t.clamp(0.0, count as f64) * 1e6).round() / 1e6)
            .collect();
        ts.sort_by(f64::total_cmp);
        ts.dedup();
        if let Some(x) = extra_mut(e) {
            if ts.is_empty() {
                x.remove(XPINS);
            } else {
                x.insert(XPINS.into(), json!(ts));
            }
        }
    }
}

/// The spot on the outline of `element` nearest to `at`, snapped to steps of `step` along its segment's longer axis
/// (0 = free). `None` when the point is farther than `reach` from the outline or the element has none.
pub fn spot_on_line(
    elements: &[Element],
    element: usize,
    at: [f64; 2],
    step: f64,
    reach: f64,
) -> Option<ManualPin> {
    let segments = outline(elements.get(element)?);
    let (i, gap, mut f) = segments
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let (gap, _, f) = snap::on_segment(at[0], at[1], s);
            (i, gap, f)
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))?;
    if gap > reach
        || (segments[i][2] - segments[i][0]).hypot(segments[i][3] - segments[i][1]) < 1e-6
    {
        return None;
    }
    if step > 0.0 {
        let [ax, ay, bx, by] = segments[i];
        let d = if (bx - ax).abs() >= (by - ay).abs() {
            bx - ax
        } else {
            by - ay
        };
        let snapped = ((f * d) / step).round() * step;
        f = (snapped / d).clamp(0.0, 1.0);
    }
    Some(ManualPin {
        element,
        t: i as f64 + f,
    })
}

/// The grid steps along every segment of a shape, from each segment's start (the places a manual point can take).
pub fn line_grid_points(e: &Element, step: f64) -> Vec<[f64; 2]> {
    let mut out = Vec::new();
    if step <= 0.0 {
        return out;
    }
    for [ax, ay, bx, by] in outline(e) {
        let (dx, dy) = (bx - ax, by - ay);
        let along = dx.abs().max(dy.abs());
        if along < 1e-9 {
            continue;
        }
        let count = (along / step + 1e-9).floor() as usize;
        out.extend((0..=count).map(|k| {
            let t = (k as f64 * step / along).min(1.0);
            [ax + dx * t, ay + dy * t]
        }));
    }
    out
}

/// The shape whose outline is nearest to `at` (within `reach`), as the index of the element.
pub fn line_at(elements: &[Element], at: [f64; 2], reach: f64) -> Option<usize> {
    (0..elements.len())
        .filter_map(|i| {
            let p = spot_on_line(elements, i, at, 0.0, reach)?;
            let q = manual_point(elements, p)?;
            Some((i, (q[0] - at[0]).hypot(q[1] - at[1])))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

/// Gives snippets without marked pins their connection points: every end of a line (shape or straight stroke) that
/// touches nothing else in the snippet. Snippets with marked pins stay as they are.
pub fn auto_pins(elements: &mut [Element]) {
    if elements
        .iter()
        .any(|e| extra(e).is_some_and(|x| x.contains_key(PINS)))
    {
        return;
    }
    let found: Vec<Vec<u64>> = elements
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let is_line = match e {
                Element::Shape(s) => matches!(s.k.as_str(), "LINE" | "ARROW" | "DOUBLE_ARROW"),
                Element::Stroke(_) => true,
                _ => false,
            };
            let Some(ends) = snap::element_anchors(e).filter(|a| is_line && a.len() == 4) else {
                return Vec::new();
            };
            (0..2u64)
                .filter(|&k| {
                    let at = (ends[k as usize * 2], ends[k as usize * 2 + 1]);
                    !elements
                        .iter()
                        .enumerate()
                        .any(|(j, other)| i != j && snap::touches(other, at, 0.5))
                })
                .collect()
        })
        .collect();
    for (e, pins) in elements.iter_mut().zip(found) {
        if let Some(x) = extra_mut(e).filter(|_| !pins.is_empty()) {
            x.insert(PINS.into(), json!(pins));
        }
    }
}

/// The extra fields of an element without any circuit marks.
pub fn plain(extra: &Extra) -> Extra {
    let mut out = extra.clone();
    for key in [PINS, XPINS, PART, WIRE, AUTO] {
        out.remove(key);
    }
    out
}

/// Removes all marks, so the automatic choice applies again.
pub fn clear_pins(elements: &mut [Element]) {
    for e in elements {
        if let Some(x) = extra_mut(e) {
            x.remove(PINS);
            x.remove(XPINS);
            x.remove(PART);
        }
    }
}

/// Makes a snippet with connection points one component.
pub fn join(elements: &mut [Element], part: &str) {
    if elements.iter().all(|e| pin_points(e).is_empty()) {
        return;
    }
    for e in elements {
        if let Some(x) = extra_mut(e) {
            x.insert(PART.into(), part.into());
        }
    }
}

/// Copies must not belong to the originals: gives every component among `elements` a new name.
pub fn renew_parts(elements: &mut [Element], namespace: &str) {
    let mut names: HashMap<String, String> = HashMap::new();
    for e in elements {
        let Some(old) = part_of(e).map(str::to_owned) else {
            continue;
        };
        let next = names.len();
        let new = names
            .entry(old)
            .or_insert_with(|| format!("{namespace}-p{next}"))
            .clone();
        if let Some(x) = extra_mut(e) {
            x.insert(PART.into(), new.into());
        }
    }
}

/// Adds the rest of every component that `ids` touches (locked elements stay out).
pub fn expand(elements: &[Element], ids: &mut Vec<String>) {
    let chosen: HashSet<&str> = ids.iter().map(String::as_str).collect();
    let parts: HashSet<&str> = elements
        .iter()
        .filter(|e| e.id().is_some_and(|id| chosen.contains(id)))
        .filter_map(part_of)
        .collect();
    if parts.is_empty() {
        return;
    }
    let more: Vec<String> = elements
        .iter()
        .filter(|e| !e.locked() && part_of(e).is_some_and(|p| parts.contains(p)))
        .filter_map(Element::id)
        .filter(|id| !chosen.contains(id))
        .map(str::to_owned)
        .collect();
    ids.extend(more);
}

/// Dissolves the components among `ids`: their elements can be selected one by one again.
pub fn split(elements: &[Element], ids: &[String]) -> Vec<Element> {
    let mut out = elements.to_vec();
    for e in &mut out {
        if e.id().is_some_and(|id| ids.iter().any(|i| i == id)) {
            if let Some(x) = extra_mut(e) {
                x.remove(PART);
            }
        }
    }
    out
}

/// Brings the connection points of an element that was just mapped (turned, mirrored) to the same places: a shape
/// may list its corners in another order afterwards (a rectangle is stored by its min and max corner), so indices and
/// positions along the outline are looked up again from the mapped points.
fn follow_map(old: &Element, new: &mut Element, map: &impl Fn(f64, f64) -> (f64, f64)) {
    let old_anchors = snap::element_anchors(old);
    let new_anchors = snap::element_anchors(new);
    if let (Some(pins), Some(old_anchors), Some(new_anchors)) = (
        extra(old)
            .and_then(|x| x.get(PINS))
            .and_then(Value::as_array),
        old_anchors,
        new_anchors,
    ) {
        let old_points = old_anchors.as_chunks::<2>().0;
        let new_points = new_anchors.as_chunks::<2>().0;
        let moved: Vec<u64> = pins
            .iter()
            .filter_map(Value::as_u64)
            .map(|index| {
                let index = index as usize;
                let Some(p) = old_points.get(index) else {
                    // The center of an ellipse stays the last index.
                    return new_points.len() as u64;
                };
                let (x, y) = map(p[0], p[1]);
                new_points
                    .iter()
                    .enumerate()
                    .min_by(|a, b| {
                        (a.1[0] - x)
                            .hypot(a.1[1] - y)
                            .total_cmp(&(b.1[0] - x).hypot(b.1[1] - y))
                    })
                    .map_or(index as u64, |(i, _)| i as u64)
            })
            .collect();
        if let Some(x) = extra_mut(new) {
            x.insert(PINS.into(), json!(moved));
        }
    }
    let old_segments = outline(old);
    let ts = manual_ts(old);
    if ts.is_empty() || old_segments.is_empty() {
        return;
    }
    let new_segments = outline(new);
    let moved: Vec<f64> = ts
        .into_iter()
        .filter_map(|t| {
            let p = point_at(&old_segments, t)?;
            let (x, y) = map(p[0], p[1]);
            let (i, _, f) = new_segments
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    let (gap, _, f) = snap::on_segment(x, y, s);
                    (i, gap, f)
                })
                .min_by(|a, b| a.1.total_cmp(&b.1))?;
            Some(i as f64 + f)
        })
        .collect();
    if let Some(x) = extra_mut(new) {
        x.insert(XPINS.into(), json!(moved));
    }
}

/// A free rotation stores a rectangle, diamond or star as a polygon, whose corners are numbered differently and which
/// has no points in the middle of its sides. Its connection points become positions along the new outline, in the same
/// order, so the wires on them still find their pin.
pub(crate) fn pins_onto_polygon(
    old: &Element,
    new: &mut Element,
    map: impl Fn(f64, f64) -> (f64, f64),
) {
    let (Element::Shape(was), Element::Shape(is)) = (old, &*new) else {
        return;
    };
    if was.k == is.k || is.k != "POLY" {
        return;
    }
    let points = pin_points(old);
    let segments = outline(new);
    if points.is_empty() || segments.is_empty() {
        return;
    }
    let ts: Vec<f64> = points
        .as_chunks::<2>()
        .0
        .iter()
        .filter_map(|p| {
            let (x, y) = map(p[0], p[1]);
            let (i, _, f) = segments
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    let (gap, _, f) = snap::on_segment(x, y, s);
                    (i, gap, f)
                })
                .min_by(|a, b| a.1.total_cmp(&b.1))?;
            Some(((i as f64 + f) * 1e6).round() / 1e6)
        })
        .collect();
    if let Some(x) = extra_mut(new) {
        x.remove(PINS);
        x.insert(XPINS.into(), json!(ts));
    }
}

/// Turns the selection a quarter clockwise, or mirrors it left to right, around the center of its frame. Unlike a free
/// rotation, rectangles stay rectangles and points stay exact.
pub fn turned(elements: &[Element], ids: &[String], mirror: bool) -> Vec<Element> {
    let targets = selection::transform_targets(elements, ids);
    let chosen = |e: &Element| e.id().is_some_and(|id| targets.contains(id));
    let Some(frame) = geom::union_bounds(elements.iter().filter(|e| chosen(e))) else {
        return elements.to_vec();
    };
    let (cx, cy) = frame.center();
    let map = |x: f64, y: f64| {
        if mirror {
            (2.0 * cx - x, y)
        } else {
            (cx - (y - cy), cy + (x - cx))
        }
    };
    let quarter = std::f64::consts::FRAC_PI_2;
    elements
        .iter()
        .map(|e| {
            if !chosen(e) {
                return e.clone();
            }
            match e {
                Element::Stroke(_) | Element::Shape(_) => {
                    let mut mapped = geom::map_element(e, map, 1.0, false);
                    follow_map(e, &mut mapped, &map);
                    mapped
                }
                Element::Comment(c) => {
                    let mut c = c.clone();
                    (c.x, c.y) = map(c.x, c.y);
                    Element::Comment(c)
                }
                _ => {
                    // Text, images and charts keep their content readable: their center moves, images and charts
                    // also turn.
                    let Some(b) = selection::bounds(e) else {
                        return e.clone();
                    };
                    let (mx, my) = b.center();
                    let (x, y) = map(mx, my);
                    let shift = Transform {
                        dx: x - mx,
                        dy: y - my,
                        ..Default::default()
                    };
                    let mut moved = selection::transform(e, shift).unwrap_or_else(|_| e.clone());
                    match &mut moved {
                        Element::Image(i) if !mirror && !crate::linked_table::keeps_shape(i) => {
                            i.set_rotation(i.rotation() + quarter);
                        }
                        Element::Diagram(g) if !mirror => {
                            g.rot = Some(g.rot.unwrap_or(0.0) + quarter);
                        }
                        _ => {}
                    }
                    moved
                }
            }
        })
        .collect()
}

/// Shortest stroke that can become a wire (one and a half raster steps): shorter ones are writing.
const MIN_WIRE: f64 = 1.5 * GRID;
/// A sideways offset below this many page points between two connection points is not a jog in the wire: pins of
/// components placed by hand are rarely exactly in line, and a step of a pixel or two looks like a mistake while a
/// stretch that is a hair off the level is invisible.
const JOG: f64 = 2.0;
/// A segment counts as level or upright up to this slope (about 25°).
const SLOPE: f64 = 0.47;

/// Corner points of a stroke (Ramer-Douglas-Peucker).
fn corners(points: &[[f64; 2]], tolerance: f64, out: &mut Vec<[f64; 2]>) {
    let (Some(&a), Some(&b)) = (points.first(), points.last()) else {
        return;
    };
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let length = dx.hypot(dy);
    let far = points
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let d = if length < 1e-9 {
                (p[0] - a[0]).hypot(p[1] - a[1])
            } else {
                ((p[0] - a[0]) * dy - (p[1] - a[1]) * dx).abs() / length
            };
            (i, d)
        })
        .max_by(|a, b| a.1.total_cmp(&b.1));
    match far {
        Some((i, d)) if d > tolerance && i > 0 && i + 1 < points.len() => {
            corners(&points[..=i], tolerance, out);
            out.pop();
            corners(&points[i..], tolerance, out);
        }
        _ => out.extend([a, b]),
    }
}

/// A hand-drawn stroke as a right-angled wire (schematic mode): `p` = x, y, pressure triples. Only strokes that
/// start at a connection point or line and consist of at most six level and upright stretches become wires; anything
/// else is writing (`None`). Returns the corner points, ends connected.
pub fn wire_from_stroke(scene: &snap::Scene, p: &[f64], radius: f64) -> Option<Vec<[f64; 2]>> {
    let points: Vec<[f64; 2]> = p.as_chunks::<3>().0.iter().map(|q| [q[0], q[1]]).collect();
    let start = *points.first()?;
    let end = *points.last()?;
    let drawn: f64 = points
        .windows(2)
        .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
        .sum();
    if !(drawn.is_finite() && drawn >= MIN_WIRE) || !scene.connects(start[0], start[1], radius) {
        return None;
    }
    let tolerance = radius.clamp(5.0, 10.0);
    let mut chain = Vec::new();
    corners(&points, tolerance, &mut chain);
    // Stretches: (coordinate shared by their points: 1 = level, 0 = upright; sum of it weighted by length; length).
    let mut runs: Vec<(usize, f64, f64)> = Vec::new();
    for w in chain.windows(2) {
        let (dx, dy) = ((w[1][0] - w[0][0]).abs(), (w[1][1] - w[0][1]).abs());
        let length = dx.hypot(dy);
        let axis = if dy <= dx * SLOPE {
            1
        } else if dx <= dy * SLOPE {
            0
        } else if length < 3.0 * tolerance {
            // The rounding of a corner drawn by hand.
            continue;
        } else {
            return None;
        };
        if length < 1.2 * tolerance {
            continue;
        }
        let middle = (w[0][axis] + w[1][axis]) / 2.0;
        match runs.last_mut() {
            Some(run) if run.0 == axis => {
                run.1 += middle * length;
                run.2 += length;
            }
            _ => runs.push((axis, middle * length, length)),
        }
    }
    if runs.is_empty() || runs.len() > 6 {
        return None;
    }
    let at: Vec<(usize, f64)> = runs.iter().map(|r| (r.0, r.1 / r.2)).collect();
    let on_run = |mut point: [f64; 2], run: (usize, f64)| {
        point[run.0] = run.1;
        point
    };
    let mut wire = vec![on_run(start, at[0])];
    wire.extend(
        at.windows(2)
            .map(|w| on_run(on_run([0.0, 0.0], w[0]), w[1])),
    );
    wire.push(on_run(end, at[at.len() - 1]));
    let free_end = !scene.connects(end[0], end[1], radius);
    scene.connect_wire(&mut wire, radius);
    let last = wire.len() - 1;
    if free_end {
        // A loose end stops on the grid and stays in line with its stretch.
        let shared = at[at.len() - 1].0;
        wire[last][shared] = wire[last - 1][shared];
        let (x, y) = scene.grid_point(wire[last][0], wire[last][1]);
        wire[last][1 - shared] = [x, y][1 - shared];
    }
    // Both ends are fixed where they connect: bend once more where a stretch would be slanted.
    let mut out = vec![wire[0]];
    for (i, &next) in wire.iter().enumerate().skip(1) {
        let previous = out[out.len() - 1];
        let (dx, dy) = ((next[0] - previous[0]).abs(), (next[1] - previous[1]).abs());
        if dx > 1e-6 && dy > 1e-6 && dx.min(dy) >= JOG {
            let shared = at[(i - 1).min(at.len() - 1)].0;
            let mut bend = next;
            bend[shared] = previous[shared];
            out.push(bend);
        }
        out.push(next);
    }
    out.dedup_by(|a, b| (a[0] - b[0]).hypot(a[1] - b[1]) < 0.5);
    (out.len() >= 2).then_some(out)
}

/// Radius of an automatic junction dot, only a little more than the wire itself (the outline adds half a width).
fn dot_radius(width: f64) -> f64 {
    (0.8 * width).max(0.15)
}

/// A junction dot for a branch at `at`, a component of its own.
pub fn junction(at: [f64; 2], color: i64, width: f64, id: &str) -> Option<Element> {
    let r = dot_radius(width);
    let mut value = json!({
        "t": "f", "id": id, "k": "ELLIPSE", "pen": "BALLPOINT", "c": color, "w": width, "f": color,
        "p": [at[0], at[1], at[0] + r, at[1], at[0], at[1] + r]
    });
    value[PINS] = json!([4]);
    value[PART] = json!(id);
    value[AUTO] = json!(true);
    serde_json::from_value(value).ok()
}

/// Marks a newly drawn line as a wire.
pub fn mark_wire(e: &mut Element) {
    if wire_ends(e).is_some() {
        if let Some(x) = extra_mut(e) {
            x.insert(WIRE.into(), json!(true));
        }
    }
}

fn drawn_wire(e: &Element) -> bool {
    extra(e).and_then(|x| x.get(WIRE)).and_then(Value::as_bool) == Some(true)
}

fn auto_dot(e: &Element) -> bool {
    extra(e).and_then(|x| x.get(AUTO)).and_then(Value::as_bool) == Some(true)
}

/// Positions along a wire (0 = first end, 1 = second end, in between = a branch in its middle) where the user deleted
/// the automatic junction dot: no dot is set there again as long as the branch stays. Stored relative to the wire, so
/// the mark moves, scales and turns with it. Older versions ignore the key.
pub const NODOT: &str = "nodot";

fn mark_ts(e: &Element) -> Vec<f64> {
    extra(e)
        .and_then(|x| x.get(NODOT))
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_f64).collect())
        .unwrap_or_default()
}

fn set_marks(e: &mut Element, ts: &[f64]) {
    let Some(x) = extra_mut(e) else {
        return;
    };
    if ts.is_empty() {
        x.remove(NODOT);
    } else {
        x.insert(NODOT.into(), json!(ts));
    }
}

fn along(ends: [[f64; 2]; 2], t: f64) -> [f64; 2] {
    [
        ends[0][0] + (ends[1][0] - ends[0][0]) * t,
        ends[0][1] + (ends[1][1] - ends[0][1]) * t,
    ]
}

/// Where `p` lies along the wire, 0 to 1.
fn param(ends: [[f64; 2]; 2], p: [f64; 2]) -> f64 {
    let (dx, dy) = (ends[1][0] - ends[0][0], ends[1][1] - ends[0][1]);
    let l2 = (dx * dx + dy * dy).max(1e-9);
    (((p[0] - ends[0][0]) * dx + (p[1] - ends[0][1]) * dy) / l2).clamp(0.0, 1.0)
}

/// The marked points of a wire in page coordinates.
fn vetoes(e: &Element) -> Vec<[f64; 2]> {
    let Some(ends) = wire_ends(e) else {
        return Vec::new();
    };
    mark_ts(e).into_iter().map(|t| along(ends, t)).collect()
}

/// Call after elements were removed: for every automatic junction dot of `before` that is gone from `after`, the wires
/// that meet there remember "no dot here", so [`tidy_junctions`] does not bring it back.
pub fn forbid_dots(before: &[Element], after: &mut [Element]) {
    let kept: HashSet<&str> = after.iter().filter_map(Element::id).collect();
    let gone: Vec<[f64; 2]> = before
        .iter()
        .filter(|e| auto_dot(e) && e.id().is_some_and(|id| !kept.contains(id)))
        .filter_map(|e| points_of(e).first().copied())
        .collect();
    if gone.is_empty() {
        return;
    }
    for e in after.iter_mut() {
        let Some(ends) = wire_ends(e) else {
            continue;
        };
        let mut ts = mark_ts(e);
        let before_len = ts.len();
        for &p in &gone {
            let touches = ends.iter().any(|&q| near(p, q)) || inside(p, ends);
            if touches && !ts.iter().any(|&t| near(along(ends, t), p)) {
                ts.push(param(ends, p));
            }
        }
        if ts.len() != before_len {
            set_marks(e, &ts);
        }
    }
}

/// Keeps the marks whose branch still exists. A wire that was mirrored has its ends swapped: its marks are turned
/// around. The rest (wires moved apart, branches removed) is dropped.
fn tidy_marks(elements: &mut [Element], spots: &[[f64; 2]]) {
    for e in elements.iter_mut() {
        let ts = mark_ts(e);
        if ts.is_empty() {
            continue;
        }
        let ends = wire_ends(e);
        let at_spot = |t: f64| ends.is_some_and(|w| spots.iter().any(|&s| near(s, along(w, t))));
        let live: Vec<f64> = ts
            .iter()
            .filter_map(|&t| {
                if at_spot(t) {
                    Some(t)
                } else if at_spot(1.0 - t) {
                    Some(1.0 - t)
                } else {
                    None
                }
            })
            .collect();
        if live != ts {
            set_marks(e, &live);
        }
    }
}

/// A junction dot, automatic or placed by hand: a filled ellipse whose only pin is its center.
fn dot(e: &Element) -> bool {
    matches!(e, Element::Shape(s) if s.k == "ELLIPSE" && s.f.is_some())
        && extra(e).and_then(|x| x.get(PINS)).and_then(Value::as_array) == Some(&vec![json!(4)])
}

/// Sets a junction dot wherever at least three connections meet, one of them a drawn wire (a wire ending on another
/// one, three wire ends, two wires on a pin) and takes automatic dots away where that is no longer so. Crossing wires stay unconnected.
pub fn tidy_junctions(elements: &mut Vec<Element>) {
    let circuit = wire_ids(elements);
    let wires: Vec<([[f64; 2]; 2], i64, f64)> = elements
        .iter()
        .filter_map(|e| match (ends_in(e, &circuit), e) {
            (Some(ends), Element::Shape(s)) => Some((ends, s.c, s.w)),
            _ => None,
        })
        .collect();
    let pins: Vec<[f64; 2]> = elements
        .iter()
        .filter(|e| !dot(e))
        .flat_map(points_of)
        .collect();
    let drawn: Vec<[[f64; 2]; 2]> = elements
        .iter()
        .filter(|e| drawn_wire(e))
        .filter_map(wire_ends)
        .collect();
    // Dots saved inside a snippet belong to its drawing: only dots on their own are ever taken away.
    let mut members: HashMap<String, usize> = HashMap::new();
    for part in elements.iter().filter_map(part_of) {
        *members.entry(part.to_owned()).or_default() += 1;
    }
    let alone = |e: &Element| part_of(e).is_none_or(|p| members.get(p) == Some(&1));
    // (position, color, width, a newly drawn wire takes part)
    let mut branches: Vec<([f64; 2], i64, f64, bool)> = Vec::new();
    let candidates = wires
        .iter()
        .flat_map(|w| w.0.map(|p| (p, w.1, w.2)))
        .collect::<Vec<_>>();
    // A pin in the middle of a wire branches off there, too.
    let on_wires = pins.iter().filter_map(|&p| {
        let wire = wires.iter().find(|w| inside(p, w.0))?;
        Some((p, wire.1, wire.2))
    });
    let candidates: Vec<_> = candidates.into_iter().chain(on_wires).collect();
    for (at, color, width) in candidates {
        if branches.iter().any(|b| near(b.0, at)) {
            continue;
        }
        let meeting: usize = wires
            .iter()
            .map(|w| {
                if inside(at, w.0) {
                    2
                } else {
                    w.0.iter().filter(|&&q| near(q, at)).count()
                }
            })
            .sum::<usize>()
            + pins.iter().filter(|&&p| near(p, at)).count();
        let wired = drawn
            .iter()
            .any(|&w| inside(at, w) || w.iter().any(|&q| near(q, at)));
        if meeting >= 3 {
            branches.push((at, color, width, wired));
        }
    }
    // Three or more components meeting at their connection points, with no wire between them, branch as well.
    let owned: Vec<([f64; 2], String, i64, f64)> = elements
        .iter()
        .filter(|e| !dot(e))
        .flat_map(|e| {
            let owner = part_of(e).or(e.id()).unwrap_or_default().to_owned();
            let (c, w) = match e {
                Element::Shape(s) => (s.c, s.w),
                Element::Stroke(s) => (s.c, s.w),
                _ => (0, 1.4),
            };
            points_of(e)
                .into_iter()
                .map(move |p| (p, owner.clone(), c, w))
        })
        .collect();
    for (at, _, color, width) in &owned {
        if branches.iter().any(|b| near(b.0, *at)) {
            continue;
        }
        let mut owners: Vec<&str> = owned
            .iter()
            .filter(|o| near(o.0, *at))
            .map(|o| o.1.as_str())
            .collect();
        owners.sort_unstable();
        owners.dedup();
        if owners.len() >= 3 {
            branches.push((*at, *color, *width, true));
        }
    }
    let center = |e: &Element| points_of(e).first().copied();
    // Places where the user took the dot away: they stay without one while the branch exists. Marks of branches that
    // are gone are dropped first.
    let spots: Vec<[f64; 2]> = branches.iter().map(|b| b.0).collect();
    tidy_marks(elements, &spots);
    let vetoed: Vec<[f64; 2]> = elements.iter().flat_map(vetoes).collect();
    let forbidden = |at: [f64; 2]| vetoed.iter().any(|&m| near(m, at));
    // Dots of another size (wire width changed, older versions) are set anew.
    let fits = |e: &Element, width: f64| {
        matches!(e, Element::Shape(s) if s.p.len() == 6
        && ((s.p[2] - s.p[0]) - dot_radius(width)).abs() < 0.05)
    };
    // Existing dots stay as long as their branch does, also on wires drawn before wires were marked.
    let mut resize: Vec<[f64; 2]> = Vec::new();
    let removed: Vec<bool> = elements
        .iter()
        .map(|e| {
            if !auto_dot(e) || !alone(e) {
                return false;
            }
            let Some(c) = center(e) else {
                return false;
            };
            match branches.iter().find(|b| near(b.0, c)) {
                None => true,
                Some(b) if forbidden(b.0) => true,
                Some(b) if !fits(e, b.2) => {
                    resize.push(b.0);
                    true
                }
                Some(_) => false,
            }
        })
        .collect();
    let mut removed = removed.into_iter();
    elements.retain(|_| !removed.next().unwrap_or(false));
    let mut n = 0;
    for (at, color, width, wired) in branches {
        if forbidden(at) || (!wired && !resize.iter().any(|&r| near(r, at))) {
            continue;
        }
        if elements
            .iter()
            .any(|e| dot(e) && center(e).is_some_and(|c| near(c, at)))
        {
            continue;
        }
        let id = loop {
            n += 1;
            let id = format!("junction-{n}");
            if elements.iter().all(|e| e.id() != Some(&id)) {
                break id;
            }
        };
        elements.extend(junction(at, color, width, &id));
    }
}

/// For dragging a single wire between two others: the axis along which it must not move (0 = x, 1 = y), so that a
/// middle stretch slides sideways and its neighbours only get longer or shorter.
pub fn slide_axis(elements: &[Element], moving: &HashSet<String>) -> Option<usize> {
    let mut chosen = elements
        .iter()
        .filter(|e| !dot(e) && e.id().is_some_and(|id| moving.contains(id)));
    let wire = chosen.next()?;
    if chosen.next().is_some() {
        return None;
    }
    let wires = wire_ids(elements);
    let ends = ends_in(wire, &wires)?;
    let shared = [1, 0]
        .into_iter()
        .find(|&k| (ends[0][k] - ends[1][k]).abs() < 0.5)?;
    let held = ends.iter().all(|&at| {
        elements
            .iter()
            .filter(|e| e.id() != wire.id())
            .filter_map(|e| ends_in(e, &wires))
            .any(|w| w.iter().any(|&q| near(q, at)) || inside(at, w))
    });
    // A level wire (shared y) moves up and down only, an upright one left and right only.
    held.then_some(1 - shared)
}

/// A wire: a plain line that belongs to no component.
fn wire_ends(e: &Element) -> Option<[[f64; 2]; 2]> {
    let Element::Shape(s) = e else {
        return None;
    };
    match s.p[..] {
        [x0, y0, x1, y1] if s.k == "LINE" && part_of(e).is_none() => Some([[x0, y0], [x1, y1]]),
        _ => None,
    }
}

/// Symbols on a wire (user request, 2026-12-10): at a loose end, as terminal symbols, or along the wire (direction of
/// current). Stored on the wire as `[[t, code], …]`, `t` = position along the wire from 0 (first end) to 1 (second
/// end), so the marks move, scale and turn with it. Older versions ignore the key.
pub const MARKS: &str = "wmarks";
/// Position of the mark at the first end, at the second end and in the middle of a wire.
pub const START: f64 = 0.0;
pub const END: f64 = 1.0;
pub const MIDDLE: f64 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkKind {
    /// Empty circle.
    Ring,
    /// Filled circle.
    Dot,
    /// Arrow in the direction of the wire (first end to second end).
    Forward,
    /// Arrow against it.
    Backward,
}

impl MarkKind {
    fn code(self) -> &'static str {
        match self {
            Self::Ring => "ring",
            Self::Dot => "dot",
            Self::Forward => "fwd",
            Self::Backward => "back",
        }
    }
    fn of_code(code: &str) -> Option<Self> {
        Some(match code {
            "ring" => Self::Ring,
            "dot" => Self::Dot,
            "fwd" => Self::Forward,
            "back" => Self::Backward,
            _ => return None,
        })
    }
    /// Tapping an arrow turns it around; other symbols stay.
    pub fn flipped(self) -> Self {
        match self {
            Self::Forward => Self::Backward,
            Self::Backward => Self::Forward,
            other => other,
        }
    }
    pub fn is_arrow(self) -> bool {
        matches!(self, Self::Forward | Self::Backward)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WireMark {
    pub t: f64,
    pub kind: MarkKind,
}

/// A wire drawn in schematic mode (a single straight piece).
pub fn is_wire(e: &Element) -> bool {
    drawn_wire(e) && wire_ends(e).is_some()
}

/// Whether the element carries marks (cheap: used on every drawn line).
/// Radius of the end symbols of a wire, stored so that it grows and shrinks when the wire is scaled (the line width
/// stays); without it the size follows the line width.
pub const MARK_SIZE: &str = "msz";

pub fn mark_radius(s: &crate::model::Shape) -> f64 {
    s.extra
        .get(MARK_SIZE)
        .and_then(Value::as_f64)
        .filter(|r| r.is_finite() && *r > 0.0)
        .unwrap_or_else(|| (2.2 * s.w).max(0.12 * GRID))
}

pub fn has_marks(e: &Element) -> bool {
    matches!(e, Element::Shape(s) if s.k == "LINE" && s.extra.contains_key(MARKS))
}

pub fn wire_marks(e: &Element) -> Vec<WireMark> {
    let Some(list) = extra(e)
        .and_then(|x| x.get(MARKS))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|item| {
            let item = item.as_array()?;
            Some(WireMark {
                t: item
                    .first()?
                    .as_f64()
                    .filter(|t| t.is_finite())?
                    .clamp(0.0, 1.0),
                kind: MarkKind::of_code(item.get(1)?.as_str()?)?,
            })
        })
        .collect()
}

/// The mark at position `t` (marks closer than this belong to the same slot).
pub fn mark_at(e: &Element, t: f64) -> Option<MarkKind> {
    wire_marks(e)
        .into_iter()
        .find(|m| (m.t - t).abs() < 0.02)
        .map(|m| m.kind)
}

/// Sets the mark at `t` (replacing the one in the same slot), or removes it with `None`.
pub fn put_mark(e: &mut Element, t: f64, kind: Option<MarkKind>) {
    if !is_wire(e) {
        return;
    }
    let mut marks = wire_marks(e);
    marks.retain(|m| (m.t - t).abs() >= 0.02);
    if let Some(kind) = kind {
        marks.push(WireMark {
            t: t.clamp(0.0, 1.0),
            kind,
        });
    }
    marks.sort_by(|a, b| a.t.total_cmp(&b.t));
    if let Some(x) = extra_mut(e) {
        if marks.is_empty() {
            x.remove(MARKS);
        } else {
            x.insert(
                MARKS.into(),
                Value::Array(marks.iter().map(|m| json!([m.t, m.kind.code()])).collect()),
            );
        }
    }
}

/// What is drawn for a mark, in page coordinates.
#[derive(Clone, Debug, PartialEq)]
pub enum MarkShape {
    Circle {
        center: [f64; 2],
        r: f64,
        filled: bool,
    },
    Triangle([[f64; 2]; 3]),
}

/// The wire as it is drawn: at an end with an empty ring the line stops at the ring, so it does not show through
/// it. `None` when nothing changes.
pub fn trimmed_for_marks(e: &Element) -> Option<Element> {
    let (Some(ends), Element::Shape(s)) = (wire_ends(e), e) else {
        return None;
    };
    let (dx, dy) = (ends[1][0] - ends[0][0], ends[1][1] - ends[0][1]);
    let length = dx.hypot(dy);
    if length < 1e-6 {
        return None;
    }
    let forward = [dx / length, dy / length];
    let r = mark_radius(s).min(length / 3.0);
    // From the end point to the ring's near edge (the ring is centered `r - w/2` inside the end).
    let cut = (2.0 * r - s.w / 2.0).min(length / 2.0);
    let mut shape = s.clone();
    let mut changed = false;
    for m in wire_marks(e)
        .into_iter()
        .filter(|m| m.kind == MarkKind::Ring)
    {
        if m.t <= 1e-6 {
            shape.p[0] += forward[0] * cut;
            shape.p[1] += forward[1] * cut;
            changed = true;
        } else if m.t >= 1.0 - 1e-6 {
            shape.p[2] -= forward[0] * cut;
            shape.p[3] -= forward[1] * cut;
            changed = true;
        }
    }
    changed.then_some(Element::Shape(shape))
}

/// The symbols of a wire. At an end they lie on the wire, touching its end point (a ring with its edge, an arrow with its tip or its
/// base); along the wire they are centered on it.
pub fn mark_shapes(e: &Element) -> Vec<MarkShape> {
    let (Some(ends), Element::Shape(s)) = (wire_ends(e), e) else {
        return Vec::new();
    };
    let (dx, dy) = (ends[1][0] - ends[0][0], ends[1][1] - ends[0][1]);
    let length = dx.hypot(dy);
    if length < 1e-6 {
        return Vec::new();
    }
    let forward = [dx / length, dy / length];
    let r = mark_radius(s).min(length / 3.0);
    let (arrow_len, arrow_half) = (2.4 * r, 1.25 * r);
    let mut out = Vec::new();
    for m in wire_marks(e) {
        let at = along(ends, m.t);
        let end_side = if m.t <= 1e-6 {
            Some(-1.0)
        } else if m.t >= 1.0 - 1e-6 {
            Some(1.0)
        } else {
            None
        };
        let arrow_dir = match m.kind {
            MarkKind::Backward => -1.0,
            _ => 1.0,
        };
        match m.kind {
            MarkKind::Ring | MarkKind::Dot => {
                let center = match end_side {
                    Some(side) => {
                        // The circle reaches the outermost point of the drawn wire (its end cap, half a line
                        // width beyond the end point), so no stub sticks out below it.
                        let reach = r - s.w / 2.0;
                        [
                            at[0] - forward[0] * side * reach,
                            at[1] - forward[1] * side * reach,
                        ]
                    }
                    None => at,
                };
                out.push(MarkShape::Circle {
                    center,
                    r,
                    filled: m.kind == MarkKind::Dot,
                });
            }
            MarkKind::Forward | MarkKind::Backward => {
                let dir = [forward[0] * arrow_dir, forward[1] * arrow_dir];
                let side = [-dir[1], dir[0]];
                // Tip and base along the arrow's direction.
                let (tip, base) = match end_side {
                    Some(outward) => {
                        let beyond = [
                            at[0] - forward[0] * outward * arrow_len,
                            at[1] - forward[1] * outward * arrow_len,
                        ];
                        if dir[0] * forward[0] * outward + dir[1] * forward[1] * outward > 0.0 {
                            // Points away from the wire: the tip sits on the end, the arrow lies on the wire.
                            (at, beyond)
                        } else {
                            // Points into the wire: the base sits on the end.
                            (beyond, at)
                        }
                    }
                    None => (
                        [
                            at[0] + dir[0] * arrow_len / 2.0,
                            at[1] + dir[1] * arrow_len / 2.0,
                        ],
                        [
                            at[0] - dir[0] * arrow_len / 2.0,
                            at[1] - dir[1] * arrow_len / 2.0,
                        ],
                    ),
                };
                out.push(MarkShape::Triangle([
                    tip,
                    [
                        base[0] + side[0] * arrow_half,
                        base[1] + side[1] * arrow_half,
                    ],
                    [
                        base[0] - side[0] * arrow_half,
                        base[1] - side[1] * arrow_half,
                    ],
                ]));
            }
        }
    }
    out
}

/// How far apart two points of a circuit may be and still be connected. Snapping makes connections exact; the small
/// value also keeps schematics apart that were made much smaller.
const TOUCH: f64 = 0.12;

fn near(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).hypot(a[1] - b[1]) < TOUCH
}

/// Strictly between the ends of an axis-parallel or slanted line.
fn inside(point: [f64; 2], line: [[f64; 2]; 2]) -> bool {
    let (dx, dy) = (line[1][0] - line[0][0], line[1][1] - line[0][1]);
    let l2 = dx * dx + dy * dy;
    if l2 < 1e-9 || near(point, line[0]) || near(point, line[1]) {
        return false;
    }
    let t = ((point[0] - line[0][0]) * dx + (point[1] - line[0][1]) * dy) / l2;
    let off = ((point[0] - line[0][0]) * dy - (point[1] - line[0][1]) * dx).abs() / l2.sqrt();
    (0.0..=1.0).contains(&t) && off < TOUCH
}

fn points_of(e: &Element) -> Vec<[f64; 2]> {
    pin_points(e).as_chunks::<2>().0.to_vec()
}

/// Do two lines connect: an end of one on an end or on the middle of the other?
fn linked(a: [[f64; 2]; 2], b: [[f64; 2]; 2]) -> bool {
    a.iter()
        .any(|&p| b.iter().any(|&q| near(p, q)) || inside(p, b))
        || b.iter().any(|&q| inside(q, a))
}

/// The lines that belong to a circuit: those drawn as wires and those ending on or passing a connection point of a
/// component, with everything connected to them. Other lines (axes, underlines, geometry) are left alone.
pub fn wire_ids(elements: &[Element]) -> HashSet<String> {
    let pins: Vec<[f64; 2]> = elements
        .iter()
        .filter(|e| !dot(e))
        .flat_map(points_of)
        .collect();
    let mut open: Vec<(&str, [[f64; 2]; 2])> = Vec::new();
    let mut found: Vec<[[f64; 2]; 2]> = Vec::new();
    let mut ids = HashSet::new();
    for e in elements {
        let (Some(id), Some(ends)) = (e.id(), wire_ends(e)) else {
            continue;
        };
        let on_pin = pins
            .iter()
            .any(|&p| ends.iter().any(|&q| near(p, q)) || inside(p, ends));
        if drawn_wire(e) || on_pin {
            ids.insert(id.to_owned());
            found.push(ends);
        } else {
            open.push((id, ends));
        }
    }
    let mut next = 0;
    while next < found.len() {
        let wire = found[next];
        next += 1;
        open.retain(|&(id, ends)| {
            let joins = linked(wire, ends);
            if joins {
                ids.insert(id.to_owned());
                found.push(ends);
            }
            !joins
        });
    }
    ids
}

/// The elements a new wire may start at or end on: components and wires.
pub fn circuit(elements: &[Element]) -> Vec<Element> {
    let wires = wire_ids(elements);
    elements
        .iter()
        .filter(|e| part_of(e).is_some() || e.id().is_some_and(|id| wires.contains(id)))
        .cloned()
        .collect()
}

/// The ends of `e` if it is one of the circuit's lines `wires`.
fn ends_in(e: &Element, wires: &HashSet<String>) -> Option<[[f64; 2]; 2]> {
    e.id()
        .filter(|id| wires.contains(*id))
        .and_then(|_| wire_ends(e))
}

/// Wires that end on a connection point or wire end of the elements `moving` (they come along).
pub fn attached_wires(elements: &[Element], moving: &HashSet<String>) -> HashSet<String> {
    let moved = |e: &Element| e.id().is_some_and(|id| moving.contains(id));
    let wires = wire_ids(elements);
    let points: Vec<[f64; 2]> = elements
        .iter()
        .filter(|e| moved(e))
        .flat_map(|e| {
            let mut points = points_of(e);
            points.extend(ends_in(e, &wires).into_iter().flatten());
            points
        })
        .collect();
    elements
        .iter()
        .filter(|e| !moved(e))
        .filter(|e| {
            dot(e)
                && points_of(e)
                    .iter()
                    .any(|c| points.iter().any(|&p| near(*c, p)))
                || ends_in(e, &wires)
                    .is_some_and(|ends| points.iter().any(|p| ends.iter().any(|&q| near(*p, q))))
        })
        .filter_map(|e| e.id().map(str::to_owned))
        .collect()
}

/// Wires follow moved components (schematic mode): every wire that ended on a connection point which differs between
/// `before` and `after` ends there again. Level and upright wires stay so: the neighbouring stretch gets longer or
/// shorter, and where an end cannot give way (a pin, a branch) the wire gets a corner.
pub fn follow(before: &[Element], after: &mut Vec<Element>) {
    let now: HashMap<&str, usize> = after
        .iter()
        .enumerate()
        .filter_map(|(i, e)| e.id().map(|id| (id, i)))
        .collect();
    let mut moves: Vec<([f64; 2], [f64; 2])> = Vec::new();
    let mut changed: HashSet<usize> = HashSet::new();
    for old in before {
        let Some(&i) = old.id().and_then(|id| now.get(id)) else {
            continue;
        };
        if after[i] == *old {
            continue;
        }
        changed.insert(i);
        moves.extend(
            points_of(old)
                .into_iter()
                .zip(points_of(&after[i]))
                .filter(|(a, b)| !near(*a, *b)),
        );
    }
    let circuit = wire_ids(before);
    let wires: Vec<usize> = (0..after.len())
        .filter(|i| !changed.contains(i) && ends_in(&after[*i], &circuit).is_some())
        .collect();
    // Pins that stay where they are and hold a wire.
    let still: Vec<[f64; 2]> = after
        .iter()
        .enumerate()
        .filter(|(i, e)| !changed.contains(i) && !dot(e))
        .flat_map(|(_, e)| points_of(e))
        .collect();
    // Moved wires take what hangs on them along; where something else holds an end, a link keeps the connection.
    let mut links: Vec<(usize, [f64; 2], [f64; 2])> = Vec::new();
    for old in before {
        let Some(&i) = old.id().and_then(|id| now.get(id)) else {
            continue;
        };
        let (true, Some(was), Some(is)) = (
            changed.contains(&i),
            ends_in(old, &circuit),
            wire_ends(&after[i]),
        ) else {
            continue;
        };
        for (from, to) in was.into_iter().zip(is) {
            if near(from, to) {
                continue;
            }
            let held = still.iter().any(|&p| near(p, from))
                || wires
                    .iter()
                    .filter_map(|&j| wire_ends(&after[j]))
                    .any(|w| inside(from, w));
            if held {
                links.push((i, from, to));
            } else {
                moves.push((from, to));
            }
        }
        // Branches onto the middle of the moved wire.
        let shift = [is[0][0] - was[0][0], is[0][1] - was[0][1]];
        for &j in &wires {
            for q in wire_ends(&after[j]).into_iter().flatten() {
                if inside(q, was) {
                    moves.push((q, [q[0] + shift[0], q[1] + shift[1]]));
                }
            }
        }
    }
    if moves.is_empty() && links.is_empty() {
        return;
    }
    let target = |p: [f64; 2]| moves.iter().find(|(from, _)| near(*from, p)).map(|m| m.1);
    // Plan on the original positions, so wires handled earlier do not hide connections of later ones.
    let original: HashMap<usize, [[f64; 2]; 2]> = wires
        .iter()
        .filter_map(|&i| wire_ends(&after[i]).map(|e| (i, e)))
        .collect();
    let fixed_pins: Vec<[f64; 2]> = after
        .iter()
        .filter(|e| !dot(e))
        .flat_map(points_of)
        .collect();
    let mut added: Vec<Element> = Vec::new();
    let set = |e: &mut Element, ends: [[f64; 2]; 2]| {
        if let Element::Shape(s) = e {
            s.p = vec![ends[0][0], ends[0][1], ends[1][0], ends[1][1]];
        }
    };
    for &i in &wires {
        let start = original[&i];
        let goals = [target(start[0]), target(start[1])];
        if goals.iter().all(Option::is_none) {
            continue;
        }
        let Some(mut ends) = wire_ends(&after[i]) else {
            continue;
        };
        // 1 = level, 0 = upright, `None` = slanted: that one simply stretches.
        let shared = [1, 0]
            .into_iter()
            .find(|&k| (start[0][k] - start[1][k]).abs() < 0.5);
        let mut corner = None;
        match (goals[0], goals[1]) {
            (Some(a), Some(b)) => {
                ends = [a, b];
                if let Some(k) = shared.filter(|&k| (a[k] - b[k]).abs() > JOG) {
                    let mut bend = b;
                    bend[k] = a[k];
                    corner = Some(bend);
                }
            }
            _ => {
                let moved = usize::from(goals[0].is_none());
                let Some(goal) = goals[moved] else {
                    continue;
                };
                let other = 1 - moved;
                let anchor = ends[other];
                ends[moved] = goal;
                if let Some(k) = shared.filter(|&k| (goal[k] - anchor[k]).abs() > JOG) {
                    // May the other end slide along? Only if nothing holds it there.
                    let held = fixed_pins.iter().any(|p| near(*p, anchor))
                        || wires.iter().filter(|&&j| j != i).any(|&j| {
                            let w = original[&j];
                            let meets = w.iter().any(|&q| near(q, anchor));
                            // A neighbour has to run across, so sliding only changes its length.
                            (meets && (w[0][1 - k] - w[1][1 - k]).abs() > 0.5)
                                || inside(anchor, w)
                                || w.iter().any(|&q| inside(q, start))
                        });
                    if held {
                        let mut bend = goal;
                        bend[k] = anchor[k];
                        corner = Some(bend);
                    } else {
                        let mut slid = anchor;
                        slid[k] = goal[k];
                        ends[other] = slid;
                        for &j in wires.iter().filter(|&&j| j != i) {
                            if let Some(mut next) = wire_ends(&after[j]) {
                                let mut touched = false;
                                for q in &mut next {
                                    if near(*q, anchor) {
                                        *q = slid;
                                        touched = true;
                                    }
                                }
                                if touched {
                                    set(&mut after[j], next);
                                }
                            }
                        }
                    }
                }
            }
        }
        match corner {
            Some(bend) => {
                // Two stretches that meet at the corner.
                set(&mut after[i], [ends[0], bend]);
                let mut second = after[i].clone();
                set(&mut second, [bend, ends[1]]);
                let base = second.id().unwrap_or("w").to_owned();
                let mut n = 1;
                let mut id = format!("{base}-j{n}");
                while after.iter().chain(&added).any(|e| e.id() == Some(&id)) {
                    n += 1;
                    id = format!("{base}-j{n}");
                }
                second.set_id(id);
                mark_wire(&mut second);
                added.push(second);
            }
            None => set(&mut after[i], ends),
        }
    }
    for (i, from, to) in links {
        let bend = [to[0], from[1]];
        for (a, b) in [(from, bend), (bend, to)] {
            if near(a, b) {
                continue;
            }
            let mut link = after[i].clone();
            set(&mut link, [a, b]);
            let base = link.id().unwrap_or("w").to_owned();
            let mut n = 1;
            let mut id = format!("{base}-l{n}");
            while after.iter().chain(&added).any(|e| e.id() == Some(&id)) {
                n += 1;
                id = format!("{base}-l{n}");
            }
            link.set_id(id);
            mark_wire(&mut link);
            added.push(link);
        }
    }
    after.extend(added);
    // Stretches that shrank to nothing disappear.
    let long: HashSet<&str> = before
        .iter()
        .filter(|e| ends_in(e, &circuit).is_some_and(|ends| !near(ends[0], ends[1])))
        .filter_map(Element::id)
        .collect();
    let own: HashSet<String> = changed
        .iter()
        .filter_map(|&i| after[i].id().map(str::to_owned))
        .collect();
    after.retain(|e| {
        !(e.id()
            .is_some_and(|id| long.contains(id) && !own.contains(id))
            && wire_ends(e).is_some_and(|ends| near(ends[0], ends[1])))
    });
}

/// The wires that move while components or wires are dragged, for showing them live. Gathered once when grabbing:
/// each step only looks at these, however full the page is.
pub struct LiveWires {
    base: Vec<Element>,
    moving: HashSet<String>,
}

impl LiveWires {
    /// `None` if nothing hangs on the moved elements.
    pub fn new(elements: &[Element], moving: &HashSet<String>) -> Option<Self> {
        let attached = attached_wires(elements, moving);
        if attached.is_empty() {
            return None;
        }
        let wires = wire_ids(elements);
        let mut chosen: HashSet<String> = attached.union(moving).cloned().collect();
        // Neighbours of the neighbours: their ends slide along, or hold an end in place.
        for _ in 0..2 {
            let ends: Vec<[f64; 2]> = elements
                .iter()
                .filter(|e| e.id().is_some_and(|id| chosen.contains(id)))
                .filter_map(|e| ends_in(e, &wires))
                .flatten()
                .collect();
            for e in elements {
                let Some(id) = e.id().filter(|id| !chosen.contains(*id)) else {
                    continue;
                };
                let meets = ends_in(e, &wires).is_some_and(|w| {
                    ends.iter()
                        .any(|&p| w.iter().any(|&q| near(p, q)) || inside(p, w))
                }) || points_of(e)
                    .iter()
                    .any(|&c| ends.iter().any(|&p| near(c, p)));
                if meets {
                    chosen.insert(id.to_owned());
                }
            }
        }
        let base = elements
            .iter()
            .filter(|e| e.id().is_some_and(|id| chosen.contains(id)))
            .cloned()
            .map(|mut e| {
                if ends_in(&e, &wires).is_some() {
                    mark_wire(&mut e);
                }
                e
            })
            .collect();
        Some(Self {
            base,
            moving: moving.clone(),
        })
    }

    /// For the displacement of the moved elements: which other elements are shown differently (not to be drawn as
    /// stored), and what to draw instead.
    pub fn preview(&self, dx: f64, dy: f64) -> (HashSet<String>, Vec<Element>) {
        let shift = Transform {
            dx,
            dy,
            ..Default::default()
        };
        let moved = |e: &Element| e.id().is_some_and(|id| self.moving.contains(id));
        let mut after: Vec<Element> = self
            .base
            .iter()
            .map(|e| {
                if moved(e) {
                    selection::transform(e, shift).unwrap_or_else(|_| e.clone())
                } else {
                    e.clone()
                }
            })
            .collect();
        follow(&self.base, &mut after);
        tidy_junctions(&mut after);
        // Dots whose branch lies partly outside this excerpt stay as they are.
        let attached = attached_wires(&self.base, &self.moving);
        for e in &self.base {
            if auto_dot(e)
                && e.id().is_some_and(|id| !attached.contains(id))
                && after.iter().all(|a| a.id() != e.id())
            {
                after.push(e.clone());
            }
        }
        let changed: Vec<Element> = after
            .into_iter()
            .filter(|e| !moved(e) && !self.base.contains(e))
            .collect();
        let hidden = self
            .base
            .iter()
            .filter(|e| !moved(e))
            .filter_map(Element::id)
            .filter(|id| {
                changed.iter().any(|c| c.id() == Some(id))
                    || (attached.contains(*id)
                        && self.base.iter().any(|e| e.id() == Some(id) && auto_dot(e)))
            })
            .map(str::to_owned)
            .collect();
        (hidden, changed)
    }
}

/// A place of a snippet that can be a connection point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PinCandidate {
    pub at: [f64; 2],
    pub element: usize,
    pub anchor: usize,
    pub on: bool,
}

/// All places that can be connection points (line ends, corners, side middles, circle points and centers), each
/// position once, with the current choice (or the automatic one for snippets without marked pins).
pub fn pin_candidates(elements: &[Element]) -> Vec<PinCandidate> {
    let mut marked = elements.to_vec();
    auto_pins(&mut marked);
    let on: Vec<[f64; 2]> = marked.iter().flat_map(points_of).collect();
    let mut out: Vec<PinCandidate> = Vec::new();
    for (element, e) in marked.iter().enumerate() {
        let Some(anchors) = snap::element_anchors(e).filter(|_| extra(e).is_some()) else {
            continue;
        };
        let mut places = anchors.as_chunks::<2>().0.to_vec();
        if let Element::Shape(s) = e {
            if s.k == "ELLIPSE" && s.p.len() >= 2 {
                places.push([s.p[0], s.p[1]]);
            }
        }
        for (anchor, at) in places.into_iter().enumerate() {
            if out.iter().all(|c| !near(c.at, at)) {
                out.push(PinCandidate {
                    at,
                    element,
                    anchor,
                    on: on.iter().any(|&p| near(p, at)),
                });
            }
        }
    }
    out
}

/// Stores the chosen connection points. Every candidate element gets the mark, also an empty one, so that nothing is
/// added automatically later.
pub fn set_pins(elements: &mut [Element], chosen: &[PinCandidate]) {
    for (i, e) in elements.iter_mut().enumerate() {
        if snap::element_anchors(e).is_none() {
            continue;
        }
        let pins: Vec<usize> = chosen
            .iter()
            .filter(|c| c.on && c.element == i)
            .map(|c| c.anchor)
            .collect();
        if let Some(x) = extra_mut(e) {
            x.remove(PART);
            x.insert(PINS.into(), json!(pins));
        }
    }
}

/// Ink of the built-in symbols (ARGB, near black).
const INK: i64 = 0xFF1A_1A1A_u32 as i32 as i64;
const WIDTH: f64 = 1.4;

struct Draft(Vec<Element>);

impl Draft {
    /// A shape in raster units. `pins`: indices of its connection points.
    fn shape(mut self, kind: &str, p: &[f64], pins: &[u64], filled: bool) -> Self {
        let p: Vec<f64> = p.iter().map(|v| v * GRID).collect();
        let mut value = json!({
            "t": "f", "id": format!("s{}", self.0.len()), "k": kind, "pen": "BALLPOINT", "c": INK, "w": WIDTH, "p": p
        });
        if !pins.is_empty() {
            value[PINS] = json!(pins);
        }
        if filled {
            value["f"] = json!(INK);
        }
        if let Ok(element) = serde_json::from_value(value) {
            self.0.push(element);
        }
        self
    }
    fn line(self, a: [f64; 2], b: [f64; 2]) -> Self {
        self.shape("LINE", &[a[0], a[1], b[0], b[1]], &[], false)
    }
    /// A connecting lead whose first (`end` 0) or second end is a pin.
    fn lead(self, a: [f64; 2], b: [f64; 2], end: u64) -> Self {
        self.shape("LINE", &[a[0], a[1], b[0], b[1]], &[end], false)
    }
    fn block(mut self, name: &str) -> Option<Block> {
        join(&mut self.0, "symbol");
        let mut block = Block::capture(name, self.0, 0).ok()?;
        block.cat = CATEGORY.into();
        Some(block)
    }
}

/// Sample circuit symbols (European forms), drawn on the 5 mm raster.
pub fn symbols() -> Vec<Block> {
    let draft = || Draft(Vec::new());
    [
        draft()
            .lead([0.0, 0.0], [1.0, 0.0], 0)
            .shape("RECT", &[1.0, -0.5, 3.0, 0.5], &[], false)
            .lead([3.0, 0.0], [4.0, 0.0], 1)
            .block("Widerstand"),
        draft()
            .lead([0.0, 0.0], [0.75, 0.0], 0)
            .line([0.75, -1.0], [0.75, 1.0])
            .line([1.25, -1.0], [1.25, 1.0])
            .lead([1.25, 0.0], [2.0, 0.0], 1)
            .block("Kondensator"),
        draft()
            .shape("POLY", &[1.0, -1.0, 7.0, 2.0, 1.0, 5.0], &[], false)
            .lead([0.0, 0.0], [1.0, 0.0], 0)
            .lead([0.0, 4.0], [1.0, 4.0], 0)
            .lead([7.0, 2.0], [8.0, 2.0], 1)
            .line([1.4, 0.0], [2.2, 0.0])
            .line([1.4, 4.0], [2.2, 4.0])
            .line([1.8, 3.6], [1.8, 4.4])
            .block("Operationsverstärker"),
        draft()
            .lead([0.0, 0.0], [0.0, 1.0], 0)
            .line([-1.0, 1.0], [1.0, 1.0])
            .line([-0.65, 1.35], [0.65, 1.35])
            .line([-0.3, 1.7], [0.3, 1.7])
            .block("Masse"),
        draft()
            .shape("ELLIPSE", &[-0.35, 0.0, 0.0, 0.0, -0.35, 0.35], &[0], false)
            .block("Klemme"),
        draft()
            .shape("ELLIPSE", &[0.0, 0.0, 0.22, 0.0, 0.0, 0.22], &[4], true)
            .block("Knotenpunkt"),
        draft()
            .lead([0.0, 0.0], [1.0, 0.0], 0)
            .shape("POLY", &[1.0, -1.0, 1.0, 1.0, 3.0, 0.0], &[], false)
            .line([3.0, -1.0], [3.0, 1.0])
            .lead([3.0, 0.0], [4.0, 0.0], 1)
            .block("Diode"),
    ]
    .into_iter()
    .flatten()
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snap::Scene;

    fn symbol(name: &str) -> Vec<Element> {
        symbols()
            .into_iter()
            .find(|b| b.name == name)
            .unwrap()
            .elements
    }

    #[test]
    fn manual_pins_also_sit_on_the_edges_of_rectangles_and_follow_a_turn() {
        let rect: Element = serde_json::from_value(serde_json::json!(
            {"t":"f","id":"r","k":"RECT","pen":"BALLPOINT","c":0,"w":1,"p":[0,0,100,60]}
        ))
        .unwrap();
        let mut elements = vec![rect];
        // On the bottom edge, 40 from the left corner (a quarter between corner and middle at step 20: 20 steps).
        let spot = spot_on_line(&elements, 0, [43.0, 61.0], 20.0, 8.0).unwrap();
        let at = manual_point(&elements, spot).unwrap();
        assert!(
            (at[1] - 60.0).abs() < 1e-9 && ((at[0] / 20.0).round() * 20.0 - at[0]).abs() < 1e-6,
            "{at:?}"
        );
        set_manual_pins(&mut elements, &[spot]);
        assert_eq!(pin_points(&elements[0]), at.to_vec());
        // Inside the rectangle, far from any edge: nothing.
        assert!(spot_on_line(&elements, 0, [50.0, 30.0], 20.0, 8.0).is_none());
        assert!(line_grid_points(&elements[0], 20.0).len() >= 12);
        // The point stays on the outline after a quarter turn.
        let turned = turned(&elements, &["r".to_string()], false);
        let after = pin_points(&turned[0]);
        let moved = outline(&turned[0]);
        assert_eq!(after.len(), 2);
        assert!(moved
            .iter()
            .any(|s| snap::on_segment(after[0], after[1], s).0 < 1e-6));
    }

    #[test]
    fn wire_end_symbols_shrink_and_grow_with_the_wire_while_the_line_width_stays() {
        let mut wire = vec![serde_json::from_value::<Element>(serde_json::json!(
            {"t":"f","id":"w","k":"LINE","pen":"BALLPOINT","c":0,"w":1.4,"wire":true,"p":[0,0,400,0],
             "wmarks":[[0,"ring"]]}
        ))
        .unwrap()];
        let Element::Shape(before) = &wire[0] else {
            panic!()
        };
        let r0 = mark_radius(before);
        wire = crate::selection::scaled_by(&wire, &["w".to_string()], 0.5, true).unwrap();
        let Element::Shape(after) = &wire[0] else {
            panic!()
        };
        assert_eq!(after.w, 1.4);
        assert!(
            (mark_radius(after) - r0 * 0.5).abs() < 0.01,
            "{} {}",
            mark_radius(after),
            r0
        );
    }

    #[test]
    fn all_three_sides_of_a_triangle_take_manual_pins() {
        let tri: Element = serde_json::from_value(serde_json::json!(
            {"t":"f","id":"t","k":"POLY","pen":"BALLPOINT","c":0,"w":1,"p":[0,0,100,50,0,100]}
        ))
        .unwrap();
        let elements = vec![tri];
        assert_eq!(outline(&elements[0]).len(), 3);
        // The closing side, from the last corner (0, 100) back to the first (0, 0).
        let spot = spot_on_line(&elements, 0, [1.0, 50.0], 12.5, 8.0).unwrap();
        let at = manual_point(&elements, spot).unwrap();
        assert!(at[0].abs() < 1e-9 && (at[1] - 50.0).abs() < 1e-9, "{at:?}");
        assert!(spot.t >= 2.0);
    }

    #[test]
    fn manual_and_automatic_pins_stay_at_their_places_when_turned_and_mirrored() {
        let rect: Element = serde_json::from_value(serde_json::json!(
            {"t":"f","id":"r","k":"RECT","pen":"BALLPOINT","c":0,"w":1,"p":[0,0,100,60],"pins":[1]}
        ))
        .unwrap();
        let mut elements = vec![rect];
        // A manual point on the bottom edge, a quarter along it.
        let spot = spot_on_line(&elements, 0, [25.0, 60.0], 0.0, 5.0).unwrap();
        set_manual_pins(&mut elements, &[spot]);
        let ids = vec!["r".to_string()];
        let place = |e: &Element| {
            let points = pin_points(e);
            let mut pairs: Vec<(i64, i64)> = points
                .chunks(2)
                .map(|p| ((p[0] * 100.0).round() as i64, (p[1] * 100.0).round() as i64))
                .collect();
            pairs.sort();
            pairs
        };
        for mirror in [false, true] {
            let before = place(&elements[0]);
            let after = turned(&elements, &ids, mirror);
            // Every point of the turned shape must be the mapped point of the old one: compare against the frame
            // center map used by `turned` (the shape is the whole selection).
            let (cx, cy) = (50.0, 30.0);
            let mut expected: Vec<(i64, i64)> = before
                .iter()
                .map(|&(x, y)| {
                    let (x, y) = (x as f64 / 100.0, y as f64 / 100.0);
                    let (nx, ny) = if mirror {
                        (2.0 * cx - x, y)
                    } else {
                        (cx - (y - cy), cy + (x - cx))
                    };
                    ((nx * 100.0).round() as i64, (ny * 100.0).round() as i64)
                })
                .collect();
            expected.sort();
            assert_eq!(place(&after[0]), expected, "mirror = {mirror}");
        }
    }

    #[test]
    fn manual_pins_follow_a_free_rotation_of_a_rectangle() {
        let rect: Element = serde_json::from_value(serde_json::json!(
            {"t":"f","id":"r","k":"RECT","pen":"BALLPOINT","c":0,"w":1,"p":[0,0,100,60]}
        ))
        .unwrap();
        let mut elements = vec![rect];
        let spot = spot_on_line(&elements, 0, [25.0, 60.0], 0.0, 5.0).unwrap();
        set_manual_pins(&mut elements, &[spot]);
        let turn = Transform {
            degrees: 30.0,
            anchor_x: 50.0,
            anchor_y: 30.0,
            ..Default::default()
        };
        let rotated = selection::transform(&elements[0], turn).unwrap();
        let (ex, ey) = crate::geom::rotation(50.0, 30.0, 30.0)(25.0, 60.0);
        let got = pin_points(&rotated);
        assert_eq!(got.len(), 2);
        assert!(
            (got[0] - ex).abs() < 0.05 && (got[1] - ey).abs() < 0.05,
            "{got:?} {ex} {ey}"
        );
    }

    #[test]
    fn all_pins_of_a_frame_follow_a_free_rotation_in_the_same_order() {
        for kind in ["RECT", "DIAMOND"] {
            // Corners and, on the rectangle, middles of sides; plus one manual point.
            let pins = if kind == "RECT" {
                vec![5, 2, 7]
            } else {
                vec![1, 3]
            };
            let shape: Element = serde_json::from_value(serde_json::json!({
                "t":"f","id":"r","k":kind,"pen":"BALLPOINT","c":0,"w":1,"p":[0,0,100,60],
                "pins":pins,"xpins":[2.25],"part":"c1"
            }))
            .unwrap();
            let turn = Transform {
                degrees: 30.0,
                anchor_x: 50.0,
                anchor_y: 30.0,
                ..Default::default()
            };
            let rotated = selection::transform(&shape, turn).unwrap();
            let map = crate::geom::rotation(50.0, 30.0, 30.0);
            let (before, after) = (pin_points(&shape), pin_points(&rotated));
            assert_eq!(before.len(), after.len(), "{kind}");
            for (a, b) in before
                .as_chunks::<2>()
                .0
                .iter()
                .zip(after.as_chunks::<2>().0)
            {
                let (x, y) = map(a[0], a[1]);
                assert!((b[0] - x).hypot(b[1] - y) < 0.05, "{kind}: {b:?} {x} {y}");
            }
        }
    }

    #[test]
    fn three_components_meeting_at_their_pins_get_a_junction_dot() {
        let part = |id: &str, part: &str, p: [f64; 4], pin: u64| -> Element {
            serde_json::from_value(serde_json::json!({
                "t": "f", "id": id, "k": "LINE", "pen": "BALLPOINT", "c": 0, "w": 1.4,
                "p": p, "pins": [pin], "part": part
            }))
            .unwrap()
        };
        let mut elements = vec![
            part("a", "pa", [0.0, 0.0, 50.0, 0.0], 1),
            part("b", "pb", [50.0, 0.0, 100.0, 0.0], 0),
            part("c", "pc", [50.0, 0.0, 50.0, 50.0], 0),
        ];
        tidy_junctions(&mut elements);
        assert!(elements.iter().any(auto_dot), "a dot at the T");
        // Two components alone do not branch.
        let mut two = elements[..2].to_vec();
        tidy_junctions(&mut two);
        assert!(!two.iter().any(auto_dot));
        // The dot goes away with the third component.
        elements.remove(2);
        tidy_junctions(&mut elements);
        assert!(!elements.iter().any(auto_dot));
    }

    #[test]
    fn manual_pins_sit_on_the_line_snap_to_steps_and_count_as_connection_points() {
        let mut elements: Vec<Element> = vec![serde_json::from_value(serde_json::json!(
            {"t":"f","id":"l","k":"LINE","pen":"BALLPOINT","c":0,"w":1,"p":[0,0,100,0]}
        ))
        .unwrap()];
        // Near the line, snapped to steps of 20 along it.
        let spot = spot_on_line(&elements, 0, [47.0, 3.0], 20.0, 8.0).unwrap();
        assert!((spot.t - 0.4).abs() < 1e-9, "{spot:?}");
        assert!(spot_on_line(&elements, 0, [47.0, 30.0], 20.0, 8.0).is_none());
        assert_eq!(line_at(&elements, [47.0, 3.0], 8.0), Some(0));
        set_manual_pins(&mut elements, &[spot]);
        assert_eq!(manual_pins(&elements), vec![spot]);
        assert_eq!(manual_point(&elements, spot), Some([40.0, 0.0]));
        assert_eq!(pin_points(&elements[0]), vec![40.0, 0.0]);
        // Marks from circuits are gone with the other marks; "automatic" removes the manual ones too.
        assert!(!plain(extra(&elements[0]).unwrap()).contains_key(XPINS));
        clear_pins(&mut elements);
        assert!(manual_pins(&elements).is_empty());
    }
    fn pins(elements: &[Element]) -> Vec<(f64, f64)> {
        elements
            .iter()
            .flat_map(|e| {
                pin_points(e)
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|p| (p[0], p[1]))
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    #[test]
    fn every_symbol_is_one_component_with_pins_on_the_raster() {
        let all = symbols();
        assert_eq!(all.len(), 7);
        for block in all {
            let found = pins(&block.elements);
            assert!(!found.is_empty(), "{}", block.name);
            assert!(block.elements.iter().all(|e| part_of(e).is_some()));
            for (x, y) in &found {
                let steps = [(x - found[0].0) / GRID, (y - found[0].1) / GRID];
                assert!(
                    steps.iter().all(|s| (s - s.round()).abs() < 0.01),
                    "{}: {found:?}",
                    block.name
                );
            }
        }
        assert_eq!(pins(&symbol("Operationsverstärker")).len(), 3);
    }

    #[test]
    fn free_line_ends_become_pins_and_inner_ends_do_not() {
        let mut elements = symbol("Widerstand");
        for e in &mut elements {
            let x = extra_mut(e).unwrap();
            x.remove(PINS);
            x.remove(PART);
        }
        auto_pins(&mut elements);
        assert_eq!(pins(&elements), pins(&symbol("Widerstand")));
    }

    #[test]
    fn a_component_is_selected_whole_and_its_copy_is_its_own() {
        let mut elements = symbol("Widerstand");
        let mut ids = vec!["s1".to_string()];
        expand(&elements, &mut ids);
        assert_eq!(ids.len(), 3);
        let before = part_of(&elements[0]).unwrap().to_owned();
        renew_parts(&mut elements, "copy");
        assert_ne!(part_of(&elements[0]), Some(before.as_str()));
        assert_eq!(part_of(&elements[0]), part_of(&elements[2]));
        let single = split(&elements, &ids);
        assert!(single.iter().all(|e| part_of(e).is_none()));
    }

    #[test]
    fn a_quarter_turn_keeps_rectangles_and_mirroring_twice_changes_nothing() {
        let elements = symbol("Widerstand");
        let ids = vec!["s0".to_string()];
        let turned_once = turned(&elements, &ids, false);
        let Element::Shape(body) = &turned_once[1] else {
            panic!("shape");
        };
        assert_eq!(body.k, "RECT");
        let found = pins(&turned_once);
        assert!((found[0].0 - found[1].0).abs() < 0.02, "upright: {found:?}");
        let twice = turned(&turned(&elements, &ids, true), &ids, true);
        for (a, b) in pins(&twice).iter().zip(pins(&elements)) {
            assert!((a.0 - b.0).abs() < 0.05 && (a.1 - b.1).abs() < 0.05);
        }
    }

    fn wire(id: &str, a: [f64; 2], b: [f64; 2]) -> Element {
        serde_json::from_value(serde_json::json!({
            "t": "f", "id": id, "k": "LINE", "pen": "BALLPOINT", "c": 0, "w": 1.4, "p": [a[0], a[1], b[0], b[1]]
        }))
        .unwrap()
    }

    /// A hand-drawn stroke along the corners, with a little wobble.
    fn stroke(corners: &[[f64; 2]]) -> Vec<f64> {
        let mut p = Vec::new();
        for w in corners.windows(2) {
            for i in 0..=20 {
                let t = i as f64 / 20.0;
                let wobble = (t * 9.0).sin() * 1.2;
                p.extend([
                    w[0][0] + (w[1][0] - w[0][0]) * t + wobble,
                    w[0][1] + (w[1][1] - w[0][1]) * t + wobble,
                    1.0,
                ]);
            }
        }
        p
    }

    #[test]
    fn a_stroke_from_a_pin_becomes_a_right_angled_wire_and_writing_stays() {
        let elements = [wire("a", [0.0, 0.0], [40.0, 0.0])];
        let scene = Scene::of_shapes(&elements).with_grid(10.0);
        let drawn = stroke(&[[43.0, 2.0], [121.0, 4.0], [118.0, 81.0]]);
        let found = wire_from_stroke(&scene, &drawn, 8.0).expect("wire");
        assert_eq!(found.len(), 3, "{found:?}");
        assert_eq!(found[0], [40.0, 0.0]);
        for w in found.windows(2) {
            assert!(w[0][0] == w[1][0] || w[0][1] == w[1][1], "{found:?}");
        }
        assert_eq!(found[2][1], 80.0, "loose end on the grid: {found:?}");
        // Far from everything, slanted or too short: writing.
        let away = stroke(&[[300.0, 300.0], [400.0, 300.0]]);
        assert!(wire_from_stroke(&scene, &away, 8.0).is_none());
        let slanted = stroke(&[[41.0, 0.0], [110.0, 70.0]]);
        assert!(wire_from_stroke(&scene, &slanted, 8.0).is_none());
        let short = stroke(&[[41.0, 0.0], [52.0, 0.0]]);
        assert!(wire_from_stroke(&scene, &short, 8.0).is_none());
    }

    #[test]
    fn pins_a_pixel_out_of_line_get_a_straight_wire_not_a_step() {
        let elements = [
            lead("a", [0.0, 0.0], [40.0, 0.0]),
            lead("b", [240.0, 1.2], [200.0, 1.2]),
        ];
        let scene = Scene::of_shapes(&elements);
        let drawn = stroke(&[[43.0, 1.0], [120.0, 0.5], [198.0, 1.0]]);
        let found = wire_from_stroke(&scene, &drawn, 8.0).expect("wire");
        assert_eq!(found.len(), 2, "no jog for a 1.2 point offset: {found:?}");
        assert_eq!(found[0], [40.0, 0.0]);
        assert_eq!(found[1], [200.0, 1.2]);
    }

    #[test]
    fn a_wire_ending_on_a_wire_is_a_branch() {
        let elements = [
            wire("a", [0.0, 0.0], [200.0, 0.0]),
            wire("b", [0.0, 100.0], [40.0, 100.0]),
        ];
        let scene = Scene::of_shapes(&elements);
        let drawn = stroke(&[[41.0, 101.0], [99.0, 99.0], [101.0, 3.0]]);
        let found = wire_from_stroke(&scene, &drawn, 8.0).expect("wire");
        let end = found[found.len() - 1];
        assert!(scene.on_body(end[0], end[1]), "{found:?}");
        assert!(!scene.on_body(found[0][0], found[0][1]));
    }

    /// A component with one pin at the right end of its drawing.
    fn lead(id: &str, a: [f64; 2], b: [f64; 2]) -> Element {
        let mut e = wire(id, a, b);
        let x = extra_mut(&mut e).unwrap();
        x.insert(PINS.into(), serde_json::json!([1]));
        x.insert(PART.into(), id.into());
        e
    }

    fn lines(elements: &[Element]) -> Vec<[[f64; 2]; 2]> {
        elements.iter().filter_map(wire_ends).collect()
    }

    fn moved(elements: &[Element], id: &str, dx: f64, dy: f64) -> Vec<Element> {
        let shift = Transform {
            dx,
            dy,
            ..Default::default()
        };
        let mut after: Vec<Element> = elements
            .iter()
            .map(|e| {
                if e.id() == Some(id) {
                    selection::transform(e, shift).unwrap()
                } else {
                    e.clone()
                }
            })
            .collect();
        follow(elements, &mut after);
        after
    }

    #[test]
    fn wires_follow_a_moved_component_and_stay_right_angled() {
        // Component pin at (0, 0), then level to (50, 0), then down to (50, 80).
        let elements = [
            lead("part", [-30.0, 0.0], [0.0, 0.0]),
            wire("h", [0.0, 0.0], [50.0, 0.0]),
            wire("v", [50.0, 0.0], [50.0, 80.0]),
        ];
        let after = moved(&elements, "part", -10.0, 20.0);
        assert_eq!(
            lines(&after),
            vec![[[-10.0, 20.0], [50.0, 20.0]], [[50.0, 20.0], [50.0, 80.0]]]
        );
        // Between two components the wire gets a corner; at the end that stays it keeps its direction.
        let elements = [
            lead("left", [-30.0, 0.0], [0.0, 0.0]),
            wire("h", [0.0, 0.0], [50.0, 0.0]),
            lead("right", [80.0, 0.0], [50.0, 0.0]),
        ];
        let after = moved(&elements, "left", 0.0, 30.0);
        assert_eq!(
            lines(&after),
            vec![[[0.0, 30.0], [0.0, 0.0]], [[0.0, 0.0], [50.0, 0.0]]]
        );
        assert_eq!(
            attached_wires(&elements, &HashSet::from(["left".to_owned()])),
            HashSet::from(["h".to_owned()])
        );
    }

    fn dots(elements: &[Element]) -> Vec<[f64; 2]> {
        elements
            .iter()
            .filter(|e| dot(e))
            .flat_map(points_of)
            .collect()
    }

    #[test]
    fn branches_get_a_dot_which_disappears_with_them() {
        let mut elements = vec![
            wire("top", [0.0, 0.0], [100.0, 0.0]),
            wire("down", [50.0, 0.0], [50.0, 60.0]),
            wire("cross", [20.0, -20.0], [20.0, 20.0]),
            wire("corner", [100.0, 0.0], [100.0, 40.0]),
            lead("part", [140.0, 20.0], [100.0, 20.0]),
        ];
        // Lines that are no drawn wires (the inside of a snippet) get no dots.
        tidy_junctions(&mut elements);
        assert!(dots(&elements).is_empty());
        elements.iter_mut().for_each(mark_wire);
        tidy_junctions(&mut elements);
        let mut found = dots(&elements);
        found.sort_by(|a, b| a[0].total_cmp(&b[0]));
        // The branch and the pin on the middle of a wire; no dot at the crossing or the corner.
        assert_eq!(found, vec![[50.0, 0.0], [100.0, 20.0]]);
        tidy_junctions(&mut elements);
        assert_eq!(dots(&elements).len(), 2, "no doubles");
        elements.retain(|e| e.id() != Some("down"));
        tidy_junctions(&mut elements);
        assert_eq!(dots(&elements), vec![[100.0, 20.0]]);
    }

    #[test]
    fn a_deleted_junction_dot_stays_away_until_its_branch_is_gone() {
        let mut elements = vec![
            wire("top", [0.0, 0.0], [100.0, 0.0]),
            wire("down", [50.0, 0.0], [50.0, 60.0]),
        ];
        elements.iter_mut().for_each(mark_wire);
        tidy_junctions(&mut elements);
        assert_eq!(dots(&elements), vec![[50.0, 0.0]]);
        // The user deletes the dot.
        let before = elements.clone();
        elements.retain(|e| !auto_dot(e));
        forbid_dots(&before, &mut elements);
        tidy_junctions(&mut elements);
        assert!(dots(&elements).is_empty(), "no dot comes back");
        tidy_junctions(&mut elements);
        assert!(dots(&elements).is_empty());
        // Moving, scaling or mirroring the drawing keeps the mark with its wires.
        for (dx, dy, scale) in [(30.0, 20.0, 1.0), (0.0, 0.0, 0.5), (0.0, 0.0, -1.0)] {
            let mut moved = elements.clone();
            for e in &mut moved {
                if let Element::Shape(s) = e {
                    for (i, v) in s.p.iter_mut().enumerate() {
                        *v = *v * scale + if i % 2 == 0 { dx } else { dy };
                    }
                }
            }
            tidy_junctions(&mut moved);
            assert!(dots(&moved).is_empty(), "scale {scale}: {:?}", dots(&moved));
        }
        // The mark survives saving and loading.
        let json = serde_json::to_string(&elements).unwrap();
        let mut again: Vec<Element> = serde_json::from_str(&json).unwrap();
        tidy_junctions(&mut again);
        assert!(dots(&again).is_empty());
        // The branch goes away: the mark goes with it, a new branch there gets its dot again.
        again.retain(|e| e.id() != Some("down"));
        tidy_junctions(&mut again);
        assert!(again.iter().all(|e| vetoes(e).is_empty()));
        let mut branch = wire("new", [50.0, 0.0], [50.0, -30.0]);
        mark_wire(&mut branch);
        again.push(branch);
        tidy_junctions(&mut again);
        assert_eq!(dots(&again), vec![[50.0, 0.0]]);
        // Deleting a hand-placed dot (not automatic) leaves no mark.
        let by_hand = vec![junction([5.0, 5.0], 0, 1.4, "d").unwrap()];
        let mut none = Vec::new();
        forbid_dots(&by_hand, &mut none);
    }

    #[test]
    fn lines_outside_a_circuit_are_left_alone() {
        // Geometry far from any component: nothing follows, nothing is shortened away, no dots.
        let elements = [
            wire("axis", [0.0, 0.0], [100.0, 0.0]),
            wire("mark", [50.0, 0.0], [50.0, 40.0]),
            wire("tick", [200.0, 200.0], [200.2, 200.0]),
            lead("part", [330.0, 0.0], [300.0, 0.0]),
        ];
        assert!(wire_ids(&elements).is_empty());
        assert_eq!(circuit(&elements).len(), 1);
        let after = moved(&elements, "axis", 0.0, 20.0);
        assert_eq!(lines(&after)[1..], lines(&elements)[1..]);
        assert_eq!(after.len(), elements.len());
        assert_eq!(
            slide_axis(&elements, &HashSet::from(["mark".to_owned()])),
            None
        );
        // Moving a component keeps tiny lines elsewhere.
        let mut with_wire = elements.to_vec();
        with_wire.push(wire("w", [300.0, 0.0], [360.0, 0.0]));
        let after = moved(&with_wire, "part", 0.0, 10.0);
        assert!(after.iter().any(|e| e.id() == Some("tick")));
        let mut tidy = elements.to_vec();
        tidy_junctions(&mut tidy);
        assert!(dots(&tidy).is_empty());
    }

    #[test]
    fn dots_of_snippets_and_of_older_wires_stay() {
        // A dot saved inside a snippet: part of that component, never removed.
        let mut snippet = vec![
            junction([0.0, 0.0], 1, 1.4, "d").unwrap(),
            wire("in", [0.0, 0.0], [20.0, 0.0]),
        ];
        for e in &mut snippet {
            extra_mut(e).unwrap().insert(PART.into(), "block".into());
        }
        tidy_junctions(&mut snippet);
        assert_eq!(dots(&snippet).len(), 1);
        // Wires drawn before they were marked, on a component: their dot stays, resized if needed.
        let mut old = vec![
            lead("part", [-30.0, 0.0], [0.0, 0.0]),
            wire("h", [0.0, 0.0], [80.0, 0.0]),
            wire("v", [40.0, 0.0], [40.0, 50.0]),
            junction([40.0, 0.0], 1, 5.0, "junction-1").unwrap(),
        ];
        tidy_junctions(&mut old);
        assert_eq!(dots(&old), vec![[40.0, 0.0]]);
        // Without the branch it goes.
        old.retain(|e| e.id() != Some("v"));
        tidy_junctions(&mut old);
        assert!(dots(&old).is_empty());
    }

    /// User request 2026-11-30: a finished schematic is made small, for summaries.
    #[test]
    fn a_whole_schematic_can_be_made_small_and_large_again() {
        let mut elements = symbol("Widerstand");
        renew_parts(&mut elements, "r");
        for (i, e) in elements.iter_mut().enumerate() {
            e.set_id(format!("r{i}"));
        }
        let pin = pins(&elements)[1];
        elements.push(wire("a", [pin.0, pin.1], [pin.0 + 60.0, pin.1]));
        elements.push(wire(
            "b",
            [pin.0 + 30.0, pin.1],
            [pin.0 + 30.0, pin.1 + 40.0],
        ));
        elements.push(wire("short", [pin.0 + 60.0, pin.1], [pin.0 + 61.5, pin.1]));
        elements.iter_mut().for_each(mark_wire);
        tidy_junctions(&mut elements);
        assert_eq!(dots(&elements).len(), 1);
        let ids: Vec<String> = elements
            .iter()
            .filter_map(|e| e.id().map(str::to_owned))
            .collect();
        for factor in [0.5, 0.3, 0.2] {
            let command = selection::Command::Transform {
                transform: Transform {
                    scale: factor,
                    ..Default::default()
                },
            };
            let mut small = selection::apply(&elements, &ids, &command).unwrap();
            follow(&elements, &mut small);
            tidy_junctions(&mut small);
            assert_eq!(small.len(), elements.len(), "nothing lost at {factor}");
            assert_eq!(dots(&small).len(), 1, "{factor}");
            // The wire still ends on the pin, the branch still sits on the wire.
            let end = pins(&small[..3])[1];
            let ends = lines(&small);
            assert!(near(ends[0][0], [end.0, end.1]), "{factor}: {ends:?}");
            assert!(inside(dots(&small)[0], ends[0]), "{factor}");
            // The dot shrinks with the lines instead of swallowing them.
            let radius = small
                .iter()
                .find_map(|e| match e {
                    Element::Shape(s) if dot(e) => Some((s.p[2] - s.p[0], s.w)),
                    _ => None,
                })
                .unwrap();
            assert!(radius.0 <= radius.1 + 1e-6, "{factor}: {radius:?}");
            let component: Vec<_> = small.iter().filter_map(part_of).collect();
            assert!(component.len() >= 4, "components stay components");
        }
    }

    #[test]
    fn dragging_the_middle_of_a_zigzag_stretches_its_neighbours() {
        let mut elements = [
            wire("a", [0.0, 0.0], [40.0, 0.0]),
            wire("middle", [40.0, 0.0], [40.0, 60.0]),
            wire("b", [40.0, 60.0], [90.0, 60.0]),
        ];
        elements.iter_mut().for_each(mark_wire);
        let moving = HashSet::from(["middle".to_owned()]);
        assert_eq!(slide_axis(&elements, &moving), Some(1), "sideways only");
        let after = moved(&elements, "middle", 20.0, 0.0);
        assert_eq!(
            lines(&after),
            vec![
                [[0.0, 0.0], [60.0, 0.0]],
                [[60.0, 0.0], [60.0, 60.0]],
                [[60.0, 60.0], [90.0, 60.0]]
            ]
        );
    }

    #[test]
    fn dragged_components_show_their_wires_along_the_way() {
        let elements = [
            lead("part", [-30.0, 0.0], [0.0, 0.0]),
            wire("h", [0.0, 0.0], [50.0, 0.0]),
            wire("v", [50.0, 0.0], [50.0, 80.0]),
            wire("far", [300.0, 300.0], [350.0, 300.0]),
        ];
        let moving = HashSet::from(["part".to_owned()]);
        let live = LiveWires::new(&elements, &moving).expect("wires attached");
        let (hidden, drawn) = live.preview(0.0, 20.0);
        assert_eq!(hidden, HashSet::from(["h".to_owned(), "v".to_owned()]));
        assert_eq!(
            lines(&drawn),
            vec![[[0.0, 20.0], [50.0, 20.0]], [[50.0, 20.0], [50.0, 80.0]]]
        );
        assert!(LiveWires::new(&elements, &HashSet::from(["far".to_owned()])).is_none());
    }

    #[test]
    fn pins_can_be_chosen_by_hand() {
        let mut elements = symbol("Widerstand");
        for e in &mut elements {
            let x = extra_mut(e).unwrap();
            x.remove(PINS);
            x.remove(PART);
        }
        let mut found = pin_candidates(&elements);
        assert_eq!(found.iter().filter(|c| c.on).count(), 2, "automatic choice");
        // Only a corner of the body.
        for c in &mut found {
            c.on = false;
        }
        let corner = found.iter().position(|c| c.element == 1).unwrap();
        found[corner].on = true;
        set_pins(&mut elements, &found);
        assert_eq!(
            pins(&elements),
            vec![(found[corner].at[0], found[corner].at[1])]
        );
        auto_pins(&mut elements);
        assert_eq!(pins(&elements).len(), 1, "the choice stays");
    }

    #[test]
    fn pins_meet_pins_and_corners_of_components_do_not_attract() {
        let mut fixed = symbol("Widerstand");
        renew_parts(&mut fixed, "a");
        let end = pins(&fixed)[1];
        // A line drawn towards the pin ends exactly on it; the body corner next to it is no target.
        let scene = Scene::new(&fixed);
        let out = scene
            .refine(
                "LINE",
                &[end.0 + 80.0, end.1 + 60.0, end.0 + 3.0, end.1 + 2.0],
                10.0,
                None,
                1,
                false,
            )
            .unwrap();
        assert_eq!((out[2], out[3]), end);
        let corner = (GRID, 0.0);
        let out = scene
            .refine(
                "LINE",
                &[corner.0, corner.1 - 90.0, corner.0 + 2.0, corner.1 - 2.0],
                6.0,
                None,
                1,
                false,
            )
            .unwrap();
        assert_ne!((out[2], out[3]), corner);
    }
}

#[cfg(test)]
mod wire_mark_tests {
    use super::*;

    fn wire() -> Element {
        serde_json::from_value(json!({
            "t": "f", "id": "w1", "k": "LINE", "pen": "BALLPOINT", "c": 0, "w": 1.0,
            "p": [0.0, 0.0, 100.0, 0.0], "wire": true
        }))
        .unwrap()
    }

    #[test]
    fn marks_sit_at_both_ends_and_along_the_wire() {
        let mut e = wire();
        assert!(is_wire(&e) && !has_marks(&e) && mark_shapes(&e).is_empty());
        put_mark(&mut e, START, Some(MarkKind::Ring));
        put_mark(&mut e, END, Some(MarkKind::Forward));
        put_mark(&mut e, MIDDLE, Some(MarkKind::Backward));
        assert!(has_marks(&e));
        assert_eq!(wire_marks(&e).len(), 3);
        let shapes = mark_shapes(&e);
        assert_eq!(shapes.len(), 3);
        // Ring at the start: on the wire, touching its first end with its edge.
        let MarkShape::Circle { center, r, filled } = shapes[0] else {
            panic!("{shapes:?}");
        };
        assert!(center[0] > 0.0 && (center[0] - (r - 0.5)).abs() < 1e-9 && !filled);
        // Arrow at the end pointing away from the wire: tip on the end, base on the wire.
        let MarkShape::Triangle(end_arrow) = &shapes[2] else {
            panic!("{shapes:?}");
        };
        assert!((end_arrow[0][0] - 100.0).abs() < 1e-9 && end_arrow[1][0] < 100.0);
        // Arrow in the middle against the wire direction: tip left of the base.
        let MarkShape::Triangle(mid_arrow) = &shapes[1] else {
            panic!("{shapes:?}");
        };
        assert!(mid_arrow[0][0] < mid_arrow[1][0]);
        // Tapping an arrow turns it around: now it points into the wire at the end (base on the end).
        let flipped = mark_at(&e, END).unwrap().flipped();
        put_mark(&mut e, END, Some(flipped));
        let MarkShape::Triangle(end_arrow) = &mark_shapes(&e)[2] else {
            panic!();
        };
        assert!(end_arrow[0][0] < 100.0 && (end_arrow[1][0] - 100.0).abs() < 1e-9);
        // Same slot is replaced, not doubled; `None` removes.
        put_mark(&mut e, END, Some(MarkKind::Dot));
        assert_eq!(wire_marks(&e).len(), 3);
        put_mark(&mut e, START, None);
        put_mark(&mut e, END, None);
        put_mark(&mut e, MIDDLE, None);
        assert!(!has_marks(&e));
    }

    #[test]
    fn an_empty_ring_at_a_wire_end_hides_the_wire_inside_it() {
        let mut e = wire();
        assert!(trimmed_for_marks(&e).is_none());
        put_mark(&mut e, START, Some(MarkKind::Ring));
        put_mark(&mut e, END, Some(MarkKind::Dot));
        let Element::Shape(cut) = trimmed_for_marks(&e).unwrap() else {
            panic!()
        };
        // The start moved in to the ring's near edge; the end (a filled dot) stays.
        assert!(cut.p[0] > 0.0 && cut.p[2] == 100.0, "{:?}", cut.p);
        let MarkShape::Circle { center, r, .. } = mark_shapes(&e)[0] else {
            panic!()
        };
        assert!((cut.p[0] - (center[0] + r)).abs() < 1e-9);
    }

    #[test]
    fn marks_move_with_the_wire() {
        let mut e = wire();
        put_mark(&mut e, MIDDLE, Some(MarkKind::Dot));
        let moved = selection::transform(
            &e,
            Transform {
                dx: 10.0,
                dy: 5.0,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(wire_marks(&moved), wire_marks(&e));
        let MarkShape::Circle { center, .. } = mark_shapes(&moved)[0] else {
            panic!();
        };
        assert!((center[0] - 60.0).abs() < 1e-9 && (center[1] - 5.0).abs() < 1e-9);
    }
}
