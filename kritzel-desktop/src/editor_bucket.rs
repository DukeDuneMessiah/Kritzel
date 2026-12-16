//! Paint bucket (user wish 2026-12-10, GitHub #2): a tap inside a closed area fills it with the pen color.
//!
//! The tap fills, in this order of preference: a fillable shape the tap lies in (it stays an editable shape, like the
//! "Form füllen" button of the selection bar did), a fill made by the bucket earlier (it is recolored), or the closed
//! area the surrounding ink and shapes enclose (`kritzel_core::region_fill`, a new fill shape below the ink). The work
//! runs once per tap on the elements of the page, never per frame.
use super::*;
use kritzel_core::geom;
use kritzel_core::region_fill;
use kritzel_core::selection::{self, Command};

/// A shape counts as "the area" when it is no more than this much larger than the area found between the ink.
const SHAPE_SLACK: f64 = 1.1;
/// An earlier bucket fill is the same area when its size differs by less than this share.
const SAME_AREA: f64 = 0.03;

/// Kinds a fill color can be set on (as `selection::fillable`).
fn fillable(s: &kritzel_core::model::Shape) -> bool {
    !region_fill::is_region(s)
        && (matches!(s.k.as_str(), "RECT" | "ELLIPSE" | "DIAMOND" | "STAR")
            || (s.k == "POLY" && s.p.len() >= 6))
}

/// Area of a closed outline (x, y, x, y, …).
fn area(xy: &[f64]) -> f64 {
    let n = xy.len() / 2;
    (0..n)
        .map(|i| {
            let j = (i + 1) % n;
            xy[2 * i] * xy[2 * j + 1] - xy[2 * j] * xy[2 * i + 1]
        })
        .sum::<f64>()
        .abs()
        / 2.0
}

impl Editor {
    pub(super) fn bucket_tap(&mut self, x: f64, y: f64) {
        if !x.is_finite() || !y.is_finite() {
            return;
        }
        let color = i64::from(self.color() as i32);
        let solid = self.fill_solid.unwrap_or(true);
        let region =
            region_fill::find_region(self.elements(), x, y, &region_fill::Options::default());
        let found = region.as_ref().ok().map(|r| r.area);
        let earlier = self.bucket_region_at(x, y);
        // 1. The same area as an earlier bucket fill: recolor it.
        if let Some((index, size)) = earlier
            && found.is_none_or(|a| (a - size).abs() <= SAME_AREA * size)
        {
            let mut next = self.elements().to_vec();
            if let Element::Shape(s) = &mut next[index] {
                let rgb = color & 0x00ff_ffff;
                s.f = Some(rgb | if solid { 0xFF00_0000 } else { 0x5900_0000 });
            }
            self.bucket_commit(next);
            return;
        }
        // 2. A shape the tap lies in, unless the ink inside it encloses a smaller area.
        if let Some((id, size)) = self.bucket_shape_at(x, y)
            && found.is_none_or(|a| size <= a * SHAPE_SLACK)
        {
            let command = if solid {
                Command::FillSolid { color }
            } else {
                Command::FillColor { color }
            };
            if let Ok(next) = selection::apply(self.elements(), &[id], &command) {
                self.bucket_commit(next);
            }
            return;
        }
        // 3. The area between the ink.
        match region {
            Ok(_) => {
                self.next_id += 1;
                let id = format!("f{}-{}", super::now_ms(), self.next_id);
                match region_fill::fill_region(
                    self.elements(),
                    x,
                    y,
                    color,
                    solid,
                    id,
                    &region_fill::Options::default(),
                ) {
                    Ok(next) => self.bucket_commit(next),
                    Err(e) => self.pending_toast = Some(e.to_string()),
                }
            }
            Err(e) => self.pending_toast = Some(e.to_string()),
        }
    }

    fn bucket_commit(&mut self, next: Vec<Element>) {
        if next == self.elements() {
            return;
        }
        self.snapshot();
        *self.elements_mut() = next;
        self.sel.clear();
        self.invalidate_shapes();
    }

