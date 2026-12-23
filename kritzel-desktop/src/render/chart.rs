//! Screen contrast for transparent charts. Only touch the cached display mesh,
//! never the notebook colors, export geometry or the live pen path.
use super::*;
use egui::epaint::{Mesh, Vertex};

#[derive(Clone, Copy)]
pub(crate) struct Backdrop {
    pub sheet: Rect,
    pub paper: Color32,
    pub outside: Color32,
    pub textured: bool,
}

pub(crate) fn luminance(c: Color32) -> f32 {
    let lin = |v: u8| {
        let v = f32::from(v) / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
}

pub(crate) fn readable(ink: Color32, bg: Color32, ratio: f32) -> Color32 {
    let l = luminance(bg);
    let target = if l > 0.179 {
        Color32::BLACK
    } else {
        Color32::WHITE
    };
    let ink = ink.to_opaque();
    for i in 0..20 {
        let c = ink.lerp_to_gamma(target, i as f32 * 0.05);
        let f = luminance(c);
        if (f.max(l) + 0.05) / (f.min(l) + 0.05) >= ratio {
            return c;
        }
    }
    target
}

impl Backdrop {
    pub fn key(self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::hash::DefaultHasher::new();
        (
            self.paper,
            self.outside,
            self.sheet.min.x.to_bits(),
            self.sheet.min.y.to_bits(),
            self.sheet.max.x.to_bits(),
            self.sheet.max.y.to_bits(),
            self.textured,
        )
            .hash(&mut h);
        h.finish()
    }
    pub fn adapt(self, e: &Element, opaque_plots: &[Rect], mut shape: Shape) -> Shape {
        let (ratio, white) = match e {
            Element::Diagram(d) => (
                4.5,
                !d.s.get("tr")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false),
            ),
            Element::Shape(s)
                if s.k == kritzel_core::signal::KIND || s.extra.contains_key("area") =>
            {
                let inside = !opaque_plots.is_empty() && {
                    let center = shape.visual_bounding_rect().center();
                    opaque_plots.iter().any(|r| r.contains(center))
                };
                (3., inside)
            }
            _ => return shape,
        };
        // Its formulas may stand beside the white backing, on the paper itself.
        if white
            && matches!(e, Element::Diagram(_))
            && let Shape::Vec(parts) = &mut shape
        {
            for part in parts {
                let center = part.visual_bounding_rect().center();
                if opaque_plots.iter().any(|r| r.contains(center)) {
                    Self {
                        paper: Color32::WHITE,
                        outside: Color32::WHITE,
                        textured: false,
                        ..self
                    }
                    .paint(part, ratio);
                } else {
                    self.paint(part, ratio);
                }
            }
            return shape;
        }
        // The legacy opaque chart has its own white backing, including outside the sheet.
        let surface = if white {
            Self {
                paper: Color32::WHITE,
                outside: Color32::WHITE,
                textured: false,
                ..self
            }
        } else {
            self
        };
        surface.paint(&mut shape, ratio);
        shape
    }

    fn paint(self, shape: &mut Shape, ratio: f32) {
        match shape {
            Shape::Vec(list) => {
                for item in list {
                    self.paint(item, ratio);
                }
            }
            Shape::Mesh(m) => {
                let Some(base) = m
                    .vertices
                    .iter()
                    .max_by_key(|v| v.color.a())
                    .map(|v| v.color)
                else {
                    return;
                };
                if base.a() == 0 {
                    return;
                }
                let ink = base.to_opaque();
                // Keep the regular and fine grids subordinate to numbers and axes.
                let ratio = if [0xffcdd3da_u32, 0xffe6e9ed, 0xffdadfe4]
                    .iter()
                    .any(|c| ink == ink::color(i64::from(*c), ""))
                {
                    1.65
                } else {
                    ratio
                };
                // Thin handwriting and dotted guides lose contrast to antialiasing.
                // Leave extra headroom on dark sheets, keeping grid lines quieter.
                let adapt = |bg| {
                    let target = if luminance(bg) < 0.055 {
                        if ratio >= 4.5 && ink.r() == ink.g() && ink.g() == ink.b() {
                            10.
                        } else if ratio >= 3. {
                            4.5
                        } else {
                            ratio
                        }
                    } else {
                        ratio
                    };
                    readable(ink, bg, target)
                };
                let a = adapt(self.paper);
                let b = adapt(self.outside);
                let bounds = m.calc_bounds();
                let inside = self.sheet.contains_rect(bounds);
                let outside = !self.sheet.intersects(bounds);
                let halo = self.textured && !outside && base.a() > 160;
                let recolor = !(inside && a == ink || outside && b == ink || a == ink && b == ink);
                if !recolor && !halo {
                    return;
                }
                let mesh = std::sync::Arc::make_mut(m);
                if recolor && (inside || outside || a == b) {
                    let color = if outside { b } else { a };
                    for v in &mut mesh.vertices {
                        tint(v, color);
                    }
                } else if recolor {
                    split_mesh(mesh, self.sheet, a, b);
                }
                // A PDF or image can change luminance at any point. A narrow
                // opposing edge keeps strokes legible without GPU readback.
                if halo {
                    let mut border = Mesh::default();
                    let edge = if luminance(a) < 0.179 {
                        Color32::WHITE
                    } else {
                        Color32::BLACK
                    };
                    for offset in [
                        egui::vec2(0.9, 0.),
                        egui::vec2(-0.9, 0.),
                        egui::vec2(0., 0.9),
                        egui::vec2(0., -0.9),
                    ] {
                        let start = border.vertices.len() as u32;
                        border
                            .vertices
                            .extend(mesh.vertices.iter().copied().map(|mut v| {
                                v.pos += offset;
                                tint(&mut v, edge);
                                v.color = v.color.gamma_multiply(0.64);
                                v
                            }));
                        border
                            .indices
                            .extend(mesh.indices.iter().map(|index| start + index));
                    }
                    *shape = Shape::Vec(vec![Shape::mesh(border), Shape::Mesh(m.clone())]);
                }
            }
            _ => {}
        }
    }
}

