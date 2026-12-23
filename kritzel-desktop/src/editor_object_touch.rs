//! Finger on an object: select, move a preview, hold for the context menu.
use super::*;
use kritzel_core::{
    model::Shape as DocShape,
    object_touch::{
        GestureState, ImageGrip, ObjectTouch, ShapeGrip, ShapePinch, image_grips, shape_grips,
    },
    selection::{self, Command, Transform},
};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PinchTarget {
    Page,
    Selection,
}

pub(super) struct TouchDraft {
    gesture: ObjectTouch,
    id: Option<String>,
    drag_ids: Vec<String>,
    locked: bool,
    screen: Pos2,
    start: Vec2,
    previous: Vec<String>,
    targets: HashSet<String>,
    pub delta: Option<Vec2>,
    /// Probably the resting hand: no context menu by holding.
    pub palm: bool,
    /// Finger on something not yet selected: tapping selects it, swiping pans the sheet
    /// (user request, 2026-11-09). Only a selection follows the finger.
    pub pan_on_drag: bool,
}

pub(super) struct SelectionDrag {
    pub source: Source,
    start: Vec2,
    delta: Vec2,
    targets: HashSet<String>,
}

impl SelectionDrag {
    pub(super) fn moved(&mut self, x: f32, y: f32) {
        self.delta = vec2(x, y) - self.start;
    }
}

/// Handle on a single image (as with shapes), with a preview until release.
pub(super) struct ImageTouch {
    base: kritzel_core::model::Image,
    pub preview: kritzel_core::model::Image,
    grip: ImageGrip,
    start: [f64; 2],
    source: Source,
}

pub(super) struct ShapeTouch {
    base: DocShape,
    pub preview: DocShape,
    mode: ShapeTouchMode,
}

enum ShapeTouchMode {
    Grip {
        source: Source,
        grip: ShapeGrip,
        start: [f64; 2],
        min_size: f64,
    },
    Pinch(ShapePinch),
}

impl TouchDraft {
    pub(super) fn moves(&self, id: &str) -> bool {
        self.targets.contains(id)
    }
}

/// Smallest size on the screen (points) of the area where a small shape can be grabbed: tiny components stay easy to
/// select and drag (user request, 2026-12-10).
pub(super) const MIN_TARGET: f64 = 28.0;

impl Editor {
    pub(super) fn start_selection_drag(
        &mut self,
        source: Source,
        x: f32,
        y: f32,
        zoom: f32,
    ) -> bool {
        if let [id] = self.sel.as_slice()
            && self.editing_domain(id)
        {
            return false;
        }
        // Only the border moves a selected plot. Its interior remains writable and its signals have their own grips.
        if self.chart_selection() {
            let Some((d, _)) = self.selected_coordinate_system() else {
                return false;
            };
            let pad = 7. / f64::from(zoom);
            if f64::from(x) > d.x + pad
                && f64::from(x) < d.x + d.w - pad
                && f64::from(y) > d.y + pad
                && f64::from(y) < d.y + d.h - pad
            {
                return false;
            }
        }
        if !self.sel_bounds().is_some_and(|bounds| {
            bounds
                .expanded(8.0 / zoom as f64)
                .contains(x as f64, y as f64)
        }) {
            return false;
        }
        self.begin_selection_move(source, x, y)
    }

    /// Moves the selection with the pointer from (x, y) on, wherever it was pressed: the move handle of a coordinate
    /// system (`chart_grips`) starts here after selecting the chart.
    pub(super) fn begin_selection_move(&mut self, source: Source, x: f32, y: f32) -> bool {
        let targets = self.sel_targets();
        if targets.is_empty() {
            return false;
        }
        self.begin_move_snap(&targets);
        self.drag_sel = Some(SelectionDrag {
            source,
            start: vec2(x, y),
            delta: Vec2::ZERO,
            targets,
        });
        true
    }

    /// Scene for aligning the moved selection with other objects, computed once on grab.
    fn begin_move_snap(&mut self, targets: &HashSet<String>) {
        let ids: Vec<String> = targets.iter().cloned().collect();
        self.move_locked_axis = self
            .schematic_mode
            .then(|| kritzel_core::schematic::slide_axis(self.elements(), targets))
            .flatten();
        self.live_wires = self
            .schematic_mode
            .then(|| kritzel_core::schematic::LiveWires::new(self.elements(), targets))
            .flatten()
            .map(|live| (live, HashSet::new(), Vec::new()));
        // Wires that come along must not hold the component where it was.
        let attached = if self.schematic_mode {
            kritzel_core::schematic::attached_wires(self.elements(), targets)
        } else {
            Default::default()
        };
        self.move_scene = (self.snap_enabled || self.schematic_mode).then(|| {
            let scene = if attached.is_empty() {
                kritzel_core::snap::Scene::for_move(self.elements(), &ids)
            } else {
                let others: Vec<Element> = self
                    .elements()
                    .iter()
                    .filter(|e| e.id().is_none_or(|id| !attached.contains(id)))
                    .cloned()
                    .collect();
                kritzel_core::snap::Scene::for_move(&others, &ids)
            };
            self.with_snap_grid(scene)
        });
        self.snap_hint = None;
    }

    /// Align the move to edges, centers and connection points of other objects; remembers the hint for display.
    fn snap_move_delta(&mut self, delta: Vec2) -> Vec2 {
        let snapped = self.snapped_delta(delta);
        let delta = match self.move_locked_axis {
            Some(0) => vec2(0.0, snapped.y),
            Some(_) => vec2(snapped.x, 0.0),
            None => snapped,
        };
        if let Some((live, hidden, drawn)) = &mut self.live_wires {
            (*hidden, *drawn) = live.preview(delta.x as f64, delta.y as f64);
        }
        delta
    }

    fn snapped_delta(&mut self, delta: Vec2) -> Vec2 {
        self.snap_hint = None;
        let radius = self.snap_radius_at(12.0);
        let Some(scene) = &self.move_scene else {
            return delta;
        };
        match scene.snap_move((delta.x as f64, delta.y as f64), radius) {
            Some(((dx, dy), hint)) => {
                self.snap_hint = Some(hint);
                vec2(dx as f32, dy as f32)
            }
            None => delta,
        }
    }

    fn end_move_snap(&mut self) {
        self.move_locked_axis = None;
        self.live_wires = None;
        self.move_scene = None;
        self.snap_hint = None;
    }

    pub(super) fn move_selection_drag(&mut self, x: f32, y: f32) {
        let Some(mut drag) = self.drag_sel.take() else {
            return;
        };
        drag.moved(x, y);
        drag.delta = self.snap_move_delta(drag.delta);
        self.drag_sel = Some(drag);
    }

    pub(super) fn finish_selection_drag(&mut self, x: f32, y: f32) {
        if let Some(mut drag) = self.drag_sel.take() {
            drag.moved(x, y);
            drag.delta = self.snap_move_delta(drag.delta);
            self.end_move_snap();
            // Pen taps a selected table without moving it: edit the cell.
            let tap = drag.delta.length() * self.zoom < 4.0;
            if tap
                && let [id] = self.sel.as_slice()
                && let Some((mid, info)) = self.media_clip_at(x as f64, y as f64)
                && mid == *id
            {
                self.media.pending_media_play = Some(info);
                return;
            }
            if tap
                && let [id] = self.sel.as_slice()
                && self.table_at(x as f64, y as f64).as_ref() == Some(id)
            {
                let id = id.clone();
                let cell = self.table_cell_at(&id, x as f64, y as f64);
                if let Err(error) = self.begin_inline_table(&id, cell) {
                    self.pending_toast = Some(error);
                }
                return;
            }
            if tap
                && let [id] = self.sel.as_slice()
                && self.note_card_at(id, x as f64, y as f64)
            {
                let id = id.clone();
                if let Err(error) = self.edit_note_card(&id) {
                    self.pending_toast = Some(error);
                }
                return;
            }
            self.apply_selection_delta(drag.delta);
        }
    }

    pub(super) fn selection_drag_delta(&self) -> Option<Vec2> {
        self.drag_sel
            .as_ref()
            .map(|drag| drag.delta)
            .or_else(|| self.object_touch.as_ref().and_then(|touch| touch.delta))
    }

    pub(super) fn selection_drag_moves(&self, id: &str) -> bool {
        if let Some(drag) = &self.drag_sel {
            drag.targets.contains(id)
        } else {
            self.object_touch
                .as_ref()
                .is_some_and(|touch| touch.moves(id))
        }
    }

    fn apply_selection_delta(&mut self, delta: Vec2) {
        if delta != Vec2::ZERO {
            self.apply_touch_command(Command::Transform {
                transform: Transform {
                    dx: delta.x as f64,
                    dy: delta.y as f64,
                    ..Default::default()
                },
            });
        }
    }

    pub(super) fn selected_touch_shape(&self) -> Option<&DocShape> {
        let [id] = self.sel.as_slice() else {
            return None;
        };
        self.elements().iter().find_map(|element| match element {
            Element::Shape(shape) if &shape.id == id && !element.locked() => Some(shape),
            _ => None,
        })
    }

    fn grip_at(shape: &DocShape, point: [f64; 2], radius: f64) -> Option<ShapeGrip> {
        let distance =
            |grip: &ShapeGrip| (grip.point[0] - point[0]).hypot(grip.point[1] - point[1]);
        let grips = shape_grips(shape);
        // A small shape: the handles must not cover its body. From inside the frame only the area near a handle
        // resizes, the rest moves the shape; from outside the full reach stays, so the handles remain easy to hit.
        let (mut l, mut t, mut r, mut b) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for g in &grips {
            (l, t, r, b) = (
                l.min(g.point[0]),
                t.min(g.point[1]),
                r.max(g.point[0]),
                b.max(g.point[1]),
            );
        }
        let inside = point[0] >= l && point[0] <= r && point[1] >= t && point[1] <= b;
        let radius = if inside {
            radius.min(0.3 * (r - l).hypot(b - t))
        } else {
            radius
        };
        grips
            .into_iter()
            .filter(|grip| distance(grip) <= radius)
            .min_by(|a, b| distance(a).total_cmp(&distance(b)))
    }

