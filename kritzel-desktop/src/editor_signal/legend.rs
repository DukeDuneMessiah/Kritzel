//! Working on the formulas beside a coordinate system.
//!
//! The formulas themselves are ink of the chart (`kritzel_core::chart_legend`): they lie on the page and zoom, move
//! and print with it. This file adds what a selected chart needs on top: tap a row to select its curve, write on the
//! selected row or on the empty line below with the pen, tap to type, hide a row, move and scale the block. Nothing
//! here is a window: the controls sit on the paper and disappear with the selection.
use super::*;
use handwriting::Zone;
use kritzel_core::chart_legend::{self, Ink, Row};

/// Room around a row that belongs to it (screen points).
const PAD: Vec2 = vec2(7., 4.);
/// Smallest height of a row that can be written on with the pen.
const WRITE: f32 = 46.;

/// The block being moved or scaled by one of its grips.
pub(super) struct LegendDrag {
    chart: String,
    scale: bool,
    start: Pos2,
    corner: Pos2,
    offset: [f64; 2],
    size: f64,
    moved: bool,
}

/// What the line being typed asked for in this frame.
enum Typed {
    Idle,
    Submit,
    Cancel,
    Remove,
}

enum Act {
    Select(String),
    Edit(String, Field, String),
    Toggle(String),
    Undo,
    Clear,
}

/// An integral being changed: the curves it can use, and the one it is about.
pub(super) struct IntegralAt {
    axes: Axes,
    signals: Vec<DocShape>,
    own: Option<String>,
}

impl IntegralAt {
    /// A typed or written integrand as the area remembers it. The `dt` behind it may be written along.
    pub(super) fn store(&self, text: &str) -> Option<String> {
        let var = chart_legend::variable(&self.axes.geo().spec);
        let text = text.trim();
        let body = text.strip_suffix(&format!("d{var}")).unwrap_or(text);
        let body = body.trim_end_matches([' ', '·', '*']);
        kritzel_core::integrand::store(body, &self.signals, var, self.own.as_deref())
    }
}

/// Formula ink as shapes on screen, exactly as the page draws it.
#[allow(clippy::too_many_arguments)]
fn written(
    glyphs: &diagram::Glyphs,
    row: &Row,
    left: f64,
    baseline: f64,
    size: f64,
    view: View,
    ink: Color32,
) -> Vec<Shape> {
    let c = i64::from(u32::from_be_bytes([255, ink.r(), ink.g(), ink.b()]));
    let fade = |mut mesh: egui::Mesh| {
        if ink.a() < 255 {
            let k = f32::from(ink.a()) / 255.;
            for v in &mut mesh.vertices {
                v.color = v.color.gamma_multiply(k);
            }
        }
        Shape::mesh(mesh)
    };
    chart_legend::ink(glyphs, row, left, baseline, size)
        .into_iter()
        .map(|part| match part {
            Ink::Line(line, w) => {
                let p: Vec<f64> = line.into_iter().flat_map(|[x, y]| [x, y, 0.5]).collect();
                fade(crate::ink::stroke_mesh(
                    &p,
                    "BALLPOINT",
                    c,
                    w,
                    view.zoom,
                    |x, y| view.to_screen(x, y),
                ))
            }
            Ink::Area(rings) => {
                let tri = diagram::Print { color: c, rings }.triangles();
                fade(crate::render::letters_mesh(&tri, c, |x, y| {
                    view.to_screen(x, y)
                }))
            }
        })
        .collect()
}

fn screen(view: View, b: geom::Bounds) -> Rect {
    Rect::from_two_pos(
        view.to_screen(b.l as f32, b.t as f32),
        view.to_screen(b.r as f32, b.b as f32),
    )
}

impl Editor {
    /// Copy of the notebook with the chosen pages and content for an export. The formulas beside the charts are brought
    /// up to date, also on pages that nobody has opened since they were written by an older version.
    pub fn export_copy(
        &self,
        pages: &[usize],
        options: &kritzel_core::pdf_export::ExportOptions,
    ) -> kritzel_core::archive::KritzelFile {
        let mut out = kritzel_core::pdf_export::prepare(&self.file, pages, options);
        kritzel_core::chart_legend::refresh_notebook(&mut out, &self.diagram.glyphs, &|w| {
            crate::i18n::tx(w)
        });
        out
    }

    /// The unturned coordinate system being worked on: selected itself, or one of its curves or areas.
    pub(super) fn active_chart(&mut self) -> Option<String> {
        let [id] = self.sel.as_slice() else {
            return None;
        };
        let id = id.clone();
        let holds = |list: &[DocShape]| list.iter().any(|s| s.id == id);
        self.chart_cache()
            .iter()
            .find(|c| c.axes.id() == id || holds(&c.signals) || holds(&c.areas))
            .filter(|c| c.axes.geo().rot == 0.)
            .map(|c| c.axes.id().to_owned())
    }

    /// The curve, area or chart whose formula is written at `p`, with its chart.
    pub(super) fn legend_at(&mut self, p: [f64; 2], reach: f64) -> Option<(String, String)> {
        self.chart_cache();
        let charts = self.signal.charts.as_ref()?;
        charts.2.iter().rev().find_map(|c| {
            let (_, block) = self
                .signal
                .blocks
                .iter()
                .find(|(id, _)| id == c.axes.id())?;
            let g = c.axes.geo();
            let (sn, cs) = g.rot.sin_cos();
            let (dx, dy) = (p[0] - g.cx(), p[1] - g.cy());
            let (x, y) = (g.cx() + dx * cs + dy * sn, g.cy() - dx * sn + dy * cs);
            let on = |b: geom::Bounds| {
                let b = b.expanded(reach);
                (b.l..=b.r).contains(&x) && (b.t..=b.b).contains(&y)
            };
            let hit = block.rows.iter().find(|r| on(r.bounds));
            // Between two rows it is still these formulas; in a chart being worked on the pen may write there.
            let asleep = !self.sel.contains(&g.id);
            let near = || {
                let away = |r: &&chart_legend::Placed| {
                    let b = r.bounds;
                    ((b.t + b.b) * 0.5 - y).abs()
                };
                let rows = block.rows.iter().filter(|_| asleep && on(block.bounds));
                rows.min_by(|a, b| away(a).total_cmp(&away(b)))
            };
            let row = hit.or_else(near)?;
            Some((g.spec.legend.get(row.row)?.owner.clone(), g.id.clone()))
        })
    }