fn tint(v: &mut Vertex, c: Color32) {
    v.color = Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), v.color.a());
}

// One line can span the entire diagram with just two endpoints. Interpolating
// endpoint colors would leave a long grey fade. Split only crossing triangles.
fn split_mesh(mesh: &mut Mesh, sheet: Rect, a: Color32, b: Color32) {
    let original = mesh.vertices.len();
    let mut kept = 0;
    let end = mesh.indices.len();
    for i in (0..end).step_by(3) {
        let triangle = [0, 1, 2].map(|j| mesh.vertices[mesh.indices[i + j] as usize]);
        let bounds = Rect::from_points(&triangle.map(|v| v.pos));
        if sheet.contains_rect(bounds) || !sheet.intersects(bounds) {
            mesh.indices.copy_within(i..i + 3, kept);
            kept += 3;
            continue;
        }
        let mut poly = triangle.to_vec();
        for (axis, edge, dir) in [
            (0, sheet.left(), 1.),
            (0, sheet.right(), -1.),
            (1, sheet.top(), 1.),
            (1, sheet.bottom(), -1.),
        ] {
            if poly.is_empty() {
                break;
            }
            let dist = |v: Vertex| (v.pos[axis] - edge) * dir;
            if poly.iter().all(|v| dist(*v) >= 0.) {
                continue;
            }
            let mut inside = Vec::with_capacity(6);
            let mut outside = Vec::with_capacity(6);
            let mut prev = *poly.last().unwrap();
            for v in poly {
                let (x, y) = (dist(prev), dist(v));
                if (x < 0.) != (y < 0.) {
                    let t = x / (x - y);
                    let mid = Vertex {
                        pos: prev.pos.lerp(v.pos, t),
                        uv: v.uv,
                        color: prev.color.lerp_to_gamma(v.color, t),
                    };
                    inside.push(mid);
                    outside.push(mid);
                }
                if y < 0. {
                    outside.push(v);
                } else {
                    inside.push(v);
                }
                prev = v;
            }
            emit(mesh, outside, b);
            poly = inside;
        }
        emit(mesh, poly, a);
    }
    mesh.indices.drain(kept..end);
    for v in &mut mesh.vertices[..original] {
        tint(v, if sheet.contains(v.pos) { a } else { b });
    }
}

