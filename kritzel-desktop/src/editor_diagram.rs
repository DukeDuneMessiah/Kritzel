//! Function diagrams (Android `DiagramUi.kt`): record handwritten digits, create and edit diagrams,
//! bar with axes, tidy up, delete. All rules live in the core (`diagram`, `diagram_edit`).
use super::*;
use crate::pen::Phase;
use eframe::egui::{Sense, Stroke, vec2};
use kritzel_core::curve_warp::{self, Warp};
use kritzel_core::diagram::{self, GLYPH_PAGES, Geo, Glyph, Glyphs, Spec};
use kritzel_core::diagram_edit::{self, Edit};
use kritzel_core::model::Diagram;
use std::collections::{BTreeMap, HashSet};

#[derive(Default)]
pub(super) struct DiagramState {
    /// Custom digits (from the settings, `glyphJson`).
    pub glyphs: Glyphs,
    glyph_src: String,
    pub bar_open: bool,
    pub(super) dialog: Option<Dialog>,
    pub(super) setup: Option<GlyphSetup>,
    /// The requested top-left corner and page for a diagram opened from the canvas menu.
    insert_at: Option<(String, (f64, f64))>,
    /// New digit set that the app writes into the settings.
    pub save_glyphs: Option<String>,
    /// Drag a curve or read values until another tool is chosen (like Android `ToolState`).
    pub(super) mode: Mode,
    pub(super) base_tool: Option<Tool>,
    warp: Option<Dragged>,
    /// Last read position (page points) and its text.
    read_at: Option<(f64, f64)>,
    pub(super) live: Option<String>,
}

#[derive(Clone, Copy, Default, PartialEq)]
pub(super) enum Mode {
    #[default]
    Off,
    Curve,
    Read,
}

/// Curve currently being held: original stroke (for resetting), deformation and grip point.
struct Dragged {
    id: String,
    original: Element,
    warp: Warp,
    anchor: (f64, f64),
}

pub(super) struct Dialog {
    /// `Some` = edit an existing diagram.
    pub(super) id: Option<String>,
    pub(super) spec: Spec,
    pub(super) x_marks_text: String,
}

impl Dialog {
    pub(super) fn open(id: Option<String>, spec: Spec) -> Self {
        let x_marks_text = spec.format_x_marks();
        Self {
            id,
            spec,
            x_marks_text,
        }
    }
}

pub(super) struct GlyphSetup {
    page: usize,
    index: usize,
    done: BTreeMap<char, Glyph>,
    /// Strokes of the current character as x, y, pressure.
    strokes: Vec<Vec<f64>>,
    heights: BTreeMap<char, f64>,
    invalid: bool,
    /// The writing field on screen (for tests).
    #[cfg_attr(not(test), allow(dead_code))]
    field: Rect,
}

impl GlyphSetup {
    fn new(saved: &Glyphs) -> Self {
        Self {
            index: 0,
            page: 0,
            done: saved.recorded().clone(),
            strokes: Vec::new(),
            heights: BTreeMap::new(),
            invalid: false,
            field: Rect::NOTHING,
        }
    }
    fn store_current(&mut self, c: char) -> bool {
        if self.strokes.is_empty() {
            return true;
        }
        let reference = if self.heights.is_empty() {
            132.
        } else {
            self.heights.values().sum::<f64>() / self.heights.len() as f64
        };
        let Some(g) = Glyphs::normalize(c, &self.strokes, reference) else {
            self.invalid = true;
            return false;
        };
        if c.is_ascii_digit() {
            self.heights.insert(c, raw_height(&self.strokes));
        }
        self.done.insert(c, g);
        self.strokes.clear();
        self.invalid = false;
        true
    }
}

fn raw_height(strokes: &[Vec<f64>]) -> f64 {
    let ys = strokes
        .iter()
        .flat_map(|s| s.as_chunks::<3>().0.iter().map(|p| p[1]));
    let (t, b) = ys.fold((f64::MAX, f64::MIN), |(t, b), y| (t.min(y), b.max(y)));
    b - t
}

impl Editor {
    /// Take over the digit set from the settings (only if the text has changed).
    pub fn sync_glyphs(&mut self, json: &str) {
        if self.diagram.glyph_src != json {
            self.diagram.glyph_src = json.to_string();
            self.diagram.glyphs = Glyphs::from_json(json);
            render::set_glyphs(self.diagram.glyphs.clone());
            self.invalidate_shapes();
        }
    }

    /// New digit set to save in the settings.
    pub fn take_saved_glyphs(&mut self) -> Option<String> {
        self.diagram.save_glyphs.take()
    }

    /// A coordinate system where the canvas menu was opened (the corner of a free spot nearby).
    pub(super) fn begin_diagram_at(&mut self, x: f64, y: f64) {
        self.diagram.insert_at = None;
        self.insert_coordinate_system(Some((x, y)));
    }

    /// A coordinate system in the middle of the view, at once: no dialog, no digit recording (user wish 2026-12-14;
    /// the digits are a built-in handwriting unless own ones were recorded).
    pub(super) fn begin_diagram(&mut self) {
        self.diagram.insert_at = None;
        self.insert_coordinate_system(None);
    }

    /// Record own digits for the axis labels (from Settings or the coordinate system's More menu).
    pub fn begin_digit_recording(&mut self) {
        self.diagram.setup = Some(GlyphSetup::new(&self.diagram.glyphs));
    }

