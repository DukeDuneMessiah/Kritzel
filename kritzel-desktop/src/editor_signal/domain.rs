//! A temporary top view for drawing the bounds of an integral. Only a valid completed contour
//! changes the notebook. The selected camera and the ordinary ink tools are untouched.
use super::*;
use crate::i18n::tx;
use diagram::region::Region;
type Point = [f64; 2];

#[derive(Clone)]
pub(super) struct Pad {
    id: String,
    span: f64,
    append: bool,
    rectangle: bool,
    snap: bool,
    error: Option<&'static str>,
}

impl Pad {
    pub(super) fn new(d: &Diagram, p: Plot) -> Self {
        let mut span = p.radius.max(2.);
        for &v in region(d).contours.iter().flatten().flatten() {
            span = span.max(v.abs());
        }
        Self {
            id: d.id.clone(),
            span: span.ceil(),
            append: false,
            rectangle: false,
            snap: false,
            error: None,
        }
    }

    fn scale(&self, d: &Diagram) -> f64 {
        d.w.min(d.h) * 0.4 / self.span
    }
    fn coords(&self, d: &Diagram, q: Point) -> Point {
        let scale = self.scale(d);
        let raw = [
            (q[0] - d.x - d.w / 2.) / scale,
            (d.y + d.h / 2. - q[1]) / scale,
        ];
        raw.map(|v| {
            let v = v.clamp(-self.span, self.span);
            if self.snap {
                (v / self.span * 8.).round() * self.span / 8.
            } else {
                v
            }
        })
    }
}

pub(super) struct Trace {
    diagram: Diagram,
    pad: Pad,
    points: Vec<Point>,
    tolerance: f64,
}

impl Trace {
    pub(super) fn push(&mut self, q: Point) {
        let v = self.pad.coords(&self.diagram, q);
        let end = self.points.last().unwrap();
        if self.pad.rectangle {
            self.points.truncate(1);
            self.points.push(v);
        } else if (v[0] - end[0]).hypot(v[1] - end[1]) >= self.tolerance / 14. {
            if self.points.len() >= 2048 {
                self.points = self.points.iter().step_by(2).copied().collect();
            }
            self.points.push(v);
        }
    }
    fn outline(&self) -> Vec<Point> {
        if self.pad.rectangle && self.points.len() == 2 {
            let [x, y] = self.points[0];
            let [u, v] = self.points[1];
            vec![[x, y], [u, y], [u, v], [x, v], [x, y]]
        } else {
            self.points.clone()
        }
    }
}

pub(super) fn region(d: &Diagram) -> Region {
    d.s.get("region3d")
        .and_then(Region::read)
        .unwrap_or_default()
}

impl Editor {
    pub(super) fn begin_trace(&mut self, d: &Diagram, src: Source, q: Point) -> bool {
        let Some(pad) = self.signal.domain.as_mut().filter(|t| t.id == d.id) else {
            return false;
        };
        if src == Source::Touch {
            return false;
        }
        pad.error = None;
        let tolerance =
            (14. / (f64::from(self.zoom) * pad.scale(d))).clamp(pad.span * 0.04, pad.span * 0.2);
        self.signal.drag = Some(Drag::Trace(Box::new(Trace {
            diagram: d.clone(),
            pad: pad.clone(),
            points: vec![pad.coords(d, q)],
            tolerance,
        })));
        true
    }

    pub(super) fn finish_trace(&mut self, t: Trace) {
        let Some((d, p)) = self.selected_integral() else {
            return;
        };
        if d != t.diagram || self.read_only || !self.editing_domain(&d.id) {
            return;
        }
        let r = region(&d);
        let result = r.traced(&t.outline(), t.tolerance, t.pad.append);
        match result.and_then(|next| self.save_region(&d, p, next)) {
            Ok(()) => {
                self.signal.domain = None;
                self.signal.integral_tool = None;
            }
            Err(e) => {
                if let Some(pad) = self.signal.domain.as_mut() {
                    pad.error = Some(e);
                }
            }
        }
    }