fn emit(mesh: &mut Mesh, poly: Vec<Vertex>, color: Color32) {
    if poly.len() < 3 {
        return;
    }
    let base = mesh.vertices.len() as u32;
    for i in 2..poly.len() as u32 {
        mesh.add_triangle(base, base + i - 1, base + i);
    }
    mesh.vertices.extend(poly.into_iter().map(|mut v| {
        tint(&mut v, color);
        v
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn intent_color_contrast_on_midtones_and_saturated_paper() {
        for r in (0..=255).step_by(17) {
            for g in (0..=255).step_by(17) {
                for b in (0..=255).step_by(17) {
                    let paper = Color32::from_rgb(r, g, b);
                    for c in [
                        paper,
                        Color32::WHITE,
                        Color32::BLACK,
                        Color32::from_rgb(22, 100, 190),
                    ] {
                        let (a, b) = (luminance(paper), luminance(readable(c, paper, 4.5)));
                        assert!((a.max(b) + 0.05) / (a.min(b) + 0.05) >= 4.5);
                    }
                }
            }
        }
    }

    #[test]
    fn intent_dark_workspace_keeps_thin_labels_bright_beyond_the_sheet() {
        let outside = Color32::from_rgb(25, 28, 35);
        let backdrop = Backdrop {
            sheet: Rect::from_min_max(egui::pos2(0., 0.), egui::pos2(50., 100.)),
            paper: Color32::WHITE,
            outside,
            textured: false,
        };
        let mut m = Mesh::default();
        let ink = Color32::from_gray(26);
        m.add_colored_rect(
            Rect::from_min_max(egui::pos2(12., 48.), egui::pos2(80., 50.)),
            ink,
        );
        let mut shape = Shape::mesh(m);
        backdrop.paint(&mut shape, 4.5);
        let Shape::Mesh(m) = shape else {
            panic!("expected mesh")
        };
        for v in &m.vertices {
            if v.pos.x > 50. {
                assert!((luminance(v.color) + 0.05) / (luminance(outside) + 0.05) >= 10.);
            } else if v.pos.x < 50. {
                assert_eq!(v.color, ink);
            }
        }
    }

    #[test]
    fn intent_long_axis_is_split_at_both_page_edges_without_color_fade() {
        let sheet = Rect::from_min_max(egui::pos2(10., 0.), egui::pos2(80., 100.));
        let mut m = Mesh::default();
        m.add_colored_rect(
            Rect::from_min_max(egui::pos2(0., 48.), egui::pos2(100., 52.)),
            Color32::BLACK,
        );
        split_mesh(&mut m, sheet, Color32::BLACK, Color32::WHITE);
        let mut area = 0.;
        for tri in m.indices.as_chunks::<3>().0 {
            let [a, b, c] = [0, 1, 2].map(|i| m.vertices[tri[i] as usize]);
            assert_eq!(a.color, b.color);
            assert_eq!(b.color, c.color);
            assert_eq!(
                a.color,
                if sheet.contains(a.pos + ((b.pos - a.pos) + (c.pos - a.pos)) / 3.) {
                    Color32::BLACK
                } else {
                    Color32::WHITE
                }
            );
            area += ((b.pos - a.pos).rot90().dot(c.pos - a.pos)).abs() / 2.;
        }
        assert!((area - 400.).abs() < 0.01);
    }
}
