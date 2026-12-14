//! Function diagrams (Android `DiagramUi.kt`): record handwritten digits, create and edit diagrams,
//! bar with axes, tidy up, delete. All rules live in the core (`diagram`, `diagram_edit`).
use super::*;
#[path = "editor_signal.rs"]
mod signal_ui;
use crate::pen::Phase;
use eframe::egui::{Align2, Area, CornerRadius, Frame, Margin, Order, Pos2, Sense, Stroke, vec2};
use kritzel_core::curve_warp::{self, Warp};
use kritzel_core::diagram::{self, CHARS, Geo, Glyph, Glyphs, Spec};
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
    pub(super) signal: Option<signal_ui::SignalEditor>,
    /// After recording the digits, open the creation window right away.
    then_new: bool,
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
}

pub(super) struct GlyphSetup {
    index: usize,
    done: BTreeMap<char, Glyph>,
    /// Strokes of the current character as x, y, pressure.
    strokes: Vec<Vec<f64>>,
    heights: Vec<f64>,
}

impl GlyphSetup {
    fn new() -> Self {
        GlyphSetup {
            index: 0,
            done: BTreeMap::new(),
            strokes: Vec::new(),
            heights: Vec::new(),
        }
    }
    fn height(&self) -> f64 {
        let hs = &self.heights;
        if hs.is_empty() {
            f64::NAN
        } else {
            hs.iter().sum::<f64>() / hs.len() as f64
        }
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

    /// Use the canvas menu anchor as the starting corner when looking for a free spot.
    pub(super) fn begin_diagram_at(&mut self, x: f64, y: f64) {
        self.begin_diagram();
        self.diagram.insert_at = Some((self.page_ref().id.clone(), (x, y)));
    }

    /// Open the chart dialog, recording digits first if needed.
    pub(super) fn begin_diagram(&mut self) {
        self.diagram.insert_at = None;
        if self.diagram.glyphs.ready() {
            self.diagram.dialog = Some(Dialog {
                id: None,
                spec: Spec::default(),
            });
        } else {
            self.diagram.setup = Some(GlyphSetup::new());
            self.diagram.then_new = true;
        }
        self.diagram.bar_open = true;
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
        self.create_diagram_replacing(spec, None);
    }

    fn create_diagram_replacing(
        &mut self,
        spec: &Spec,
        replace: Option<(&str, kritzel_core::geom::Bounds)>,
    ) {
        let insert_at = self.diagram.insert_at.take();
        let page = self.page_ref();
        let (pw, ph) = (page.w, page.h);
        let (w, h) = replace.map_or_else(
            || {
                let w = 400.0;
                (w, diagram::equal_scale_height(spec, w).unwrap_or(300.0))
            },
            |(_, b)| (b.r - b.l, b.b - b.t),
        );
        let (x, y) = replace
            .map(|(_, b)| (b.l, b.t))
            .or_else(|| {
                insert_at
                    .filter(|(id, _)| *id == page.id)
                    .map(|(_, point)| point)
            })
            .unwrap_or_else(|| {
                let (x, y) = self.canvas_rect.map_or((pw / 2.0, ph / 3.0), |rect| {
                    let (x, y) = self.view(rect).to_page(rect.center());
                    (x as f64, y as f64)
                });
                (x - w / 2.0, y - h / 2.0)
            });
        let mut s = serde_json::Map::new();
        spec.write_into(&mut s);
        let id = self.fresh_id();
        // Do not place over existing writing: the white background would hide it, and tidying/editing
        // would convert it as diagram content.
        let others: Vec<kritzel_core::geom::Bounds> = self
            .elements()
            .iter()
            .filter(|e| {
                (spec.signals.is_some() || !matches!(e, Element::Diagram(_)))
                    && replace.is_none_or(|(id, _)| e.id() != Some(id))
            })
            .filter_map(kritzel_core::geom::element_bounds)
            .collect();
        let (x, y) = if replace.is_some() {
            (x, y)
        } else {
            diagram::free_spot((x.max(0.0), y.max(0.0)), (w, h), (pw, ph), &others)
        };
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
        let replace_index = replace.and_then(|(id, _)| {
            self.elements()
                .iter()
                .position(|element| element.id() == Some(id))
        });
        if let Some(index) = replace_index {
            self.snapshot();
            let element = Element::Diagram(d);
            if let Some(edge) = &mut self.endless_edge {
                edge.include_element(&element);
            }
            self.elements_mut()[index] = element;
        } else {
            self.append_element(Element::Diagram(d));
        }
        self.sel = vec![id];
        self.dirty = true;
        self.invalidate_shapes();
    }

    fn change_diagram(&mut self, id: &str, spec: &Spec) {
        let Some(old) = self.diagrams().into_iter().find(|d| d.id == id) else {
            return;
        };
        let cur = Geo::from_element(&old);
        let mut new = cur.clone();
        new.spec = spec.clone();
        let mut counter = 0;
        let base = self.fresh_id();
        let edit = diagram_edit::remap_content(&cur, &new, self.elements(), || {
            counter += 1;
            format!("{base}-{counter}")
        });
        self.snapshot();
        for e in self.elements_mut() {
            if let Element::Diagram(d) = e
                && d.id == id
            {
                spec.write_into(&mut d.s);
            }
        }
        let removed: HashSet<String> = edit.removed.into_iter().collect();
        let els = self.elements_mut();
        els.retain(|e| !e.id().is_some_and(|i| removed.contains(i)));
        els.extend(edit.added);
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

    /// The bar stays as long as the page has a diagram (not in study mode), like on Android.
    pub(super) fn diagram_bar_visible(&self) -> bool {
        // A selected diagram is handled by the selection bar (core `selection_bar`); then no second bar.
        let selected_diagram = self.sel.len() == 1
            && self
                .elements()
                .iter()
                .any(|e| matches!(e, Element::Diagram(d) if d.id == self.sel[0]));
        !selected_diagram
            && !self.study.state.active
            && !self.study.covering
            && self
                .elements()
                .iter()
                .any(|e| matches!(e, Element::Diagram(_)))
    }

    /// Space the diagram bar takes at the top center; the selection bar moves below it.
    pub(super) fn diagram_bar_offset(&self) -> f32 {
        // `overlay_top`: room for the small bar at the top right in the second notebook (Android).
        self.overlay_top
            + if self.diagram_bar_visible() {
                62.0
            } else {
                0.0
            }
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
        self.signal_inline_ui(ui, th);
        self.diagram_bar_ui(ui, th);
    }

    fn glyph_setup_ui(&mut self, ui: &Ui, th: &Theme) {
        let Some(setup) = &mut self.diagram.setup else {
            return;
        };
        let chars: Vec<char> = CHARS.chars().collect();
        let c = chars[setup.index];
        let mut close = false;
        let mut finished = false;
        let id = ui.scope_id().with("glyph_setup");
        let modal = crate::material::modal(ui.ctx(), id, |ui| {
            ui.set_width(300.0);
            ui.heading(crate::i18n::t("Eigene Ziffern"));
            ui.label(
                crate::i18n::t("Zeichne jedes Zeichen einmal so, wie du es in Diagrammen schreibst. Sie werden danach als Beschriftung der Achsen verwendet."),
            );
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new(crate::i18n::trs(format!(
                    "Zeichen {} von {}:  «{}»",
                    setup.index + 1,
                    chars.len(),
                    c
                )))
                .strong(),
            );
            let (rect, resp) = ui.allocate_exact_size(vec2(300.0, 220.0), Sense::drag());
            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, 8.0, egui::Color32::WHITE);
            if !c.is_ascii_digit() {
                // Guide lines: baseline for minus and comma
                let y = rect.center().y;
                painter.line_segment(
                    [egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)],
                    Stroke::new(1.0, egui::Color32::from_gray(225)),
                );
            }
            if resp.drag_started()
                && let Some(p) = resp.interact_pointer_pos()
            {
                setup.strokes.push(vec![
                    (p.x - rect.left()) as f64,
                    (p.y - rect.top()) as f64,
                    0.5,
                ]);
            }
            if resp.dragged()
                && let (Some(p), Some(s)) = (resp.interact_pointer_pos(), setup.strokes.last_mut())
            {
                s.extend([(p.x - rect.left()) as f64, (p.y - rect.top()) as f64, 0.5]);
            }
            for s in &setup.strokes {
                let pts: Vec<Pos2> = s
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .map(|p| egui::pos2(rect.left() + p[0] as f32, rect.top() + p[1] as f32))
                    .collect();
                if pts.len() > 1 {
                    painter.add(egui::Shape::line(
                        pts,
                        Stroke::new(3.0, egui::Color32::BLACK),
                    ));
                }
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button(crate::i18n::t("Neu zeichnen")).clicked() {
                    setup.strokes.clear();
                }
                if ui
                    .add_enabled(setup.index > 0, egui::Button::new(crate::i18n::t("Zurück")))
                    .clicked()
                {
                    setup.index -= 1;
                    setup.strokes.clear();
                }
                let last = setup.index + 1 == chars.len();
                let label = if last { "Fertig" } else { "Weiter" };
                if ui
                    .add_enabled(
                        !setup.strokes.is_empty(),
                        egui::Button::new(
                            egui::RichText::new(crate::i18n::tx(label)).color(th.onacc),
                        )
                        .fill(th.acc),
                    )
                    .clicked()
                {
                    let raw = std::mem::take(&mut setup.strokes);
                    if c.is_ascii_digit() {
                        setup.heights.push(raw_height(&raw));
                    }
                    match Glyphs::normalize(c, &raw, setup.height()) {
                        Some(g) => {
                            setup.done.insert(c, g);
                            if last {
                                finished = true;
                            } else {
                                setup.index += 1;
                            }
                        }
                        None => {
                            // too small or empty: once more
                        }
                    }
                }
                if ui.button(crate::i18n::t("Abbrechen")).clicked() {
                    close = true;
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
            if std::mem::take(&mut self.diagram.then_new) {
                self.diagram.dialog = Some(Dialog {
                    id: None,
                    spec: Spec::default(),
                });
            }
        } else if close {
            self.diagram.setup = None;
            self.diagram.then_new = false;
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
        let modal = crate::material::modal(ui.ctx(), id, |ui| {
            ui.set_width(340.0);
            ui.heading(crate::i18n::t(if dialog.id.is_some() {
                "Achsen ändern"
            } else {
                "Diagramm einfügen"
            }));
            let spec = &mut dialog.spec;
            if dialog.id.is_none() {
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::t("Art"));
                    ui.selectable_value(&mut spec.kind, 0, crate::i18n::t("x / y"));
                    ui.selectable_value(&mut spec.kind, 1, crate::i18n::t("x / y / z"));
                });
                // Presets: they only fill the fields, everything stays editable afterwards.
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::t("Vorlage"));
                    if ui.button(crate::i18n::t("Standard")).clicked() {
                        *spec = Spec::default();
                    }
                    if ui
                        .button(crate::i18n::t("Gaußsche Zahlenebene"))
                        .on_hover_text(
                            crate::i18n::t("Re/Im-Ebene: x und y von −5 bis 5, Achsen im Nullpunkt, quadratisch, y-Achse mit j"),
                        )
                        .clicked()
                    {
                        *spec = Spec::gauss_plane();
                    }
                });
                // Empty Bode plots: logarithmic frequency axis, straight lines to draw into.
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::t("Bode-Diagramm"));
                    if ui
                        .selectable_label(spec.bode == 1, crate::i18n::t("Betrag (dB)"))
                        .clicked()
                    {
                        *spec = Spec::bode_magnitude();
                    }
                    if ui
                        .selectable_label(spec.bode == 2, crate::i18n::t("Phase (°)"))
                        .clicked()
                    {
                        *spec = Spec::bode_phase();
                    }
                });
                if spec.kind == 0 {
                    ui.checkbox(
                        &mut spec.y_imag,
                        crate::i18n::t("y-Achse mit j (j, 2j, …) statt Zahlen"),
                    );
                }
            }
            let signals = spec.signals.is_some();
            let axes: &mut [(&str, bool)] = &mut [("x", true), ("y", true), ("z", spec.kind == 1)];
            for (name, show) in axes.iter_mut() {
                if !*show {
                    continue;
                }
                let (axis, log) = match *name {
                    "x" => (&mut spec.x, Some(&mut spec.x_log)),
                    "y" => (&mut spec.y, Some(&mut spec.y_log)),
                    _ => (&mut spec.z, None),
                };
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::trs(format!("{name}-Achse")));
                    ui.add(
                        egui::DragValue::new(&mut axis.min)
                            .speed(0.1)
                            .prefix(crate::i18n::t("von ")),
                    );
                    ui.add(
                        egui::DragValue::new(&mut axis.max)
                            .speed(0.1)
                            .prefix(crate::i18n::t("bis ")),
                    );
                    ui.add(
                        egui::DragValue::new(&mut axis.step)
                            .speed(0.05)
                            .range(0.0001..=1.0e9)
                            .prefix(crate::i18n::t("Schritt ")),
                    );
                    if !signals && let Some(log) = log {
                        ui.checkbox(log, crate::i18n::t("log"));
                    }
                });
            }
            ui.horizontal(|ui| {
                ui.label(crate::i18n::t("Gitter"));
                for (v, label) in [(0, "Kein"), (1, "Grob"), (2, "Fein"), (3, "Nur Achsen")] {
                    if !signals || v != 3 {
                        ui.selectable_value(&mut spec.grid, v, crate::i18n::tx(label));
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label(crate::i18n::t("Ziffernhöhe"));
                ui.add(egui::DragValue::new(&mut spec.label_size).range(5.0..=30.0));
            });
            if spec.kind == 1 {
                ui.checkbox(&mut spec.help_grid, crate::i18n::t("Hilfsgitter"));
            }
            // White background is the default; without it the page template shows through.
            let mut white = !spec.transparent;
            if ui
                .checkbox(&mut white, crate::i18n::t("Weisser Hintergrund"))
                .changed()
            {
                spec.transparent = !white;
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui
                    .add(
                        egui::Button::new(
                            egui::RichText::new(crate::i18n::t(if dialog.id.is_some() {
                                "Übernehmen"
                            } else {
                                "Einfügen"
                            }))
                            .color(th.onacc),
                        )
                        .fill(th.acc),
                    )
                    .clicked()
                {
                    accept = true;
                }
                if ui.button(crate::i18n::t("Abbrechen")).clicked() {
                    close = true;
                }
            });
        });
        if modal.should_close() {
            close = true;
        }
        if accept {
            if dialog.spec.signals.is_some() && !dialog.spec.accepts_signals() {
                self.pending_toast = Some("Die Achsengrenzen müssen aufsteigend sein.".into());
                return;
            }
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

    /// Floating bar at the top center (Android `DiagramBar`).
    fn diagram_bar_ui(&mut self, ui: &Ui, th: &Theme) {
        let Some(rect) = self.canvas_rect else {
            return;
        };
        let Some(dg) = self.active_diagram() else {
            return;
        };
        if !self.diagram_bar_visible() {
            return;
        }
        let open = self.diagram.bar_open;
        let many = self.diagrams().len() > 1;
        let mode = self.diagram.mode;
        let live = self.diagram.live.clone();
        let items: Vec<(&'static str, &'static str, bool, &'static str)> = if open {
            let mut v = vec![
                ("mi_Tune", "Achsen", true, ""),
                ("mi_OpenWith", "Verschieben", true, ""),
                ("mi_AutoFixHigh", "Glätten", true, ""),
                ("mi_Gesture", "Ziehen", true, ""),
                ("mi_MyLocation", "Werte", true, ""),
                ("mi_DeleteOutline", "Löschen", true, ""),
            ];
            if many {
                v.push(("mi_ArrowForward", "Nächstes", true, ""));
            }
            v.push(("mi_ExpandLess", "Zuklappen", true, ""));
            v
        } else {
            vec![("mi_ShowChart", "Diagramm", true, "")]
        };
        let mut pressed: Option<&'static str> = None;
        Area::new(ui.scope_id().with(("diagram_bar", &self.file.meta.id)))
            .order(Order::Foreground)
            .pivot(Align2::CENTER_TOP)
            .fixed_pos(egui::pos2(rect.center().x, rect.top() + 8.0))
            .show(ui.ctx(), |ui| {
                Frame::new()
                    .fill(th.surface.gamma_multiply(0.62))
                    .stroke(Stroke::new(1.0, th.line))
                    .corner_radius(CornerRadius::same(24))
                    .inner_margin(Margin::symmetric(8, 4))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        ui.horizontal(|ui| {
                            if let Some(text) = &live {
                                ui.label(
                                    egui::RichText::new(text.as_str())
                                        .font(font(14.0, W::Semi))
                                        .color(th.acc),
                                );
                            }
                            for (icon, label, enabled, hint) in &items {
                                let on = (*label == "Ziehen" && mode == Mode::Curve)
                                    || (*label == "Werte" && mode == Mode::Read);
                                let (r, resp) = ui.allocate_exact_size(
                                    vec2(60.0, 46.0),
                                    if *enabled {
                                        Sense::click()
                                    } else {
                                        Sense::hover()
                                    },
                                );
                                let col = if on {
                                    th.acc
                                } else if *enabled {
                                    th.ink
                                } else {
                                    th.ink.gamma_multiply(0.35)
                                };
                                if on {
                                    ui.painter().rect_filled(
                                        r,
                                        CornerRadius::same(12),
                                        th.acc.gamma_multiply(0.16),
                                    );
                                } else if *enabled && resp.hovered() {
                                    ui.painter()
                                        .rect_filled(r, CornerRadius::same(12), th.hover());
                                }
                                self.text_icons.paint(
                                    ui.painter(),
                                    r.center_top() + vec2(0.0, 15.0),
                                    22.0,
                                    icon,
                                    col,
                                );
                                ui.painter().text(
                                    r.center_bottom() - vec2(0.0, 8.0),
                                    Align2::CENTER_CENTER,
                                    crate::i18n::tx(label),
                                    font(11.0, W::Medium),
                                    col,
                                );
                                if !hint.is_empty() {
                                    resp.clone().on_hover_text(crate::i18n::tx(hint));
                                }
                                if *enabled && resp.clicked() {
                                    pressed = Some(label);
                                }
                            }
                        });
                    });
            });
        if let Some(name) = pressed {
            self.diagram_action(name, &dg);
        }
    }

    /// One button of the diagram bar or the selection bar (same names).
    pub(super) fn diagram_action(&mut self, name: &str, dg: &Diagram) {
        match name {
            "Diagramm" => self.diagram.bar_open = true,
            "Zuklappen" => self.diagram.bar_open = false,
            "Achsen" if dg.s.contains_key("signals") => self.edit_signal_axes(dg),
            "Achsen" => {
                self.diagram.dialog = Some(Dialog {
                    id: Some(dg.id.clone()),
                    spec: Geo::from_element(dg).spec,
                });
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