    pub(super) fn start_shape_grip(&mut self, source: Source, x: f32, y: f32, zoom: f32) -> bool {
        let (point, zoom) = ([x as f64, y as f64], zoom as f64);
        let radius = if source == Source::Touch { 17.0 } else { 12.0 } / zoom;
        let Some(shape) = self.selected_touch_shape() else {
            return false;
        };
        let Some(grip) = Self::grip_at(shape, point, radius) else {
            return false;
        };
        self.shape_scene = self
            .snap_enabled
            .then(|| self.with_snap_grid(kritzel_core::snap::Scene::new(self.elements())));
        let shape = self.selected_touch_shape().expect("Form").clone();
        self.shape_touch = Some(ShapeTouch {
            base: shape.clone(),
            preview: shape.clone(),
            mode: ShapeTouchMode::Grip {
                source,
                grip,
                start: point,
                min_size: 8.0 / zoom,
            },
        });
        self.sel_bar = None;
        true
    }

    /// The one selected, unlocked image.
    pub(super) fn selected_touch_image(&self) -> Option<&kritzel_core::model::Image> {
        let [id] = self.sel.as_slice() else {
            return None;
        };
        self.elements().iter().find_map(|element| match element {
            Element::Image(image) if &image.id == id && !element.locked() => Some(image),
            _ => None,
        })
    }

    pub(super) fn image_grip_at(&self, x: f64, y: f64, radius: f64) -> Option<ImageGrip> {
        let image = self.selected_touch_image()?;
        let distance = |g: &ImageGrip| (g.point[0] - x).hypot(g.point[1] - y);
        image_grips(image)
            .into_iter()
            .filter(|g| distance(g) <= radius)
            .min_by(|a, b| distance(a).total_cmp(&distance(b)))
    }

    pub(super) fn start_image_grip(&mut self, source: Source, x: f32, y: f32, zoom: f32) -> bool {
        if self.drawing() {
            return false;
        }
        let radius = if source == Source::Touch { 17.0 } else { 12.0 } / zoom as f64;
        let Some(grip) = self.image_grip_at(x as f64, y as f64, radius) else {
            return false;
        };
        let Some(image) = self.selected_touch_image().cloned() else {
            return false;
        };
        self.image_touch = Some(ImageTouch {
            preview: image.clone(),
            base: image,
            grip,
            start: [x as f64, y as f64],
            source,
        });
        self.sel_bar = None;
        self.pointer.hold = None;
        true
    }

    pub(super) fn move_image_grip(&mut self, source: Source, x: f32, y: f32) -> bool {
        let min = 8.0 / self.zoom.max(0.01) as f64;
        let Some(touch) = &mut self.image_touch else {
            return false;
        };
        if source == touch.source {
            let dx = x as f64 - touch.start[0];
            let dy = y as f64 - touch.start[1];
            if dx.hypot(dy) < min / 4.0 {
                touch.preview.clone_from(&touch.base);
            } else if let Some(preview) = touch.grip.resize(
                &touch.base,
                [touch.grip.point[0] + dx, touch.grip.point[1] + dy],
                min,
            ) {
                touch.preview = preview;
            }
        }
        true
    }

    pub(super) fn finish_image_grip(&mut self, source: Source, x: f32, y: f32) -> bool {
        if self
            .image_touch
            .as_ref()
            .is_some_and(|touch| touch.source != source)
        {
            return self.image_touch.is_some();
        }
        if !self.move_image_grip(source, x, y) {
            return false;
        }
        let touch = self.image_touch.take().expect("Bildgriff läuft");
        if touch.preview != touch.base
            && let Some(index) = self
                .elements()
                .iter()
                .position(|e| matches!(e, Element::Image(image) if image.id == touch.preview.id))
        {
            self.snapshot();
            self.elements_mut()[index] = Element::Image(touch.preview);
            self.selection_scene = None;
            self.invalidate_shapes();
        }
        true
    }

    pub(super) fn grip_source(&self) -> Option<Source> {
        if let Some(src) = self.signal_owner() {
            return Some(src);
        }
        if let Some(touch) = &self.image_touch {
            return Some(touch.source);
        }
        match self.shape_touch.as_ref()?.mode {
            ShapeTouchMode::Grip { source, .. } => Some(source),
            ShapeTouchMode::Pinch(_) => None,
        }
    }

    pub(super) fn grip_cursor(&self, x: f32, y: f32, zoom: f32) -> Option<egui::CursorIcon> {
        if let Some(cursor) = self.signal_cursor(x, y, zoom) {
            return Some(cursor);
        }
        let grip = if let Some(ShapeTouch {
            mode: ShapeTouchMode::Grip { grip, .. },
            ..
        }) = self.shape_touch
        {
            grip
        } else {
            Self::grip_at(
                self.selected_touch_shape()?,
                [x as f64, y as f64],
                12.0 / zoom as f64,
            )?
        };
        let [dx, dy] = grip.direction();
        Some(if dy.abs() < dx.abs() * 0.414 {
            egui::CursorIcon::ResizeHorizontal
        } else if dx.abs() < dy.abs() * 0.414 {
            egui::CursorIcon::ResizeVertical
        } else if dx * dy > 0.0 {
            egui::CursorIcon::ResizeNwSe
        } else {
            egui::CursorIcon::ResizeNeSw
        })
    }

    pub(super) fn start_object_touch(
        &mut self,
        source: Source,
        pos: Pos2,
        x: f32,
        y: f32,
        zoom: f32,
        now: u64,
    ) -> bool {
        let id = self
            .chart_pick(
                [x.into(), y.into()],
                if source == Source::Touch { 18. } else { 10. },
            )
            .or_else(|| {
                self.query_scene()
                    .touch_object_for_context_min(
                        x as f64,
                        y as f64,
                        8.0 / zoom as f64,
                        MIN_TARGET / zoom as f64,
                    )
                    .map(str::to_owned)
            });
        let locked = id.as_deref().is_some_and(|id| {
            self.elements()
                .iter()
                .any(|e| e.id() == Some(id) && e.locked())
        });
        // Inside the selection frame the whole selection drags, even if it is only a thin stroke and the
        // finger or mouse lands next to it (user finding, 2026-11-09: a stroke could not be dragged this way).
        let within_group = (!self.chart_selection() || id.is_some())
            && !self.sel.is_empty()
            && self.sel_bounds().is_some_and(|bounds| {
                bounds
                    .expanded(8.0 / zoom as f64)
                    .contains(x as f64, y as f64)
            });
        // A press on a curve that is not the selected one drags its whole coordinate system, never the curve (user
        // feedback 2026-12-18); a tap still picks the curve (`chart_pick`).
        let chart_drag = id
            .clone()
            .filter(|id| !self.sel.contains(id) || self.is_chart_area(id))
            .and_then(|id| self.owning_chart(&id).filter(|chart| *chart != id));
        let on_group = (within_group
            && chart_drag.is_none()
            && id.as_ref().is_none_or(|id| self.sel.contains(id)))
            || chart_drag
                .as_ref()
                .is_some_and(|chart| self.sel.as_slice() == [chart.clone()]);
        if id.is_none() && !on_group {
            return false;
        }
        // Finger (user request, 2026-11-09): swiping in the selection moves it, swiping on something not yet
        // selected pans the sheet; tapping selects it.
        let pan_on_drag =
            source == Source::Touch && (!on_group || !self.explicit_pinch_selection());
        let drag_ids = if locked {
            vec![]
        } else if on_group {
            self.sel.clone()
        } else if let Some(chart) = &chart_drag {
            vec![chart.clone()]
        } else {
            id.clone().into_iter().collect()
        };
        self.object_touch = Some(TouchDraft {
            gesture: ObjectTouch::new(now, pos.x as f64, pos.y as f64),
            id,
            drag_ids,
            locked,
            screen: pos,
            start: vec2(x, y),
            previous: self.sel.clone(),
            targets: HashSet::new(),
            delta: None,
            palm: false,
            pan_on_drag,
        });
        true
    }

    pub(super) fn move_object_touch(&mut self, source: Source, pos: Pos2, x: f32, y: f32) -> bool {
        let snap_radius = self.snap_radius_at(16.0);
        let angle_magnet = self.snap_angle_on();
        if let Some(touch) = &mut self.shape_touch
            && let ShapeTouchMode::Grip {
                grip,
                start,
                min_size,
                source: owner,
            } = touch.mode
        {
            if source != owner {
                return true;
            }
            let delta = [x as f64 - start[0], y as f64 - start[1]];
            if let Some(mut preview) = grip.resize(&touch.base, delta, min_size) {
                // Line ends snap to other lines (ends, body, 90°), as in the legacy Android app.
                self.snap_hint = None;
                if let (Some(index), Some(scene)) = (grip.endpoint_index(), &self.shape_scene)
                    && matches!(preview.k.as_str(), "LINE" | "ARROW" | "DOUBLE_ARROW")
                    && let Ok((out, hint)) = scene.refine_hint(
                        &preview.k,
                        &preview.p,
                        snap_radius,
                        Some(&preview.id),
                        index,
                        false,
                    )
                {
                    preview.p = out;
                    self.snap_hint = (hint != Default::default()).then_some(hint);
                }
                // A leg of an angle snaps its value (right angles, steps of 15°, whole degrees) with the magnet on.
                if let Some(index @ (0 | 2)) = grip.endpoint_index()
                    && preview.k == kritzel_core::angle_shape::KIND
                    && angle_magnet
                {
                    kritzel_core::angle_shape::snap_leg(&mut preview, index);
                }
                // Frame handles (rectangle, triangle, diamond, star, ellipse): a corner or side snaps to edges and
                // corners of other shapes.
                if grip.endpoint_index().is_none()
                    && let Some(scene) = &self.shape_scene
                    && let Some((snapped, hint)) =
                        scene.refine_frame_grip(&touch.base, grip, delta, snap_radius, min_size)
                {
                    preview = snapped;
                    self.snap_hint = Some(hint);
                }
                touch.preview = preview;
            }
            return true;
        }
        if !matches!(source, Source::Touch | Source::Maus) {
            return false;
        }
        let Some(mut draft) = self.object_touch.take() else {
            return false;
        };
        let dragging = draft.gesture.moved(pos.x as f64, pos.y as f64) == GestureState::Drag;
        if dragging && draft.pan_on_drag && source == Source::Touch {
            // From here on like swiping on empty space: the sheet follows the finger from the touch-down point.
            self.pan_from = Some(draft.screen);
            self.pan_touch = true;
            return false;
        }
        if dragging && !draft.drag_ids.is_empty() {
            if draft.delta.is_none() {
                self.sel.clone_from(&draft.drag_ids);
                self.grow_selection();
                self.sel_bar = None;
                draft.targets = self.sel_targets();
                self.begin_move_snap(&draft.targets);
            }
            draft.delta = Some(self.snap_move_delta(vec2(x, y) - draft.start));
        }
        self.object_touch = Some(draft);
        true
    }