    /// Changes how a chart looks. `undo`: as a step of its own (not while a grip is dragged).
    pub(super) fn edit_chart(&mut self, chart: &str, undo: bool, edit: impl FnOnce(&mut Spec)) {
        if undo {
            self.snapshot();
        }
        if let Some(Element::Diagram(d)) = self
            .elements_mut()
            .iter_mut()
            .find(|e| e.id() == Some(chart))
        {
            let mut sp = Spec::from_map(&d.s);
            edit(&mut sp);
            sp.write_into(&mut d.s);
            self.dirty = true;
        }
        self.invalidate_shapes();
    }

    /// Writes the formulas of a chart beside it, or takes them away.
    pub(super) fn set_formula_panel(&mut self, chart: &str, on: bool) {
        self.edit_chart(chart, true, |s| s.formulas = on);
        if !on
            && self
                .signal
                .entry
                .as_ref()
                .is_some_and(|e| e.panel.is_some())
        {
            self.signal.entry = None;
        }
    }

    /// Letters a chart by hand or in print: its numbers, names and formulas. New charts follow the last choice.
    pub(super) fn set_chart_print(&mut self, chart: &str, print: bool) {
        self.edit_chart(chart, true, |s| s.print = print);
        self.chart_print = print;
        self.signal.print_chosen = Some(print);
    }

    /// The choice of [`Self::set_chart_print`], once, for the settings.
    pub fn take_chart_print(&mut self) -> Option<bool> {
        self.signal.print_chosen.take()
    }

    /// "Aa" in the lettering the chart has now; a tap changes it.
    pub(super) fn lettering_button(&mut self, ui: &mut Ui, lk: sel_bar::Look, spec: &Spec) -> bool {
        let tip = if spec.print {
            "Druckschrift – antippen für Handschrift"
        } else {
            "Handschrift – antippen für Druckschrift"
        };
        let resp = sel_bar::text_button(
            ui,
            lk.btn + 6.,
            egui::RichText::new(""),
            spec.print,
            lk,
            tip,
        );
        let glyphs = self.diagram.glyphs.for_chart(spec);
        let row = Row {
            key: String::new(),
            owner: String::new(),
            word: String::new(),
            text: "Aa".into(),
            color: 0,
            sub: false,
            mark: None,
        };
        let size = 17.;
        let width = chart_legend::width(glyphs, &row, size) as f32;
        let at = resp.rect.center() + vec2(-width / 2., 6.);
        // Drawn on the button itself, in the ink of the bar.
        let view = View {
            origin: at,
            zoom: 1.,
        };
        ui.painter()
            .extend(written(glyphs, &row, 0., 0., size, view, lk.ink));
        resp.clicked()
    }

    /// The formula of a curve as it is typed, if it can be typed: written as the keypad writes it.
    fn typed_formula(shape: &DocShape, var: &str) -> Option<String> {
        let sig = Signal::of(shape)?;
        let source = match sig.form {
            Form::Equation => signal::equation(shape).map(str::to_owned),
            Form::Discrete if signal::equation(shape).is_some() => None,
            Form::Discrete | Form::Dirac => return signal::formula_of(shape, var),
            Form::Sampled => None,
            _ => kritzel_core::typed_signal::text(shape)
                .map(str::to_owned)
                .or_else(|| sig.editable_expr(var)),
        }?;
        Some(kritzel_core::plot_expression::as_written(&source))
    }

    /// Opens a formula for typing: on its row beside the chart when the formulas are shown, else in the bar.
    /// From where to where the selected area reaches: an area shape, or the fill of a curve (row `<curve>#area`).
    fn area_limits(&self, key: &str, owner: &str) -> Option<[f64; 2]> {
        let shape = self.elements().iter().find_map(|e| match e {
            Element::Shape(s) if s.id == owner => Some(s),
            _ => None,
        })?;
        if let Some(area) = shape.extra.get("area") {
            return Some([area["a"].as_f64()?, area["b"].as_f64()?]);
        }
        if !key.ends_with("#area") {
            return None;
        }
        let axes = signal::axes_for(self.elements(), shape)?;
        let (a, b) = Signal::of(shape)?.visible_span(&axes, signal::shade_span(shape));
        Some([a, b])
    }

    /// `1,96 ; 4` typed for the selected area. A side left empty reaches to the end of the axis.
    pub(super) fn save_area_limits(&mut self, id: &str, text: &str) -> bool {
        use kritzel_core::signal_region as region;
        let parts: Vec<&str> = text.split(';').map(str::trim).collect();
        let mut limits = [None; 2];
        if parts.len() > 2 {
            return false;
        }
        for (limit, part) in limits.iter_mut().zip(&parts) {
            if !part.is_empty() {
                let Some(v) = super::number_value(part) else {
                    return false;
                };
                *limit = Some(v);
            }
        }
        let Some(Element::Shape(shape)) = self.elements().iter().find(|e| e.id() == Some(id))
        else {
            return false;
        };
        let mut shape = shape.clone();
        let chart = match shape.extra.get("area") {
            Some(area) => area["chart"].as_str().map(str::to_owned),
            None => signal::axes_for(self.elements(), &shape).map(|a| a.id().to_owned()),
        };
        let Some(axes) = chart.and_then(|c| self.cached_chart(&c).map(|c| c.axes.clone())) else {
            return false;
        };
        let (x0, x1) = axes.x_range();
        let near = (x1 - x0) * 1e-3;
        let (a, b) = (limits[0].unwrap_or(x0), limits[1].unwrap_or(x1));
        if b - a < near {
            return false;
        }
        if a < x0 - near || b > x1 + near {
            self.signal.reason = Some("Die Grenzen liegen ausserhalb der Achse");
            return false;
        }
        limits = [
            limits[0].filter(|v| *v > x0 + near),
            limits[1].filter(|v| *v < x1 - near),
        ];
        let span = (limits != [None; 2]).then_some((a, b));
        self.snapshot();
        let mut whole = None;
        if let Some(area) = shape.extra.get_mut("area") {
            region::set_limits(area, limits);
            let own: Vec<String> = region::boundaries(area).map(str::to_owned).collect();
            self.put_shape(shape.clone());
            self.refit_chart_areas(axes.id());
            let done = self.elements().iter().find_map(|e| match e {
                Element::Shape(s) if s.id == id => s.extra.get("area"),
                _ => None,
            });
            let reaches = done.is_some_and(|m| {
                let at = |key: &str| m[key].as_f64().unwrap_or(f64::NAN);
                m.get("A").is_some() && (at("a") - a).abs() < near && (at("b") - b).abs() < near
            });
            // Further than this face goes (over a zero of the curve): the curve itself is filled from a to b.
            if let ([curve], false) = (own.as_slice(), reaches) {
                whole = Some(curve.clone());
            }
        } else {
            let mode = signal::shade(&shape);
            signal::set_shade(&mut shape, &axes, mode, span);
            self.put_shape(shape.clone());
        }
        if let Some(curve) = whole {
            let color = i64::from(shape.f.unwrap_or(shape.c) as u32 | 0xFF00_0000);
            for e in self.elements_mut() {
                if let Element::Shape(s) = e
                    && s.id == curve
                {
                    signal::set_shade(s, &axes, Shade::Hatch, span);
                    s.extra.insert("shadeColor".into(), color.into());
                }
            }
            self.elements_mut().retain(|e| e.id() != Some(id));
            self.sel = vec![curve];
        }
        self.dirty = true;
        self.selection_scene = None;
        self.invalidate_shapes();
        true
    }

