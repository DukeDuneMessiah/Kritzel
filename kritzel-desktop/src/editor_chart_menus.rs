//! The menus of a coordinate system's bar as pictures (user feedback 2026-12-18: "the menu of a selected coordinate
//! system is not intuitive and not pretty yet"). Before, `+ Signal ▾` and the kind of chart were lists of words
//! (`Dreieck`, `Spektrum |X(Ω)|, −π…π`); with the pen the user looked for a shape and had to read. Now both are
//! grids of tiles with a small picture drawn from the signal model itself (`kritzel_core::signal::pictogram`) or of
//! the axes of that kind, the view menu has the grid as one segmented row and switches instead of a word list, and
//! the bar's buttons carry a picture or an icon next to a short name.
//!
//! Only drawing and picking here; what is allowed where comes from `kritzel_core::signal_domain`.

use super::*;
use kritzel_core::signal::{self, Form, Preset};
use kritzel_core::signal_domain::{self, Kind, Reading};
use std::f32::consts::PI;

/// Size of a form tile and of a kind tile (larger on the tablet: 48 dp and more).
fn form_tile() -> Vec2 {
    if cfg!(target_os = "android") {
        vec2(104.0, 84.0)
    } else {
        vec2(92.0, 70.0)
    }
}

fn kind_tile() -> Vec2 {
    if cfg!(target_os = "android") {
        vec2(136.0, 112.0)
    } else {
        vec2(128.0, 104.0)
    }
}

/// A point of the unit square (x right, y up) in `r`.
fn at(r: Rect, u: f32, v: f32) -> Pos2 {
    pos2(r.left() + u * r.width(), r.bottom() - v * r.height())
}

/// A line with a small arrow head at its end.
fn arrow(p: &egui::Painter, from: Pos2, to: Pos2, stroke: Stroke) {
    p.line_segment([from, to], stroke);
    let d = (to - from).normalized();
    let side = vec2(-d.y, d.x);
    let head = 4.0;
    p.line_segment([to, to - d * head + side * head * 0.7], stroke);
    p.line_segment([to, to - d * head - side * head * 0.7], stroke);
}

pub(super) fn paint_preset(p: &egui::Painter, r: Rect, preset: Preset, ink: Color32) {
    match preset {
        Preset::Standard(form) => paint_form(p, r, form, ink),
        Preset::Constant => {
            arrow(
                p,
                at(r, 0., 0.14),
                at(r, 1., 0.14),
                Stroke::new(1., ink.gamma_multiply(0.35)),
            );
            p.line_segment([at(r, 0., 0.7), at(r, 1., 0.7)], Stroke::new(2., ink));
        }
    }
}

/// The picture of a signal form (`signal::pictogram`): its time axis faint, its line in `ink`.
pub(super) fn paint_form(p: &egui::Painter, r: Rect, form: Form, ink: Color32) {
    let pic = signal::pictogram(form);
    let axis = ink.gamma_multiply(0.35);
    let y = pic.axis_y as f32;
    arrow(p, at(r, 0.0, y), at(r, 1.0, y), Stroke::new(1.0, axis));
    for path in &pic.paths {
        let pts: Vec<Pos2> = path
            .iter()
            .map(|q| at(r, q[0] as f32, q[1] as f32))
            .collect();
        p.add(Shape::line(pts, Stroke::new(2.0, ink)));
    }
}