    pub(super) fn finish_object_touch(
        &mut self,
        source: Source,
        pos: Pos2,
        x: f32,
        y: f32,
    ) -> bool {
        if self.grip_source().is_some_and(|owner| source != owner) {
            return true;
        }
        if !self.move_object_touch(source, pos, x, y) {
            return false;
        }
        if let Some(touch) = self.shape_touch.take() {
            self.commit_shape_touch(touch);
            return true;
        }
        let draft = self.object_touch.take().expect("Objektgeste wurde bewegt");
        self.end_move_snap();
        if let Some(delta) = draft.delta
            && delta != Vec2::ZERO
        {
            self.apply_selection_delta(delta);
        } else if self.open_tick_edit(x as f64, y as f64) {
            // A tapped number of the selected coordinate system became a field there.
        } else if let Some(id) = draft.id.clone().filter(|_| !draft.locked) {
            if draft.previous == [id.clone()]
                && let Some((mid, info)) = self.media_clip_at(x as f64, y as f64)
                && mid == id
            {
                self.media.pending_media_play = Some(info);
                return true;
            }
            // Tapping an already selected table: write directly into the tapped cell.
            if draft.previous == [id.clone()]
                && self.table_at(x as f64, y as f64).as_ref() == Some(&id)
            {
                let cell = self.table_cell_at(&id, x as f64, y as f64);
                if let Err(error) = self.begin_inline_table(&id, cell) {
                    self.pending_toast = Some(error);
                }
                return true;
            }
            if draft.previous == [id.clone()] && self.note_card_at(&id, x as f64, y as f64) {
                if let Err(error) = self.edit_note_card(&id) {
                    self.pending_toast = Some(error);
                }
                return true;
            }
            self.sel = self.click_selection(&id, draft.previous);
            self.pinch_selection.clone_from(&self.sel);
            self.sel_bar = None;
        } else {
            // Locked object or empty space: selection gone, insertion caret at this position.
            self.sel.clear();
            self.sel_bar = None;
            self.set_caret(x as f64, y as f64);
        }
        true
    }

    fn commit_shape_touch(&mut self, touch: ShapeTouch) {
        let Some(index) = self.elements().iter().position(|element| {
            !element.locked()
                && matches!(element, Element::Shape(shape) if shape.id == touch.preview.id && *shape != touch.preview)
        }) else { return };
        self.snapshot();
        self.elements_mut()[index] = Element::Shape(touch.preview);
        self.invalidate_shapes();
    }

    /// Selects what the user just inserted (paste, image, table, PDF pages, chart) as if it had been tapped: a
    /// finger drags it right away and a pinch scales it, without deselecting and selecting it again first
    /// (user finding 2026-11-30: a pasted picture only followed the pen until then).
    pub(super) fn select_inserted(&mut self, ids: Vec<String>) {
        self.sel = ids;
        self.grow_selection();
        self.pinch_selection.clone_from(&self.sel);
    }

    pub(super) fn explicit_pinch_selection(&self) -> bool {
        !self.sel.is_empty() && self.sel == self.pinch_selection
    }

    /// The gesture keeps its initial assignment until the last lift-off.
    pub(super) fn route_pinch(
        &mut self,
        ui: &Ui,
        rect: Rect,
        pen: &PenFrame,
        allow: bool,
        multi: Option<egui::MultiTouchInfo>,
    ) -> Option<PinchTarget> {
        if multi.is_none() && self.pinch_target.is_none() {
            return None;
        }
        let (any, cancelled) = ui.input(|input| {
            (
                input.any_touches(),
                !input.focused
                    || input.events.iter().any(|event| {
                        matches!(
                            event,
                            egui::Event::Touch {
                                phase: egui::TouchPhase::Cancel,
                                ..
                            }
                        )
                    }),
            )
        });
        let allow = allow
            && ui.is_enabled()
            && !self.input_blocked
            && !self.read_only
            && !cancelled
            && self.live.is_none()
            && self.drag_sel.is_none()
            && self.lasso.is_none()
            && !self.erasing
            && self.shape_draft.is_none()
            && self.ruler_drag.is_none()
            && self.text_edit.is_none()
            && !self.study.covering
            && !self.study.state.active
            && self.pen_hover.is_none()
            && !Self::stylus_touch_active(ui, pen);
        if let Some(target) = self.pinch_target {
            self.pinch_target = any.then_some(target);
            if target == PinchTarget::Page {
                return Some(target);
            }
            if !allow || multi.is_some_and(|m| m.num_touches != 2) {
                self.shape_touch = None;
                self.pointer.pinch = None;
            } else if let Some(multi) = multi {
                let center = self.view(rect).to_page(multi.center_pos);
                if let Some(pinch) = &mut self.pointer.pinch
                    && let Some(tf) = pinch.gesture.update(
                        [center.0 as f64, center.1 as f64],
                        multi.zoom_delta as f64,
                        multi.rotation_delta as f64,
                    )
                {
                    pinch.tf = tf;
                }
                if let Some(touch) = &mut self.shape_touch
                    && let ShapeTouchMode::Pinch(gesture) = &mut touch.mode
                    && let Some(preview) = gesture.preview(
                        &touch.base,
                        [center.0 as f64, center.1 as f64],
                        multi.zoom_delta as f64,
                        multi.rotation_delta as f64,
                    )
                {
                    touch.preview = preview;
                }
            } else if let Some(touch) = self.shape_touch.take() {
                self.commit_shape_touch(touch);
            } else if let Some(pinch) = self.pointer.pinch.take() {
                self.apply_touch_command(Command::Transform {
                    transform: pinch.tf,
                });
                self.selection_scene = None;
            }
            return Some(target);
        }
        let multi = multi?;
        if self.live.is_some() || self.lasso.is_some() || self.erasing || self.drag_sel.is_some() {
            return None;
        }
        if self
            .grip_source()
            .is_some_and(|owner| owner != Source::Touch)
        {
            return Some(PinchTarget::Selection);
        }
        let mut target = PinchTarget::Page;
        if allow
            && multi.num_touches == 2
            && rect.contains(multi.center_pos)
            && self.explicit_pinch_selection()
            && self.pan_from.is_none()
            && self
                .object_touch
                .as_ref()
                .is_none_or(|touch| !touch.pan_on_drag)
        {
            let center = self.view(rect).to_page(multi.center_pos);
            let center = [center.0 as f64, center.1 as f64];
            if let Some(shape) = self.pinch_shape(center) {
                self.cancel_object_touch();
                self.shape_touch = Some(ShapeTouch {
                    preview: shape.clone(),
                    base: shape,
                    mode: ShapeTouchMode::Pinch(ShapePinch::new(center)),
                });
                target = PinchTarget::Selection;
            } else if let Some(pinch) = self.selection_pinch_start(center) {
                self.cancel_object_touch();
                self.pointer.pinch = Some(pinch);
                target = PinchTarget::Selection;
            }
        }
        if target == PinchTarget::Page {
            // The editor keeps open context menus until the user closes them.
            if self.object_touch.is_some() || self.grip_source() == Some(Source::Touch) {
                self.cancel_object_touch();
            }
        } else {
            self.sel_bar = None;
        }
        self.pointer.hold = None;
        self.pointer.scale = None;
        self.pointer.rotate = None;
        self.pointer.part_button = None;
        self.hand_tap = None;
        self.pan_from = None;
        self.fling = None;
        self.stop_wheel_motion();
        self.fling_tracker.clear();
        self.pinch_target = Some(target);
        Some(target)
    }

    /// Two fingers on a selection of images, strokes, text or several objects. A move already running
    /// with the first finger is taken over, so that nothing jumps back.
    fn selection_pinch_start(&mut self, [x, y]: [f64; 2]) -> Option<super::pointer::SelPinch> {
        let bounds = self.sel_bounds()?;
        let delta = self
            .object_touch
            .as_ref()
            .and_then(|touch| touch.delta)
            .unwrap_or_default();
        let reach = 24.0 / self.zoom.max(0.01) as f64;
        if !bounds
            .expanded(reach)
            .contains(x - delta.x as f64, y - delta.y as f64)
        {
            return None;
        }
        let targets = self.sel_targets();
        if targets.is_empty() {
            return None;
        }
        let start = [x - delta.x as f64, y - delta.y as f64];
        let base = selection::own_rotation(self.elements(), &targets).unwrap_or(0.0);
        let mut gesture = kritzel_core::object_touch::SelectionPinch::with_base(start, base);
        let tf = gesture.update([x, y], 1.0, 0.0)?;
        Some(super::pointer::SelPinch {
            gesture,
            tf,
            targets,
        })
    }

    fn pinch_shape(&self, [x, y]: [f64; 2]) -> Option<DocShape> {
        let shape = self.selected_touch_shape()?;
        let delta = self
            .object_touch
            .as_ref()
            .and_then(|touch| touch.delta)
            .unwrap_or_default();
        let element = Element::Shape(shape.clone());
        let reach = 24.0 / self.zoom.max(0.01) as f64;
        if !selection::bounds(&element)?
            .expanded(reach)
            .contains(x - delta.x as f64, y - delta.y as f64)
        {
            return None;
        }
        let Element::Shape(shape) = selection::transform(
            &element,
            Transform {
                dx: delta.x as f64,
                dy: delta.y as f64,
                ..Default::default()
            },
        )
        .ok()?
        else {
            return None;
        };
        Some(shape)
    }