    pub(super) fn diagrams(&self) -> Vec<Diagram> {
        self.elements()
            .iter()
            .filter_map(|e| match e {
                Element::Diagram(d) => Some(d.clone()),
                _ => None,
            })
            .collect()
    }

    /// The diagram meant: the selected one, otherwise the first one on the page.
    pub(super) fn active_diagram(&self) -> Option<Diagram> {
        let all = self.diagrams();
        all.iter()
            .find(|d| self.sel.contains(&d.id))
            .or(all.first())
            .cloned()
    }

    fn fresh_id(&mut self) -> String {
        self.next_id += 1;
        format!("dg{}-{}", now_ms(), self.next_id)
    }

    fn apply_diagram_edit(&mut self, edit: Edit) {
        if edit.is_empty() && edit.removed.is_empty() {
            self.pending_toast = Some("Es gibt nichts zu ändern.".into());
            return;
        }
        self.snapshot();
        let removed: HashSet<String> = edit.removed.into_iter().collect();
        let els = self.elements_mut();
        els.retain(|e| !e.id().is_some_and(|id| removed.contains(id)));
        els.extend(edit.added);
        self.sel.clear();
        self.invalidate_shapes();
    }

    pub(super) fn create_diagram(&mut self, spec: &Spec) {
        let insert_at = self.diagram.insert_at.take();
        let page = self.page_ref();
        let (pw, ph) = (page.w, page.h);
        let w = 400.0;
        let h = diagram::equal_scale_height(spec, w).unwrap_or(300.0);
        let (x, y) = insert_at.filter(|(id, _)| *id == page.id).map_or_else(
            || {
                let (x, y) = self.canvas_rect.map_or((pw / 2.0, ph / 3.0), |rect| {
                    let (x, y) = self.view(rect).to_page(rect.center());
                    (x as f64, y as f64)
                });
                (x - w / 2.0, y - h / 2.0)
            },
            |(_, position)| position,
        );
        let mut s = serde_json::Map::new();
        spec.write_into(&mut s);
        let id = self.fresh_id();
        // Do not place over existing writing: the white background would hide it, and tidying/editing
        // would convert it as diagram content.
        let others: Vec<kritzel_core::geom::Bounds> = self
            .elements()
            .iter()
            .filter(|e| !matches!(e, Element::Diagram(_)))
            .filter_map(kritzel_core::geom::element_bounds)
            .collect();
        let (x, y) = diagram::free_spot((x.max(0.0), y.max(0.0)), (w, h), (pw, ph), &others);
        let d = Diagram {
            id: id.clone(),
            x,
            y,
            w,
            h,
            rot: None,
            s,
            extra: Default::default(),
        };
        self.append_element(Element::Diagram(d));
        self.sel = vec![id];
        self.dirty = true;
        self.invalidate_shapes();
    }

    pub(super) fn change_diagram(&mut self, id: &str, spec: &Spec) {
        let Some(old) = self.diagrams().into_iter().find(|d| d.id == id) else {
            return;
        };
        let cur = Geo::from_element(&old);
        let mut new = cur.clone();
        new.spec = spec.clone();
        if spec.unit_circle
            && let Some(eq_h) = diagram::equal_scale_height(spec, new.w)
        {
            new.h = eq_h;
        }
        let mut counter = 0;
        let base = self.fresh_id();
        let edit = diagram_edit::remap_content(&cur, &new, self.elements(), || {
            counter += 1;
            format!("{base}-{counter}")
        });
        self.snapshot();
        let before = self.elements().to_vec();
        // Unknown keys of newer versions stay.
        let mut s = old.s.clone();
        spec.write_into(&mut s);
        for e in self.elements_mut() {
            if let Element::Diagram(d) = e
                && d.id == id
            {
                d.s = s.clone();
                d.h = new.h;
            }
        }
        let removed: HashSet<String> = edit.removed.into_iter().collect();
        let els = self.elements_mut();
        els.retain(|e| !e.id().is_some_and(|i| removed.contains(i)));
        els.extend(edit.added);
        // Signals keep their values on the new axes.
        kritzel_core::signal::follow(&before, self.elements_mut());
        self.invalidate_shapes();
    }

    /// "Aufräumen" (tidy up) like Android: first snap lines, then smooth curves.
    fn tidy_diagram(&mut self, d: &Diagram) {
        let geo = Geo::from_element(d);
        let mut n = 0;
        let base = self.fresh_id();
        let mut ids = || {
            n += 1;
            format!("{base}-{n}")
        };
        let snapped = match diagram_edit::snap_lines(&geo, self.elements(), &mut ids) {
            Ok(e) => e,
            Err(error) => {
                self.pending_toast = Some(error);
                return;
            }
        };
        // The second step works on the result of the first.
        let mut after: Vec<Element> = self
            .elements()
            .iter()
            .filter(|e| {
                !e.id()
                    .is_some_and(|i| snapped.removed.iter().any(|r| r == i))
            })
            .cloned()
            .collect();
        after.extend(snapped.added.iter().cloned());
        let smoothed = match diagram_edit::smooth_curves(&geo, &after, &mut ids) {
            Ok(e) => e,
            Err(error) => {
                self.pending_toast = Some(error);
                return;
            }
        };
        let mut removed = snapped.removed;
        removed.extend(smoothed.removed.iter().cloned());
        let mut added: Vec<Element> = snapped
            .added
            .into_iter()
            .filter(|e| {
                !e.id()
                    .is_some_and(|i| smoothed.removed.iter().any(|r| r == i))
            })
            .collect();
        added.extend(smoothed.added);
        self.apply_diagram_edit(Edit { removed, added });
    }