    pub(in crate::editor) fn editing_domain(&self, id: &str) -> bool {
        self.signal.domain.as_ref().is_some_and(|p| p.id == id)
    }

    pub(super) fn save_region(
        &mut self,
        d: &Diagram,
        p: Plot,
        r: Region,
    ) -> Result<(), &'static str> {
        if self.read_only || self.sel.as_slice() != [d.id.as_str()] {
            return Err("Auswahl prüfen");
        }
        if r.value(p).is_none() {
            return Err("Funktion im Gebiet nicht definiert oder Gebiet zu komplex");
        }
        if r != region(d) || Spec::from_map(&d.s).integral != Some(p) {
            self.snapshot();
            self.edit_chart_quietly(&d.id, |s| {
                s.region = r;
                s.integral = Some(p);
            });
            self.selection_scene = None;
            self.invalidate_shapes();
        }
        Ok(())
    }

    pub(super) fn save_limits(&mut self, text: &str) -> bool {
        let Some((d, p)) = self.selected_integral() else {
            return false;
        };
        let Some(pad) = self.signal.domain.as_ref().filter(|t| t.id == d.id) else {
            return false;
        };
        if text.len() > 512 {
            return false;
        }
        let parts = text.split(';').map(str::trim).collect::<Vec<_>>();
        let [a, b, g, h] = parts.as_slice() else {
            return false;
        };
        let (Some(lo), Some(hi)) = (number_value(a), number_value(b)) else {
            return false;
        };
        let Some(r) = region(&d).between(lo, hi, g, h, pad.append) else {
            return false;
        };
        if let Err(e) = self.save_region(&d, p, r) {
            self.signal.reason = Some(e);
            return false;
        }
        self.signal.domain = None;
        self.signal.integral_tool = None;
        true
    }

    pub(super) fn save_surface(&mut self, text: &str) -> bool {
        let Some((d, p)) = self.selected_integral() else {
            return false;
        };
        if !matches!(
            p.kind,
            diagram::integral::Integral::Double | diagram::integral::Integral::Surface
        ) {
            return false;
        }
        let mut r = region(&d);
        let text = text.trim();
        if kritzel_core::plot_expression::Expression::parse_xy(text).is_none() {
            self.signal.reason = Some("Formel mit x und y prüfen");
            return false;
        }
        r.formula = text
            .split_once('=')
            .map_or(text, |(_, rhs)| rhs.trim())
            .into();
        match self.save_region(&d, p, r) {
            Ok(()) => {
                self.signal.integral_tool = None;
                true
            }
            Err(e) => {
                self.signal.reason = Some(e);
                false
            }
        }
    }

    pub(super) fn domain_controls(
        &mut self,
        ui: &mut Ui,
        lk: sel_bar::Look,
        d: &Diagram,
        p: Plot,
    ) -> bool {
        let Some(pad) = self.signal.domain.as_mut().filter(|v| v.id == d.id) else {
            return false;
        };
        let mut cancel = false;
        let mut reset = false;
        let mut bounds = false;
        let r = region(d);
        ui.horizontal_wrapped(|ui| {
            let mut tool = |title: &str, on| {
                sel_bar::text_button(ui, 0., egui::RichText::new(tx(title)), on, lk, title)
                    .clicked()
            };
            if tool("Umriss", !pad.rectangle) {
                pad.rectangle = false;
            }
            if tool("Rechteck", pad.rectangle) {
                pad.rectangle = true;
            }
            bounds = tool("Grenzen eingeben", false);
            if tool("Einrasten", pad.snap) {
                pad.snap = !pad.snap;
            }
            if !r.contours.is_empty() {
                if tool("Loch oder Insel", pad.append) {
                    pad.append = !pad.append;
                }
                reset = tool("Zum Kreissektor", false);
            }
            if tool("−", false) {
                pad.span = (pad.span * 2.).min(512.);
            }
            if tool("+", false) {
                pad.span = (pad.span * 0.5).max(0.125);
            }
            cancel = tool("Abbrechen", false);
        });
        let hint = if pad.rectangle {
            "Zwei gegenüberliegende Ecken mit dem Stift verbinden"
        } else if pad.append {
            "Innen ein Loch oder daneben eine Insel zeichnen"
        } else {
            "Neuen Rand mit dem Stift zeichnen und am Startpunkt schliessen"
        };
        ui.label(egui::RichText::new(tx(pad.error.unwrap_or(hint))).color(lk.ink));
        if bounds {
            self.enter_value(&d.id, Field::Bounds, String::new());
        }
        if reset {
            let result = self.save_region(
                d,
                p,
                Region {
                    formula: r.formula,
                    ..Default::default()
                },
            );
            if let Err(e) = result {
                if let Some(pad) = self.signal.domain.as_mut() {
                    pad.error = Some(e);
                }
            } else {
                cancel = true;
            }
        }
        if cancel {
            self.signal.domain = None;
            self.signal.integral_tool = None;
        }
        true
    }

    pub(super) fn paint_domain(&self, painter: &egui::Painter, th: &Theme, view: View) -> bool {
        let Some(pad) = &self.signal.domain else {
            return false;
        };
        let Some((d, _)) = self.selected_integral().filter(|(d, _)| d.id == pad.id) else {
            return false;
        };
        let unit = pad.scale(&d);
        let xy = |[x, y]: Point| {
            view.to_screen(
                (d.x + d.w / 2. + x * unit) as f32,
                (d.y + d.h / 2. - y * unit) as f32,
            )
        };
        let box_rect = Rect::from_two_pos(
            view.to_screen(d.x as f32, d.y as f32),
            view.to_screen((d.x + d.w) as f32, (d.y + d.h) as f32),
        );
        let painter = painter.with_clip_rect(painter.clip_rect().intersect(box_rect));
        painter.rect_filled(box_rect.shrink(2.), 3., th.surface);
        let l = pad.span;
        for i in -8..=8 {
            let t = i as f64 * l / 8.;
            let stroke = if i == 0 {
                Stroke::new(1.5, th.ink)
            } else {
                Stroke::new(1., th.line2)
            };
            painter.line_segment([xy([-l, t]), xy([l, t])], stroke);
            painter.line_segment([xy([t, -l]), xy([t, l])], stroke);
            if i % 4 == 0 {
                painter.text(
                    xy([t, -l]) + vec2(0., 2.),
                    Align2::CENTER_TOP,
                    t.to_string(),
                    font(11., W::Medium),
                    th.ink,
                );
                painter.text(
                    xy([-l, t]) - vec2(4., 0.),
                    Align2::RIGHT_CENTER,
                    t.to_string(),
                    font(11., W::Medium),
                    th.ink,
                );
            }
        }
        for (q, s) in [([l, 0.], "x"), ([0., l], "y")] {
            painter.text(xy(q), Align2::LEFT_BOTTOM, s, font(12., W::Semi), th.ink);
        }
        for contour in region(&d).contours {
            painter.add(Shape::closed_line(
                contour.into_iter().map(xy).collect(),
                Stroke::new(2., if pad.append { th.acc } else { th.muted }),
            ));
        }
        if let Some(Drag::Trace(t)) = &self.signal.drag {
            let points: Vec<_> = t.outline().into_iter().map(xy).collect();
            let a = points[0];
            let b = *points.last().unwrap();
            let r = (t.tolerance * unit) as f32 * view.zoom;
            painter.circle_stroke(a, r, Stroke::new(1.5, th.acc));
            if points.len() >= 4 && a.distance(b) <= r {
                painter.circle_filled(a, 4., th.acc);
            }
            painter.add(Shape::line(points, Stroke::new(2.5, th.acc)));
            let [x, y] = *t.points.last().unwrap();
            painter.text(
                b - vec2(5., 12.),
                Align2::RIGHT_BOTTOM,
                format!("({x:.2} | {y:.2})"),
                font(12., W::Semi),
                th.ink,
            );
        }
        true
    }
}