    pub(super) fn apply_touch_command(&mut self, command: Command) {
        let mark = self.undo.len();
        match selection::apply(self.elements(), &self.sel, &command) {
            Ok(mut elements) if elements != self.elements() => {
                self.follow_wires(&mut elements);
                self.snapshot();
                *self.elements_mut() = elements;
                self.invalidate_shapes();
            }
            Ok(_) => {}
            Err(error) => {
                self.pending_toast = Some(error);
                return;
            }
        }
        // Selected tape moves, scales and takes the color with the ink.
        self.covers_follow(&command, mark);
    }

    pub(super) fn tick_object_touch(&mut self, ctx: &egui::Context, now: u64) {
        let Some(draft) = &mut self.object_touch else {
            return;
        };
        if draft.id.is_none() || draft.palm {
            return;
        }
        if draft.gesture.tick(now) {
            let draft = self
                .object_touch
                .take()
                .expect("Objektgeste wurde gehalten");
            if draft.locked {
                self.sel.clear();
                self.sel_bar = None;
                self.object_context_locked = draft.id;
                self.object_context = Some(draft.screen);
            } else if draft.id.is_some() {
                self.sel = draft.drag_ids;
                self.grow_selection();
                self.object_context = Some(draft.screen);
            }
        } else if let Some(deadline) = draft.gesture.deadline() {
            ctx.request_repaint_after(std::time::Duration::from_millis(
                deadline.saturating_sub(now),
            ));
        }
    }

    pub(super) fn cancel_object_touch(&mut self) {
        self.shape_touch = None;
        self.image_touch = None;
        self.live_wires = None;
        if let Some(draft) = self.object_touch.take()
            && draft.delta.is_some()
        {
            self.sel = draft.previous;
        }
        self.object_context = None;
        self.object_context_locked = None;
    }

    pub(super) fn object_context_ui(&mut self, ui: &Ui, th: &Theme) {
        let Some(pos) = self.object_context else {
            return;
        };
        let mut action = None;
        // As wide as the longest entry shown (not the 600-point default of an area).
        let mut labels: Vec<(String, &'static str)> = Vec::new();
        if self.object_context_locked.is_some() {
            labels.push(("Entsperren".into(), ""));
        } else {
            if self.selected_media_clip().is_some() {
                labels.push(("Abspielen".into(), ""));
            }
            if self.selected_note_card().is_some() {
                labels.push(("Markdown bearbeiten".into(), ""));
            }
            if self.selected_table().is_some() {
                labels.extend(
                    [
                        "Tabelle bearbeiten",
                        "Diagramm aus Tabelle",
                        "Alle Zeilen in Liste …",
                        "Aus Datei aktualisieren",
                    ]
                    .map(|l| (l.to_owned(), "")),
                );
            }
            if self.selected_chart().is_some() {
                labels.extend(
                    kritzel_core::chart::ChartKind::ALL.map(|k| (format!("✓ {}", k.label()), "")),
                );
            }
            if self.selected_clip().is_some() {
                labels.push(("Hintergrund entfernen".into(), ""));
            }
            labels.extend([
                ("Kopieren".to_owned(), crate::theme::key_hint("Strg+C")),
                ("Ausschneiden".to_owned(), crate::theme::key_hint("Strg+X")),
                ("Duplizieren".to_owned(), ""),
                ("Nach vorne".to_owned(), ""),
                ("Nach hinten".to_owned(), ""),
            ]);
        }
        let menu = egui::Area::new(ui.scope_id().with("object_context"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos + vec2(6.0, 6.0))
            .constrain(true)
            .show(ui.ctx(), |ui| {
                super::pointer::menu_frame(ui, th).show(ui, |ui| {
                    ui.set_width(super::pointer::menu_width(
                        ui,
                        labels.iter().map(|(l, h)| (l.as_str(), *h)),
                    ));
                    if self.object_context_locked.is_some() {
                        if super::pointer::menu_row(
                            ui,
                            &mut self.text_icons,
                            th,
                            "mi_LockOpen",
                            "Entsperren",
                            "",
                            true,
                        )
                        .clicked()
                        {
                            action = Some(7);
                        }
                        return;
                    }
                    if self.selected_media_clip().is_some() {
                        if super::pointer::menu_row(
                            ui,
                            &mut self.text_icons,
                            th,
                            "mi_Slideshow",
                            "Abspielen",
                            "",
                            true,
                        )
                        .clicked()
                        {
                            action = Some(31);
                        }
                        super::pointer::menu_separator(ui, th);
                    }
                    if self.selected_note_card().is_some() {
                        if super::pointer::menu_row(
                            ui,
                            &mut self.text_icons,
                            th,
                            "a_description",
                            "Markdown bearbeiten",
                            "",
                            true,
                        )
                        .clicked()
                        {
                            action = Some(12);
                        }
                        super::pointer::menu_separator(ui, th);
                    }
                    if let Some((_, link)) = self.selected_table() {
                        for (index, icon, label, shown) in [
                            (8, "r_table", "Tabelle bearbeiten", true),
                            (11, "r_diagram", "Diagramm aus Tabelle", true),
                            (10, "r_grid", "Alle Zeilen in Liste …", true),
                            (9, "r_sync", "Aus Datei aktualisieren", link.path.is_some()),
                        ] {
                            if shown
                                && super::pointer::menu_row(
                                    ui,
                                    &mut self.text_icons,
                                    th,
                                    icon,
                                    label,
                                    "",
                                    true,
                                )
                                .clicked()
                            {
                                action = Some(index);
                            }
                        }
                        super::pointer::menu_separator(ui, th);
                    }
                    if let Some((_, link)) = self.selected_chart() {
                        for (index, kind) in (20..).zip(kritzel_core::chart::ChartKind::ALL) {
                            let label = if kind == link.kind {
                                format!("✓ {}", kind.label())
                            } else {
                                kind.label().to_owned()
                            };
                            if super::pointer::menu_row(
                                ui,
                                &mut self.text_icons,
                                th,
                                "r_diagram",
                                &label,
                                "",
                                true,
                            )
                            .clicked()
                            {
                                action = Some(index);
                            }
                        }
                        super::pointer::menu_separator(ui, th);
                    }
                    if let Some((_, cleared)) = self.selected_clip() {
                        let label = if cleared {
                            "Hintergrund zeigen"
                        } else {
                            "Hintergrund entfernen"
                        };
                        if super::pointer::menu_row(
                            ui,
                            &mut self.text_icons,
                            th,
                            "r_image",
                            label,
                            "",
                            true,
                        )
                        .clicked()
                        {
                            action = Some(30);
                        }
                        super::pointer::menu_separator(ui, th);
                    }
                    for (index, icon, label, hint) in [
                        (
                            0,
                            "mi_ContentCopy",
                            "Kopieren",
                            crate::theme::key_hint("Strg+C"),
                        ),
                        (
                            1,
                            "mi_ContentCut",
                            "Ausschneiden",
                            crate::theme::key_hint("Strg+X"),
                        ),
                        (2, "mi_ControlPointDuplicate", "Duplizieren", ""),
                        (3, "mi_FlipToFront", "Nach vorne", ""),
                        (4, "mi_FlipToBack", "Nach hinten", ""),
                        (6, "mi_Lock", "Sperren", ""),
                        (5, "mi_Delete", "Löschen", "Entf"),
                    ] {
                        if index == 5 {
                            super::pointer::menu_separator(ui, th);
                        }
                        if super::pointer::menu_row(
                            ui,
                            &mut self.text_icons,
                            th,
                            icon,
                            label,
                            hint,
                            true,
                        )
                        .clicked()
                        {
                            action = Some(index);
                        }
                    }
                });
            });
        let outside = ui.input(|i| {
            i.pointer.any_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| !menu.response.rect.contains(p))
        });
        if let Some(action) = action {
            match action {
                0 => self.pending_clipboard = Some(clipboard::ClipboardAction::Copy),
                1 => self.pending_clipboard = Some(clipboard::ClipboardAction::Cut),
                2 => self.duplicate_sel(),
                3 => self.apply_touch_command(Command::Reorder { front: true }),
                4 => self.apply_touch_command(Command::Reorder { front: false }),
                5 => self.delete_sel(),
                6 => {
                    self.apply_touch_command(Command::LockObjects { locked: true });
                    self.sel.clear();
                    self.sel_bar = None;
                }
                8 => {
                    let result = match self.selected_table() {
                        Some((id, _)) => self.begin_inline_table(&id, None),
                        None => Err("Bitte zuerst eine Tabelle auswählen.".into()),
                    };
                    if let Err(error) = result {
                        self.pending_toast = Some(error);
                    }
                }
                12 => {
                    if let Some((id, _)) = self.selected_note_card()
                        && let Err(error) = self.edit_note_card(&id)
                    {
                        self.pending_toast = Some(error);
                    }
                }
                10 => {
                    if let Err(error) = self.open_table_editor() {
                        self.pending_toast = Some(error);
                    }
                }
                11 => {
                    let result = match self.selected_table() {
                        Some((id, _)) => {
                            self.insert_chart(&id, None, kritzel_core::chart::ChartKind::Line)
                        }
                        None => Err("Bitte zuerst eine Tabelle auswählen.".into()),
                    };
                    if let Err(error) = result {
                        self.pending_toast = Some(error);
                    }
                }
                31 => {
                    if let Some((_, info)) = self.selected_media_clip() {
                        self.media.pending_media_play = Some(info);
                    }
                }
                30 => {
                    if let Err(error) = self.toggle_clip_background(ui.ctx()) {
                        self.pending_toast = Some(error);
                    }
                }
                20..=23 => {
                    let kind = kritzel_core::chart::ChartKind::ALL[action - 20];
                    if let Err(error) = self.set_chart_kind(kind) {
                        self.pending_toast = Some(error);
                    }
                }
                9 => {
                    self.pending_toast = Some(match self.refresh_table() {
                        Ok(true) => "Tabelle aus der Datei aktualisiert.".into(),
                        Ok(false) => "Die Tabelle ist schon aktuell.".into(),
                        Err(error) => error,
                    });
                }
                7 => {
                    if let Some(id) = self.object_context_locked.take() {
                        self.sel = vec![id];
                        self.apply_touch_command(Command::LockObjects { locked: false });
                    }
                }
                _ => {}
            }
        }
        if action.is_some() || outside {
            self.object_context = None;
            self.object_context_locked = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_util::{editor_with, pen, touch};
    use super::*;

    fn setup() -> (Editor, egui::Context) {
        let editor = editor_with(
            serde_json::json!([
                {"t":"f","id":"box","k":"RECT","pen":"BALLPOINT","c":-16777216,"w":2,"p":[140,150,260,230]},
                {"t":"i","id":"locked","file":"image.png","x":350,"y":150,"w":120,"h":80,"lk":true}
            ]),
            Tool::Pen("BALLPOINT"),
        );
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        (editor, ctx)
    }

    fn frame(ed: &mut Editor, ctx: &egui::Context, millis: u64, samples: Vec<crate::pen::Sample>) {
        event_frame(ed, ctx, millis, samples, vec![]);
    }

    fn event_frame(
        ed: &mut Editor,
        ctx: &egui::Context,
        millis: u64,
        samples: Vec<crate::pen::Sample>,
        events: Vec<egui::Event>,
    ) -> egui::CursorIcon {
        let mut out = ctx.run_ui(
            egui::RawInput {
                time: Some(millis as f64 / 1000.0),
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))),
                events,
                ..Default::default()
            },
            |ui| {
                ed.canvas(
                    ui,
                    &Theme::LIGHT,
                    &PenFrame {
                        samples: samples.clone(),
                        near: false,
                    },
                    false,
                    true,
                );
            },
        );
        out.textures_delta.clear();
        out.platform_output.cursor_icon
    }