    /// The integral of the area `id` (an area, or a curve that is filled as a whole) with everything it can be about.
    pub(super) fn integral_at(&mut self, id: &str) -> Option<IntegralAt> {
        let chart = self.active_chart()?;
        let c = self.cached_chart(&chart)?;
        let shape = c.areas.iter().chain(&c.signals).find(|s| s.id == id)?;
        Some(IntegralAt {
            axes: c.axes.clone(),
            own: kritzel_core::integrand::own_curve(shape).map(str::to_owned),
            signals: c.signals.clone(),
        })
    }

    /// `x₁²` typed or written for what the selected area integrates. Nothing: just the area again.
    pub(super) fn save_integrand(&mut self, id: &str, text: &str) -> bool {
        use kritzel_core::integrand;
        let Some(at) = self.integral_at(id) else {
            return false;
        };
        let stored = match text.trim() {
            "" => None,
            text => match at.store(text) {
                Some(stored) => Some(stored),
                None => return false,
            },
        };
        let owner = self.elements().iter().find_map(|e| match e {
            Element::Shape(s) if s.id == id => Some(id.to_owned()),
            _ => None,
        });
        let limits = owner.and_then(|id| self.area_limits(&format!("{id}#area"), &id));
        if let (Some(stored), Some([a, b])) = (&stored, limits)
            && integrand::value(stored, &at.axes, &at.signals, a, b).is_none()
        {
            self.signal.reason = Some("Zwischen diesen Grenzen hat das Integral keinen Wert");
            return false;
        }
        self.snapshot();
        integrand::set(self.elements_mut(), id, &at.axes, stored.as_deref());
        self.dirty = true;
        self.selection_scene = None;
        self.invalidate_shapes();
        true
    }

    /// What the integral in `row` is about now, as one types it.
    fn typed_integrand(&self, c: &ChartInfo, row: &Row, part: &std::ops::Range<usize>) -> String {
        use kritzel_core::integrand;
        let var = chart_legend::variable(&c.axes.geo().spec);
        let shown = &row.text[part.clone()];
        let text = (shown.strip_prefix('(').and_then(|t| t.strip_suffix(')'))).unwrap_or(shown);
        let reads = |t: &str| integrand::store(t, &c.signals, var, None).is_some();
        (reads(text).then_some(text))
            .or(reads(shown).then_some(shown))
            .unwrap_or_default()
            .to_owned()
    }

    fn put_shape(&mut self, shape: DocShape) {
        let place = (self.elements_mut().iter_mut()).find(|e| e.id() == Some(&shape.id));
        if let Some(place) = place {
            *place = Element::Shape(shape);
        }
    }

    pub(super) fn type_formula(&mut self, id: &str, kind: Field, text: String) {
        self.sel = vec![id.to_owned()];
        self.sel_bar = None;
        self.selection_scene = None;
        self.enter_value(id, kind, text);
        let chart = self.active_chart();
        let shown = chart.filter(|c| {
            self.cached_chart(c)
                .is_some_and(|c| c.axes.geo().spec.formulas)
        });
        if let Some(e) = self.signal.entry.as_mut() {
            e.panel = shown;
        }
    }

    /// Per frame, before the pen is read: brings the formulas of the page up to date and lays the controls over the
    /// ones of the selected chart. Nothing but a comparison on a page without charts or without a selection.
    pub(in crate::editor) fn chart_legend_ui(&mut self, ui: &Ui, th: &Theme, cx: &CanvasFrame) {
        self.signal.panels.clear();
        self.signal.zones.clear();
        self.signal.overlay.clear();
        self.signal.legend_frame = None;
        self.signal.row_hover = None;
        if self.no_charts() || self.chart_cache().is_empty() {
            self.signal.legend_drag = None;
            return;
        }
        let quiet = !cx.allow_start
            || self.read_only
            || self.signal.drag.is_some()
            || self.drag_sel.is_some()
            || self.selection_preview().is_some();
        let chart = (!quiet).then(|| self.active_chart()).flatten();
        let Some(chart) = chart.and_then(|id| self.cached_chart(&id).cloned()) else {
            self.signal.legend_drag = None;
            self.lower_line();
            return;
        };
        let paper = self.grip_paper();
        let paper_th = if crate::render::chart::luminance(paper) > 0.179 {
            &Theme::LIGHT
        } else {
            &Theme::DARK
        };
        self.edit_on_axes(ui, paper_th, cx, &chart, paper);
        if chart.axes.geo().spec.formulas {
            self.legend_rows(ui, th, paper_th, cx, &chart, paper);
        }
        if self.signal.entry.is_none() {
            self.lower_line();
        }
    }