/// A small picture of a kind of coordinate system: its axes and what typically lies in it.
pub(super) fn paint_kind(p: &egui::Painter, r: Rect, kind: Kind, ink: Color32) {
    let axis = Stroke::new(1.1, ink.gamma_multiply(0.45));
    let line = Stroke::new(1.8, ink);
    let curve = |f: &dyn Fn(f32) -> f32, u0: f32, u1: f32| {
        let pts: Vec<Pos2> = (0..=32)
            .map(|i| {
                let u = u0 + (u1 - u0) * i as f32 / 32.0;
                at(r, u, f(u))
            })
            .collect();
        p.add(Shape::line(pts, line));
    };
    let cross = |c: Pos2, s: f32| {
        p.line_segment([c - vec2(s, s), c + vec2(s, s)], line);
        p.line_segment([c - vec2(s, -s), c + vec2(s, -s)], line);
    };
    match kind {
        Kind::Time => {
            arrow(p, at(r, 0.02, 0.22), at(r, 1.0, 0.22), axis);
            arrow(p, at(r, 0.15, 0.02), at(r, 0.15, 1.0), axis);
            let pts = [
                (0.02, 0.22),
                (0.35, 0.22),
                (0.35, 0.8),
                (0.62, 0.8),
                (0.62, 0.22),
                (0.95, 0.22),
            ];
            p.add(Shape::line(
                pts.iter().map(|&(u, v)| at(r, u, v)).collect(),
                line,
            ));
        }
        Kind::Function => {
            arrow(p, at(r, 0.02, 0.3), at(r, 1.0, 0.3), axis);
            arrow(p, at(r, 0.5, 0.02), at(r, 0.5, 1.0), axis);
            curve(&|u| 0.18 + 3.0 * (u - 0.5).powi(2), 0.12, 0.88);
        }
        Kind::Sequence => {
            arrow(p, at(r, 0.02, 0.2), at(r, 1.0, 0.2), axis);
            for (i, h) in [0.55_f32, 0.85, 0.65, 0.4, 0.3, 0.5].iter().enumerate() {
                let u = 0.12 + i as f32 * 0.15;
                p.line_segment([at(r, u, 0.2), at(r, u, *h)], line);
                p.circle_filled(at(r, u, *h), 2.4, ink);
            }
        }
        Kind::Spectrum | Kind::SpectrumFree | Kind::SpectrumNorm => {
            arrow(p, at(r, 0.02, 0.15), at(r, 1.0, 0.15), axis);
            arrow(p, at(r, 0.5, 0.02), at(r, 0.5, 1.0), axis);
            curve(
                &|u| {
                    let x = (u - 0.5) * 16.0;
                    let s = if x.abs() < 1e-3 {
                        1.0
                    } else {
                        (x.sin() / x).abs()
                    };
                    0.15 + 0.75 * s
                },
                0.06,
                0.94,
            );
            if kind == Kind::SpectrumNorm {
                // −π and π as two short bars on the axis: the band repeats outside them.
                for u in [0.12, 0.88] {
                    p.line_segment([at(r, u, 0.06), at(r, u, 0.26)], Stroke::new(1.6, ink));
                }
            } else if kind == Kind::SpectrumFree {
                for u in [0.32, 0.68] {
                    p.extend(Shape::dashed_line(
                        &[at(r, u, 0.15), at(r, u, 0.95)],
                        Stroke::new(1.0, ink.gamma_multiply(0.6)),
                        3.0,
                        2.0,
                    ));
                }
            }
        }
        Kind::ZPlane => {
            arrow(p, at(r, 0.1, 0.5), at(r, 0.9, 0.5), axis);
            arrow(p, at(r, 0.5, 0.0), at(r, 0.5, 1.0), axis);
            let c = at(r, 0.5, 0.5);
            let rad = r.height() * 0.36;
            p.circle_stroke(c, rad, Stroke::new(1.3, ink.gamma_multiply(0.7)));
            cross(c + vec2(rad * 0.45, -rad * 0.45), 3.0);
            cross(c + vec2(rad * 0.45, rad * 0.45), 3.0);
            p.circle_stroke(c + vec2(-rad * 0.55, 0.0), 3.2, line);
        }
        Kind::Complex => {
            arrow(p, at(r, 0.05, 0.5), at(r, 0.95, 0.5), axis);
            arrow(p, at(r, 0.62, 0.0), at(r, 0.62, 1.0), axis);
            cross(at(r, 0.32, 0.78), 3.0);
            cross(at(r, 0.32, 0.22), 3.0);
            p.circle_stroke(at(r, 0.18, 0.5), 3.2, line);
        }
        Kind::Phasor => {
            arrow(p, at(r, 0.05, 0.62), at(r, 0.95, 0.62), axis);
            arrow(p, at(r, 0.4, 1.0), at(r, 0.4, 0.0), axis);
            arrow(p, at(r, 0.4, 0.62), at(r, 0.85, 0.2), line);
            arrow(
                p,
                at(r, 0.4, 0.62),
                at(r, 0.78, 0.86),
                Stroke::new(1.8, ink.gamma_multiply(0.6)),
            );
        }
        Kind::BodeMagnitude | Kind::BodePhase => {
            let frame = Rect::from_min_max(at(r, 0.08, 0.95), at(r, 0.95, 0.05));
            p.rect_stroke(frame, 1.0, axis, egui::StrokeKind::Middle);
            for u in [0.37, 0.66] {
                p.extend(Shape::dashed_line(
                    &[at(r, u, 0.05), at(r, u, 0.95)],
                    Stroke::new(0.8, ink.gamma_multiply(0.35)),
                    2.0,
                    2.0,
                ));
            }
            if kind == Kind::BodeMagnitude {
                curve(
                    &|u| {
                        let x = (u - 0.5) * 8.0;
                        0.78 - 0.1 * (1.0 + x.exp()).ln()
                    },
                    0.08,
                    0.95,
                );
            } else {
                curve(&|u| 0.5 + 0.38 * (-(u - 0.52) * 10.0).tanh(), 0.08, 0.95);
            }
        }
    }
}