    fn contact(id: u64, phase: egui::TouchPhase, pos: Pos2) -> egui::Event {
        egui::Event::Touch {
            device_id: egui::TouchDeviceId(10),
            id: egui::TouchId(id),
            phase,
            pos,
            force: None,
        }
    }

    #[test]
    fn a_single_selected_stroke_drags_from_anywhere_inside_its_frame() {
        let mut ed = editor_with(
            serde_json::json!([
                {"t":"s","id":"line","pen":"BALLPOINT","c":-16777216,"w":2,"p":[100,100,0.5,400,400,0.5]}
            ]),
            Tool::Hand,
        );
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        ed.sel = vec!["line".into()];
        ed.pinch_selection.clone_from(&ed.sel);
        // Far away from the stroke, but inside the selection frame.
        let at = pos2(340.0, 160.0);
        let to = at + vec2(40.0, 30.0);
        frame(&mut ed, &ctx, 0, vec![touch(Phase::Down, at, 0.0)]);
        frame(
            &mut ed,
            &ctx,
            30,
            vec![touch(Phase::Move, at + vec2(20.0, 15.0), 30.0)],
        );
        frame(&mut ed, &ctx, 60, vec![touch(Phase::Move, to, 60.0)]);
        frame(&mut ed, &ctx, 90, vec![touch(Phase::Up, to, 90.0)]);
        let Element::Stroke(stroke) = &ed.elements()[0] else {
            panic!("Strich erwartet")
        };
        assert!(
            stroke.p[0] > 110.0 && stroke.p[1] > 105.0,
            "der Strich ist mitgezogen: {:?}",
            &stroke.p[..2]
        );
        assert_eq!(ed.sel, ["line"], "die Auswahl bleibt");
        assert_eq!(ed.undo.len(), 1, "ein Rückgängig-Schritt");
    }

    #[test]
    fn dragging_a_selection_snaps_to_other_objects_and_shows_the_hint() {
        let mut ed = editor_with(
            serde_json::json!([
                {"t":"f","id":"box","k":"RECT","pen":"BALLPOINT","c":-16777216,"w":2,"p":[140,150,260,230]},
                {"t":"f","id":"other","k":"RECT","pen":"BALLPOINT","c":-16777216,"w":2,"p":[400,150,500,230]}
            ]),
            Tool::Hand,
        );
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let tap = pos2(200., 190.);
        frame(&mut ed, &ctx, 0, vec![touch(Phase::Down, tap, 0.)]);
        frame(&mut ed, &ctx, 5, vec![touch(Phase::Up, tap, 5.)]);
        assert_eq!(ed.sel, ["box"]);
        let at = pos2(200.0, 190.0);
        frame(&mut ed, &ctx, 10, vec![touch(Phase::Down, at, 10.0)]);
        frame(
            &mut ed,
            &ctx,
            30,
            vec![touch(Phase::Move, at + vec2(30.0, 0.0), 30.0)],
        );
        // 138 to the right: the top right corner (398, 150) snaps to the corner (400, 150).
        let to = at + vec2(138.0, 0.0);
        frame(&mut ed, &ctx, 60, vec![touch(Phase::Move, to, 60.0)]);
        assert_eq!(ed.selection_drag_delta(), Some(vec2(140.0, 0.0)));
        assert_eq!(ed.snap_hint.unwrap().point, Some((400.0, 150.0)));
        frame(&mut ed, &ctx, 90, vec![touch(Phase::Up, to, 90.0)]);
        assert!(ed.snap_hint.is_none() && ed.move_scene.is_none());
        let Element::Shape(shape) = &ed.elements()[0] else {
            panic!("Form erwartet")
        };
        assert_eq!(shape.p, [280., 150., 400., 230.]);
    }

    #[test]
    fn rectangle_grips_snap_to_the_edges_of_other_shapes() {
        let mut ed = editor_with(
            serde_json::json!([
                {"t":"f","id":"box","k":"RECT","pen":"BALLPOINT","c":-16777216,"w":2,"p":[140,150,260,230]},
                {"t":"f","id":"other","k":"RECT","pen":"BALLPOINT","c":-16777216,"w":2,"p":[300,400,400,460]}
            ]),
            Tool::Pen("BALLPOINT"),
        );
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let tap = pos2(200., 190.);
        frame(&mut ed, &ctx, 0, vec![touch(Phase::Down, tap, 0.)]);
        frame(&mut ed, &ctx, 5, vec![touch(Phase::Up, tap, 5.)]);
        assert_eq!(ed.sel, ["box"]);
        // Right side handle, just before the edge x = 300 of the other shape: snaps, guide line.
        let side = pos2(273.0, 190.0);
        frame(&mut ed, &ctx, 10, vec![touch(Phase::Down, side, 10.0)]);
        frame(
            &mut ed,
            &ctx,
            20,
            vec![touch(Phase::Move, pos2(310.0, 190.0), 20.0)],
        );
        assert_eq!(
            ed.shape_touch.as_ref().unwrap().preview.p,
            [140., 150., 300., 230.]
        );
        assert_eq!(ed.snap_hint.unwrap().guide_x, Some(300.0));
        // Far away: nothing snaps, no indicator.
        frame(
            &mut ed,
            &ctx,
            40,
            vec![touch(Phase::Move, pos2(340.0, 190.0), 40.0)],
        );
        assert_eq!(
            ed.shape_touch.as_ref().unwrap().preview.p,
            [140., 150., 327., 230.]
        );
        assert!(ed.snap_hint.is_none());
    }

    /// User report 2026-12-02: with a finger on a selected arc only the end under it moves, the other one stays.
    #[test]
    fn dragging_one_end_of_a_selected_arc_leaves_the_other_end_in_place() {
        let arc: Vec<f64> = (0..=48)
            .flat_map(|i| {
                let a = (180.0 + 180.0 * i as f64 / 48.0).to_radians();
                [300.0 + 100.0 * a.cos(), 300.0 + 100.0 * a.sin()]
            })
            .collect();
        let mut ed = editor_with(
            serde_json::json!([
                {"t":"f","id":"arc","k":"ARC","pen":"BALLPOINT","c":-16777216,"w":2,"p":arc}
            ]),
            Tool::Pen("BALLPOINT"),
        );
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        ed.sel = vec!["arc".into()];
        ed.pinch_selection.clone_from(&ed.sel);
        let before = ed.elements()[0].clone();
        let Element::Shape(first) = &before else {
            panic!("Form erwartet")
        };
        let (start, end) = (
            [first.p[0], first.p[1]],
            [first.p[first.p.len() - 2], first.p[first.p.len() - 1]],
        );
        // Touch the start end, a few points beside it, and drag it away.
        let at = pos2(start[0] as f32 + 3.0, start[1] as f32 + 2.0);
        let to = at + vec2(-53.0, 48.0);
        frame(&mut ed, &ctx, 0, vec![touch(Phase::Down, at, 0.0)]);
        frame(&mut ed, &ctx, 20, vec![touch(Phase::Move, to, 20.0)]);
        let preview = &ed.shape_touch.as_ref().unwrap().preview;
        assert_eq!(preview.p[..2], [start[0] - 53.0, start[1] + 48.0]);
        assert_eq!(preview.p[preview.p.len() - 2..], end, "the other end stays");
        frame(&mut ed, &ctx, 40, vec![touch(Phase::Up, to, 40.0)]);
        let Element::Shape(done) = ed.elements()[0].clone() else {
            panic!("Form erwartet")
        };
        assert_eq!(done.p[done.p.len() - 2..], end);
        assert!((done.p[0] - (start[0] - 53.0)).abs() < 1e-6);
        assert_eq!(ed.undo.len(), 1);
        // And the other way round: the end under the finger moves, the start stays.
        let at = pos2(end[0] as f32 - 2.0, end[1] as f32 + 3.0);
        let to = at + vec2(20.0, -40.0);
        frame(&mut ed, &ctx, 60, vec![touch(Phase::Down, at, 60.0)]);
        frame(&mut ed, &ctx, 80, vec![touch(Phase::Move, to, 80.0)]);
        frame(&mut ed, &ctx, 100, vec![touch(Phase::Up, to, 100.0)]);
        let Element::Shape(done2) = &ed.elements()[0] else {
            panic!("Form erwartet")
        };
        assert_eq!(done2.p[..2], done.p[..2], "the start stays");
        assert!((done2.p[done2.p.len() - 2] - (end[0] + 20.0)).abs() < 1e-6);
    }