    fn legend_rows(
        &mut self,
        ui: &Ui,
        th: &Theme,
        paper_th: &Theme,
        cx: &CanvasFrame,
        c: &ChartInfo,
        paper: Color32,
    ) {
        let geo = c.axes.geo();
        let spec = &geo.spec;
        let id = c.axes.id().to_owned();
        let kind = Kind::of(spec);
        let var = chart_legend::variable(spec);
        let view = cx.view;
        let zoom = f64::from(view.zoom.max(0.05));
        let glyphs = self.diagram.glyphs.clone();
        let glyphs = glyphs.for_chart(spec);
        let block = chart_legend::layout(geo, glyphs, true);
        let touch = cfg!(target_os = "android");
        let accent = accent_on(th.acc, paper);
        let mut act: Option<Act> = None;
        let mut paint: Vec<Shape> = Vec::new();
        let editing = self
            .signal
            .entry
            .as_ref()
            .filter(|e| e.panel.as_deref() == Some(id.as_str()))
            .map(|e| (e.id.clone(), e.kind));
        let mut frame = screen(view, block.bounds);
        let mut bottom = block.bounds.t;
        for placed in &block.rows {
            let row = &spec.legend[placed.row];
            bottom = bottom.max(placed.bounds.b);
            let tight = screen(view, placed.bounds);
            frame = frame.union(tight);
            if !cx.rect.expand(40.).intersects(tight) {
                continue;
            }
            let on = self.sel.as_slice() == [row.owner.clone()] && row.owner != id;
            let transfer = row.key == chart_legend::TRANSFER;
            // An integral has two places to change: from where to where, and what is integrated.
            let integral = (on.then(|| self.area_limits(&row.key, &row.owner)))
                .flatten()
                .map(|[a, b]| format!("{} ; {}", signal::format_value(a), signal::format_value(b)));
            let parts = (integral.as_ref()).and_then(|_| chart_legend::integral_parts(&row.text));
            let part = |i: usize| {
                let range = &parts.as_ref()?[i];
                let [l, r] = chart_legend::part_span(glyphs, row, placed, range);
                let x = |v: f64| view.to_screen(v as f32, 0.).x;
                Some(Rect::from_x_y_ranges(x(l)..=x(r), tight.y_range()))
            };
            let source = if transfer {
                Some((Field::Transfer, spec.tf.clone()))
            } else if let Some(limits) = &integral {
                match &parts {
                    Some([_, body]) => Some((Field::Integrand, self.typed_integrand(c, row, body))),
                    None => Some((Field::Limits, limits.clone())),
                }
            } else if row.sub || row.key != row.owner {
                None
            } else {
                c.signals
                    .iter()
                    .find(|s| s.id == row.owner)
                    .and_then(|s| Self::typed_formula(s, var))
                    .map(|t| (Field::Equation, t))
            };
            let ink = crate::render::chart::readable(argb(row.color as u32), paper, 4.5);
            // The row being typed: a field in its place.
            let typing = |field: Field| {
                (editing.as_ref()).is_some_and(|(e, kind)| *e == row.owner && *kind == field)
            };
            // Beside its integral sign, which stays.
            if let (true, Some(body)) = (typing(Field::Integrand), part(1)) {
                let over = Rect::from_min_max(body.left_top(), tight.right_bottom());
                let at = body.left_top() + vec2(4., 0.);
                match self.edit_line(ui, paper_th, cx, &id, at, over, "", ink, paper) {
                    Typed::Submit => self.submit_entry(),
                    Typed::Cancel => self.signal.entry = None,
                    Typed::Remove | Typed::Idle => {}
                }
                continue;
            }
            let limits = integral.is_some() && (parts.is_none() || typing(Field::Limits));
            let typed = match &source {
                _ if integral.is_some() => typing(Field::Limits),
                Some((field, _)) => typing(*field),
                None => false,
            };
            if typed {
                let head = match row.text.split_once(" = ") {
                    _ if limits => crate::i18n::tx("Grenzen"),
                    Some((head, _)) => format!("{head} ="),
                    None => String::new(),
                };
                let at = tight.left_top();
                match self.edit_line(ui, paper_th, cx, &id, at, tight, &head, ink, paper) {
                    Typed::Submit => self.submit_entry(),
                    Typed::Cancel => self.signal.entry = None,
                    Typed::Remove | Typed::Idle => {}
                }
                continue;
            }
            let writable = on && source.is_some() && !transfer && !limits && !placed.hidden;
            let mut rect = tight.expand2(PAD);
            let least = if writable {
                WRITE
            } else if touch {
                44.
            } else {
                26.
            };
            if rect.height() < least && !row.sub {
                rect = rect.expand2(vec2(0., (least - rect.height()) / 2.));
            }
            let resp = ui
                .interact(
                    rect,
                    ui.scope_id()
                        .with(("formula_row", &id, &row.key, placed.row)),
                    Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            self.signal.panels.push((id.clone(), rect));
            if resp.hovered() && !on {
                self.signal.row_hover = Some(row.owner.clone());
            }
            let tint = match (on, resp.hovered()) {
                (true, _) => 0.13,
                (_, true) => 0.07,
                _ => 0.,
            };
            if tint > 0. {
                paint.push(Shape::rect_filled(
                    tight.expand2(PAD),
                    7.,
                    accent.gamma_multiply(tint),
                ));
            }
            // A line under each of the two places of an integral, stronger under the pointer.
            let over = (resp.hover_pos().or(resp.interact_pointer_pos()))
                .map(|p| usize::from(part(0).is_none_or(|limits| p.x > limits.right())));
            for (i, place) in [part(0), part(1)].into_iter().enumerate() {
                if let Some(place) = place.filter(|_| editing.is_none() && !placed.hidden) {
                    let y = tight.bottom() + 1.5;
                    let strong = if over == Some(i) { 0.9 } else { 0.45 };
                    paint.push(Shape::line_segment(
                        [pos2(place.left() + 2., y), pos2(place.right() - 3., y)],
                        Stroke::new(1.4, accent.gamma_multiply(strong)),
                    ));
                }
            }
            if placed.hidden {
                paint.extend(written(
                    glyphs,
                    row,
                    placed.bounds.l,
                    placed.baseline,
                    placed.size,
                    view,
                    ink.gamma_multiply(0.38),
                ));
            }
            if writable {
                let body = part(1).map_or(rect.left(), |b| b.left() - 2.);
                self.signal.zones.push(Zone {
                    rect: Rect::from_min_max(pos2(body, rect.top()), rect.max),
                    chart: id.clone(),
                    target: row.owner.clone(),
                    field: source.as_ref().map_or(Field::Equation, |(field, _)| *field),
                    scale: view.zoom,
                });
            }
            if resp.clicked() {
                act = Some(match source.clone() {
                    _ if placed.hidden => Act::Toggle(row.key.clone()),
                    // A tap on the integral sign or its limits is about the limits.
                    _ if parts.is_some() && over == Some(0) => Act::Edit(
                        row.owner.clone(),
                        Field::Limits,
                        integral.clone().unwrap_or_default(),
                    ),
                    Some((field, text)) if on || transfer => {
                        Act::Edit(row.owner.clone(), field, text)
                    }
                    _ => Act::Select(row.owner.clone()),
                });
            }
            // Two small buttons beside the selected formula, an eye beside a hidden one.
            let writing = self
                .signal
                .writing
                .as_ref()
                .is_some_and(|d| d.target == row.owner);
            if editing.is_none() && !row.sub && !writing && (on || placed.hidden) {
                let mut items: Vec<(&'static str, &'static str, Act)> = Vec::new();
                if let Some((field, text)) = source.filter(|_| !placed.hidden) {
                    items.push((
                        "mi_Edit",
                        if limits {
                            "Grenzen eingeben"
                        } else if parts.is_some() {
                            "Integral ändern (oder mit dem Stift darauf schreiben)"
                        } else {
                            "Formel ändern (oder mit dem Stift darauf schreiben)"
                        },
                        Act::Edit(row.owner.clone(), field, text),
                    ));
                }
                items.push(if placed.hidden {
                    (
                        "mi_VisibilityOff",
                        "Formel wieder zeigen",
                        Act::Toggle(row.key.clone()),
                    )
                } else {
                    (
                        "mi_Visibility",
                        "Formel ausblenden",
                        Act::Toggle(row.key.clone()),
                    )
                });
                if let Some(a) = self.line_buttons(
                    ui,
                    paper_th,
                    cx,
                    (&id, &row.key),
                    tight.expand2(PAD),
                    paper,
                    items,
                ) {
                    act = Some(a);
                }
            }
        }
        // The empty line below: write or type the next curve, or the transfer function of the chart.
        let transfer = kind.transfer_var().filter(|_| spec.tf.is_empty());
        let head = if kind.takes_equation() {
            let name = chart_legend::next_name(&c.signals, var);
            Some(format!("{} =", chart_legend::shown(spec, &name)))
        } else {
            transfer.map(|v| format!("H({v}) ="))
        };
        if let Some(head) = head {
            let size = block.size;
            let top = if block.rows.is_empty() {
                block.bounds.t
            } else {
                bottom + 0.45 * size
            };
            let height = (size * 1.8).max(f64::from(WRITE) / zoom);
            let width = (block.bounds.r - block.bounds.l)
                .max(size * 13.)
                .max(210. / zoom);
            let l = block.bounds.l;
            // Not over the edge of the page, as long as the name and a few signs fit before it.
            let mut r = l + width;
            if !self.is_endless_page() {
                r = r.min((self.page_ref().w - 10.).max(l + size * 7.));
            }
            let b = geom::Bounds {
                l,
                t: top,
                r,
                b: top + height,
            };
            let rect = screen(view, b);
            frame = frame.union(rect);
            // While another line is being written, or its ink still shows, this one would lie under it.
            let covered = (self.signal.writing.as_ref())
                .is_some_and(|d| d.chart == id && d.target != id && !d.paths.is_empty());
            let field = if transfer.is_some() {
                Field::Transfer
            } else {
                Field::Equation
            };
            if editing
                .as_ref()
                .is_some_and(|(e, k)| *e == id && *k == field)
            {
                let at = rect.left_top();
                match self.edit_line(ui, paper_th, cx, &id, at, rect, &head, paper_th.ink, paper) {
                    Typed::Submit => self.submit_entry(),
                    Typed::Cancel => self.signal.entry = None,
                    Typed::Remove | Typed::Idle => {}
                }
            } else if editing.is_none() && cx.rect.intersects(rect) {
                let resp = ui
                    .interact(
                        rect,
                        ui.scope_id().with(("formula_new", &id)),
                        Sense::click(),
                    )
                    .on_hover_cursor(egui::CursorIcon::Text);
                self.signal.panels.push((id.clone(), rect));
                let baseline = top + height * 0.70;
                let busy = self
                    .signal
                    .writing
                    .as_ref()
                    .is_some_and(|d| d.target == id && !d.paths.is_empty());
                let row = Row {
                    key: String::new(),
                    owner: String::new(),
                    word: String::new(),
                    text: head,
                    color: 0,
                    sub: false,
                    mark: None,
                };
                let name_w = chart_legend::width(glyphs, &row, size);
                let from = view.to_screen((l + name_w + 0.4 * size) as f32, baseline as f32);
                let y = from.y + 5.;
                if !covered {
                    paint.push(Shape::rect_filled(
                        rect.expand2(vec2(PAD.x, 0.)),
                        7.,
                        accent.gamma_multiply(if resp.hovered() { 0.10 } else { 0.05 }),
                    ));
                    paint.extend(written(
                        glyphs,
                        &row,
                        l,
                        baseline,
                        size,
                        view,
                        paper_th.muted,
                    ));
                    paint.push(Shape::line_segment(
                        [pos2(from.x, y), pos2(rect.right() - 6., y)],
                        Stroke::new(1.2, accent.gamma_multiply(0.55)),
                    ));
                }
                if !busy && !covered {
                    let hint = if field == Field::Transfer {
                        "antippen und tippen"
                    } else {
                        "schreiben oder antippen"
                    };
                    // The short word where the long one does not fit.
                    let fit = [hint, "schreiben"].into_iter().find_map(|hint| {
                        let galley = ui.painter().layout_no_wrap(
                            crate::i18n::tx(hint),
                            font(14., W::Regular),
                            paper_th.muted,
                        );
                        (from.x + galley.size().x < rect.right() - 4.).then_some(galley)
                    });
                    if let Some(galley) = fit {
                        paint.push(Shape::galley(
                            pos2(from.x + 2., y - galley.size().y - 3.),
                            galley,
                            paper_th.muted,
                        ));
                    }
                }
                if field == Field::Equation {
                    self.signal.zones.push(Zone {
                        rect: rect.expand2(vec2(PAD.x, 0.)),
                        chart: id.clone(),
                        target: id.clone(),
                        field,
                        scale: view.zoom,
                    });
                }
                if resp.clicked() {
                    act = Some(Act::Edit(id.clone(), field, String::new()));
                }
            }
        }
        // What the pen just wrote, over the formula it replaces.
        if let Some(d) = self.signal.writing.as_ref().filter(|d| d.chart == id) {
            let row = block.rows.iter().find(|r| {
                let row = &spec.legend[r.row];
                let integral = d.field == Field::Integrand;
                let own = row.key == row.owner || (integral && row.key.ends_with("#area"));
                let own = own && (!integral || chart_legend::integral_parts(&row.text).is_some());
                row.owner == d.target && own && !row.sub
            });
            if let Some(row) = row.filter(|_| d.target != id) {
                let mut r = screen(view, row.bounds).expand2(PAD);
                if let (Field::Integrand, Some([_, body])) = (
                    d.field,
                    chart_legend::integral_parts(&spec.legend[row.row].text),
                ) {
                    let [l, _] = chart_legend::part_span(glyphs, &spec.legend[row.row], row, &body);
                    r.min.x = view.to_screen(l as f32, 0.).x - 1.;
                }
                paint.push(Shape::rect_filled(r, 7., paper));
                if !d.applied {
                    paint.push(Shape::rect_filled(r, 7., accent.gamma_multiply(0.08)));
                }
            }
            let color = c
                .signals
                .iter()
                .find(|s| s.id == d.target)
                .map_or(paper_th.ink, |s| {
                    crate::render::chart::readable(argb(s.c as u32), paper, 4.5)
                });
            let mut around: Option<Rect> = None;
            for path in &d.paths {
                let p: Vec<Pos2> = path.iter().map(|q| view.to_screen(q[0], q[1])).collect();
                for q in &p {
                    let r = Rect::from_min_size(*q, Vec2::ZERO);
                    around = Some(around.map_or(r, |a| a.union(r)));
                }
                if p.len() == 1 {
                    paint.push(Shape::circle_filled(p[0], 1.4, color));
                } else {
                    paint.push(Shape::line(p, Stroke::new(2.2, color)));
                }
            }
            let error = d.error;
            if let (Some(r), true) = (around, d.owner.is_none() && !d.applied) {
                let r = r.expand(6.);
                if error {
                    paint.push(Shape::line_segment(
                        [r.left_bottom(), r.right_bottom()],
                        Stroke::new(2., paper_th.err),
                    ));
                    let galley = ui.painter().layout_no_wrap(
                        crate::i18n::tx("Nicht lesbar – weiterschreiben oder tippen"),
                        font(14., W::Medium),
                        paper_th.err,
                    );
                    paint.push(Shape::galley(
                        r.left_bottom() + vec2(0., 4.),
                        galley,
                        paper_th.err,
                    ));
                }
                let items = vec![
                    ("r_undo", "Letzten Strich entfernen", Act::Undo),
                    ("mi_Close", "Geschriebenes verwerfen", Act::Clear),
                ];
                // Beside the line, never over the place where the pen goes on.
                let line = (self.signal.zones.iter())
                    .find(|z| z.target == d.target && z.field == d.field)
                    .map_or(r, |z| {
                        Rect::from_x_y_ranges(
                            z.rect.left()..=z.rect.right().max(r.right() + 30.),
                            z.rect.y_range(),
                        )
                    });
                if let Some(a) =
                    self.line_buttons(ui, paper_th, cx, (&id, "draft"), line, paper, items)
                {
                    act = Some(a);
                }
            }
        }
        let frame = frame.expand2(vec2(PAD.x + 5., 8.));
        self.signal.legend_frame = Some(frame);
        if editing.is_none() && self.signal.writing.is_none() {
            self.legend_grips(ui, th, cx, c, frame, paper, &mut paint);
        }
        self.signal.overlay.extend(paint);
        match act {
            Some(Act::Select(id)) => {
                self.sel = vec![id];
                self.signal.entry = None;
                self.signal.writing = None;
                self.sel_bar = None;
                self.selection_scene = None;
            }
            Some(Act::Edit(id, field, text)) => {
                self.signal.writing = None;
                self.type_formula(&id, field, text);
            }
            Some(Act::Toggle(key)) => self.edit_chart(&id, true, |s| {
                match s.formulas_hidden.iter().position(|k| *k == key) {
                    Some(i) => {
                        s.formulas_hidden.remove(i);
                    }
                    None => s.formulas_hidden.push(key),
                }
            }),
            Some(Act::Undo) => self.drop_formula_stroke(ui.input(|i| i.time)),
            Some(Act::Clear) => self.signal.writing = None,
            None => return,
        }
        ui.ctx().request_repaint();
    }

    /// The block's own handles: like the chart's, move at the top left, size at the bottom right.
    #[allow(clippy::too_many_arguments)]
    fn legend_grips(
        &mut self,
        ui: &Ui,
        th: &Theme,
        cx: &CanvasFrame,
        c: &ChartInfo,
        frame: Rect,
        paper: Color32,
        paint: &mut Vec<Shape>,
    ) {
        let geo = c.axes.geo();
        let id = c.axes.id().to_owned();
        let accent = accent_on(th.acc, paper);
        let mut handled = false;
        let side = if cfg!(target_os = "android") {
            46.
        } else {
            30.
        };
        for (scale, at, tip) in [
            (false, frame.left_top(), "Formeln verschieben"),
            (
                true,
                frame.right_bottom(),
                "Formeln vergrössern oder verkleinern",
            ),
        ] {
            let rect = Rect::from_center_size(at, vec2(side, side));
            let resp = ui
                .interact(
                    rect,
                    ui.scope_id().with(("formula_grip", &id, scale)),
                    Sense::drag(),
                )
                .on_hover_cursor(if scale {
                    egui::CursorIcon::ResizeNwSe
                } else {
                    egui::CursorIcon::Grab
                })
                .on_hover_text(crate::i18n::tx(tip));
            self.signal.panels.push((id.clone(), rect));
            let active = self
                .signal
                .legend_drag
                .as_ref()
                .is_some_and(|d| d.chart == id && d.scale == scale);
            let grip = if scale {
                ChartGrip::Resize
            } else {
                ChartGrip::Move
            };
            let (fill, ink) = if active {
                (accent, paper)
            } else {
                (paper, accent)
            };
            paint.extend(grip_disc(at, 10.5, grip, fill, accent, ink));
            handled |= active || resp.hovered();
            let Some(pos) = resp.interact_pointer_pos() else {
                if resp.drag_stopped() {
                    self.signal.legend_drag = None;
                }
                continue;
            };
            if resp.drag_started() {
                let origin = chart_legend::origin(geo);
                self.signal.legend_drag = Some(LegendDrag {
                    chart: id.clone(),
                    scale,
                    start: ui.input(|i| i.pointer.press_origin()).unwrap_or(pos),
                    corner: cx.view.to_screen(origin[0] as f32, origin[1] as f32),
                    offset: [origin[0] - geo.x - geo.w, origin[1] - geo.y],
                    size: chart_legend::font_size(geo),
                    moved: false,
                });
            }
            if resp.dragged()
                && let Some(mut d) = self
                    .signal
                    .legend_drag
                    .take()
                    .filter(|d| d.chart == id && d.scale == scale)
            {
                let by = pos - d.start;
                if d.moved || by.length() > 2. {
                    // The first step remembers the page as it was: one undo takes the whole drag back.
                    let first = !std::mem::replace(&mut d.moved, true);
                    let zoom = f64::from(cx.view.zoom.max(0.05));
                    let grow = f64::from((pos - d.corner).length() / (d.start - d.corner).length());
                    let (offset, size) = (d.offset, d.size);
                    self.edit_chart(&id, first, |s| {
                        // A block that is scaled keeps its corner.
                        s.formulas_at = Some(if scale {
                            offset
                        } else {
                            [
                                offset[0] + f64::from(by.x) / zoom,
                                offset[1] + f64::from(by.y) / zoom,
                            ]
                        });
                        if scale && grow.is_finite() {
                            let (lo, hi) =
                                (*chart_legend::SIZES.start(), *chart_legend::SIZES.end());
                            s.formulas_size = Some((size * grow).clamp(lo, hi));
                        }
                    });
                    ui.ctx().request_repaint();
                }
                self.signal.legend_drag = Some(d);
            }
            if resp.drag_stopped() {
                self.signal.legend_drag = None;
            }
        }
        // The outline shows what a handle takes along, only while one is touched.
        if handled {
            paint.extend(Shape::dashed_line(
                &[
                    frame.left_top(),
                    frame.right_top(),
                    frame.right_bottom(),
                    frame.left_bottom(),
                    frame.left_top(),
                ],
                Stroke::new(1., accent.gamma_multiply(0.6)),
                4.,
                4.,
            ));
        }
    }

    /// A few icon buttons right of a line (above it when there is no room).
    #[allow(clippy::too_many_arguments)]
    fn line_buttons(
        &mut self,
        ui: &Ui,
        th: &Theme,
        cx: &CanvasFrame,
        salt: (&str, &str),
        line: Rect,
        paper: Color32,
        items: Vec<(&'static str, &'static str, Act)>,
    ) -> Option<Act> {
        let side = crate::widgets::row_height();
        let size = vec2(side * items.len() as f32 + 4., side);
        let beside = pos2(line.right() + 4., line.center().y - size.y / 2.);
        let at = if beside.x + size.x <= cx.rect.right() - 4. {
            beside
        } else {
            pos2(
                (line.right() - size.x).min(cx.rect.right() - size.x - 4.),
                line.top() - size.y - 2.,
            )
        };
        let area = egui::Area::new(ui.scope_id().with(("formula_buttons", salt)))
            .order(egui::Order::Middle)
            .fixed_pos(at)
            .fade_in(false)
            .movable(false)
            .show(ui.ctx(), |ui| {
                egui::Frame::new()
                    .fill(paper.gamma_multiply(0.94))
                    .corner_radius(side / 2.)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing = Vec2::ZERO;
                        let mut picked = None;
                        crate::widgets::row(ui, |ui| {
                            for (icon, tip, act) in items {
                                if crate::widgets::icon_button(
                                    ui,
                                    th,
                                    &mut self.text_icons,
                                    icon,
                                    false,
                                    tip,
                                )
                                .clicked()
                                {
                                    picked = Some(act);
                                }
                            }
                        });
                        picked
                    })
                    .inner
            });
        self.signal
            .panels
            .push((salt.0.to_owned(), area.response.rect));
        area.inner
    }

    /// The open entry as a line on the paper: name, text, ✓ and ✕, no box around it. `over` is what it stands in for.
    #[allow(clippy::too_many_arguments)]
    fn edit_line(
        &mut self,
        ui: &Ui,
        th: &Theme,
        cx: &CanvasFrame,
        chart: &str,
        at: Pos2,
        over: Rect,
        name: &str,
        ink: Color32,
        paper: Color32,
    ) -> Typed {
        let Some(mut e) = self.signal.entry.take() else {
            return Typed::Idle;
        };
        let bracket = e.kind == Field::Bracket;
        let hint = match e.kind {
            Field::Transfer if name.contains('z') => "(z+1)/(z−0,5)",
            Field::Transfer => "1/(s+1)",
            Field::Bracket => "2",
            Field::Limits => "1 ; 2",
            Field::Integrand => "x²",
            _ => "2·sin(π·t)",
        };
        let text_size = (over.height() * 0.62).clamp(15., 26.);
        let side = crate::widgets::row_height();
        let buttons = side * if bracket { 3. } else { 2. } + 6.;
        let least = if bracket { 64. } else { 170. };
        let field_w = (over.width() - buttons)
            .clamp(least, 420.)
            .min((cx.rect.width() - buttons - 120.).max(56.));
        let width = field_w + buttons + 110.;
        // The text stands exactly where the formula stands, so nothing of it looks out at the side.
        let mut at = pos2(
            (at.x - 9.)
                .min(cx.rect.right() - width)
                .max(cx.rect.left() + 6.),
            over.center().y - side * 0.5 - 4.,
        );
        self.raise_line(ui, cx, at.y + side + 34.);
        at.y = at.y.max(cx.rect.top() + 4.);
        let mut out = Typed::Idle;
        let area = egui::Area::new(ui.scope_id().with(("formula_edit", chart)))
            .order(egui::Order::Middle)
            .fixed_pos(at)
            .fade_in(false)
            .movable(false)
            .show(ui.ctx(), |ui| {
                egui::Frame::new()
                    .fill(paper)
                    .stroke(Stroke::new(
                        1.,
                        accent_on(th.acc, paper).gamma_multiply(0.35),
                    ))
                    .corner_radius(10)
                    .inner_margin(egui::Margin::symmetric(8, 4))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing = vec2(3., 2.);
                        ui.set_min_width(over.width().min(width) - 16.);
                        crate::widgets::row(ui, |ui| {
                            if !name.is_empty() {
                                ui.label(
                                    egui::RichText::new(name)
                                        .font(font(text_size, W::Regular))
                                        .color(ink),
                                );
                            }
                            let edit = crate::widgets::line_field(
                                ui,
                                th,
                                &mut e.text,
                                hint,
                                field_w,
                                text_size,
                                ink,
                                e.error,
                            );
                            self.signal.bind_field(&edit, &mut e);
                            let enter =
                                edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                            let mut button = |ui: &mut Ui, icon, on, tip| {
                                crate::widgets::icon_button(
                                    ui,
                                    th,
                                    &mut self.text_icons,
                                    icon,
                                    on,
                                    tip,
                                )
                                .clicked()
                            };
                            if button(ui, "mi_Check", true, "Übernehmen") || enter {
                                out = Typed::Submit;
                            }
                            if bracket && button(ui, "mi_Delete", false, "Messklammer entfernen") {
                                out = Typed::Remove;
                            }
                            if button(ui, "mi_Close", false, "Abbrechen")
                                || ui.input(|i| i.key_pressed(egui::Key::Escape))
                            {
                                out = Typed::Cancel;
                            }
                        });
                        if e.error {
                            let msg = e.reason.unwrap_or(entry_error(e.kind));
                            ui.label(
                                egui::RichText::new(crate::i18n::tx(msg))
                                    .font(font(12.5, W::Medium))
                                    .color(th.err),
                            );
                        }
                    });
            });
        self.signal
            .panels
            .push((chart.to_owned(), area.response.rect));
        self.signal.entry = Some(e);
        out
    }

    /// Takes the open entry; one that cannot be taken stays open and says why.
    pub(super) fn submit_entry(&mut self) {
        let Some(mut e) = self.signal.entry.take() else {
            return;
        };
        if self.save_entry(&e) {
            self.signal.pad = None;
        } else {
            e.error = true;
            e.reason = self.signal.reason.take();
            e.focus = true;
            self.signal.entry = Some(e);
        }
    }

    /// A line behind the keypad comes up above it; the page goes back when the line closes ([`Self::lower_line`]).
    fn raise_line(&mut self, ui: &Ui, cx: &CanvasFrame, bottom: f32) {
        let hidden = bottom - cx.rect.bottom();
        let before = match self.signal.lifted {
            // Moved by hand since: the page stays where it was put.
            Some((_, then)) if then != self.offset => return,
            Some((by, _)) => by,
            None => 0.,
        };
        if hidden > 0.5 && self.signal.pad.is_some() {
            self.offset.y -= hidden;
            self.signal.lifted = Some((before + hidden, self.offset));
            ui.ctx().request_repaint();
        }
    }

    fn lower_line(&mut self) {
        if let Some((by, then)) = self.signal.lifted.take()
            && self.offset == then
        {
            self.offset.y += by;
        }
    }

    /// The length of the Δt bracket and a tapped number of an axis are typed where they stand.
    fn edit_on_axes(
        &mut self,
        ui: &Ui,
        th: &Theme,
        cx: &CanvasFrame,
        c: &ChartInfo,
        paper: Color32,
    ) {
        let geo = c.axes.geo();
        let id = c.axes.id();
        let to_screen = |p: [f64; 2]| {
            let [x, y] = c.axes.page(p);
            cx.view.to_screen(x as f32, y as f32)
        };
        let size = diagram::eff_size(geo) as f32 * cx.view.zoom;
        if self
            .signal
            .entry
            .as_ref()
            .is_some_and(|e| e.kind == Field::Bracket && e.id == id)
        {
            let Some([a, b]) = geo.spec.bracket_handles() else {
                self.signal.entry = None;
                return;
            };
            let (a, b) = (to_screen(a), to_screen(b));
            // Above the bracket: what it measures stays in sight.
            let up = crate::widgets::row_height() / 2. + 6.;
            let over = Rect::from_center_size(a.lerp(b, 0.5) - vec2(0., up), vec2(60., 26.));
            let at = over.left_top() - vec2(70., 0.);
            match self.edit_line(ui, th, cx, id, at, over, "Δt =", th.ink, paper) {
                Typed::Submit => self.submit_entry(),
                Typed::Cancel => self.signal.entry = None,
                Typed::Remove => {
                    self.signal.entry = None;
                    self.edit_chart(id, true, |s| s.study.bracket = None);
                }
                Typed::Idle => {}
            }
        }
        let Some(mut edit) = self.signal.tick_edit.take().filter(|e| e.chart == id) else {
            return;
        };
        let (lo, hi) = if edit.x {
            c.axes.x_range()
        } else {
            c.axes.y_range()
        };
        if self.sel.as_slice() != [id] || !(lo - 1e-9..=hi + 1e-9).contains(&edit.value) {
            return;
        }
        let [zx, zy] = c.axes.origin();
        let side = crate::widgets::row_height();
        let (w, h) = (70. + 2. * side + 14., side + 8.);
        let at = if edit.x {
            to_screen([edit.value, zy]) + vec2(-41., size * 0.7)
        } else {
            to_screen([zx, edit.value]) + vec2(-w - 6., -h / 2.)
        };
        let at = pos2(
            at.x.clamp(
                cx.rect.left() + 4.,
                (cx.rect.right() - w).max(cx.rect.left() + 4.),
            ),
            at.y.clamp(
                cx.rect.top() + 4.,
                (cx.rect.bottom() - h).max(cx.rect.top() + 4.),
            ),
        );
        let mut done = None;
        let area = egui::Area::new(ui.scope_id().with(("tick_edit", id)))
            .order(egui::Order::Middle)
            .fixed_pos(at)
            .fade_in(false)
            .movable(false)
            .show(ui.ctx(), |ui| {
                egui::Frame::new()
                    .fill(paper)
                    .corner_radius(8)
                    .inner_margin(egui::Margin::symmetric(6, 4))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing = vec2(3., 2.);
                        crate::widgets::row(ui, |ui| {
                            let r = crate::widgets::line_field(
                                ui,
                                th,
                                &mut edit.text,
                                "Zahl",
                                70.,
                                16.,
                                th.ink,
                                false,
                            )
                            .on_hover_text(crate::i18n::tx(
                                "Diese Zahl anders beschriften: die ganze Achse folgt",
                            ));
                            if !std::mem::replace(&mut edit.focused, true) {
                                r.request_focus();
                            }
                            let mut button = |ui: &mut Ui, icon, on, tip| {
                                crate::widgets::icon_button(
                                    ui,
                                    th,
                                    &mut self.text_icons,
                                    icon,
                                    on,
                                    tip,
                                )
                                .clicked()
                            };
                            if button(ui, "mi_Check", true, "Übernehmen")
                                || ui.input(|i| i.key_pressed(egui::Key::Enter))
                            {
                                done = Some(true);
                            }
                            if button(ui, "mi_Close", false, "Abbrechen")
                                || ui.input(|i| i.key_pressed(egui::Key::Escape))
                            {
                                done = Some(false);
                            }
                        });
                    });
            });
        self.signal.panels.push((id.to_owned(), area.response.rect));
        match done {
            Some(true) => self.apply_tick_edit(&edit),
            Some(false) => {}
            None => self.signal.tick_edit = Some(edit),
        }
    }
}
