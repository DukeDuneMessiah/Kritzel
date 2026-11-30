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
    let Some(pins) = extra(e).and_then(|x| x.get(PINS)).and_then(Value::as_array) else {
        return Vec::new();
    };
    let Some(anchors) = snap::element_anchors(e) else {
        return Vec::new();
    };
    let center = match e {
        Element::Shape(s) if s.k == "ELLIPSE" && s.p.len() >= 2 => Some([s.p[0], s.p[1]]),
        _ => None,
    };
    let mut out = Vec::new();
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
                Element::Stroke(_) | Element::Shape(_) => geom::map_element(e, map, 1.0, false),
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
        assert_eq!(all.len(), 6);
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