    #[test]
    fn side_and_corner_grips_resize_without_moving_the_opposite_corner() {
        let (mut ed, ctx) = setup();
        ed.sel = vec!["box".into()];
        ed.pinch_selection.clone_from(&ed.sel);
        let side = pos2(273.0, 190.0);
        let side_after = pos2(313.0, 205.0);
        let old = ed.elements()[0].clone();
        frame(&mut ed, &ctx, 0, vec![touch(Phase::Down, side, 0.0)]);
        frame(
            &mut ed,
            &ctx,
            20,
            vec![touch(Phase::Move, side_after, 20.0)],
        );
        assert_eq!(ed.elements()[0], old);
        assert_eq!(
            ed.shape_touch.as_ref().unwrap().preview.p,
            [140., 150., 300., 230.]
        );
        frame(&mut ed, &ctx, 40, vec![touch(Phase::Up, side_after, 40.0)]);
        let corner = pos2(300.0, 230.0);
        let corner_after = pos2(330.0, 270.0);
        frame(&mut ed, &ctx, 60, vec![touch(Phase::Down, corner, 60.0)]);
        frame(
            &mut ed,
            &ctx,
            80,
            vec![touch(Phase::Up, corner_after, 80.0)],
        );
        assert!(
            matches!(&ed.elements()[0], Element::Shape(shape) if shape.p == [140., 150., 330., 270.])
        );
        assert_eq!(ed.undo.len(), 2);
        ed.do_undo();
        ed.do_undo();
        assert_eq!(ed.elements()[0], old);
    }

    #[test]
    fn pen_hover_and_resize_use_the_selected_corner_even_with_palm_samples() {
        let (mut ed, ctx) = setup();
        ed.sel = vec!["box".into()];
        ed.pinch_selection.clone_from(&ed.sel);
        let corner = pos2(146., 154.);
        let resized = corner + vec2(-25., -15.);
        assert_eq!(
            event_frame(
                &mut ed,
                &ctx,
                0,
                vec![],
                vec![egui::Event::PointerMoved(corner)],
            ),
            egui::CursorIcon::ResizeNwSe
        );
        frame(&mut ed, &ctx, 20, vec![pen(Phase::Down, corner)]);
        frame(
            &mut ed,
            &ctx,
            40,
            vec![
                touch(Phase::Down, pos2(300., 310.), 40.),
                touch(Phase::Cancel, pos2(300., 310.), 41.),
                pen(Phase::Move, resized),
            ],
        );
        assert_eq!(
            ed.shape_touch.as_ref().unwrap().preview.p,
            [115., 135., 260., 230.]
        );
        assert!(ed.live.is_none());
        frame(&mut ed, &ctx, 60, vec![pen(Phase::Up, resized)]);
        assert!(matches!(&ed.elements()[0], Element::Shape(s) if s.p == [115., 135., 260., 230.]));
        assert_eq!(ed.undo.len(), 1);
    }

    #[test]
    fn pen_tool_moves_the_interior_of_a_selected_shape_without_inking() {
        let (mut ed, ctx) = setup();
        let edge = pos2(200., 150.);
        frame(&mut ed, &ctx, 0, vec![touch(Phase::Down, edge, 0.)]);
        frame(&mut ed, &ctx, 10, vec![touch(Phase::Up, edge, 10.)]);
        assert_eq!(ed.sel, ["box"]);
        let start = pos2(200., 190.);
        let end = pos2(245., 220.);
        let before = ed.elements().to_vec();
        frame(&mut ed, &ctx, 20, vec![pen(Phase::Down, start)]);
        frame(
            &mut ed,
            &ctx,
            40,
            vec![
                pen(Phase::Move, end),
                touch(Phase::Move, pos2(500., 300.), 41.),
                touch(Phase::Cancel, pos2(500., 300.), 42.),
            ],
        );
        assert!(ed.live.is_none());
        assert_eq!(ed.selection_drag_delta(), Some(end - start));
        assert_eq!(ed.elements(), before);
        frame(&mut ed, &ctx, 60, vec![pen(Phase::Up, end)]);
        assert!(matches!(&ed.elements()[0], Element::Shape(s) if s.p == [185., 180., 305., 260.]));
        assert_eq!(&ed.elements()[1..], &before[1..]);
        assert_eq!(ed.undo.len(), 1);
        ed.do_undo();
        assert_eq!(ed.elements(), before);
    }

    #[test]
    fn a_pen_tap_outside_the_selection_deselects_but_a_drag_can_draw() {
        let (mut ed, ctx) = setup();
        ed.double_tip = false;
        ed.triple_tip = false;
        ed.sel = vec!["box".into()];
        ed.pinch_selection.clone_from(&ed.sel);
        let blank = pos2(320., 280.);
        let before = ed.elements().to_vec();
        frame(&mut ed, &ctx, 0, vec![pen(Phase::Down, blank)]);
        frame(&mut ed, &ctx, 40, vec![pen(Phase::Up, blank)]);
        assert!(ed.sel.is_empty());
        assert!(ed.pending_dot.is_none());
        assert_eq!(ed.elements(), before);
        assert!(ed.undo.is_empty());

        ed.sel = vec!["box".into()];
        ed.pinch_selection.clone_from(&ed.sel);
        frame(&mut ed, &ctx, 100, vec![pen(Phase::Down, blank)]);
        let end = blank + vec2(30., 20.);
        frame(&mut ed, &ctx, 120, vec![pen(Phase::Move, end)]);
        frame(&mut ed, &ctx, 140, vec![pen(Phase::Up, end)]);
        assert_eq!(&ed.elements()[..before.len()], before);
        assert!(matches!(ed.elements().last(), Some(Element::Stroke(_))));
        assert_eq!(ed.elements().len(), before.len() + 1);
    }

    #[test]
    fn two_fingers_rotate_and_scale_only_the_selected_shape_with_one_undo() {
        use egui::TouchPhase::{End, Move, Start};
        let (mut ed, ctx) = setup();
        let tap = pos2(200., 190.);
        frame(&mut ed, &ctx, 0, vec![touch(Phase::Down, tap, 0.)]);
        frame(&mut ed, &ctx, 5, vec![touch(Phase::Up, tap, 5.)]);
        let a = pos2(170., 190.);
        let b = pos2(230., 190.);
        let c = pos2(200., 130.);
        let d = pos2(200., 250.);
        let old = ed.elements()[0].clone();
        let zoom = ed.zoom;
        event_frame(
            &mut ed,
            &ctx,
            8,
            vec![],
            vec![egui::Event::PointerMoved(a), contact(1, Start, a)],
        );
        event_frame(&mut ed, &ctx, 10, vec![], vec![contact(2, Start, b)]);
        assert_eq!(ed.pinch_target, Some(PinchTarget::Selection));
        event_frame(
            &mut ed,
            &ctx,
            25,
            vec![],
            vec![contact(1, Move, c), contact(2, Move, d)],
        );
        let preview = &ed.shape_touch.as_ref().unwrap().preview;
        assert_eq!(preview.k, "POLY");
        assert_eq!(preview.p, [280., 70., 280., 310., 120., 310., 120., 70.]);
        assert_eq!(ed.elements()[0], old);
        assert_eq!(ed.zoom, zoom);
        event_frame(&mut ed, &ctx, 50, vec![], vec![contact(1, End, c)]);
        assert_eq!(ed.undo.len(), 1);
        assert_eq!(ed.pinch_target, Some(PinchTarget::Selection));
        event_frame(&mut ed, &ctx, 75, vec![], vec![contact(2, End, d)]);
        assert!(ed.pinch_target.is_none());
        ed.do_undo();
        assert_eq!(ed.elements()[0], old);
    }

    #[test]
    fn finger_tap_selects_shape_interior_and_hold_opens_context_without_document_changes() {
        let (mut ed, ctx) = setup();
        let pos = pos2(210.0, 200.0);
        frame(&mut ed, &ctx, 0, vec![touch(Phase::Down, pos, 0.0)]);
        frame(&mut ed, &ctx, 80, vec![touch(Phase::Up, pos, 80.0)]);
        assert_eq!(ed.sel, ["box"]);
        assert!(ed.tool == Tool::Pen("BALLPOINT"));
        frame(&mut ed, &ctx, 1000, vec![touch(Phase::Down, pos, 1000.0)]);
        frame(&mut ed, &ctx, 1501, vec![]);
        assert_eq!(ed.object_context, Some(pos));
        assert!(ed.undo.is_empty());
        assert!(!ed.dirty);
    }

    #[test]
    fn lasso_selection_moves_as_one_with_finger_or_pen_and_blank_tap_clears_it() {
        let (mut ed, ctx) = setup();
        ed.elements_mut().push(serde_json::from_value(serde_json::json!(
            {"t":"f","id":"overlap","k":"RECT","pen":"BALLPOINT","c":-16777216,"w":2,"p":[180,175,290,250]}
        )).unwrap());
        ed.select_tool(Tool::Lasso);
        let original = ed.elements().to_vec();
        let selected = vec!["box".to_owned(), "overlap".to_owned()];
        let outline = [
            pos2(110., 125.),
            pos2(315., 125.),
            pos2(315., 275.),
            pos2(110., 275.),
            pos2(110., 125.),
        ];
        for (index, point) in outline.into_iter().enumerate() {
            let phase = if index == 0 { Phase::Down } else { Phase::Move };
            frame(&mut ed, &ctx, index as u64 * 10, vec![pen(phase, point)]);
        }
        frame(&mut ed, &ctx, 50, vec![pen(Phase::Up, outline[0])]);
        assert_eq!(ed.sel, selected);
        let start = pos2(205., 200.);
        let end = pos2(255., 225.);
        frame(&mut ed, &ctx, 100, vec![touch(Phase::Down, start, 100.)]);
        frame(&mut ed, &ctx, 120, vec![touch(Phase::Move, end, 120.)]);
        assert_eq!(ed.sel, selected);
        assert_eq!(ed.elements(), original);
        frame(&mut ed, &ctx, 140, vec![touch(Phase::Up, end, 140.)]);
        let moved = ed.elements().to_vec();
        assert_ne!(moved[0], original[0]);
        assert_ne!(moved[2], original[2]);
        assert_eq!(moved[1], original[1]);
        assert_eq!(ed.undo.len(), 1);
        ed.do_undo();
        ed.sel = selected;
        ed.pinch_selection.clone_from(&ed.sel);
        frame(&mut ed, &ctx, 160, vec![pen(Phase::Down, start)]);
        frame(&mut ed, &ctx, 180, vec![pen(Phase::Move, end)]);
        assert_eq!(ed.elements(), original);
        frame(&mut ed, &ctx, 200, vec![pen(Phase::Cancel, end)]);
        assert_eq!(ed.elements(), original);
        assert!(ed.undo.is_empty());
        frame(&mut ed, &ctx, 220, vec![pen(Phase::Down, start)]);
        frame(&mut ed, &ctx, 240, vec![pen(Phase::Move, end)]);
        frame(&mut ed, &ctx, 260, vec![pen(Phase::Up, end)]);
        assert_eq!(ed.elements(), moved);
        let blank = pos2(480., 390.);
        frame(&mut ed, &ctx, 280, vec![touch(Phase::Down, blank, 280.)]);
        frame(&mut ed, &ctx, 300, vec![touch(Phase::Up, blank, 300.)]);
        assert!(ed.sel.is_empty());
        assert_eq!(ed.undo.len(), 1);
    }