/// How many tiles go side by side, `most` at the widest: a low menu leaves the drawing visible.
fn fitting(ui: &mut Ui, size: Vec2, most: usize) -> usize {
    let columns = (((ui.available_width() + 6.0) / (size.x + 6.0)) as usize).clamp(2, most);
    ui.set_width((size.x + 6.0) * columns as f32 - 6.0);
    columns
}

/// Grid of signal form tiles, three in a row; the chosen one (if any) is marked. Returns the tapped form.
pub(super) fn form_grid(
    ui: &mut Ui,
    th: &Theme,
    forms: &[Form],
    chosen: Option<Preset>,
) -> Option<Preset> {
    let mut forms: Vec<_> = forms.iter().copied().map(Preset::Standard).collect();
    if let Some(i) = forms
        .iter()
        .position(|f| *f == Preset::Standard(Form::Line))
    {
        forms.insert(i + 1, Preset::Constant);
    }
    let size = form_tile();
    let mut pick = None;
    let columns = fitting(ui, size, 5);
    for row in forms.chunks(columns) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for &form in row {
                if crate::widgets::picture_tile(
                    ui,
                    th,
                    size,
                    form.label(),
                    "",
                    chosen == Some(form),
                    true,
                    |p, r, ink| paint_preset(p, r, form, ink),
                )
                .clicked()
                {
                    pick = Some(form);
                }
            }
        });
    }
    pick
}

/// Grid of chart kind tiles. With content only the kinds of the same family can be picked (the
/// others are greyed with the reason as their tooltip). Returns the tapped kind.
pub(super) fn kind_grid(
    ui: &mut Ui,
    th: &Theme,
    spec: &kritzel_core::diagram::Spec,
    has_content: bool,
) -> Option<Kind> {
    let size = kind_tile();
    let now = Kind::of(spec);
    let mut pick = None;
    let columns = fitting(ui, size, 4);
    for row in Kind::ALL.chunks(columns) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for &k in row {
                let ok = signal_domain::can_switch(spec, k, has_content);
                let r = crate::widgets::picture_tile(
                    ui,
                    th,
                    size,
                    k.short(),
                    k.hint(),
                    k == now,
                    ok,
                    |p, rect, ink| paint_kind(p, rect, k, ink),
                );
                let r = if ok {
                    r.on_hover_text(crate::i18n::tx(k.label()))
                } else {
                    r.on_hover_text(crate::i18n::tx(
                        "Nur bei leerem Koordinatensystem – sonst über „Umwandeln“",
                    ))
                };
                if ok && r.clicked() && k != now {
                    pick = Some(k);
                }
            }
        });
    }
    pick
}

fn reading_tile() -> Vec2 {
    if cfg!(target_os = "android") {
        vec2(104.0, 84.0)
    } else {
        vec2(94.0, 74.0)
    }
}

/// Tiles side by side in this width: all, or even rows of them with room left for the ✕ beside.
fn tile_columns(count: usize, width: f32) -> usize {
    let fits = |n: &usize| *n as f32 * (reading_tile().x + 5.0) + 40.0 <= width;
    (1..=3)
        .map(|rows| count.div_ceil(rows))
        .find(fits)
        .unwrap_or(2)
}

/// The offer after a sketch: every way to read it as a picture of what one gets. Returns the tapped one.
pub(super) fn reading_tiles(
    ui: &mut Ui,
    th: &Theme,
    readings: &[Reading],
    chosen: Option<Reading>,
) -> Option<Reading> {
    let columns = tile_columns(readings.len(), ui.available_width());
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
        let rows = readings.chunks(columns);
        rows.fold(None, |pick, row| {
            ui.horizontal(|ui| tile_row(ui, th, row, chosen))
                .inner
                .or(pick)
        })
    })
    .inner
}

fn tile_row(
    ui: &mut Ui,
    th: &Theme,
    readings: &[Reading],
    chosen: Option<Reading>,
) -> Option<Reading> {
    let mut pick = None;
    for &reading in readings {
        let on = chosen == Some(reading);
        let paint = |p: &egui::Painter, r: Rect, ink: Color32| match reading.axis {
            None if reading.numbers => paint_kind(p, r, reading.kind, ink),
            _ => paint_wave(p, r, reading, ink, th.acc),
        };
        if crate::widgets::picture_tile(
            ui,
            th,
            reading_tile(),
            reading.label(),
            "",
            on,
            true,
            paint,
        )
        .on_hover_text(crate::i18n::tx(reading.hint()))
        .clicked()
        {
            pick = Some(reading);
        }
    }
    pick
}