    pub(super) fn delete_diagram(&mut self, id: &str) {
        self.sel = vec![id.to_string()];
        self.delete_sel();
    }

    /// Value text "x = …  |  y = …" for a page position in the diagram.
    fn value_text(&self, x: f64, y: f64) -> Option<String> {
        let dg = self.diagram_at(x, y).or_else(|| self.active_diagram())?;
        let geo = Geo::from_element(&dg);
        let (vx, vy) = diagram::value_at(&geo, x, y)?;
        let sp = &geo.spec;
        Some(format!(
            "x = {}   |   y = {}",
            diagram::format_axis(vx, sp.x.step, sp.x_log),
            diagram::format_axis(vy, sp.y.step, sp.y_log)
        ))
    }

    /// Angle of a straight curve to the x axis in axis units ("Winkel = 37,5°", as the line looks in the diagram:
    /// rising is positive). `None` if the curve is not straight or an axis is logarithmic.
    fn straight_angle_text(&self, pts: &[f64], x: f64, y: f64) -> Option<String> {
        let (first, last) = (pts.get(..2)?, pts.rchunks(3).next()?.get(..2)?);
        let chord = (last[0] - first[0]).hypot(last[1] - first[1]);
        if chord < 1.0 {
            return None;
        }
        // Largest distance of the points from the chord.
        let off = pts
            .as_chunks::<3>()
            .0
            .iter()
            .map(|p| {
                ((p[0] - first[0]) * (last[1] - first[1])
                    - (p[1] - first[1]) * (last[0] - first[0]))
                    .abs()
                    / chord
            })
            .fold(0.0, f64::max);
        if off > (0.02 * chord).max(1.5) {
            return None;
        }
        let dg = self.diagram_at(x, y).or_else(|| self.active_diagram())?;
        let geo = Geo::from_element(&dg);
        if geo.spec.x_log || geo.spec.y_log {
            return None;
        }
        let (ax, ay) = diagram::value_at(&geo, first[0], first[1])?;
        let (bx, by) = diagram::value_at(&geo, last[0], last[1])?;
        let (dx, dy) = if bx >= ax {
            (bx - ax, by - ay)
        } else {
            (ax - bx, ay - by)
        };
        if dx.hypot(dy) < 1e-12 {
            return None;
        }
        let mut deg = dy.atan2(dx).to_degrees();
        if deg.abs() < 0.05 {
            deg = 0.0;
        }
        Some(format!("{deg:.1}°").replace('.', ","))
    }

    /// Topmost diagram that contains the page position.
    pub(super) fn diagram_at(&self, x: f64, y: f64) -> Option<Diagram> {
        self.diagrams().into_iter().rev().find(|d| {
            let (lx, ly) = Geo::from_element(d).to_local(x, y);
            lx >= d.x && lx <= d.x + d.w && ly >= d.y && ly <= d.y + d.h
        })
    }

    fn end_diagram_modes(&mut self) {
        self.diagram.mode = Mode::Off;
        self.diagram.base_tool = None;
        self.diagram.read_at = None;
        self.diagram.live = None;
        self.cancel_warp();
    }

    /// Discard the held curve: original stroke back, undo step removed again.
    fn cancel_warp(&mut self) {
        if let Some(d) = self.diagram.warp.take() {
            let id = d.id;
            for e in self.elements_mut() {
                if e.id() == Some(id.as_str()) {
                    *e = d.original.clone();
                }
            }
            self.undo.pop();
            self.invalidate_shapes();
        }
    }

    /// Pointer event in the canvas. `true` = consumed (no drawing, no selection).
    pub(super) fn diagram_pointer(
        &mut self,
        phase: Phase,
        x: f32,
        y: f32,
        zoom: f32,
        inside: bool,
    ) -> bool {
        let (x, y) = (x as f64, y as f64);
        match (self.diagram.mode, phase) {
            (Mode::Off, _) => false,
            (Mode::Read, Phase::Down | Phase::Move) => {
                if phase == Phase::Down && !inside {
                    return false;
                }
                self.diagram.read_at = Some((x, y));
                self.diagram.live = self.value_text(x, y);
                if self.diagram.live.is_none() {
                    self.diagram.live = Some("Dort liegt keine Zeichenfläche.".into());
                }
                true
            }
            (Mode::Read, _) => true,
            (Mode::Curve, Phase::Down) => {
                if !inside {
                    return false;
                }
                let reach = 22.0 / zoom as f64;
                let Some(hit) = curve_warp::nearest_point(self.elements(), x, y, reach) else {
                    return true;
                };
                let id = hit.stroke.id.clone();
                let Some(original) = self.elements().get(hit.element).cloned() else {
                    return true;
                };
                let geo = self.diagram_at(x, y).map(|d| Geo::from_element(&d));
                let warp = Warp::begin(&hit, x, y, geo);
                let anchor = warp.anchor();
                // Already on grab: value and, for a straight line, its angle.
                self.diagram.live = self.value_text(anchor.0, anchor.1).map(|text| {
                    match self.straight_angle_text(&hit.stroke.p, anchor.0, anchor.1) {
                        Some(angle) => format!("{text}   |   Winkel = {angle}"),
                        None => text,
                    }
                });
                self.snapshot();
                self.diagram.warp = Some(Dragged {
                    id,
                    original,
                    warp,
                    anchor,
                });
                true
            }
            (Mode::Curve, Phase::Move) => {
                let Some(d) = &mut self.diagram.warp else {
                    return false;
                };
                let (pts, anchor) = d.warp.move_to(x, y);
                d.anchor = anchor;
                let id = d.id.clone();
                self.diagram.live = self.value_text(anchor.0, anchor.1).map(|text| {
                    match self.straight_angle_text(&pts, anchor.0, anchor.1) {
                        Some(angle) => format!("{text}   |   Winkel = {angle}"),
                        None => text,
                    }
                });
                for e in self.elements_mut() {
                    if let Element::Stroke(st) = e
                        && st.id == id
                    {
                        st.p = pts.clone();
                    }
                }
                self.invalidate_shapes();
                true
            }
            (Mode::Curve, Phase::Up) => {
                let Some(d) = self.diagram.warp.take() else {
                    return false;
                };
                let new_id = self.fresh_id();
                let result = d.warp.result(x, y, &new_id);
                for e in self.elements_mut() {
                    if e.id() == Some(d.id.as_str()) {
                        *e = Element::Stroke(result.clone());
                    }
                }
                self.dirty = true;
                self.diagram.live = None;
                self.invalidate_shapes();
                true
            }
            (Mode::Curve, Phase::Cancel) => {
                self.cancel_warp();
                self.diagram.live = None;
                true
            }
        }
    }