    /// The smallest fillable shape that contains the point, with its area.
    fn bucket_shape_at(&self, x: f64, y: f64) -> Option<(String, f64)> {
        self.elements()
            .iter()
            .filter_map(|e| match e {
                Element::Shape(s) if fillable(s) && !e.locked() => {
                    let xy: Vec<f64> = geom::shape_outline(s)
                        .as_chunks::<3>()
                        .0
                        .iter()
                        .flat_map(|p| [p[0], p[1]])
                        .collect();
                    (xy.len() >= 6 && geom::in_poly(x, y, &xy)).then(|| (s.id.clone(), area(&xy)))
                }
                _ => None,
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// The smallest earlier bucket fill that contains the point (and not in one of its holes): index and area.
    fn bucket_region_at(&self, x: f64, y: f64) -> Option<(usize, f64)> {
        self.elements()
            .iter()
            .enumerate()
            .filter_map(|(i, e)| match e {
                Element::Shape(s) if region_fill::is_region(s) && geom::in_poly(x, y, &s.p) => {
                    let holes = region_fill::holes_of(s);
                    (!holes.iter().any(|h| geom::in_poly(x, y, h)))
                        .then(|| (i, area(&s.p) - holes.iter().map(|h| area(h)).sum::<f64>()))
                }
                _ => None,
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_util::editor_with;
    use super::*;

    fn circle(id: &str, r: f64) -> serde_json::Value {
        let p: Vec<f64> = (0..=120)
            .flat_map(|i| {
                let a = std::f64::consts::TAU * f64::from(i) / 120.0;
                [200.0 + r * a.cos(), 200.0 + r * a.sin(), 0.5]
            })
            .collect();
        serde_json::json!({"t":"s","id":id,"pen":"BALLPOINT","c":-16777216,"w":2,"p":p})
    }

    fn bucket(elements: serde_json::Value) -> Editor {
        let mut ed = editor_with(elements, Tool::Bucket);
        ed.pen_color = 0xFF33_66CC;
        ed
    }

    #[test]
    fn a_tap_inside_a_hand_drawn_circle_fills_it_below_the_ink_and_undoes() {
        let mut ed = bucket(serde_json::json!([circle("c", 50.0)]));
        ed.bucket_tap(200.0, 200.0);
        assert_eq!(ed.elements().len(), 2);
        let Element::Shape(s) = &ed.elements()[0] else {
            panic!("the fill goes below the ink")
        };
        assert!(region_fill::is_region(s));
        assert_eq!(s.f.map(|f| f & 0x00ff_ffff), Some(0x0033_66CC));
        assert_eq!(s.f.map(|f| f >> 24 & 0xff), Some(0xFF), "solid by default");
        ed.do_undo();
        assert_eq!(ed.elements().len(), 1);
    }

    #[test]
    fn a_tap_inside_a_rectangle_fills_the_shape_itself() {
        let mut ed = bucket(serde_json::json!([
            {"t":"f","id":"r","k":"RECT","pen":"BALLPOINT","c":-16777216,"w":2,"p":[100,100,300,250]}
        ]));
        ed.bucket_tap(200.0, 170.0);
        assert_eq!(
            ed.elements().len(),
            1,
            "no extra element: the shape takes the fill"
        );
        let Element::Shape(s) = &ed.elements()[0] else {
            panic!("shape")
        };
        assert_eq!(s.f.map(|f| f & 0x00ff_ffff), Some(0x0033_66CC));
    }

    #[test]
    fn ink_inside_a_rectangle_wins_when_it_encloses_a_smaller_area() {
        let mut elements = vec![serde_json::json!(
            {"t":"f","id":"r","k":"RECT","pen":"BALLPOINT","c":-16777216,"w":2,"p":[0,0,500,500]}
        )];
        elements.push(circle("c", 50.0));
        let mut ed = bucket(serde_json::Value::Array(elements));
        ed.bucket_tap(200.0, 200.0);
        assert_eq!(ed.elements().len(), 3, "a fill for the circle");
        let Element::Shape(rect) = &ed.elements()[0] else {
            panic!("rect")
        };
        assert_eq!(rect.f, None, "the rectangle stays unfilled");
        let Element::Shape(fill) = &ed.elements()[1] else {
            panic!("fill below the circle")
        };
        assert!(region_fill::is_region(fill));
    }

    #[test]
    fn tapping_a_filled_area_again_recolors_it() {
        let mut ed = bucket(serde_json::json!([circle("c", 50.0)]));
        ed.bucket_tap(200.0, 200.0);
        ed.pen_color = 0xFFCC_3333;
        ed.bucket_tap(200.0, 200.0);
        assert_eq!(ed.elements().len(), 2, "still one fill");
        let Element::Shape(s) = &ed.elements()[0] else {
            panic!("fill")
        };
        assert_eq!(s.f.map(|f| f & 0x00ff_ffff), Some(0x00CC_3333));
    }

    #[test]
    fn an_open_area_changes_nothing_and_says_so() {
        let mut ed = bucket(serde_json::json!([
            {"t":"s","id":"a","pen":"BALLPOINT","c":-16777216,"w":2,"p":[100,100,0.5,200,80,0.5,300,100,0.5]}
        ]));
        ed.bucket_tap(200.0, 150.0);
        assert_eq!(ed.elements().len(), 1);
        assert!(ed.undo.is_empty());
        assert!(ed.pending_toast.is_some());
    }

    #[test]
    fn the_light_tint_is_used_when_deckend_is_off() {
        let mut ed = bucket(serde_json::json!([circle("c", 50.0)]));
        ed.fill_solid = Some(false);
        ed.bucket_tap(200.0, 200.0);
        let Element::Shape(s) = &ed.elements()[0] else {
            panic!("fill")
        };
        assert_eq!(s.f.map(|f| f >> 24 & 0xff), Some(0x59));
    }
}
