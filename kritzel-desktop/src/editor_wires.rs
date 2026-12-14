//! Schematic mode ("Schaltplan-Modus"): pen strokes from a connection become right-angled wires on lift, and wires
//! follow moved components. The geometry is in `kritzel_core::schematic`. Nothing runs while the pen is down.

use super::*;
use kritzel_core::schematic;

impl Editor {
    /// Turns the finished stroke into a wire if it is one. `false`: it stays handwriting.
    pub(super) fn try_wire(&mut self, stroke: &Element) -> bool {
        let radius = self.snap_radius_at(16.0);
        let Element::Stroke(stroke) = stroke else {
            return false;
        };
        if radius <= 0.0 {
            return false;
        }
        // Components and wires only: other drawings and handwriting never turn a stroke into a wire.
        let circuit = schematic::circuit(self.elements());
        let scene = self.with_snap_grid(kritzel_core::snap::Scene::of_shapes(&circuit));
        let Some(chain) = schematic::wire_from_stroke(&scene, &stroke.p, radius) else {
            return false;
        };
        let (pen, color) = (stroke.pen.as_str(), stroke.c);
        let width = stroke.w;
        self.next_id += 1;
        let base = format!("w{}-{}", now_ms(), self.next_id);
        let mut added: Vec<Element> = chain
            .windows(2)
            .enumerate()
            .filter_map(|(i, w)| {
                kritzel_core::shapes::shape_from_drag(
                    "LINE",
                    (w[0][0], w[0][1]),
                    (w[1][0], w[1][1]),
                    &format!("{base}-{i}"),
                    pen,
                    color,
                    width,
                )
            })
            .collect();
        if added.is_empty() {
            return false;
        }
        for element in &mut added {
            if let Element::Shape(shape) = element {
                shape.d = stroke.d;
            }
            schematic::mark_wire(element);
        }
        self.snapshot();
        self.elements_mut().append(&mut added);
        schematic::tidy_junctions(self.elements_mut());
        self.selection_scene = None;
        self.invalidate_shapes();
        self.wet_mesh.clear();
        self.wet_layer.reset();
        self.offer_ink(stroke.p.clone());
        true
    }

    /// In schematic mode the wires on moved connection points move along with `elements`, the next state of the page,
    /// and the junction dots are brought up to date.
    pub(super) fn follow_wires(&self, elements: &mut Vec<Element>) {
        if self.schematic_mode {
            schematic::follow(self.elements(), elements);
            schematic::tidy_junctions(elements);
        }
        // Signals follow their coordinate system exactly, or take their own move as a shift in time.
        kritzel_core::signal::follow(self.elements(), elements);
    }

    /// Junction dots after lines were added or removed (schematic mode), within the same undo step.
    pub(super) fn tidy_schematic(&mut self) {
        if self.schematic_mode {
            schematic::tidy_junctions(self.elements_mut());
            self.selection_scene = None;
            self.invalidate_shapes();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_util::editor_pages;
    use super::*;
    use kritzel_core::tip_gestures::TapResult;

    fn ends(ed: &Editor) -> Vec<Vec<f64>> {
        ed.elements()
            .iter()
            .filter_map(|e| match e {
                Element::Shape(s) if s.k == "LINE" && schematic::part_of(e).is_none() => {
                    Some(s.p.clone())
                }
                _ => None,
            })
            .collect()
    }

    fn line(a: (f64, f64), b: (f64, f64)) -> Vec<f64> {
        (0..=20)
            .flat_map(|i| {
                let t = i as f64 / 20.0;
                [a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t, 1.0]
            })
            .collect()
    }

    #[test]
    fn a_stroke_from_a_connection_becomes_a_wire_that_follows_the_component() {
        let mut ed = editor_pages(1, Tool::Pen("BALLPOINT"));
        ed.zoom = 1.0;
        ed.schematic_mode = true;
        ed.snap_grid = 0.0;
        // A component: the resistor sample, its right pin at (156.7, 100).
        let mut part = schematic::symbols().remove(0).component().elements;
        for e in &mut part {
            let shift = kritzel_core::selection::Transform {
                dx: 100.0,
                dy: 90.0,
                ..Default::default()
            };
            *e = kritzel_core::selection::transform(e, shift).unwrap();
        }
        let pins: Vec<f64> = part.iter().flat_map(schematic::pin_points).collect();
        let pin = (pins[2], pins[3]);
        ed.elements_mut().extend(part);
        ed.finish_live_stroke(
            line((pin.0 + 2.0, pin.1 + 1.0), (260.0, pin.1 + 3.0)),
            TapResult::None,
        );
        assert_eq!(ends(&ed).len(), 1, "{:?}", ed.elements());
        assert_eq!(ends(&ed)[0][..2], [pin.0, pin.1]);
        // "Keep handwriting" brings the stroke back instead of the wire.
        ed.restore_ink();
        assert!(ends(&ed).is_empty());
        assert!(matches!(ed.elements().last(), Some(Element::Stroke(_))));
        ed.do_undo();
        // Draw it again, then move the component down: the wire comes along.
        ed.finish_live_stroke(line((pin.0 + 2.0, pin.1), (260.0, pin.1)), TapResult::None);
        ed.sel = vec![ed.elements()[0].id().unwrap().to_owned()];
        ed.grow_selection();
        ed.apply_touch_command(kritzel_core::selection::Command::Transform {
            transform: kritzel_core::selection::Transform {
                dy: 30.0,
                ..Default::default()
            },
        });
        let wire = &ends(&ed)[0];
        assert!((wire[1] - (pin.1 + 30.0)).abs() < 0.05, "{wire:?}");
        assert_eq!(wire[1], wire[3], "still level");
        // Without the mode a stroke stays a stroke.
        ed.schematic_mode = false;
        let before = ed.elements().len();
        ed.finish_live_stroke(
            line((260.0, wire_y(&ed)), (320.0, wire_y(&ed))),
            TapResult::None,
        );
        assert!(matches!(ed.elements().last(), Some(Element::Stroke(_))));
        assert_eq!(ed.elements().len(), before + 1);
    }

    fn wire_y(ed: &Editor) -> f64 {
        ends(ed)[0][1]
    }
}