    #[test]
    fn locked_shape_ignores_drag_and_remains_reachable_by_hold() {
        let (mut ed, ctx) = setup();
        ed.sel = vec!["box".into()];
        ed.pinch_selection.clone_from(&ed.sel);
        ed.apply_touch_command(Command::LockObjects { locked: true });
        ed.sel.clear();
        let start = pos2(205., 200.);
        let end = pos2(255., 225.);
        let original = ed.elements()[0].clone();
        frame(&mut ed, &ctx, 0, vec![touch(Phase::Down, start, 0.)]);
        frame(&mut ed, &ctx, 20, vec![touch(Phase::Move, end, 20.)]);
        frame(&mut ed, &ctx, 40, vec![touch(Phase::Up, end, 40.)]);
        assert_eq!(ed.elements()[0], original);
        assert!(ed.sel.is_empty());
        frame(&mut ed, &ctx, 100, vec![touch(Phase::Down, start, 100.)]);
        frame(&mut ed, &ctx, 620, vec![]);
        assert_eq!(ed.object_context_locked.as_deref(), Some("box"));
        assert_eq!(ed.object_context, Some(start));
        assert_eq!(ed.undo.len(), 1);
        let restored = KritzelFile::read(&ed.file.write().unwrap()).unwrap();
        assert!(restored.pages["p1"].elements[0].locked());
    }

    #[test]
    fn drag_only_changes_document_on_lift_and_ink_cancels_a_pending_finger_drag() {
        let (mut ed, ctx) = setup();
        let pos = pos2(210.0, 200.0);
        let other = pos + vec2(45.0, 20.0);
        let old = ed.elements().to_vec();
        // Only a selection follows the finger (user request, 2026-11-09).
        ed.sel = vec!["box".into()];
        ed.pinch_selection.clone_from(&ed.sel);
        frame(&mut ed, &ctx, 0, vec![touch(Phase::Down, pos, 0.0)]);
        frame(&mut ed, &ctx, 80, vec![touch(Phase::Move, other, 80.0)]);
        assert_eq!(ed.elements(), old);
        assert_eq!(
            ed.object_touch.as_ref().unwrap().delta,
            Some(vec2(45.0, 20.0))
        );
        frame(&mut ed, &ctx, 120, vec![touch(Phase::Up, other, 120.0)]);
        assert!(
            matches!(&ed.elements()[0], Element::Shape(s) if s.p == [185.0, 170.0, 305.0, 250.0])
        );
        assert_eq!(ed.undo.len(), 1);
        ed.do_undo();
        ed.sel = vec!["box".into()];
        ed.pinch_selection.clone_from(&ed.sel);
        frame(&mut ed, &ctx, 500, vec![touch(Phase::Down, pos, 500.0)]);
        frame(&mut ed, &ctx, 580, vec![touch(Phase::Move, other, 580.0)]);
        frame(
            &mut ed,
            &ctx,
            600,
            vec![pen(Phase::Down, pos2(500.0, 350.0))],
        );
        assert!(ed.object_touch.is_none());
        assert_eq!(ed.elements(), old);
        assert!(ed.live.is_some());
        assert!(ed.undo.is_empty());
    }

    /// User request, 2026-11-09: a finger pans the sheet on something not selected, taps it to select it,
    /// and only moves it once inside the selection. The finger does not select handwriting.
    #[test]
    fn a_finger_swipe_pans_unless_it_starts_in_the_selection() {
        let (mut ed, ctx) = setup();
        let pos = pos2(210.0, 200.0);
        let old = ed.elements().to_vec();
        let offset = ed.offset;
        let swipe = |ed: &mut Editor, t: u64| {
            let to = pos + vec2(60.0, 40.0);
            frame(ed, &ctx, t, vec![touch(Phase::Down, pos, t as f64)]);
            frame(
                ed,
                &ctx,
                t + 30,
                vec![touch(Phase::Move, pos + vec2(30.0, 20.0), (t + 30) as f64)],
            );
            frame(
                ed,
                &ctx,
                t + 60,
                vec![touch(Phase::Move, to, (t + 60) as f64)],
            );
            frame(
                ed,
                &ctx,
                t + 90,
                vec![touch(Phase::Up, to, (t + 90) as f64)],
            );
        };
        // Nothing selected: the sheet follows, the shape stays and is not selected.
        swipe(&mut ed, 0);
        assert_eq!(ed.elements(), old);
        assert!(ed.sel.is_empty());
        assert!(
            (ed.offset - offset).length() > 30.0,
            "Blatt verschoben: {:?}",
            ed.offset - offset
        );
        // Tapping selects.
        let at = ed.offset;
        let tap_pos = pos + (at - offset);
        frame(&mut ed, &ctx, 400, vec![touch(Phase::Down, tap_pos, 400.0)]);
        frame(&mut ed, &ctx, 450, vec![touch(Phase::Up, tap_pos, 450.0)]);
        assert_eq!(ed.sel, ["box"]);
        // Swiping in the selection moves the shape, not the sheet.
        let to = tap_pos + vec2(40.0, 0.0);
        frame(&mut ed, &ctx, 800, vec![touch(Phase::Down, tap_pos, 800.0)]);
        frame(
            &mut ed,
            &ctx,
            830,
            vec![touch(Phase::Move, tap_pos + vec2(20.0, 0.0), 830.0)],
        );
        frame(&mut ed, &ctx, 860, vec![touch(Phase::Move, to, 860.0)]);
        frame(&mut ed, &ctx, 890, vec![touch(Phase::Up, to, 890.0)]);
        assert_eq!(ed.offset, at, "das Blatt bleibt");
        assert_ne!(ed.elements(), old, "die Form ist verschoben");
    }

    fn picture() -> (Editor, egui::Context) {
        let mut ed = editor_with(
            serde_json::json!([
                {"t":"i","id":"pic","file":"pic.png","x":150,"y":150,"w":100,"h":80}
            ]),
            Tool::Pen("BALLPOINT"),
        );
        ed.zoom = 1.0;
        ed.offset = Vec2::ZERO;
        ed.sel = vec!["pic".into()];
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        (ed, ctx)
    }

    fn image(ed: &Editor) -> kritzel_core::model::Image {
        match &ed.elements()[0] {
            Element::Image(image) => image.clone(),
            _ => panic!("Bild fehlt"),
        }
    }

    #[test]
    fn a_finger_on_an_automatically_selected_image_can_pan_then_tap() {
        let (mut ed, ctx) = picture();
        let original = image(&ed);
        let edge = pos2(246., 190.);
        let end = edge + vec2(28., 0.);
        for (at, phase, pos) in [
            (0, Phase::Down, edge),
            (15, Phase::Move, end),
            (30, Phase::Up, end),
        ] {
            frame(&mut ed, &ctx, at, vec![touch(phase, pos, at as f64)]);
        }
        assert_ne!(ed.offset, Vec2::ZERO);
        assert_eq!(image(&ed), original);
        let point = pos2(200., 190.) + ed.offset;
        frame(&mut ed, &ctx, 50, vec![touch(Phase::Down, point, 50.)]);
        frame(&mut ed, &ctx, 65, vec![touch(Phase::Up, point, 65.)]);
        assert!(ed.explicit_pinch_selection());
        let grip = pos2(246., 190.) + ed.offset;
        frame(&mut ed, &ctx, 100, vec![touch(Phase::Down, grip, 100.)]);
        frame(&mut ed, &ctx, 110, vec![touch(Phase::Up, grip, 110.)]);
        assert_eq!(
            image(&ed),
            original,
            "ein Tipp neben dem Griff verschiebt ihn nicht"
        );
        assert!(ed.undo.is_empty());
    }

    #[test]
    fn images_resize_live_at_their_grips_with_pen_finger_or_mouse() {
        for source in [Source::Stift, Source::Touch, Source::Maus] {
            let (mut ed, ctx) = picture();
            ed.pinch_selection.clone_from(&ed.sel);
            let sample = |phase, pos| crate::pen::Sample {
                src: source,
                ..pen(phase, pos)
            };
            // Bottom right corner: aspect ratio is kept.
            frame(
                &mut ed,
                &ctx,
                0,
                vec![sample(crate::pen::Phase::Down, pos2(250.0, 230.0))],
            );
            frame(
                &mut ed,
                &ctx,
                20,
                vec![sample(crate::pen::Phase::Move, pos2(350.0, 310.0))],
            );
            let preview = ed
                .image_touch
                .as_ref()
                .expect("Griff gefasst")
                .preview
                .clone();
            assert_eq!((preview.w, preview.h), (200.0, 160.0), "{source:?}");
            assert_eq!(image(&ed).w, 100.0, "erst beim Loslassen im Dokument");
            frame(
                &mut ed,
                &ctx,
                40,
                vec![sample(crate::pen::Phase::Up, pos2(350.0, 310.0))],
            );
            assert_eq!((image(&ed).w, image(&ed).h), (200.0, 160.0), "{source:?}");
            // Right side: stretch.
            frame(
                &mut ed,
                &ctx,
                60,
                vec![sample(crate::pen::Phase::Down, pos2(350.0, 230.0))],
            );
            frame(
                &mut ed,
                &ctx,
                80,
                vec![sample(crate::pen::Phase::Up, pos2(400.0, 230.0))],
            );
            let after = image(&ed);
            assert_eq!(
                (after.x, after.w, after.h),
                (150.0, 250.0, 160.0),
                "{source:?}"
            );
            assert_eq!(ed.undo.len(), 2);
            assert_eq!(ed.elements().len(), 1, "{source:?}: kein Strich");
        }
    }