    /// Blue marker: read position, held curve point or the point under the hovering pen.
    pub(super) fn paint_diagram_marker(&self, ui: &Ui, painter: &egui::Painter, view: View) {
        let point = match self.diagram.mode {
            Mode::Off => return,
            Mode::Read => self.diagram.read_at,
            Mode::Curve => self.diagram.warp.as_ref().map(|d| d.anchor).or_else(|| {
                let pos = ui.input(|i| i.pointer.hover_pos())?;
                let (x, y) = view.to_page(pos);
                let hit = curve_warp::nearest_point(
                    self.elements(),
                    x as f64,
                    y as f64,
                    22.0 / view.zoom as f64,
                )?;
                let k = hit.index * 3;
                Some((hit.stroke.p[k], hit.stroke.p[k + 1]))
            }),
        };
        let Some((px, py)) = point else {
            return;
        };
        let c = view.to_screen(px as f32, py as f32);
        painter.circle_filled(c, 9.0, egui::Color32::WHITE);
        painter.circle_filled(c, 6.0, egui::Color32::from_rgb(10, 96, 238));
    }

    /// Select a diagram and grab it with the hand tool: the content moves along (core `selection`).
    fn start_diagram_move(&mut self, id: &str) {
        self.end_diagram_modes();
        self.select_tool(Tool::Hand);
        self.sel = vec![id.to_string()];
        self.pending_toast =
            Some("Diagramm anfassen und ziehen. Tippe daneben, um fertig zu sein.".into());
    }

    /// Space above the selection bar at the top center. The floating diagram bar of the legacy Android app is gone
    /// (user wish 2026-12-14: everything is in the selection bar of a selected coordinate system, and it scanned the
    /// page every frame); only `overlay_top` stays, the room for the small bar of the second notebook (Android).
    pub(super) fn diagram_bar_offset(&self) -> f32 {
        self.overlay_top
    }

    pub(super) fn diagram_ui(&mut self, ui: &Ui, th: &Theme) {
        // The full-screen page overview (Android) lies on top: hide the diagram bar.
        if self.input_blocked || self.media.overview || self.presentation.is_some() {
            return;
        }
        if self.diagram.mode != Mode::Off
            && (self.diagram.base_tool != Some(self.tool)
                || ui.input(|i| i.key_pressed(egui::Key::Escape)))
        {
            self.end_diagram_modes();
        }
        self.glyph_setup_ui(ui, th);
        self.diagram_dialog_ui(ui, th);
    }

