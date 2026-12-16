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

/// What the bucket does with a tap (menu on the button, kept while the editor runs).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct BucketOptions {
    /// Fill with the light tint instead of covering fully ("Deckend" off).
    pub tint: bool,
    /// A tap takes the fill away instead of adding one ("Füllung entfernen").
    pub clear: bool,
    /// How hand-drawn shapes are filled; `None` keeps what the shape has.
    pub pattern: Option<kritzel_core::sketch::FillStyle>,
}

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
        if self.bucket.clear {
            self.bucket_clear_at(x, y);
            return;
        }
        let color = i64::from(self.color() as i32);
        let solid = !self.bucket.tint;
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
            Self::bucket_pattern(&mut next, index, self.bucket.pattern);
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
            if let Ok(mut next) =
                selection::apply(self.elements(), std::slice::from_ref(&id), &command)
            {
                // Hatched, crossed or solid as chosen in the bucket's options.
                if let Some(index) = next
                    .iter()
                    .position(|e| matches!(e, Element::Shape(s) if s.id == id))
                {
                    Self::bucket_pattern(&mut next, index, self.bucket.pattern);
                }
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
                    id.clone(),
                    &region_fill::Options::default(),
                ) {
                    Ok(mut next) => {
                        if let Some(index) = next
                            .iter()
                            .position(|e| matches!(e, Element::Shape(s) if s.id == id))
                        {
                            Self::bucket_pattern(&mut next, index, self.bucket.pattern);
                        }
                        self.bucket_commit(next)
                    }
                    Err(e) => self.pending_toast = Some(e.to_string()),
                }
            }
            Err(e) => self.pending_toast = Some(e.to_string()),
        }
    }

    /// Applies the chosen pattern to the shape at `index`: hatched or crossed lines (any fillable shape or bucket fill
    /// takes them); "Voll" or no choice leaves the plain fill.
    fn bucket_pattern(
        next: &mut [Element],
        index: usize,
        pattern: Option<kritzel_core::sketch::FillStyle>,
    ) {
        use kritzel_core::sketch::{self, FillStyle};
        let Some(style) = pattern else { return };
        let Some(Element::Shape(s)) = next.get_mut(index) else {
            return;
        };
        if style == FillStyle::Solid {
            // A hand-drawn shape goes back to solid; a clean one has nothing to change.
            sketch::set_fill_style(s, style);
            return;
        }
        let seed = s.id.bytes().fold(2_166_136_261u32, |h, b| {
            (h ^ u32::from(b)).wrapping_mul(16_777_619)
        });
        sketch::set_fill_pattern(s, style, seed);
    }

    /// "Füllung entfernen": takes away the fill the tap lies in, the smaller one if two lie on top of each other. A
    /// bucket fill goes away entirely, a shape stays and only loses its fill.
    fn bucket_clear_at(&mut self, x: f64, y: f64) {
        let filled_shape = self
            .elements()
            .iter()
            .enumerate()
            .filter_map(|(i, e)| match e {
                Element::Shape(s) if fillable(s) && s.f.unwrap_or(0) != 0 && !e.locked() => {
                    let xy: Vec<f64> = geom::shape_outline(s)
                        .as_chunks::<3>()
                        .0
                        .iter()
                        .flat_map(|p| [p[0], p[1]])
                        .collect();
                    (xy.len() >= 6 && geom::in_poly(x, y, &xy)).then(|| (i, area(&xy)))
                }
                _ => None,
            })
            .min_by(|a, b| a.1.total_cmp(&b.1));
        let region = self.bucket_region_at(x, y);
        let mut next = self.elements().to_vec();
        match (region, filled_shape) {
            (Some((i, a)), Some((_, b))) if a <= b => {
                next.remove(i);
            }
            (Some((i, _)), None) => {
                next.remove(i);
            }
            (_, Some((i, _))) => {
                if let Element::Shape(s) = &mut next[i] {
                    s.f = None;
                }
            }
            (None, None) => {}
        }
        self.bucket_commit(next);
    }

    /// Options of the bucket: a right-click or long press on its button opens this menu.
    pub(super) fn bucket_menu_items(&mut self, ui: &mut Ui, th: &Theme) {
        use kritzel_core::sketch::FillStyle;
        let mut options = self.bucket;
        ui.set_width(240.0);
        pointer::menu_caption(ui, th, "Farbeimer");
        if pointer::menu_toggle(
            ui,
            &mut self.text_icons,
            th,
            "mi_FormatColorFill",
            "Deckend",
            !options.tint,
        )
        .clicked()
        {
            options.tint = !options.tint;
        }
        if pointer::menu_toggle(
            ui,
            &mut self.text_icons,
            th,
            "mi_Close",
            "Füllung entfernen",
            options.clear,
        )
        .clicked()
        {
            options.clear = !options.clear;
        }
        let styles = [FillStyle::Hachure, FillStyle::Cross, FillStyle::Solid];
        let chosen = styles
            .iter()
            .position(|s| Some(*s) == options.pattern)
            .unwrap_or(0);
        if let Some(i) = pointer::menu_segments(
            ui,
            th,
            "Muster",
            &["Schraffur", "Kreuz", "Voll"],
            chosen,
            None,
        ) {
            options.pattern = Some(styles[i]);
        }
        self.bucket = options;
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
    fn clear_mode_removes_a_bucket_fill_and_the_fill_of_a_shape() {
        let mut ed = bucket(serde_json::json!([
            circle("c", 50.0),
            {"t":"f","id":"r","k":"RECT","pen":"BALLPOINT","c":-16777216,"w":2,"f":-65536,"p":[400,100,600,250]}
        ]));
        ed.bucket_tap(200.0, 200.0);
        assert_eq!(ed.elements().len(), 3);
        ed.bucket.clear = true;
        ed.bucket_tap(200.0, 200.0);
        assert_eq!(ed.elements().len(), 2, "the fill is gone, the circle stays");
        ed.bucket_tap(500.0, 170.0);
        let Element::Shape(r) = &ed.elements()[1] else {
            panic!("rect")
        };
        assert_eq!(r.f, None, "the rectangle keeps its outline only");
        let steps = ed.undo.len();
        ed.bucket_tap(900.0, 900.0);
        assert_eq!(ed.undo.len(), steps, "nothing to clear: no step");
    }

    #[test]
    fn the_pattern_of_the_menu_is_given_to_a_hand_drawn_shape() {
        use kritzel_core::sketch::{FillStyle, Sketch};
        let mut ed = bucket(serde_json::json!([
            {"t":"f","id":"r","k":"RECT","pen":"BALLPOINT","c":-16777216,"w":2,"p":[10,10,200,120],
             "sketch":{"seed":5,"rough":1}}
        ]));
        ed.bucket.pattern = Some(FillStyle::Cross);
        ed.bucket_tap(100.0, 60.0);
        let Element::Shape(s) = &ed.elements()[0] else {
            panic!("shape")
        };
        assert_eq!(Sketch::of(s).map(|k| k.fill), Some(FillStyle::Cross));
        assert!(kritzel_core::sketch::pattern_fill(s).is_some());
    }

    #[test]
    fn a_pattern_also_hatches_a_clean_shape_and_a_bucket_fill() {
        use kritzel_core::sketch::{pattern_fill, FillStyle};
        let mut ed = bucket(serde_json::json!([
            {"t":"f","id":"r","k":"RECT","pen":"BALLPOINT","c":-16777216,"w":2,"p":[10,10,200,120]},
            circle("c", 50.0)
        ]));
        ed.bucket.pattern = Some(FillStyle::Hachure);
        ed.bucket_tap(100.0, 60.0);
        let Element::Shape(rect) = &ed.elements()[0] else {
            panic!("shape")
        };
        assert!(pattern_fill(rect).is_some(), "clean rectangle hatched");
        ed.bucket_tap(200.0, 200.0);
        let fill = ed
            .elements()
            .iter()
            .find_map(|e| match e {
                Element::Shape(s) if kritzel_core::region_fill::is_region(s) => Some(s),
                _ => None,
            })
            .expect("bucket fill");
        let (lines, _, _) = pattern_fill(fill).expect("hatched bucket fill");
        assert!(lines.len() > 5);
        ed.bucket.pattern = Some(FillStyle::Solid);
        ed.bucket_tap(100.0, 60.0);
        let Element::Shape(rect) = &ed.elements()[0] else {
            panic!("shape")
        };
        assert!(pattern_fill(rect).is_none(), "solid again");
    }

    #[test]
    fn the_light_tint_is_used_when_deckend_is_off() {
        let mut ed = bucket(serde_json::json!([circle("c", 50.0)]));
        ed.bucket.tint = true;
        ed.bucket_tap(200.0, 200.0);
        let Element::Shape(s) = &ed.elements()[0] else {
            panic!("fill")
        };
        assert_eq!(s.f.map(|f| f >> 24 & 0xff), Some(0x59));
    }
}