/// Two periods of a wave over the axis it would get, with the numbers written there.
fn paint_wave(p: &egui::Painter, r: Rect, reading: Reading, ink: Color32, accent: Color32) {
    let axis = Stroke::new(1.1, ink.gamma_multiply(0.5));
    let line = Stroke::new(1.8, accent);
    let (left, end, middle) = (0.08, 0.84, 0.56);
    arrow(p, at(r, 0.0, middle), at(r, 1.0, middle), axis);
    arrow(p, at(r, left, 0.1), at(r, left, 1.05), axis);
    let wave = |u: f32| middle + 0.4 * ((u - left) / (end - left) * 4.0 * PI).sin();
    if reading.kind == Kind::Sequence {
        for i in 0..=12 {
            let u = left + (end - left) * i as f32 / 12.0;
            p.line_segment([at(r, u, middle), at(r, u, wave(u))], line);
            p.circle_filled(at(r, u, wave(u)), 1.8, accent);
        }
    } else {
        let pts = (0..=48).map(|i| left + (end - left) * i as f32 / 48.0);
        p.add(Shape::line(pts.map(|u| at(r, u, wave(u))).collect(), line));
    }
    let [one, two] = reading.ticks();
    let text = |u: f32, align: egui::Align2, s: &str| {
        let at = at(r, u, 0.0) + vec2(0.0, 3.0);
        p.text(
            at,
            align,
            s,
            crate::theme::font(9.5, crate::theme::W::Medium),
            ink,
        );
    };
    for (u, s) in [((left + end) / 2.0, one), (end, two)] {
        if !s.is_empty() {
            p.line_segment(
                [
                    at(r, u, middle) - vec2(0.0, 2.5),
                    at(r, u, middle) + vec2(0.0, 2.5),
                ],
                axis,
            );
            text(u, egui::Align2::CENTER_BOTTOM, s);
        }
    }
}

/// A small double arrow "⇄" for the transform button, drawn so it matches the other bar pictures.
pub(super) fn paint_transform(p: &egui::Painter, r: Rect, ink: Color32) {
    let s = Stroke::new(1.6, ink);
    arrow(p, at(r, 0.1, 0.65), at(r, 0.9, 0.65), s);
    arrow(p, at(r, 0.9, 0.35), at(r, 0.1, 0.35), s);
}

/// A plus for "+ Signal" with a small wave, so it reads "put a signal in".
pub(super) fn paint_add_signal(p: &egui::Painter, r: Rect, ink: Color32) {
    let s = Stroke::new(1.6, ink);
    let pts: Vec<Pos2> = (0..=20)
        .map(|i| {
            let u = i as f32 / 20.0;
            at(r, u * 0.62, 0.5 + 0.3 * (u * 2.0 * PI).sin())
        })
        .collect();
    p.add(Shape::line(pts, s));
    let c = at(r, 0.84, 0.5);
    p.line_segment([c - vec2(4.0, 0.0), c + vec2(4.0, 0.0)], s);
    p.line_segment([c - vec2(0.0, 4.0), c + vec2(0.0, 4.0)], s);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pictures of the two grids for a look by eye (`target/onenote-qa/chart-menus.png`).
    #[test]
    #[ignore = "renders a PNG with the GPU"]
    fn chart_menu_snapshots() {
        use crate::qa_render;
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        Theme::LIGHT.apply(&ctx);
        let th = Theme::LIGHT;
        let spec = kritzel_core::diagram::Spec::default();
        let mut output: Option<egui::FullOutput> = None;
        for i in 0..4 {
            if let Some(out) = output.as_mut() {
                qa_render::upload(out);
            }
            output = Some(ctx.run_ui(qa_render::input(800.0, 720.0, i), |ui| {
                egui::Frame::new()
                    .fill(th.surface)
                    .inner_margin(16.0)
                    .show(ui, |ui| {
                        ui.horizontal_top(|ui| {
                            ui.vertical(|ui| {
                                ui.set_max_width(400.0);
                                super::super::pointer::menu_caption(
                                    ui,
                                    &th,
                                    "Art des Koordinatensystems",
                                );
                                kind_grid(ui, &th, &spec, false);
                            });
                            ui.add_space(16.0);
                            ui.vertical(|ui| {
                                ui.set_max_width(300.0);
                                super::super::pointer::menu_caption(
                                    ui,
                                    &th,
                                    "Einfügen – oder einfach hineinzeichnen",
                                );
                                form_grid(
                                    ui,
                                    &th,
                                    Kind::Time.forms(),
                                    Some(Preset::Standard(Form::Sine)),
                                );
                            });
                        });
                    });
            }));
        }
        qa_render::save(&ctx, output.unwrap(), 800.0, 720.0, "chart-menus");
    }
}