    fn glyph_setup_ui(&mut self, ui: &Ui, th: &Theme) {
        let Some(setup) = &mut self.diagram.setup else {
            return;
        };
        let chars: Vec<char> = GLYPH_PAGES[setup.page].chars().collect();
        let c = chars[setup.index];
        let mut close = false;
        let mut finished = false;
        let id = ui.scope_id().with("glyph_setup");
        let width = (ui.ctx().content_rect().width() - 60.).clamp(240., 354.);
        let modal = crate::material::card(ui.ctx(), th, id, width, |ui| {
            use crate::widgets::{Kind, button, chip};
            crate::material::card_title(
                ui,
                th,
                "Eigene Zeichen",
                Some("Zeichen wählen und schreiben. Leere Felder verwenden die Standardschrift."),
            );
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(3., 3.);
                for (page, group) in GLYPH_PAGES.iter().enumerate() {
                    let label: String = group.chars().take(3).collect();
                    if chip(ui, th, page == setup.page, &label).clicked() && setup.store_current(c)
                    {
                        setup.page = page;
                        setup.index = 0;
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(3., 3.);
                for (i, &digit) in chars.iter().enumerate() {
                    let r = chip(ui, th, i == setup.index, &digit.to_string());
                    if setup.done.contains_key(&digit) {
                        ui.painter().circle_filled(
                            r.rect.center_bottom() - vec2(0., 5.),
                            2.,
                            if i == setup.index { th.onacc } else { th.acc },
                        );
                    }
                    if r.clicked() && setup.store_current(c) {
                        setup.index = i;
                    }
                }
            });
            let (rect, resp) = ui.allocate_exact_size(vec2(width, 180.), Sense::drag());
            setup.field = rect;
            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, 10., th.surface2);
            for y in [rect.top() + 24., rect.bottom() - 24., rect.center().y] {
                painter.line_segment(
                    [pos2(rect.left() + 10., y), pos2(rect.right() - 10., y)],
                    Stroke::new(1., th.line2),
                );
            }
            painter.text(
                rect.left_top() + vec2(12., 10.),
                Align2::LEFT_TOP,
                c,
                font(18., W::Semi),
                th.muted,
            );
            if resp.drag_started() {
                setup.strokes.push(Vec::new());
                setup.invalid = false;
            }
            if (resp.dragged() || resp.drag_started())
                && let (Some(p), Some(s)) = (resp.interact_pointer_pos(), setup.strokes.last_mut())
            {
                let p = rect.clamp(p);
                let q = [
                    f64::from(p.x - rect.left()),
                    f64::from(p.y - rect.top()),
                    0.5,
                ];
                if !s.ends_with(&q) {
                    s.extend(q);
                }
            }
            if setup.strokes.is_empty()
                && let Some(g) = setup.done.get(&c)
            {
                let k = 132f32.min((width - 40.) / (g.width as f32).max(0.01));
                let start = rect.center() - vec2(g.width as f32 * k * 0.5, k * 0.5);
                for stroke in &g.strokes {
                    let points = stroke
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|p| start + vec2(p[0] as f32, p[1] as f32) * k)
                        .collect();
                    painter.add(egui::Shape::line(points, Stroke::new(3., th.muted)));
                }
            }
            for stroke in &setup.strokes {
                let points = stroke
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .map(|p| rect.min + vec2(p[0] as f32, p[1] as f32))
                    .collect();
                painter.add(egui::Shape::line(points, Stroke::new(3., th.ink)));
            }
            if setup.invalid {
                ui.colored_label(th.err, crate::i18n::t("Bitte etwas grösser schreiben."));
            }
            ui.horizontal_wrapped(|ui| {
                if chip(ui, th, false, "Neu zeichnen").clicked() {
                    setup.strokes.clear();
                    setup.invalid = false;
                }
                if chip(ui, th, false, "Standard").clicked() {
                    setup.strokes.clear();
                    setup.done.remove(&c);
                    setup.heights.remove(&c);
                    setup.invalid = false;
                }
                if chip(ui, th, false, "Weiter").clicked() && setup.store_current(c) {
                    setup.index = (setup.index + 1) % chars.len();
                    if setup.index == 0 {
                        setup.page = (setup.page + 1) % GLYPH_PAGES.len();
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                if button(
                    ui,
                    th,
                    &mut self.text_icons,
                    Kind::Secondary,
                    None,
                    "Abbrechen",
                    true,
                )
                .clicked()
                {
                    close = true;
                }
                if button(
                    ui,
                    th,
                    &mut self.text_icons,
                    Kind::Primary,
                    Some("mi_Check"),
                    "Speichern",
                    true,
                )
                .clicked()
                {
                    finished = setup.store_current(c);
                }
            });
        });
        if modal.should_close() {
            close = true;
        }
        if finished {
            let glyphs = Glyphs::new(std::mem::take(&mut setup.done));
            let json = glyphs.to_json();
            self.diagram.glyphs = glyphs.clone();
            self.diagram.glyph_src = json.clone();
            render::set_glyphs(glyphs);
            self.diagram.save_glyphs = Some(json);
            self.diagram.setup = None;
            self.invalidate_shapes();
        } else if close {
            self.diagram.setup = None;
            self.diagram.insert_at = None;
        }
    }