    #[test]
    fn several_selected_objects_scale_live_at_the_frame_corners() {
        let (mut ed, ctx) = picture();
        ed.elements_mut().push(
            serde_json::from_value(serde_json::json!(
                {"t":"i","id":"zwei","file":"z.png","x":150,"y":250,"w":100,"h":80}
            ))
            .unwrap(),
        );
        ed.sel = vec!["pic".into(), "zwei".into()];
        let corner = pos2(256.0, 336.0);
        frame(&mut ed, &ctx, 0, vec![pen(crate::pen::Phase::Down, corner)]);
        frame(
            &mut ed,
            &ctx,
            20,
            vec![pen(crate::pen::Phase::Move, pos2(362.0, 522.0))],
        );
        let tf = ed.selection_preview().expect("Vorschau läuft");
        assert!((tf.scale - 2.0).abs() < 0.01, "{}", tf.scale);
        frame(
            &mut ed,
            &ctx,
            40,
            vec![pen(crate::pen::Phase::Up, pos2(362.0, 522.0))],
        );
        assert!((image(&ed).w - 200.0).abs() < 1.0);
    }

    #[test]
    fn images_turn_at_the_handle_and_keep_their_grips_on_the_turned_edges() {
        let (mut ed, ctx) = picture();
        let (hx, hy) = ed.rot_handle().unwrap();
        let center = (200.0, 190.0);
        frame(
            &mut ed,
            &ctx,
            0,
            vec![pen(crate::pen::Phase::Down, pos2(hx as f32, hy as f32))],
        );
        let r = center.1 - hy;
        let end = pos2((center.0 + r) as f32, center.1 as f32);
        frame(&mut ed, &ctx, 20, vec![pen(crate::pen::Phase::Move, end)]);
        frame(&mut ed, &ctx, 40, vec![pen(crate::pen::Phase::Up, end)]);
        let turned = image(&ed);
        assert!((turned.rotation() - std::f64::consts::FRAC_PI_2).abs() < 1e-3);
        let grips = kritzel_core::object_touch::image_grips(&turned);
        let right = grips.iter().find(|g| (g.sx, g.sy) == (1, 0)).unwrap();
        assert!((right.point[0] - 200.0).abs() < 0.1 && (right.point[1] - 240.0).abs() < 0.1);
    }

    #[test]
    fn two_fingers_turn_and_scale_any_selection_like_a_shape() {
        use egui::TouchPhase::{End, Move, Start};
        let (mut ed, ctx) = picture();
        let click = |phase| crate::pen::Sample {
            src: Source::Maus,
            ..pen(phase, pos2(200., 190.))
        };
        frame(&mut ed, &ctx, 0, vec![click(Phase::Down)]);
        frame(&mut ed, &ctx, 5, vec![click(Phase::Up)]);
        let (a, b) = (pos2(180., 190.), pos2(220., 190.));
        event_frame(
            &mut ed,
            &ctx,
            8,
            vec![],
            vec![egui::Event::PointerMoved(a), contact(1, Start, a)],
        );
        event_frame(&mut ed, &ctx, 10, vec![], vec![contact(2, Start, b)]);
        assert_eq!(ed.pinch_target, Some(PinchTarget::Selection));
        assert!(ed.pointer.pinch.is_some());
        let (c, d) = (pos2(160., 190.), pos2(240., 190.));
        event_frame(
            &mut ed,
            &ctx,
            25,
            vec![],
            vec![contact(1, Move, c), contact(2, Move, d)],
        );
        let tf = ed.selection_preview().unwrap();
        assert!((tf.scale - 2.0).abs() < 0.01, "{}", tf.scale);
        assert_eq!(image(&ed).w, 100.0);
        event_frame(&mut ed, &ctx, 50, vec![], vec![contact(1, End, c)]);
        event_frame(&mut ed, &ctx, 75, vec![], vec![contact(2, End, d)]);
        assert!(ed.pinch_target.is_none() && ed.pointer.pinch.is_none());
        assert!((image(&ed).w - 200.0).abs() < 1.0);
        assert_eq!(ed.undo.len(), 1);
        ed.do_undo();
        assert_eq!(image(&ed).w, 100.0);
    }

    #[test]
    #[ignore = "Erzeugt das eingecheckte Beispielheft"]
    fn example_notebook_touch_gestures() {
        let (mut ed, _) = setup();
        ed.file.meta.id = "beispiel-gesten".into();
        ed.file.meta.title = "Beispiel Gesten".into();
        ed.file.meta.folder.clear();
        ed.elements_mut().push(
            serde_json::from_value(serde_json::json!({
                "t":"i","id":"foto","file":"probe.png","x":140,"y":310,"w":180,"h":100
            }))
            .unwrap(),
        );
        ed.elements_mut().retain(|e| e.id() != Some("locked"));
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_fn(90, 50, |x, y| {
            let color = if (x / 15 + y / 10) % 2 == 0 {
                [62, 99, 156]
            } else {
                [205, 225, 245]
            };
            image::Rgb(color)
        })
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
        ed.file.set_entry("images/probe.png", png.into_inner());
        let directory =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../claude/beispiele/gesten");
        std::fs::create_dir_all(&directory).unwrap();
        crate::host::save_notebook(&ed.file, &directory.join("Beispiel Gesten.kritzel")).unwrap();
    }

    #[test]
    fn pinching_over_images_and_shapes_zooms_the_page_until_an_explicit_selection() {
        use egui::TouchPhase::{End, Move, Start};
        for (mut ed, ctx) in [picture(), setup()] {
            // An automatically selected image already shows handles; a newly recognized shape is unselected.
            let old = ed.elements().to_vec();
            let zoom = ed.zoom;
            let (a, b) = (pos2(180., 190.), pos2(220., 190.));
            event_frame(
                &mut ed,
                &ctx,
                0,
                vec![touch(Phase::Down, a, 0.)],
                vec![egui::Event::PointerMoved(a), contact(1, Start, a)],
            );
            event_frame(&mut ed, &ctx, 10, vec![], vec![contact(2, Start, b)]);
            assert_eq!(ed.pinch_target, Some(PinchTarget::Page));
            let (c, d) = (pos2(160., 190.), pos2(240., 190.));
            event_frame(
                &mut ed,
                &ctx,
                25,
                vec![],
                vec![contact(1, Move, c), contact(2, Move, d)],
            );
            event_frame(
                &mut ed,
                &ctx,
                50,
                vec![touch(Phase::Up, c, 50.)],
                vec![contact(1, End, c)],
            );
            event_frame(&mut ed, &ctx, 75, vec![], vec![contact(2, End, d)]);
            assert_eq!(ed.zoom, zoom * 2.);
            assert_eq!(ed.elements(), old);
            assert!(ed.undo.is_empty() && ed.pinch_selection.is_empty());
            assert!(ed.pinch_target.is_none());
        }
    }

    /// A small PNG, as if pasted from another program.
    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut bytes = Vec::new();
        image::ImageEncoder::write_image(
            image::codecs::png::PngEncoder::new(&mut bytes),
            &vec![200u8; (w * h * 4) as usize],
            w,
            h,
            image::ExtendedColorType::Rgba8,
        )
        .unwrap();
        bytes
    }

    /// Drags the finger from the middle of `id` by `by` (screen points) and returns how far it moved on the page.
    fn finger_drag(ed: &mut Editor, ctx: &egui::Context, id: &str, by: Vec2) -> Vec2 {
        let bounds = |ed: &Editor| {
            let element = ed.elements().iter().find(|e| e.id() == Some(id)).unwrap();
            kritzel_core::geom::element_bounds(element).unwrap()
        };
        let before = bounds(ed);
        let page = pos2(
            ((before.l + before.r) / 2.0) as f32,
            ((before.t + before.b) / 2.0) as f32,
        );
        let at = ed.offset.to_pos2() + page.to_vec2() * ed.zoom;
        frame(ed, ctx, 1000, vec![touch(Phase::Down, at, 1000.0)]);
        frame(
            ed,
            ctx,
            1030,
            vec![touch(Phase::Move, at + by * 0.5, 1030.0)],
        );
        frame(ed, ctx, 1060, vec![touch(Phase::Move, at + by, 1060.0)]);
        frame(ed, ctx, 1090, vec![touch(Phase::Up, at + by, 1090.0)]);
        let after = bounds(ed);
        vec2((after.l - before.l) as f32, (after.t - before.t) as f32)
    }

    #[test]
    fn a_pasted_image_follows_the_finger_right_away() {
        let (mut ed, ctx) = setup();
        frame(&mut ed, &ctx, 0, vec![]);
        ed.zoom = 1.0;
        ed.offset = Vec2::ZERO;
        ed.set_caret(300.0, 300.0);
        ed.import_image_bytes(png(120, 80)).unwrap();
        let id = ed.sel[0].clone();
        let offset = ed.offset;
        let moved = finger_drag(&mut ed, &ctx, &id, vec2(60.0, 40.0));
        assert!(
            moved.length() > 50.0,
            "the image moved with the finger, not the page: {moved:?}"
        );
        assert_eq!(ed.offset, offset, "the page stays");
        assert_eq!(ed.sel, [id], "the image stays selected");
    }

    #[test]
    fn pasted_objects_follow_the_finger_right_away() {
        let (mut ed, ctx) = setup();
        frame(&mut ed, &ctx, 0, vec![]);
        ed.zoom = 1.0;
        ed.offset = Vec2::ZERO;
        let clipboard = kritzel_core::clipboard::Clipboard::capture(
            &ed.file,
            &ed.page_ref().id,
            &["box".into()],
        )
        .unwrap();
        ed.paste_clipboard(&clipboard, Some((200.0, 400.0)))
            .unwrap();
        let id = ed.sel[0].clone();
        assert_ne!(id, "box");
        let offset = ed.offset;
        let moved = finger_drag(&mut ed, &ctx, &id, vec2(60.0, 40.0));
        assert!(moved.length() > 50.0, "the copy moved: {moved:?}");
        assert_eq!(ed.offset, offset, "the page stays");
    }
}