    fn diagram_dialog_ui(&mut self, ui: &Ui, th: &Theme) {
        let Some(dialog) = &mut self.diagram.dialog else {
            return;
        };
        let mut accept = false;
        let mut close = false;
        let id = ui.scope_id().with("diagram_dialog");
        let width = (ui.ctx().content_rect().width() - 48.0).clamp(320.0, 420.0);
        let modal = crate::material::card(ui.ctx(), th, id, width, |ui| {
            use crate::widgets::{Kind, button, chip, switch_row, text_field};
            crate::material::card_title(
                ui,
                th,
                if dialog.id.is_some() {
                    "Achsen & Darstellung"
                } else {
                    "Koordinatensystem einfügen"
                },
                None,
            );
            let spec = &mut dialog.spec;

            // Quick preset bar (works both on insert and edit, keeping everything editable below).
            ui.label(
                egui::RichText::new(crate::i18n::t("Vorlage"))
                    .font(font(12.0, W::Semi))
                    .color(th.muted),
            );
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                let presets: [(&str, Spec); 7] = [
                    ("Signal", Spec::signal()),
                    ("Diskret", Spec::discrete()),
                    ("−π…π", Spec::spectrum_pi()),
                    ("Spektrum frei", Spec::spectrum_symbolic()),
                    ("Einheitskreis", Spec::unit_circle()),
                    ("x / y", Spec::function()),
                    ("Bode", Spec::bode_magnitude()),
                ];
                for (label, preset) in presets {
                    let active = preset.unit_circle == spec.unit_circle
                        && preset.x_pi == spec.x_pi
                        && preset.bode == spec.bode
                        && preset.hide_x_nums == spec.hide_x_nums
                        && preset.x_name == spec.x_name;
                    if chip(ui, th, active, label).clicked() {
                        let keep_sketch = spec.sketch;
                        let keep_color = spec.color;
                        *spec = preset;
                        spec.sketch = keep_sketch;
                        spec.color = keep_color;
                        dialog.x_marks_text = spec.format_x_marks();
                    }
                }
            });

            if dialog.id.is_none() {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if chip(ui, th, spec.kind == 0, "2D (x / y)").clicked() {
                        spec.kind = 0;
                    }
                    if chip(ui, th, spec.kind == 1, "3D (x / y / z)").clicked() {
                        spec.kind = 1;
                    }
                });
            }

            let drag_num = |ui: &mut Ui, val: &mut f64, label: &str, speed: f64, positive: bool| {
                ui.label(
                    egui::RichText::new(crate::i18n::tx(label))
                        .font(font(12.0, W::Medium))
                        .color(th.muted),
                );
                let mut dv = egui::DragValue::new(val).speed(speed);
                if positive {
                    dv = dv.range(0.0001..=1.0e9);
                }
                ui.add_sized(vec2(52.0, 26.0), dv);
            };

            // X axis section
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(
                    egui::RichText::new(crate::i18n::t("x-Achse"))
                        .font(font(12.5, W::Semi))
                        .color(th.ink),
                );
                text_field(ui, th, &mut spec.x_name, "t", 54.0);
                drag_num(ui, &mut spec.x.min, "von", 0.1, false);
                drag_num(ui, &mut spec.x.max, "bis", 0.1, false);
                drag_num(ui, &mut spec.x.step, "Δ", 0.05, true);
            });
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                if chip(ui, th, !spec.hide_x_nums, "Zahlen X").clicked() {
                    spec.hide_x_nums = !spec.hide_x_nums;
                }
                if spec.kind == 0 && chip(ui, th, spec.x_pi, "π-Skala (−π…π)").clicked() {
                    spec.x_pi = !spec.x_pi;
                    if spec.x_pi {
                        spec.x = diagram::Axis {
                            min: -std::f64::consts::PI,
                            max: std::f64::consts::PI,
                            step: std::f64::consts::FRAC_PI_2,
                        };
                        spec.x_log = false;
                        spec.hide_x_nums = false;
                        if spec.x_name.is_empty() || spec.x_name == "t" {
                            spec.x_name = "Ω".into();
                        }
                    }
                }
                if chip(ui, th, spec.x_log, "log").clicked() {
                    spec.x_log = !spec.x_log;
                    if spec.x_log {
                        spec.x_pi = false;
                    }
                }
            });

            // Custom symbolic x-axis marks
            if spec.kind == 0 && !spec.x_log {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.label(
                        egui::RichText::new(crate::i18n::t("Marken"))
                            .font(font(12.0, W::Medium))
                            .color(th.muted),
                    );
                    let resp = text_field(
                        ui,
                        th,
                        &mut dialog.x_marks_text,
                        "-fc, 0, fc, fs/2, fs",
                        (width - 96.0).max(160.0),
                    );
                    if resp.changed() {
                        let parsed =
                            Spec::parse_x_marks(&dialog.x_marks_text, spec.x.min, spec.x.max);
                        if !parsed.is_empty() && spec.x_marks.is_empty() {
                            spec.hide_x_nums = true;
                        }
                        spec.x_marks = parsed;
                    }
                });
            }

            // Y axis section
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(
                    egui::RichText::new(crate::i18n::t("y-Achse"))
                        .font(font(12.5, W::Semi))
                        .color(th.ink),
                );
                text_field(ui, th, &mut spec.y_name, "x(t)", 54.0);
                drag_num(ui, &mut spec.y.min, "von", 0.1, false);
                drag_num(ui, &mut spec.y.max, "bis", 0.1, false);
                drag_num(ui, &mut spec.y.step, "Δ", 0.05, true);
            });
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                if chip(ui, th, !spec.hide_y_nums, "Zahlen Y").clicked() {
                    spec.hide_y_nums = !spec.hide_y_nums;
                }
                if spec.kind == 0 && chip(ui, th, spec.y_imag, "j-Achse").clicked() {
                    spec.y_imag = !spec.y_imag;
                }
                if chip(ui, th, spec.y_log, "log").clicked() {
                    spec.y_log = !spec.y_log;
                }
            });

            if spec.kind == 1 {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.label(
                        egui::RichText::new(crate::i18n::t("z-Achse"))
                            .font(font(12.5, W::Semi))
                            .color(th.ink),
                    );
                    drag_num(ui, &mut spec.z.min, "von", 0.1, false);
                    drag_num(ui, &mut spec.z.max, "bis", 0.1, false);
                    drag_num(ui, &mut spec.z.step, "Δ", 0.05, true);
                });
                switch_row(ui, th, &mut spec.help_grid, "Hilfsgitter");
            }

            // Grid & Label Size
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                ui.label(
                    egui::RichText::new(crate::i18n::t("Gitter"))
                        .font(font(12.0, W::Medium))
                        .color(th.muted),
                );
                for (v, label) in [(0, "Kein"), (1, "Grob"), (2, "Fein"), (3, "Nur Achsen")] {
                    if chip(ui, th, spec.grid == v, label).clicked() {
                        spec.grid = v;
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(
                    egui::RichText::new(crate::i18n::t("Ziffernhöhe"))
                        .font(font(12.0, W::Medium))
                        .color(th.muted),
                );
                for s_val in [8.0, 10.0, 12.0, 14.0] {
                    if chip(
                        ui,
                        th,
                        (spec.label_size - s_val).abs() < 0.5,
                        &format!("{}", s_val as i32),
                    )
                    .clicked()
                    {
                        spec.label_size = s_val;
                    }
                }
            });

            // Switches
            if spec.kind == 0 {
                if switch_row(ui, th, &mut spec.unit_circle, "Einheitskreis (|z| = 1)").changed()
                    && spec.unit_circle
                {
                    let axis = diagram::Axis {
                        min: -1.5,
                        max: 1.5,
                        step: 0.5,
                    };
                    spec.x = axis;
                    spec.y = axis;
                    spec.y_imag = true;
                    spec.x_log = false;
                    spec.y_log = false;
                    spec.x_pi = false;
                    spec.x_name = "Re".into();
                    spec.y_name = "Im".into();
                }
            }
            let mut white = !spec.transparent;
            if switch_row(ui, th, &mut white, "Weisser Hintergrund").changed() {
                spec.transparent = !white;
            }
            let mut hand = spec.sketch.is_some();
            if switch_row(ui, th, &mut hand, "Handgezeichnet").changed() {
                spec.sketch = if hand {
                    Some((1, kritzel_core::sketch::HAND))
                } else {
                    None
                };
            }

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if button(
                    ui,
                    th,
                    &mut self.text_icons,
                    Kind::Secondary,
                    None,
                    "Abbrechen",
                    true,
                )
                .clicked()
                {
                    close = true;
                }
                if button(
                    ui,
                    th,
                    &mut self.text_icons,
                    Kind::Primary,
                    Some("mi_Check"),
                    if dialog.id.is_some() {
                        "Übernehmen"
                    } else {
                        "Einfügen"
                    },
                    true,
                )
                .clicked()
                {
                    spec.x_marks =
                        Spec::parse_x_marks(&dialog.x_marks_text, spec.x.min, spec.x.max);
                    accept = true;
                }
            });
        });
        if modal.should_close() {
            close = true;
        }
        if accept {
            let Some(d) = self.diagram.dialog.take() else {
                return;
            };
            match d.id {
                Some(id) => self.change_diagram(&id, &d.spec),
                None => self.create_diagram(&d.spec),
            }
        } else if close {
            self.diagram.dialog = None;
            self.diagram.insert_at = None;
        }
    }

    /// One button of the diagram bar or the selection bar (same names).
    pub(super) fn diagram_action(&mut self, name: &str, dg: &Diagram) {
        match name {
            "Diagramm" => self.diagram.bar_open = true,
            "Zuklappen" => self.diagram.bar_open = false,
            "Achsen" => {
                self.diagram.dialog = Some(Dialog::open(
                    Some(dg.id.clone()),
                    Geo::from_element(dg).spec,
                ));
            }
            "Glätten" => self.tidy_diagram(dg),
            "Verschieben" => self.start_diagram_move(&dg.id),
            "Ziehen" => {
                let was = self.diagram.mode == Mode::Curve;
                self.end_diagram_modes();
                if !was {
                    self.diagram.mode = Mode::Curve;
                    self.diagram.base_tool = Some(self.tool);
                    self.pending_toast = Some(
                        "Kurve ziehen: eine Kurve anfassen und ziehen. Anderes Werkzeug oder Esc beendet.".into(),
                    );
                } else {
                    self.pending_toast = Some("Kurve ziehen beendet".into());
                }
            }
            "Werte" => {
                let was = self.diagram.mode == Mode::Read;
                self.end_diagram_modes();
                if !was {
                    self.diagram.mode = Mode::Read;
                    self.diagram.base_tool = Some(self.tool);
                    self.pending_toast =
                        Some("Tippe auf eine Stelle im Diagramm, um die Werte zu lesen.".into());
                } else {
                    self.pending_toast = Some("Werte ablesen beendet".into());
                }
            }
            "Löschen" => self.delete_diagram(&dg.id),
            "Nächstes" => {
                let all = self.diagrams();
                if let Some(i) = all.iter().position(|d| d.id == dg.id) {
                    self.sel = vec![all[(i + 1) % all.len()].id.clone()];
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod angle_tests {
    use super::*;

    #[test]
    fn digit_edits_keep_other_characters_and_reject_tiny_marks() {
        let mut setup = GlyphSetup::new(&Glyphs::default());
        setup.strokes.push(vec![1., 1., 0.5]);
        assert!(!setup.store_current('1'));
        setup.strokes[0].extend([1., 101., 0.5]);
        assert!(setup.store_current('1'));
        let saved = Glyphs::from_json(&Glyphs::new(setup.done).to_json());
        let mut edit = GlyphSetup::new(&saved);
        edit.strokes.push(vec![1., 0., 0.5, 100., 0., 0.5]);
        assert!(edit.store_current('-'));
        assert!(edit.done.contains_key(&'1') && edit.done.contains_key(&'-'));
        assert!(!saved.has('-'));
        for c in ['j', 'J', 'ω', '∫', 'Σ'] {
            edit.strokes.push(vec![5., 20., 0.5, 65., 120., 0.5]);
            assert!(edit.store_current(c));
            let loaded = Glyphs::from_json(&Glyphs::new(edit.done.clone()).to_json());
            assert_eq!(loaded.recorded()[&c].strokes[0], [0., 0., 0.6, 1.]);
        }
    }

    /// User report 2026-12-17: with "Eigene Ziffern" open the pen wrote on the page behind the dialog, and the field
    /// stayed empty (while the canvas inks, pen moves do not reach the widgets). The dialog blocks the canvas now.
    #[test]
    fn the_pen_writes_into_the_digit_field_not_on_the_page() {
        use crate::pen::{PenFrame, Phase};
        let mut ed = super::super::test_util::editor_pages(1, Tool::Pen("PEN"));
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let mut icons = Icons::default();
        let mut frame =
            |ed: &mut Editor, events: Vec<egui::Event>, samples: Vec<crate::pen::Sample>| {
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 800.0))),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        ed.editor_ui(
                            ui,
                            &Theme::LIGHT,
                            &mut icons,
                            &PenFrame {
                                samples: samples.clone(),
                                near: false,
                            },
                            false,
                        );
                    },
                );
                out.textures_delta.clear();
            };
        for _ in 0..3 {
            frame(&mut ed, vec![], vec![]);
        }
        ed.begin_digit_recording();
        for _ in 0..3 {
            frame(&mut ed, vec![], vec![]);
        }
        let field = ed.diagram.setup.as_ref().unwrap().field;
        assert!(field.width() > 100.0, "{field:?}");
        // What the pen reader hands over: samples for the canvas, pointer events for the widgets.
        let points: Vec<Pos2> = (0..12)
            .map(|i| field.left_top() + vec2(60.0, 30.0 + 10.0 * i as f32))
            .collect();
        let last = points.len() - 1;
        for (i, &at) in points.iter().enumerate() {
            let phase = match i {
                0 => Phase::Down,
                i if i == last => Phase::Up,
                _ => Phase::Move,
            };
            let mut events = vec![egui::Event::PointerMoved(at)];
            if phase != Phase::Move {
                events.push(egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed: phase == Phase::Down,
                    modifiers: egui::Modifiers::NONE,
                });
            }
            frame(
                &mut ed,
                events,
                vec![super::super::test_util::pen(phase, at)],
            );
        }
        frame(&mut ed, vec![], vec![]);
        assert!(
            ed.elements().is_empty(),
            "nothing on the page: {:?}",
            ed.elements()
        );
        let setup = ed.diagram.setup.as_ref().unwrap();
        assert_eq!(setup.strokes.len(), 1);
        assert!(setup.strokes[0].len() >= 3 * 8, "{:?}", setup.strokes);
    }

    fn editor_with_diagram() -> Editor {
        let mut ed = super::super::test_util::editor_pages(1, Tool::Hand);
        let mut map = serde_json::Map::new();
        Spec::default().write_into(&mut map);
        ed.append_element(Element::Diagram(Diagram {
            id: "d".into(),
            x: 20.0,
            y: 20.0,
            w: 400.0,
            h: 300.0,
            rot: None,
            s: map,
            extra: Default::default(),
        }));
        ed
    }

    /// `cargo test -p kritzel-desktop --lib example_notebook_bode -- --ignored`, stored under
    /// `claude/beispiele/bode-diagramme/`.
    #[test]
    #[ignore]
    fn example_notebook_bode() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../claude/beispiele/bode-diagramme");
        std::fs::create_dir_all(&dir).unwrap();
        let meta: kritzel_core::DocMeta = serde_json::from_value(serde_json::json!({
            "id": "beispiel-bode",
            "title": "Beispiel: Bode-Diagramme",
            "folder": "",
            "pages": [{"id": "p1", "w": 595, "h": 842}]
        }))
        .unwrap();
        let mut ed = Editor::new(KritzelFile::new(meta), None);
        let hint: Element = serde_json::from_value(serde_json::json!(
            {"t":"x","id":"hinweis","text":"Diagramm einfügen (Bausteine) › Bode-Diagramm: Betrag oder Phase.\nLeere Diagramme zum Hineinzeichnen; die Achsen lassen sich ändern.","x":50,"y":40,"size":12,"c":-11184811}
        ))
        .unwrap();
        ed.elements_mut().push(hint);
        for (id, spec, y) in [
            ("betrag", Spec::bode_magnitude(), 90.0),
            ("phase", Spec::bode_phase(), 420.0),
        ] {
            let mut s = serde_json::Map::new();
            spec.write_into(&mut s);
            ed.elements_mut().push(Element::Diagram(Diagram {
                id: id.into(),
                x: 60.0,
                y,
                w: 440.0,
                h: 300.0,
                rot: None,
                s,
                extra: Default::default(),
            }));
        }
        let bytes = ed.file.write().unwrap();
        std::fs::write(dir.join("Beispiel Bode-Diagramme.kritzel"), bytes).unwrap();
    }

    #[test]
    fn a_straight_curve_reports_its_angle_and_a_bent_one_does_not() {
        let ed = editor_with_diagram();
        let line: Vec<f64> = (0..=10)
            .flat_map(|i| [100.0 + i as f64 * 20.0, 250.0 - i as f64 * 10.0, 0.5])
            .collect();
        let text = ed.straight_angle_text(&line, 150.0, 220.0).expect("Gerade");
        assert!(text.ends_with('°'), "{text}");
        let bent: Vec<f64> = (0..=10)
            .flat_map(|i| {
                let t = i as f64;
                [
                    100.0 + t * 20.0,
                    250.0 - (t - 5.0).powi(2) * -4.0 - 100.0,
                    0.5,
                ]
            })
            .collect();
        assert!(ed.straight_angle_text(&bent, 150.0, 220.0).is_none());
    }
}
