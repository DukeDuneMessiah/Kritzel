//! Mouse and finger like in OneNote, while "Nur der Stift zeichnet" (only the pen draws) is on:
//! - Tapping or clicking selects an object, dragging moves it (also a whole selection).
//! - With the mouse, dragging on empty space spans a selection rectangle. It also captures locked items,
//!   so that they can be unlocked again.
//! - Shift selects everything between the last selected and the clicked object, Ctrl toggles individual ones.
//! - The corners of a selection scale it around the opposite corner.
//! - A click or tap on empty space sets a blinking insertion caret: PDF, images and paste land there.
//! - Right-click and a long hold with the finger open a menu for inserting at that position.

use super::*;
use crate::i18n::t;
use crate::new_menu::{self, Extra};
use crate::theme::AppMenu;
use eframe::egui::containers::menu::SubMenu;
use kritzel_core::selection::{Command, Transform};
use std::collections::HashSet;

/// Screen points beyond which a press counts as a drag instead of a tap.
const TAP_SLOP: f32 = 6.0;
/// Holding with the finger opens the menu after this time.
const HOLD_S: f64 = 0.5;
/// For this long after a pen sample, a finger touch counts as the resting hand.
const PALM_S: f64 = 1.0;

pub(super) struct RectSelect {
    from: (f64, f64),
    to: (f64, f64),
    screen: Pos2,
    keep: Vec<String>,
}

/// Seconds an insertion caret blinks before it stays on.
const CARET_BLINK_S: f64 = 10.0;

pub(super) struct Caret {
    page: String,
    x: f64,
    y: f64,
    /// Time of the first frame that showed it.
    since: std::cell::Cell<Option<f64>>,
}

pub(super) struct CanvasMenu {
    screen: Pos2,
    page: String,
    x: f64,
    y: f64,
    /// Endless canvas: the menu shows the background templates and paper colors instead of its entries.
    pub(super) background: bool,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
enum CanvasAction {
    Paste,
    SelectAll,
    Text,
    Comment,
    Image,
    /// Arms the frame for the next drag on the page (as Einfügen › Ausschnitt).
    FrameClip,
    MediaClip,
    Pdf,
    ScreenClip,
    LinkTable,
    Diagram,
    /// New Markdown card at the press point.
    NoteCard,
    /// Markdown from the library or the device.
    NoteList,
    /// Snippet gallery ("Bausteine").
    Blocks,
    /// New spreadsheet file (`xlsx` or `csv`) shown as a table here.
    NewTable(&'static str),
    /// The page background: dialog on a paper page, templates in the menu on an endless canvas.
    Background,
}

pub(super) struct PressHold {
    /// Finger or pen; the mouse opens the menu via right-click.
    source: Source,
    screen: Pos2,
    since: f64,
    x: f64,
    y: f64,
}

/// Rotating the selection by the handle above the frame, like Android's `rotHandle`.
pub(super) struct SelRotate {
    center: (f64, f64),
    start: f64,
    targets: HashSet<String>,
    /// Angle in degrees, snapped to 15° when close to it (always with Shift).
    degrees: f64,
    /// A single image's own orientation in degrees; the orientation is snapped, not the change.
    base_degrees: f64,
}

pub(super) struct SelScale {
    anchor: (f64, f64),
    /// The corner (or side middle) being dragged, on the selection's own outline: it is the one that snaps.
    corner: (f64, f64),
    start: f64,
    factor: f64,
    targets: HashSet<String>,
    /// Side handle: only this axis (0 = x, 1 = y) is squeezed or stretched; corners keep the proportions.
    axis: Option<usize>,
    /// The size handle of a coordinate system (`chart_grips`): width and height follow the pointer each on its own,
    /// `factor` is then the stretch in x and this one the stretch in y. The smallest size is kept in `min`.
    free: Option<FreeStretch>,
}

#[derive(Clone, Copy)]
struct FreeStretch {
    factor_y: f64,
    min: (f64, f64),
    /// Where the handle was pressed: the corner moves by as much as the pointer since then.
    press: (f64, f64),
}

impl SelScale {
    fn transform(&self) -> Transform {
        let mut tf = Transform {
            anchor_x: self.anchor.0,
            anchor_y: self.anchor.1,
            ..Default::default()
        };
        if let Some(free) = self.free {
            tf.stretch_x = self.factor;
            tf.stretch_y = free.factor_y;
            return tf;
        }
        match self.axis {
            None => tf.scale = self.factor,
            Some(0) => tf.stretch_x = self.factor,
            Some(_) => tf.stretch_y = self.factor,
        }
        tf
    }
}

/// Two fingers on a selection that is not a single shape (that one has `ShapePinch`).
pub(super) struct SelPinch {
    pub gesture: kritzel_core::object_touch::SelectionPinch,
    pub tf: Transform,
    pub targets: HashSet<String>,
}

#[derive(Default)]
pub(super) struct Pointer {
    pub mods: egui::Modifiers,
    pub rect: Option<RectSelect>,
    pub caret: Option<Caret>,
    pub menu: Option<CanvasMenu>,
    pub hold: Option<PressHold>,
    /// Last individually selected object, starting point for Shift.
    pub anchor: Option<String>,
    pub scale: Option<SelScale>,
    pub rotate: Option<SelRotate>,
    /// A press on one of the buttons above a selected component (0 turn left, 1 mirror, 2 turn right).
    pub part_button: Option<usize>,
    pub pinch: Option<SelPinch>,
    /// Time of the last pen sample: if the hand rests while writing, that is not a hold.
    pub pen_at: Option<f64>,
    palm_touch: bool,
    /// Pen wheel: waiting for the dwell time, and the open wheel (`editor_pen_wheel.rs`).
    pub wheel_arm: Option<super::pen_wheel::WheelArm>,
    pub wheel: Option<super::pen_wheel::PenWheel>,
}

/// A side handle of the selection frame: (axis, handle, point on the opposite side).
type SideHandle = (usize, (f64, f64), (f64, f64));

impl Pointer {
    /// Keep rejecting a palm until all of its contacts lift, including the final release event.
    pub(super) fn block_palm_touch(&mut self, touching: bool, pen_owns_canvas: bool) -> bool {
        let reject = self.palm_touch || pen_owns_canvas;
        self.palm_touch = touching && reject;
        reject
    }
}

/// The four side handles of a frame.
fn side_handles(b: geom::Bounds) -> [SideHandle; 4] {
    let (mx, my) = b.center();
    [
        (0, (b.l, my), (b.r, my)),
        (0, (b.r, my), (b.l, my)),
        (1, (mx, b.t), (mx, b.b)),
        (1, (mx, b.b), (mx, b.t)),
    ]
}

fn dist(a: (f64, f64), b: (f64, f64)) -> f64 {
    ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt()
}

/// The three small buttons above a selected component: a curved arrow with a triangle head turning left, the mirror
/// symbol, and the arrow turning right. `hover` highlights the one under the pointer.
fn paint_part_buttons(
    painter: &egui::Painter,
    th: &Theme,
    centers: [Pos2; 3],
    hover: Option<Pos2>,
) {
    let reach = if cfg!(target_os = "android") {
        26.0
    } else {
        14.0
    };
    for (i, center) in centers.into_iter().enumerate() {
        let color = if hover.is_some_and(|p| p.distance(center) <= reach) {
            th.acc
        } else {
            th.acc.gamma_multiply(0.8)
        };
        let stroke = Stroke::new(2.0, color);
        if i == 1 {
            // Mirror: dashed axis between a hollow and a filled triangle.
            for y in [-8.0, -2.0, 4.0] {
                painter.line_segment(
                    [center + vec2(0.0, y), center + vec2(0.0, y + 3.5)],
                    Stroke::new(1.5, color),
                );
            }
            let left = vec![
                center + vec2(-2.5, -7.0),
                center + vec2(-2.5, 7.0),
                center + vec2(-9.5, 7.0),
            ];
            let right = vec![
                center + vec2(2.5, -7.0),
                center + vec2(2.5, 7.0),
                center + vec2(9.5, 7.0),
            ];
            painter.add(Shape::convex_polygon(left, th.surface, stroke));
            painter.add(Shape::convex_polygon(right, color, stroke));
            continue;
        }
        // Arrow: a swung line that ends in a triangle pointing down and out; the right one mirrors the left one.
        let side = if i == 0 { 1.0 } else { -1.0 };
        let at = |x: f32, y: f32| center + vec2(side * x, y);
        let (p0, p1, p2, p3) = (at(7.0, -6.0), at(-1.0, -6.0), at(-7.0, -2.0), at(-9.0, 4.0));
        let curve: Vec<Pos2> = (0..=10)
            .map(|k| {
                let t = k as f32 / 10.0;
                let u = 1.0 - t;
                (p0.to_vec2() * (u * u * u)
                    + p1.to_vec2() * (3.0 * u * u * t)
                    + p2.to_vec2() * (3.0 * u * t * t)
                    + p3.to_vec2() * (t * t * t))
                    .to_pos2()
            })
            .collect();
        let tangent = (p3 - p2).normalized();
        let across = vec2(-tangent.y, tangent.x);
        let head = vec![
            p3 + tangent * 6.0,
            p3 + across * 4.0 - tangent * 1.0,
            p3 - across * 4.0 - tangent * 1.0,
        ];
        painter.add(Shape::line(curve, stroke));
        painter.add(Shape::convex_polygon(head, th.surface, stroke));
    }
}

impl Editor {
    /// The mouse selects and moves like a finger instead of drawing.
    pub(super) fn mouse_selects(&self, source: Source) -> bool {
        // With the laser pointer the mouse points instead of selecting.
        source == Source::Maus
            && self.stylus_only
            && self.tool != Tool::Hand
            && self.tool != Tool::Laser
    }

    pub(super) fn caret_point(&self) -> Option<(f64, f64)> {
        self.pointer
            .caret
            .as_ref()
            .filter(|caret| caret.page == self.page_ref().id)
            .map(|caret| (caret.x, caret.y))
    }

    pub(super) fn set_caret(&mut self, x: f64, y: f64) {
        if x.is_finite() && y.is_finite() {
            self.pointer.caret = Some(Caret {
                page: self.page_ref().id.clone(),
                x,
                y,
                since: Default::default(),
            });
        }
    }

    /// Typing after a click on empty space: a text box with the typed text appears at the insertion caret.
    pub(super) fn type_at_caret(&mut self, ui: &Ui) {
        if self.text_edit.is_some() || ui.ctx().egui_wants_keyboard_input() {
            return;
        }
        let Some((x, y)) = self.caret_point() else {
            return;
        };
        let typed: String = ui.input(|i| {
            i.events
                .iter()
                .filter_map(|event| match event {
                    egui::Event::Text(text) => Some(text.as_str()),
                    _ => None,
                })
                .collect()
        });
        if typed.trim().is_empty() {
            return;
        }
        self.select_tool(Tool::Text);
        self.open_text(x, y);
        let ctx = ui.ctx().clone();
        if let Some(draft) = &mut self.text_edit {
            let state = draft.state(&ctx);
            draft.apply(&ctx, kritzel_core::text::edit::insert(&state, &typed, None));
        }
        self.pointer.caret = None;
    }

    // ------------------------------------------------------------ Selection rectangle

    pub(super) fn begin_rect_select(&mut self, screen: Pos2, x: f32, y: f32) {
        let additive = self.pointer.mods.shift || self.pointer.mods.command;
        self.pointer.rect = Some(RectSelect {
            from: (x as f64, y as f64),
            to: (x as f64, y as f64),
            screen,
            keep: if additive {
                self.sel.clone()
            } else {
                Vec::new()
            },
        });
    }

    pub(super) fn move_rect_select(&mut self, x: f32, y: f32) -> bool {
        let Some(rect) = &mut self.pointer.rect else {
            return false;
        };
        rect.to = (x as f64, y as f64);
        true
    }

    pub(super) fn finish_rect_select(&mut self, screen: Pos2, x: f32, y: f32) -> bool {
        let Some(mut rect) = self.pointer.rect.take() else {
            return false;
        };
        rect.to = (x as f64, y as f64);
        if rect.screen.distance(screen) < TAP_SLOP {
            // Click on empty space: insertion caret, selection cleared (except with Shift or Ctrl).
            self.set_caret(rect.from.0, rect.from.1);
            self.sel = rect.keep;
            self.sel_bar = None;
            return true;
        }
        let area = geom::Bounds {
            l: rect.from.0.min(rect.to.0),
            t: rect.from.1.min(rect.to.1),
            r: rect.from.0.max(rect.to.0),
            b: rect.from.1.max(rect.to.1),
        };
        let mut sel = rect.keep;
        let comments_visible = self.show_comments;
        for element in self.elements() {
            if let (Some(id), Some(b)) = (element.id(), kritzel_core::selection::bounds(element))
                && kritzel_core::selection::kind_selectable(element, comments_visible)
                && b.l <= area.r
                && b.r >= area.l
                && b.t <= area.b
                && b.b >= area.t
                && !sel.iter().any(|s| s == id)
            {
                sel.push(id.to_owned());
            }
        }
        // Text boxes and ink running over from other pages (`editor_overflow`, user report 2026-12-15: a box
        // reaching over the page above could not be selected there).
        if self.multi_view() {
            if sel.is_empty() && self.rect_overflow(area) {
                self.sel_bar = None;
                self.pointer.caret = None;
                return true;
            }
            if !sel.is_empty() {
                let taken = self.rect_take_over(area);
                sel.extend(taken);
            }
        }
        self.sel = sel;
        self.grow_selection();
        self.pinch_selection.clone_from(&self.sel);
        self.sel_bar = None;
        self.pointer.caret = None;
        true
    }

    /// A selected part of a component selects the whole component.
    pub(super) fn grow_selection(&mut self) {
        let mut ids = std::mem::take(&mut self.sel);
        kritzel_core::schematic::expand(self.elements(), &mut ids);
        self.sel = ids;
    }

    /// Selection after a click on an object with Shift (range) or Ctrl (toggle).
    pub(super) fn click_selection(&mut self, id: &str, previous: Vec<String>) -> Vec<String> {
        let mods = self.pointer.mods;
        let mut whole = vec![id.to_owned()];
        kritzel_core::schematic::expand(self.elements(), &mut whole);
        if mods.command || mods.ctrl {
            let mut sel = previous;
            if sel.iter().any(|s| s == id) {
                sel.retain(|s| !whole.contains(s));
            } else {
                sel.append(&mut whole);
            }
            self.pointer.anchor = Some(id.to_owned());
            return sel;
        }
        if mods.shift
            && let Some(anchor) = self.pointer.anchor.clone()
        {
            let index = |wanted: &str| self.elements().iter().position(|e| e.id() == Some(wanted));
            if let (Some(a), Some(b)) = (index(&anchor), index(id)) {
                let (from, to) = (a.min(b), a.max(b));
                return self.elements()[from..=to]
                    .iter()
                    .filter(|e| !e.locked())
                    .filter_map(|e| e.id().map(str::to_owned))
                    .collect();
            }
        }
        self.pointer.anchor = Some(id.to_owned());
        whole
    }

    // ------------------------------------------------------------ Scaling at the corners

    fn sel_frame(&self) -> Option<geom::Bounds> {
        let b = self.sel_bounds()?;
        let pad = 6.0 / self.zoom.max(0.01) as f64;
        Some(geom::Bounds {
            l: b.l - pad,
            t: b.t - pad,
            r: b.r + pad,
            b: b.b + pad,
        })
    }

    /// Corner of the selection under the point, as (corner, opposite corner).
    fn sel_corner(&self, x: f64, y: f64, reach: f64) -> Option<((f64, f64), (f64, f64))> {
        if self.sel.is_empty()
            || self.object_touch.is_some()
            || self.selected_coordinate_system().is_some()
            || self.selected_touch_shape().is_some()
            || self.selected_touch_image().is_some()
        {
            return None;
        }
        let b = self.sel_frame()?;
        let reach = reach / self.zoom.max(0.01) as f64;
        [
            ((b.l, b.t), (b.r, b.b)),
            ((b.r, b.t), (b.l, b.b)),
            ((b.r, b.b), (b.l, b.t)),
            ((b.l, b.b), (b.r, b.t)),
        ]
        .into_iter()
        .find(|(corner, _)| dist(*corner, (x, y)) <= reach)
    }

    /// Middle of a side of the selection under the point, as (axis, handle, point on the opposite side).
    fn sel_side(&self, x: f64, y: f64, reach: f64) -> Option<SideHandle> {
        // Same conditions as for the corners; a corner within reach comes first.
        if self.sel.is_empty()
            || self.object_touch.is_some()
            || self.selected_coordinate_system().is_some()
            || self.selected_touch_shape().is_some()
            || self.selected_touch_image().is_some()
            || self.sel_corner(x, y, reach).is_some()
        {
            return None;
        }
        let b = self.sel_frame()?;
        let reach = reach / self.zoom.max(0.01) as f64;
        side_handles(b)
            .into_iter()
            .find(|(_, handle, _)| dist(*handle, (x, y)) <= reach)
    }

    /// Does the selection contain a component (circuit symbol)?
    fn selects_part(&self) -> bool {
        self.elements().iter().any(|e| {
            e.id().is_some_and(|id| self.sel.iter().any(|s| s == id))
                && kritzel_core::schematic::part_of(e).is_some()
        })
    }

    /// Buttons above a selected component (user request 2026-12-02): turn a quarter left, mirror, turn a quarter right.
    /// The free rotation handle sits above the mirror button (user request 2026-12-17). Centers in page coordinates, `None` without a component.
    pub(super) fn part_buttons(&self) -> Option<[(f64, f64); 3]> {
        if self.sel.is_empty()
            || self.lasso.is_some()
            || self.object_touch.is_some()
            || !self.selects_part()
        {
            return None;
        }
        let b = self.sel_frame()?;
        let zoom = self.zoom.max(0.01) as f64;
        // Tablet: finger-sized targets (platform difference, see docs/PLATFORM_DIFFERENCES.md).
        let gap = (if cfg!(target_os = "android") {
            56.0
        } else {
            34.0
        }) / zoom;
        let (x, y) = ((b.l + b.r) / 2.0, b.t - 26.0 / zoom);
        Some([(x - gap, y), (x, y), (x + gap, y)])
    }

    fn part_button_reach(&self) -> f64 {
        (if cfg!(target_os = "android") {
            26.0
        } else {
            14.0
        }) / self.zoom.max(0.01) as f64
    }

    fn part_button_at(&self, x: f32, y: f32) -> Option<usize> {
        let reach = self.part_button_reach();
        self.part_buttons()?
            .iter()
            .position(|center| dist(*center, (x as f64, y as f64)) <= reach)
    }

    pub(super) fn start_part_button(&mut self, x: f32, y: f32) -> bool {
        if self.drawing() {
            return false;
        }
        let Some(index) = self.part_button_at(x, y) else {
            return false;
        };
        self.pointer.part_button = Some(index);
        self.sel_bar = None;
        true
    }

    pub(super) fn move_part_button(&self) -> bool {
        self.pointer.part_button.is_some()
    }

    /// Lifting on the same button does what it shows.
    pub(super) fn finish_part_button(&mut self, x: f32, y: f32) -> bool {
        let Some(index) = self.pointer.part_button.take() else {
            return false;
        };
        if self.part_button_at(x, y) == Some(index) {
            match index {
                0 => self.turn_selection(false, 3),
                1 => self.turn_selection(true, 1),
                _ => self.turn_selection(false, 1),
            }
        }
        true
    }

    /// Rotation handle above the middle of the top edge, if the selection can be rotated. For a component it sits above
    /// the mirror button.
    pub(super) fn rot_handle(&self) -> Option<(f64, f64)> {
        if self.sel.is_empty() || self.lasso.is_some() || self.object_touch.is_some() {
            return None;
        }
        // Tables, charts and Markdown cards are not rotated.
        let only_tables = self.elements().iter().all(|e| {
            !e.id().is_some_and(|id| self.sel.iter().any(|s| s == id))
                || matches!(e, Element::Image(i) if kritzel_core::linked_table::keeps_shape(i))
                // A signal is changed by its own handles; turning it means nothing on its axes. A coordinate system
                // has handles at its axis ends there (user wish 2026-12-14: simple, nothing in the way).
                || matches!(e, Element::Shape(s)
                    if s.k == kritzel_core::signal::KIND || s.extra.contains_key("area"))
                || matches!(e, Element::Diagram(_))
        });
        if only_tables {
            return None;
        }
        if let Some([_, (x, y), _]) = self.part_buttons() {
            // Clear of the button below: both reaches together.
            return Some((x, y - self.part_button_reach() - self.rot_handle_reach()));
        }
        let b = self.sel_frame()?;
        Some(((b.l + b.r) / 2.0, b.t - 26.0 / self.zoom.max(0.01) as f64))
    }

    /// How far from its center the rotation handle can be grabbed. Above a component on the tablet it is as large as
    /// the buttons below it.
    fn rot_handle_reach(&self) -> f64 {
        if cfg!(target_os = "android") && self.selects_part() {
            self.part_button_reach()
        } else {
            12.0 / self.zoom.max(0.01) as f64
        }
    }

    pub(super) fn start_sel_rotate(&mut self, x: f32, y: f32) -> bool {
        if self.drawing() {
            return false;
        }
        let Some(handle) = self.rot_handle() else {
            return false;
        };
        if dist(handle, (x as f64, y as f64)) > self.rot_handle_reach() {
            return false;
        }
        let Some(b) = self.sel_bounds() else {
            return false;
        };
        let targets = self.sel_targets();
        if targets.is_empty() {
            return false;
        }
        let center = ((b.l + b.r) / 2.0, (b.t + b.b) / 2.0);
        let base_degrees = kritzel_core::selection::own_rotation(self.elements(), &targets)
            .unwrap_or(0.0)
            .to_degrees();
        self.pointer.rotate = Some(SelRotate {
            center,
            start: (y as f64 - center.1).atan2(x as f64 - center.0),
            degrees: 0.0,
            base_degrees,
            targets,
        });
        self.sel_bar = None;
        true
    }

    pub(super) fn move_sel_rotate(&mut self, x: f32, y: f32) -> bool {
        let always = self.pointer.mods.shift;
        let Some(rotate) = &mut self.pointer.rotate else {
            return false;
        };
        let angle = (y as f64 - rotate.center.1).atan2(x as f64 - rotate.center.0) - rotate.start;
        let mut degrees = angle.to_degrees();
        degrees = (degrees + 180.0).rem_euclid(360.0) - 180.0;
        rotate.degrees = kritzel_core::selection::snap_turn(rotate.base_degrees, degrees, always);
        true
    }

    pub(super) fn finish_sel_rotate(&mut self, x: f32, y: f32) -> bool {
        if !self.move_sel_rotate(x, y) {
            return false;
        }
        let rotate = self.pointer.rotate.take().expect("Drehen läuft");
        if rotate.degrees.abs() < 0.1 {
            return true;
        }
        let command = Command::Transform {
            transform: Transform {
                anchor_x: rotate.center.0,
                anchor_y: rotate.center.1,
                degrees: rotate.degrees,
                ..Default::default()
            },
        };
        let mark = self.undo.len();
        if let Ok(mut changed) =
            kritzel_core::selection::apply(self.elements(), &self.sel, &command)
            && changed != self.elements()
        {
            self.follow_wires(&mut changed);
            self.snapshot();
            *self.elements_mut() = changed;
            self.selection_scene = None;
            self.invalidate_shapes();
        }
        self.covers_follow(&command, mark);
        true
    }

    /// Grab and drag a corner with mouse, finger or pen; the content scales live.
    pub(super) fn start_sel_scale(&mut self, source: Source, x: f32, y: f32) -> bool {
        if self.drawing() {
            return false;
        }
        let reach = if source == Source::Touch { 17.0 } else { 12.0 };
        let at = (x as f64, y as f64);
        let Some(b) = self.sel_bounds() else {
            return false;
        };
        // Scaling is about the opposite corner (or side) of the selection itself, not of the padded frame drawn
        // around it, and about the line's center, not its outer edge: that corner stays exactly where it is, so a
        // component keeps its place on the grid (user report 2026-12-10).
        let half = self.sel_half_width();
        let pick = |s: f64, lo: f64, hi: f64| if s > 0.0 { hi } else { lo };
        let (axis, anchor, corner, start) =
            if let Some((grab, opposite)) = self.sel_corner(at.0, at.1, reach) {
                let (sx, sy) = (
                    (grab.0 - opposite.0).signum(),
                    (grab.1 - opposite.1).signum(),
                );
                let corner = (
                    pick(sx, b.l, b.r) - sx * half,
                    pick(sy, b.t, b.b) - sy * half,
                );
                let anchor = (
                    pick(-sx, b.l, b.r) + sx * half,
                    pick(-sy, b.t, b.b) + sy * half,
                );
                (None, anchor, corner, dist(anchor, at))
            } else if let Some((axis, handle, opposite)) = self.sel_side(at.0, at.1, reach) {
                let s = [handle.0 - opposite.0, handle.1 - opposite.1][axis].signum();
                let (cx, cy) = b.center();
                let (mut anchor, mut corner) = ((cx, cy), (cx, cy));
                if axis == 0 {
                    anchor.0 = pick(-s, b.l, b.r) + s * half;
                    corner.0 = pick(s, b.l, b.r) - s * half;
                } else {
                    anchor.1 = pick(-s, b.t, b.b) + s * half;
                    corner.1 = pick(s, b.t, b.b) - s * half;
                }
                // Signed distance from the opposite side along the axis.
                let start = [at.0 - anchor.0, at.1 - anchor.1][axis];
                (Some(axis), anchor, corner, start)
            } else {
                return false;
            };
        if start.abs() < 1.0 {
            return false;
        }
        let targets = self.sel_targets();
        if targets.is_empty() {
            return false;
        }
        self.pointer.scale = Some(SelScale {
            anchor,
            corner,
            start,
            factor: 1.0,
            targets,
            axis,
            free: None,
        });
        self.sel_bar = None;
        true
    }

    /// The size handle of the selected coordinate system (`kritzel_core::chart_grips`): its top left corner stays,
    /// the bottom right corner follows the pointer. Width and height change each on its own (`proportional`: one
    /// factor for both, for planes where a circle must stay round); what lies in the chart comes along, and its
    /// signals are redrawn on the stretched axes when the drag ends (`signal::follow`). Never smaller than
    /// `min` (width, height in page points).
    pub(super) fn start_chart_resize(
        &mut self,
        x: f32,
        y: f32,
        proportional: bool,
        min: (f64, f64),
    ) -> bool {
        let Some(b) = self.sel_bounds() else {
            return false;
        };
        let targets = self.sel_targets();
        if targets.is_empty() {
            return false;
        }
        let anchor = (b.l, b.t);
        let corner = (b.r, b.b);
        let start = dist(anchor, (x as f64, y as f64)).max(1.0);
        self.pointer.scale = Some(SelScale {
            anchor,
            corner,
            start,
            factor: 1.0,
            targets,
            axis: None,
            free: (!proportional).then_some(FreeStretch {
                factor_y: 1.0,
                min,
                press: (x as f64, y as f64),
            }),
        });
        self.sel_bar = None;
        true
    }

    /// Running preview of the selection (move, scale, rotate, two fingers), the same for all object kinds.
    pub(super) fn selection_preview(&self) -> Option<Transform> {
        if let Some(scale) = &self.pointer.scale {
            return Some(scale.transform());
        }
        if let Some(rotate) = &self.pointer.rotate {
            return Some(Transform {
                anchor_x: rotate.center.0,
                anchor_y: rotate.center.1,
                degrees: rotate.degrees,
                ..Default::default()
            });
        }
        if let Some(pinch) = &self.pointer.pinch {
            return Some(pinch.tf);
        }
        self.selection_drag_delta().map(|delta| Transform {
            dx: delta.x as f64,
            dy: delta.y as f64,
            ..Default::default()
        })
    }

    /// Does the running preview move this element along?
    pub(super) fn preview_moves(&self, id: &str) -> bool {
        if let Some(scale) = &self.pointer.scale {
            scale.targets.contains(id)
        } else if let Some(rotate) = &self.pointer.rotate {
            rotate.targets.contains(id)
        } else if let Some(pinch) = &self.pointer.pinch {
            pinch.targets.contains(id)
        } else {
            self.selection_drag_moves(id)
        }
    }

    pub(super) fn move_sel_scale(&mut self, x: f32, y: f32) -> bool {
        let Some(scale) = &self.pointer.scale else {
            return false;
        };
        let at = (x as f64, y as f64);
        if let Some(free) = scale.free {
            let (anchor, corner) = (scale.anchor, scale.corner);
            let along = |a: usize, min: f64| {
                let extent = [corner.0 - anchor.0, corner.1 - anchor.1][a];
                if extent.abs() < 1e-6 {
                    return 1.0;
                }
                let moved = [at.0 - free.press.0, at.1 - free.press.1][a];
                ((extent + moved) / extent).clamp(min / extent.abs(), 20.0)
            };
            let (fx, fy) = (along(0, free.min.0), along(1, free.min.1));
            if let Some(scale) = &mut self.pointer.scale {
                scale.factor = fx;
                scale.free = Some(FreeStretch {
                    factor_y: fy,
                    ..free
                });
            }
            return true;
        }
        let now = match scale.axis {
            None => dist(scale.anchor, at),
            Some(axis) => [at.0 - scale.anchor.0, at.1 - scale.anchor.1][axis],
        };
        // Never mirrored: dragging past the opposite side stops at the smallest size.
        let mut factor = (now / scale.start).clamp(0.05, 20.0);
        let (anchor, corner, axis) = (scale.anchor, scale.corner, scale.axis);
        if self.snap_resize && self.snap_enabled {
            factor = self.snapped_scale(factor, anchor, corner, axis);
        }
        if let Some(scale) = &mut self.pointer.scale {
            scale.factor = factor;
        }
        true
    }

    /// The factor adjusted so that the dragged corner lands on a grid line (the nearer of the two axes; a side handle
    /// only its own), if one is within the snap radius. The grid is the one of the settings, also "Papier".
    fn snapped_scale(
        &self,
        factor: f64,
        anchor: (f64, f64),
        corner: (f64, f64),
        axis: Option<usize>,
    ) -> f64 {
        let radius = self.snap_radius_at(16.0);
        let scene = self.with_snap_grid(kritzel_core::snap::Scene::new(&[]));
        let (mut best, mut best_gap) = (factor, radius);
        for a in (0..2).filter(|a| axis.is_none_or(|only| only == *a)) {
            let extent = [corner.0 - anchor.0, corner.1 - anchor.1][a];
            if extent.abs() < 1e-6 {
                continue;
            }
            let from = [anchor.0, anchor.1][a];
            let at = from + extent * factor;
            let line = if a == 0 {
                scene.grid_point(at, 0.0).0
            } else {
                scene.grid_point(0.0, at).1
            };
            let candidate = (line - from) / extent;
            let gap = (candidate - factor).abs() * extent.abs();
            if candidate >= 0.05 && gap < best_gap {
                (best, best_gap) = (candidate, gap);
            }
        }
        best.min(20.0)
    }

    /// Half the thickest line of the selection: the selection's outline lies this far outside the line's center.
    fn sel_half_width(&self) -> f64 {
        self.elements()
            .iter()
            .filter(|e| e.id().is_some_and(|id| self.sel.iter().any(|s| s == id)))
            .map(|e| match e {
                Element::Stroke(s) => s.w,
                Element::Shape(s) => s.w,
                _ => 0.0,
            })
            .fold(0.0, f64::max)
            / 2.0
    }

    pub(super) fn finish_sel_scale(&mut self, x: f32, y: f32) -> bool {
        if !self.move_sel_scale(x, y) {
            return false;
        }
        let scale = self.pointer.scale.take().expect("Skalieren läuft");
        let unchanged_y = scale
            .free
            .is_none_or(|free| (free.factor_y - 1.0).abs() < 1e-3);
        if (scale.factor - 1.0).abs() < 1e-3 && unchanged_y {
            return true;
        }
        let command = Command::Transform {
            transform: scale.transform(),
        };
        let mark = self.undo.len();
        if let Ok(mut changed) =
            kritzel_core::selection::apply(self.elements(), &self.sel, &command)
            && changed != self.elements()
        {
            self.follow_wires(&mut changed);
            self.snapshot();
            *self.elements_mut() = changed;
            self.selection_scene = None;
            self.invalidate_shapes();
        }
        self.covers_follow(&command, mark);
        true
    }

    // ------------------------------------------------------------ Holding and right-click

    /// A pen sample: holding with the finger (resting hand) or an ongoing multi-finger palm contact no longer counts.
    pub(super) fn note_pen_sample(&mut self, ui: &Ui) {
        self.pointer.pen_at = Some(ui.input(|i| i.time));
        self.finger_track = None;
        if self
            .pointer
            .hold
            .as_ref()
            .is_some_and(|hold| hold.source != Source::Stift)
        {
            self.pointer.hold = None;
        }
    }

    /// True if a pen sample or stylus hover occurred within `secs` seconds.
    pub(super) fn palm_likely_within(&self, ui: &Ui, secs: f64) -> bool {
        let now = ui.input(|i| i.time);
        self.pointer.pen_at.is_some_and(|t| now - t < secs)
    }

    /// Is the hand resting? Shortly after the pen, a finger touch is not a hold gesture.
    pub(super) fn palm_likely(&self, ui: &Ui) -> bool {
        self.palm_likely_within(ui, PALM_S)
    }

    /// True when a stylus contact is present in this frame's pen or Android touch events.
    pub(super) fn stylus_touch_active(ui: &Ui, pen: &PenFrame) -> bool {
        if pen.samples.iter().any(|s| s.src == Source::Stift) {
            return true;
        }
        #[cfg(target_os = "android")]
        {
            if ui.input(|i| {
                i.events
                    .iter()
                    .any(|e| matches!(e, egui::Event::Touch { id, .. } if ((id.0 >> 32) & 3) != 0))
            }) {
                return true;
            }
        }
        #[cfg(not(target_os = "android"))]
        let _ = ui;
        false
    }

    pub(super) fn begin_press_hold(
        &mut self,
        ui: &Ui,
        source: Source,
        screen: Pos2,
        x: f32,
        y: f32,
    ) {
        let now = ui.input(|i| i.time);
        if source == Source::Touch && self.pointer.pen_at.is_some_and(|t| now - t < PALM_S) {
            return;
        }
        self.pointer.hold = Some(PressHold {
            source,
            screen,
            since: now,
            x: x as f64,
            y: y as f64,
        });
    }

    /// May a pen held still open the menu? Only while nothing else is running and the stroke is a dot.
    pub(super) fn pen_hold_allowed(&self) -> bool {
        let slop = (TAP_SLOP * 1.5 / self.zoom.max(0.01)) as f64;
        let still = self.live.as_ref().is_none_or(|p| {
            let (x0, y0) = (
                p.first().copied().unwrap_or(0.0),
                p.get(1).copied().unwrap_or(0.0),
            );
            p.chunks(3)
                .all(|c| c.len() < 2 || ((c[0] - x0).powi(2) + (c[1] - y0).powi(2)).sqrt() <= slop)
        });
        still
            && self.pointer.rotate.is_none()
            && self.pointer.scale.is_none()
            && self.pointer.rect.is_none()
            && self.drag_sel.is_none()
            && self.object_touch.is_none()
            && self.shape_touch.is_none()
            && self.text_edit.is_none()
            && self.erase_session.is_none()
    }

    pub(super) fn move_press_hold(&mut self, screen: Pos2) {
        if self
            .pointer
            .hold
            .as_ref()
            .is_some_and(|hold| hold.screen.distance(screen) > TAP_SLOP * 1.5)
        {
            self.pointer.hold = None;
        }
    }

    /// Once per frame: a finger held still opens the menu.
    pub(super) fn tick_press_hold(&mut self, ui: &Ui) {
        let Some(hold) = &self.pointer.hold else {
            return;
        };
        let now = ui.input(|i| i.time);
        let alive = match hold.source {
            // The finger must still be down, and neither pen nor stroke may have come in between.
            Source::Touch => {
                ui.input(|i| i.any_touches())
                    && self.live.is_none()
                    && self.pointer.pen_at.is_none_or(|t| t < hold.since)
            }
            Source::Stift => self.pen_hold_allowed(),
            _ => false,
        };
        if !alive {
            self.pointer.hold = None;
            return;
        }
        if now - hold.since < HOLD_S {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(
                    HOLD_S - (now - hold.since),
                ));
            return;
        }
        let hold = self.pointer.hold.take().expect("Halten läuft");
        if hold.source == Source::Stift {
            // The started dot was not drawing: discard it; on an object open its menu, otherwise the insert menu.
            let zoom = self.zoom;
            self.secondary_click(hold.screen, hold.x as f32, hold.y as f32, zoom);
            return;
        }
        self.pan_from = None;
        self.hand_tap = None;
        self.fling_tracker.clear();
        // Finger on PDF text: select a word (dragging extends), otherwise the page menu.
        if hold.source == Source::Touch && self.begin_pdf_text_hold(hold.x, hold.y) {
            return;
        }
        self.open_canvas_menu(hold.screen, hold.x, hold.y);
    }

    pub(super) fn open_canvas_menu(&mut self, screen: Pos2, x: f64, y: f64) {
        // Read-only: there is nothing to insert.
        if self.read_only {
            return;
        }
        self.pointer.menu = Some(CanvasMenu {
            screen,
            page: self.page_ref().id.clone(),
            x,
            y,
            background: false,
        });
    }

    /// Right-click: on an object its menu, otherwise the insert menu.
    pub(super) fn secondary_click(&mut self, screen: Pos2, x: f32, y: f32, zoom: f32) {
        self.cancel_canvas_input();
        let hit = self
            .query_scene()
            .touch_object_for_context_min(
                x as f64,
                y as f64,
                8.0 / zoom as f64,
                super::object_touch::MIN_TARGET / zoom as f64,
            )
            .map(str::to_owned);
        match hit {
            Some(id) => {
                let locked = self
                    .elements()
                    .iter()
                    .any(|e| e.id() == Some(id.as_str()) && e.locked());
                if locked {
                    self.object_context_locked = Some(id);
                } else if !self.sel.contains(&id) {
                    self.sel = vec![id];
                    self.grow_selection();
                }
                self.object_context = Some(screen);
            }
            None => self.open_canvas_menu(screen, x as f64, y as f64),
        }
    }

    pub(super) fn canvas_menu_ui(&mut self, ui: &Ui, th: &Theme) -> Option<EdAction> {
        let menu = self.pointer.menu.as_ref()?;
        if menu.page != self.page_ref().id {
            self.pointer.menu = None;
            return None;
        }
        let (screen, x, y, background) = (menu.screen, menu.x, menu.y, menu.background);
        let endless = self.is_endless_page();
        let paper = if background && endless {
            let config = self.endless_config();
            Some((config.bg.clone(), config.paper))
        } else {
            None
        };
        let mut open = true;
        let mut paper_change = None;
        let mut back = false;
        let choice = egui::Popup::new(
            ui.scope_id().with("canvas_menu"),
            ui.ctx().clone(),
            screen + vec2(4.0, 4.0),
            ui.layer_id(),
        )
        .kind(egui::PopupKind::Menu)
        .open_bool(&mut open)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .app_menu()
        .frame(menu_frame(ui, th))
        .show(|ui| {
            if let Some((bg, paper)) = &paper {
                // "Hintergrund …" on an endless canvas: its templates and paper colors right here (as in the
                // header bar's "Endlosblatt" menu), with a row back to the entries.
                ui.set_width(super::view::paper_picker_width(ui));
                back = new_menu::row(
                    ui,
                    th,
                    &mut self.text_icons,
                    "a_chevronLeft",
                    t("Zurück"),
                    Extra::default(),
                )
                .clicked();
                menu_separator(ui, th);
                paper_change = super::view::endless_paper_picker(ui, th, bg, *paper);
                return None;
            }
            new_menu::scrolling(ui, 256.0, |ui| self.canvas_menu_items(ui, th))
        })
        .and_then(|response| response.inner);
        let mut act = None;
        if let Some((bg, paper)) = paper_change
            && let Err(error) = self.set_endless_paper(bg, paper)
        {
            act = Some(EdAction::Toast(error));
        }
        if back && let Some(menu) = &mut self.pointer.menu {
            menu.background = false;
        }
        // Background: an endless canvas switches the menu to its templates, a paper page opens the dialog.
        if choice == Some(CanvasAction::Background) && endless {
            if let Some(menu) = &mut self.pointer.menu {
                menu.background = true;
            }
            return act;
        }
        if !open || choice.is_some() {
            self.pointer.menu = None;
        }
        choice
            .and_then(|choice| self.run_canvas_action(choice, ui.ctx(), x, y))
            .or(act)
    }

    fn canvas_menu_items(&mut self, ui: &mut Ui, th: &Theme) -> Option<CanvasAction> {
        use CanvasAction as A;
        let endless = self.is_endless_page();
        // Pages imported from a PDF have the PDF as their background: there is nothing to choose there.
        let pdf_page = self.page_ref().extra.contains_key("src");
        // Compact (user request 2026-11-19, trimmed 2026-12-12): general actions as a row of icons at the top (name
        // and keyboard shortcut in the tooltip), below them what can be inserted at this spot and the page
        // background. Undo/redo, date and task left the menu: they are in the bars. The image and the frame clip
        // (the notebook's "Ausschnitt", used more often than the screen clip) sit up here too.
        let quick = [
            // Always possible: the system clipboard may also have content.
            (A::Paste, "mi_ContentPaste", "Einfügen", "Strg+V", true),
            (A::Image, "r_image", "Bild einfügen", "", true),
            (A::FrameClip, "r_snip", "Ausschnitt mit Rahmen", "", true),
            (
                A::SelectAll,
                "r_lasso",
                "Alles auswählen",
                "Strg+A",
                !self.elements().is_empty(),
            ),
        ];
        // "PDF" only where it can be inserted at a spot (endless notebook), the screen clip only on the desktop.
        let rows = [
            // Not on a comment's writing sheet: no comment inside the comment (user wish 2026-12-12).
            (A::Comment, "a_addComment", "Kommentar", !self.view_locked),
            (A::Text, "r_text", "Text schreiben", true),
            (
                A::ScreenClip,
                "r_screenclip",
                "Bildschirmausschnitt …",
                SCREEN_CLIP,
            ),
            (A::Pdf, "r_pdf", "PDF …", endless),
            (A::MediaClip, "mi_AttachFile", "Audio / Video", true),
        ];
        // The same things as the Insert ribbon (user wish 2026-12-12: Markdown and snippets were missing here).
        let notes = [
            (A::NoteCard, "a_description", "Neue Markdown-Karte"),
            (A::NoteList, "r_folder", "Markdown einfügen …"),
            (A::Blocks, "r_block", "Baustein …"),
        ];
        let data = [
            (A::NewTable("xlsx"), "r_table", "Neue Excel-Tabelle …"),
            (A::NewTable("csv"), "a_description", "Neue CSV-Tabelle …"),
            (A::LinkTable, "r_link", "Vorhandene Datei verknüpfen …"),
            (A::Diagram, "r_diagram", "Koordinatensystem"),
        ];
        let icons = &mut self.text_icons;
        let mut choice = quick_row(ui, icons, th, &quick);
        menu_separator(ui, th);
        menu_caption(ui, th, "Hier einfügen");
        for (action, icon, label, visible) in rows {
            if visible && new_menu::row(ui, th, icons, icon, t(label), Extra::default()).clicked() {
                choice = Some(action);
            }
        }
        menu_separator(ui, th);
        for (icon, label, items) in [
            ("a_description", "Notizen und Bausteine", notes.as_slice()),
            ("r_table", "Tabellen und Diagramme", data.as_slice()),
        ] {
            let trigger = new_menu::row(
                ui,
                th,
                icons,
                icon,
                t(label),
                Extra {
                    unfolded: Some(false),
                    ..Default::default()
                },
            );
            let submenu = SubMenu::new().show(ui, &trigger, |ui| {
                new_menu::scrolling(ui, 240.0, |ui| {
                    let mut selected = None;
                    for &(action, icon, label) in items {
                        if new_menu::row(ui, th, icons, icon, t(label), Extra::default()).clicked()
                        {
                            selected = Some(action);
                            ui.close();
                        }
                    }
                    selected
                })
            });
            if let Some(action) = submenu.and_then(|menu| menu.inner) {
                choice = Some(action);
            }
        }
        if !pdf_page {
            menu_separator(ui, th);
            if new_menu::row(
                ui,
                th,
                icons,
                "a_gridView",
                t("Hintergrund …"),
                Extra::default(),
            )
            .clicked()
            {
                choice = Some(A::Background);
            }
        }
        choice
    }

    fn run_canvas_action(
        &mut self,
        action: CanvasAction,
        ctx: &egui::Context,
        x: f64,
        y: f64,
    ) -> Option<EdAction> {
        use CanvasAction as A;
        if !matches!(action, A::Background | A::FrameClip) {
            self.set_caret(x, y);
        }
        let result = match action {
            A::Paste => {
                self.pending_paste_at = Some((x, y));
                Ok(())
            }
            A::Text => {
                self.select_tool(Tool::Text);
                self.open_text(x, y);
                Ok(())
            }
            A::Image => self.pick_image(ctx),
            A::MediaClip => self.pick_media_clip(ctx),
            A::Pdf => self.pick_pdf(ctx),
            A::LinkTable => self.pick_table(ctx),
            A::Diagram => {
                self.begin_diagram_at(x, y);
                Ok(())
            }
            A::NoteCard => {
                self.new_note_card();
                Ok(())
            }
            A::NoteList => return Some(EdAction::NoteList),
            A::Blocks => return Some(EdAction::BlockGallery),
            A::NewTable(kind) => {
                self.new_table(ctx, kind);
                Ok(())
            }
            A::ScreenClip => return Some(EdAction::ScreenClip),
            A::Comment => {
                self.add_comment_at([x, y]);
                Ok(())
            }
            A::Background => {
                self.open_background_dialog();
                Ok(())
            }
            A::FrameClip => {
                self.set_clip_mode(super::quick_clip::ClipMode::Once);
                Ok(())
            }
            A::SelectAll => {
                self.sel = self
                    .elements()
                    .iter()
                    .filter(|e| !e.locked())
                    .filter_map(|e| e.id().map(str::to_owned))
                    .collect();
                Ok(())
            }
        };
        result.err().map(EdAction::Toast)
    }

    // ------------------------------------------------------------ Drawing

    pub(super) fn paint_pointer(
        &mut self,
        ui: &Ui,
        painter: &egui::Painter,
        th: &Theme,
        view: View,
    ) {
        // Selection rectangle
        if let Some(rect) = &self.pointer.rect {
            let r = Rect::from_two_pos(
                view.to_screen(rect.from.0 as f32, rect.from.1 as f32),
                view.to_screen(rect.to.0 as f32, rect.to.1 as f32),
            );
            painter.rect(
                r,
                CornerRadius::same(2),
                th.acc.gamma_multiply(0.14),
                Stroke::new(1.0, th.acc),
                StrokeKind::Inside,
            );
        }
        // Selection handles: corners for scaling, top for rotating. During a preview only the angle.
        if self.lasso.is_none()
            && self.object_touch.is_none()
            && let Some(b) = self.sel_frame()
        {
            let previewing = self.selection_preview().is_some();
            // A coordinate system has its own handles (move, size, axis ends: `editor_signal`).
            if !previewing
                && self.selected_touch_shape().is_none()
                && self.selected_touch_image().is_none()
                && self.selected_coordinate_system().is_none()
            {
                for (x, y) in [(b.l, b.t), (b.r, b.t), (b.r, b.b), (b.l, b.b)] {
                    let c = view.to_screen(x as f32, y as f32);
                    painter.circle_filled(c, 4.5, th.surface);
                    painter.circle_stroke(c, 4.5, Stroke::new(1.5, th.acc));
                }
                // Side handles: squeeze or stretch in one direction.
                for (axis, (x, y), _) in side_handles(b) {
                    let size = if axis == 0 {
                        vec2(6.0, 14.0)
                    } else {
                        vec2(14.0, 6.0)
                    };
                    let r = Rect::from_center_size(view.to_screen(x as f32, y as f32), size);
                    painter.rect(
                        r,
                        CornerRadius::same(3),
                        th.surface,
                        Stroke::new(1.5, th.acc),
                        StrokeKind::Middle,
                    );
                }
            }
            if let Some(rotate) = &self.pointer.rotate {
                let at = view.to_screen(rotate.center.0 as f32, b.t as f32 - 26.0 / view.zoom);
                let label = format!("{:.0}°", rotate.degrees);
                let galley = painter.layout_no_wrap(
                    crate::i18n::tx(&label),
                    egui::FontId::proportional(12.0),
                    th.onacc,
                );
                let pill =
                    Rect::from_center_size(at + vec2(0.0, -6.0), galley.size() + vec2(12.0, 6.0));
                painter.rect_filled(pill, CornerRadius::same(9), th.acc);
                painter.galley(pill.min + vec2(6.0, 3.0), galley, th.onacc);
            } else if !previewing {
                let buttons = self.part_buttons();
                if let Some(centers) = buttons {
                    let hover = ui.input(|i| i.pointer.hover_pos());
                    paint_part_buttons(
                        painter,
                        th,
                        centers.map(|(x, y)| view.to_screen(x as f32, y as f32)),
                        hover,
                    );
                }
                if let Some((hx, hy)) = self.rot_handle() {
                    let handle = view.to_screen(hx as f32, hy as f32);
                    // The stem starts at the frame, or above the mirror button of a component.
                    let foot = match buttons {
                        Some([_, (x, y), _]) => {
                            view.to_screen(x as f32, y as f32) - vec2(0.0, 11.0)
                        }
                        None => view.to_screen(((b.l + b.r) / 2.0) as f32, b.t as f32),
                    };
                    painter.line_segment([foot, handle], Stroke::new(1.2, th.acc));
                    painter.circle(handle, 7.0, th.surface, Stroke::new(1.5, th.acc));
                    self.text_icons
                        .paint(painter, handle, 10.0, "r_rotate", th.acc);
                }
            }
            if let Some(pos) = ui.input(|i| i.pointer.hover_pos()) {
                let (x, y) = view.to_page(pos);
                if self
                    .rot_handle()
                    .is_some_and(|h| dist(h, (x as f64, y as f64)) <= self.rot_handle_reach())
                    || self.pointer.rotate.is_some()
                {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                } else if let Some((corner, _)) = self.sel_corner(x as f64, y as f64, 12.0) {
                    let diagonal = (corner.0 == b.l) == (corner.1 == b.t);
                    ui.ctx().set_cursor_icon(if diagonal {
                        egui::CursorIcon::ResizeNwSe
                    } else {
                        egui::CursorIcon::ResizeNeSw
                    });
                } else if let Some((axis, ..)) = self.sel_side(x as f64, y as f64, 12.0) {
                    ui.ctx().set_cursor_icon(if axis == 0 {
                        egui::CursorIcon::ResizeHorizontal
                    } else {
                        egui::CursorIcon::ResizeVertical
                    });
                }
            }
        }
        // Lock on locked objects: selected or under the pointer
        let hover = ui
            .input(|i| i.pointer.hover_pos())
            .map(|pos| view.to_page(pos));
        let mut badges = Vec::new();
        for element in self.elements() {
            if !element.locked() {
                continue;
            }
            let Some(b) = kritzel_core::selection::bounds(element) else {
                continue;
            };
            let selected = element
                .id()
                .is_some_and(|id| self.sel.iter().any(|s| s == id));
            let hovered = hover.is_some_and(|(x, y)| {
                (x as f64) >= b.l && (x as f64) <= b.r && (y as f64) >= b.t && (y as f64) <= b.b
            });
            // Setting "immer zeigen" (always show; tablet default): faded; full when selected or under the pointer.
            let faint = self.lock_badge && !selected;
            if selected || hovered || faint {
                let pos = view.to_screen(b.r as f32, b.t as f32) + vec2(-14.0, 14.0);
                badges.push((pos, if faint && !hovered { 0.35 } else { 1.0 }));
            }
        }
        for (c, alpha) in badges {
            painter.circle(
                c,
                11.0,
                th.surface.gamma_multiply(alpha),
                Stroke::new(1.0, th.line2.gamma_multiply(alpha)),
            );
            self.text_icons
                .paint(painter, c, 14.0, "r_lock", th.ink.gamma_multiply(alpha));
        }
        // Insertion caret, blinking
        if let Some((x, y)) = self.caret_point() {
            let now = ui.input(|i| i.time);
            let t = self.pointer.caret.as_ref().map_or(0.0, |caret| {
                let since = caret.since.get().unwrap_or(now);
                caret.since.set(Some(since));
                now - since
            });
            // It stops blinking after a while and stays visible: an endless blink redraws the window all day.
            let blinking = t < CARET_BLINK_S;
            if !blinking || (t * 2.0).floor() as i64 % 2 == 0 {
                let top = view.to_screen(x as f32, y as f32);
                let h = (22.0 * view.zoom).clamp(12.0, 60.0);
                painter.line_segment([top, top + vec2(0.0, h)], Stroke::new(1.6, th.acc));
            }
            if blinking {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(500));
            }
        }
    }
}

/// Frame of the menus on the canvas, like the ribbon dropdowns.
pub(crate) fn menu_frame(ui: &Ui, th: &Theme) -> egui::Frame {
    egui::Frame::popup(ui.style())
        .fill(th.surface)
        .stroke(Stroke::new(1.0, th.line2))
        .corner_radius(12)
        .inner_margin(6)
}

/// Screen clip from other programs exists on the desktop only (`screen_clip.rs`).
const SCREEN_CLIP: bool = !cfg!(any(target_arch = "wasm32", target_os = "android"));

/// Smallest width of a menu on the canvas.
const MENU_MIN_W: f32 = 132.0;

/// Width of a menu with these rows (label, hint): as wide as its longest entry. Without this, rows that fill
/// `available_width` would stretch an `egui::Area` to its 600-point default size (user feedback 2026-11-19:
/// "braucht horizontal zu viel Platz").
pub(crate) fn menu_width<'a>(ui: &Ui, rows: impl IntoIterator<Item = (&'a str, &'a str)>) -> f32 {
    rows.into_iter()
        .map(|(label, hint)| row_width(ui, label, hint))
        .fold(MENU_MIN_W, f32::max)
}

/// Width of a menu of [`menu_toggle`] rows: the longest label plus its switch. With a fixed width that is too
/// narrow, the longest row grows past it and its switch no longer lines up with the others (user report
/// 2026-12-15, "Leseansicht").
pub(crate) fn toggle_menu_width<'a>(ui: &Ui, labels: impl IntoIterator<Item = &'a str>) -> f32 {
    labels
        .into_iter()
        .map(|label| row_width(ui, label, "") + TOGGLE_W)
        .fold(MENU_MIN_W, f32::max)
}

/// Room of the switch at the end of a [`menu_toggle`] row.
const TOGGLE_W: f32 = 52.0;

/// Width one row needs: icon column, label, gap and hint, right padding.
fn row_width(ui: &Ui, label: &str, hint: &str) -> f32 {
    let text = |s: &str, f: egui::FontId| {
        ui.painter()
            .layout_no_wrap(crate::i18n::tx(s), f, Color32::WHITE)
            .size()
            .x
    };
    let mut w = 40.0 + text(label, font(13.0, W::Medium)) + 14.0;
    if !hint.is_empty() {
        w += 18.0 + text(hint, font(11.5, W::Regular));
    }
    w.ceil()
}

/// Small muted caption above a group of rows.
pub(crate) fn menu_caption(ui: &mut Ui, th: &Theme, text: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
    ui.painter().text(
        pos2(r.left() + 10.0, r.center().y + 1.0),
        Align2::LEFT_CENTER,
        crate::i18n::tx(text),
        font(11.0, W::Medium),
        th.muted,
    );
}

/// Shortcuts at the top of the canvas menu, also reachable as individually labelled buttons.
fn quick_row(
    ui: &mut Ui,
    icons: &mut Icons,
    th: &Theme,
    entries: &[(CanvasAction, &'static str, &'static str, &'static str, bool)],
) -> Option<CanvasAction> {
    // Use the same 48 dp touch target as the Android menu rows below.
    let height = if cfg!(target_os = "android") {
        48.0
    } else {
        34.0
    };
    let mut chosen = None;
    let gap = 2.0;
    let n = entries.len() as f32;
    let w = ((ui.available_width() - gap * (n - 1.0)) / n).max(28.0);
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    for (i, &(action, icon, label, keys, enabled)) in entries.iter().enumerate() {
        let rect = Rect::from_min_size(row.min + vec2(i as f32 * (w + gap), 0.0), vec2(w, height));
        let response = ui.interact(
            rect,
            ui.scope_id().with(("canvas_quick", action)),
            if enabled {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        let label = t(label);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
        if enabled && (response.hovered() || response.has_focus()) {
            ui.painter()
                .rect_filled(rect, CornerRadius::same(8), th.hover());
        }
        let fg = if enabled {
            th.ink
        } else {
            th.ink.gamma_multiply(0.3)
        };
        icons.paint(ui.painter(), rect.center(), 18.0, icon, fg);
        if enabled && response.clicked() {
            chosen = Some(action);
        }
        let keys = crate::theme::key_hint(keys);
        if keys.is_empty() {
            response.on_hover_text(label);
        } else {
            response.on_hover_text(format!("{label} ({keys})"));
        }
    }
    chosen
}

pub(crate) fn menu_separator(ui: &mut Ui, th: &Theme) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.0), Sense::hover());
    ui.painter().line_segment(
        [
            pos2(r.left() + 8.0, r.center().y),
            pos2(r.right() - 8.0, r.center().y),
        ],
        Stroke::new(1.0, th.line),
    );
}

/// Row with icon, label and a switch on the right (a mode or a view that is on or off). Click toggles.
pub(super) fn menu_toggle(
    ui: &mut Ui,
    icons: &mut Icons,
    th: &Theme,
    icon: &'static str,
    label: &str,
    on: bool,
) -> egui::Response {
    menu_toggle_ex(ui, icons, th, icon, label, on, None, 0.0)
}

/// [`menu_toggle`] for a switch that depends on another: `indent` moves it right, and `blocked` (the reason) greys it
/// out so that it does not react and shows the reason as its tooltip.
#[allow(clippy::too_many_arguments)]
pub(super) fn menu_toggle_ex(
    ui: &mut Ui,
    icons: &mut Icons,
    th: &Theme,
    icon: &'static str,
    label: &str,
    on: bool,
    blocked: Option<&str>,
    indent: f32,
) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(
        vec2(
            ui.available_width()
                .max(row_width(ui, label, "") + TOGGLE_W + indent),
            34.0,
        ),
        if blocked.is_some() {
            Sense::hover()
        } else {
            Sense::click()
        },
    );
    if blocked.is_none() && resp.hovered() {
        ui.painter()
            .rect_filled(r, CornerRadius::same(8), th.hover());
    }
    let fade = if blocked.is_some() { 0.4 } else { 1.0 };
    icons.paint(
        ui.painter(),
        pos2(r.left() + 20.0 + indent, r.center().y),
        18.0,
        icon,
        th.ink.gamma_multiply(fade),
    );
    ui.painter().text(
        pos2(r.left() + 40.0 + indent, r.center().y),
        Align2::LEFT_CENTER,
        crate::i18n::tx(label),
        font(13.0, W::Medium),
        th.ink.gamma_multiply(fade),
    );
    // Switch: the same pill as on the settings page (accent when on, sliding knob).
    let switch_th = Theme {
        acc: th.acc.gamma_multiply(fade),
        line2: th.line2.gamma_multiply(fade),
        onacc: th.onacc.gamma_multiply(fade),
        surface: th.surface.gamma_multiply(fade),
        ..*th
    };
    crate::settings_ui::paint_toggle(
        ui,
        &switch_th,
        pos2(r.right() - 29.0, r.center().y),
        resp.id,
        on,
    );
    match blocked {
        Some(why) => resp.on_hover_text(crate::i18n::tx(why)),
        None => resp.on_hover_text(crate::i18n::tx(label)),
    }
}

/// One row with a label and a few choices side by side (one of them is chosen). Returns the index clicked; with
/// `blocked` (the reason) the row is greyed out and does not react.
pub(super) fn menu_segments(
    ui: &mut Ui,
    th: &Theme,
    label: &str,
    options: &[&str],
    chosen: usize,
    blocked: Option<&str>,
) -> Option<usize> {
    let width = ui.available_width();
    // Touch targets of 48 points on the tablet.
    let height = if cfg!(target_os = "android") {
        48.0
    } else {
        34.0
    };
    let fade = if blocked.is_some() { 0.4 } else { 1.0 };
    // Cells as wide as the widest word plus room on both sides (user test 2026-12-18: with a fixed 54 pt "Nur
    // Achsen" touched the edge while "Keins" floated); when the row is too narrow for the caption beside them, the
    // caption goes above and the cells share the whole width.
    let words: Vec<String> = options
        .iter()
        .map(|o| crate::i18n::tx(o).to_owned())
        .collect();
    let widest = words
        .iter()
        .map(|w| {
            ui.painter()
                .layout_no_wrap(w.clone(), font(12.0, W::Semi), th.ink)
                .size()
                .x
        })
        .fold(0.0_f32, f32::max);
    let caption = crate::i18n::tx(label).to_owned();
    let caption_w = ui
        .painter()
        .layout_no_wrap(caption.clone(), font(13.0, W::Medium), th.ink)
        .size()
        .x;
    let n = options.len().max(1) as f32;
    let cell_w = segment_width(widest);
    let beside = caption_w + 22.0 + cell_w * n + 6.0 <= width;
    let (r, resp) = ui.allocate_exact_size(
        vec2(width, if beside { height } else { height + 22.0 }),
        Sense::hover(),
    );
    ui.painter().text(
        if beside {
            pos2(r.left() + 10.0, r.center().y)
        } else {
            pos2(r.left() + 10.0, r.top() + 11.0)
        },
        Align2::LEFT_CENTER,
        caption,
        font(13.0, W::Medium),
        th.ink.gamma_multiply(fade),
    );
    let (left, seg_w, top) = if beside {
        (r.right() - 6.0 - cell_w * n, cell_w, r.top() + 4.0)
    } else {
        (r.left() + 6.0, (r.width() - 12.0) / n, r.top() + 26.0)
    };
    let mut clicked = None;
    for (i, option) in words.iter().enumerate() {
        let cell = Rect::from_min_size(
            pos2(left + seg_w * i as f32, top),
            vec2(seg_w, height - 8.0),
        );
        let hit = ui.interact(
            cell,
            ui.scope_id().with(("segments", label, i)),
            if blocked.is_some() {
                Sense::hover()
            } else {
                Sense::click()
            },
        );
        let on = i == chosen;
        if on {
            ui.painter()
                .rect_filled(cell, CornerRadius::same(7), th.acc.gamma_multiply(fade));
        } else if blocked.is_none() && hit.hovered() {
            ui.painter()
                .rect_filled(cell, CornerRadius::same(7), th.hover());
        }
        ui.painter().text(
            cell.center(),
            Align2::CENTER_CENTER,
            option,
            font(12.0, if on { W::Semi } else { W::Medium }),
            if on {
                Color32::WHITE.gamma_multiply(fade)
            } else {
                th.ink.gamma_multiply(fade)
            },
        );
        if hit.clicked() {
            clicked = Some(i);
        }
    }
    if let Some(why) = blocked {
        resp.on_hover_text(crate::i18n::tx(why));
    }
    clicked
}

/// Width of one segment cell whose widest word is `widest` points wide: 11 points of room on each side, at
/// least 44.
pub(super) fn segment_width(widest: f32) -> f32 {
    (widest + 22.0).max(44.0)
}

/// Row of one choice in a group (mode, option): a check mark in the icon column when chosen, the label in the
/// accent color then. Same size and font as [`menu_row`]; 44 points high on the tablet (touch target).
pub(crate) fn menu_choice(
    ui: &mut Ui,
    icons: &mut Icons,
    th: &Theme,
    label: &str,
    on: bool,
) -> egui::Response {
    let height = if cfg!(target_os = "android") {
        44.0
    } else {
        32.0
    };
    let (r, resp) = ui.allocate_exact_size(
        vec2(ui.available_width().max(row_width(ui, label, "")), height),
        Sense::click(),
    );
    if resp.hovered() {
        ui.painter()
            .rect_filled(r, CornerRadius::same(8), th.hover());
    }
    let fg = if on { th.acc } else { th.ink };
    if on {
        icons.paint(
            ui.painter(),
            pos2(r.left() + 20.0, r.center().y),
            18.0,
            "m_check",
            fg,
        );
    }
    ui.painter().text(
        pos2(r.left() + 40.0, r.center().y),
        Align2::LEFT_CENTER,
        crate::i18n::tx(label),
        font(13.0, if on { W::Semi } else { W::Medium }),
        fg,
    );
    resp
}

/// Row with icon, label and a subtle hint on the right (keyboard shortcut).
pub(crate) fn menu_row(
    ui: &mut Ui,
    icons: &mut Icons,
    th: &Theme,
    icon: &'static str,
    label: &str,
    hint: &str,
    enabled: bool,
) -> egui::Response {
    row_at(ui, icons, th, (icon, label, hint), enabled, 32.0, false)
}

/// Menu entry that can also be the one chosen with the arrow keys (`marked`), e.g. in a menu that follows typing.
/// 44 dp tall on the tablet.
pub(crate) fn menu_row_marked(
    ui: &mut Ui,
    icons: &mut Icons,
    th: &Theme,
    icon: &'static str,
    label: &str,
    hint: &str,
    marked: bool,
) -> egui::Response {
    let height = if cfg!(target_os = "android") {
        44.0
    } else {
        32.0
    };
    let resp = row_at(ui, icons, th, (icon, label, hint), true, height, marked);
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, true, marked, crate::i18n::tx(label))
    });
    resp
}

fn row_at(
    ui: &mut Ui,
    icons: &mut Icons,
    th: &Theme,
    (icon, label, hint): (&'static str, &str, &str),
    enabled: bool,
    height: f32,
    marked: bool,
) -> egui::Response {
    // As wide as the menu (set by the caller with `menu_width`), at least as wide as this row's own text.
    let (r, resp) = ui.allocate_exact_size(
        vec2(ui.available_width().max(row_width(ui, label, hint)), height),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    if enabled && (resp.hovered() || marked) {
        ui.painter()
            .rect_filled(r, CornerRadius::same(8), th.hover());
    }
    let fg = if enabled {
        th.ink
    } else {
        th.ink.gamma_multiply(0.38)
    };
    let danger = matches!(icon, "r_del" | "mi_Delete");
    let fg = if danger && enabled { th.err } else { fg };
    icons.paint(
        ui.painter(),
        pos2(r.left() + 20.0, r.center().y),
        18.0,
        icon,
        fg,
    );
    ui.painter().text(
        pos2(r.left() + 40.0, r.center().y),
        Align2::LEFT_CENTER,
        crate::i18n::tx(label),
        font(13.0, W::Medium),
        fg,
    );
    if !hint.is_empty() {
        ui.painter().text(
            pos2(r.right() - 10.0, r.center().y),
            Align2::RIGHT_CENTER,
            crate::i18n::tx(hint),
            font(11.5, W::Regular),
            th.muted,
        );
    }
    resp
}

#[cfg(test)]
mod tests {
    use super::super::test_util::{editor_with, frame_with};
    use super::*;
    use crate::pen::{Phase, Sample};

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "Windowless GPU capture"]
    fn canvas_menu_snapshot() {
        use crate::qa_render;
        let ctx = egui::Context::default();
        let th = &Theme::DARK;
        crate::theme::install_fonts(&ctx);
        th.apply(&ctx);
        crate::i18n::set(crate::i18n::from_setting("de"));
        let mut editor = editor_with(serde_json::json!([]), Tool::Hand);
        editor.file.meta.pages[0].endless = Some(true);
        editor.open_canvas_menu(pos2(162.0, 53.0), 20.0, 20.0);
        let (w, h) = (736.0, 384.0);
        let mut output = None;
        for frame in 0..8 {
            if let Some(out) = output.as_mut() {
                qa_render::upload(out);
            }
            let mut input = qa_render::input(w, h, frame);
            if frame == 3 {
                input
                    .events
                    .push(egui::Event::PointerMoved(pos2(215.0, 283.0)));
            }
            output = Some(ctx.run_ui(input, |ui| {
                let p = ui.painter();
                p.rect_filled(ui.max_rect(), 0.0, Color32::from_gray(249));
                for x in (0..w as u32).step_by(20) {
                    p.vline(
                        x as f32,
                        ui.max_rect().y_range(),
                        Stroke::new(1.0, Color32::from_rgb(221, 230, 242)),
                    );
                }
                for y in (0..h as u32).step_by(20) {
                    p.hline(
                        ui.max_rect().x_range(),
                        y as f32,
                        Stroke::new(1.0, Color32::from_rgb(221, 230, 242)),
                    );
                }
                editor.canvas_menu_ui(ui, th);
            }));
        }
        qa_render::save(&ctx, output.unwrap(), w, h, "canvas-context-menu");
    }

    fn mouse(phase: Phase, pos: Pos2) -> Sample {
        Sample {
            time_ms: None,
            src: Source::Maus,
            phase,
            pos,
            pressure: 0.5,
            captured_at: None,
        }
    }

    fn images() -> Editor {
        let mut ed = editor_with(
            serde_json::json!([
                {"t":"i","id":"a","x":100,"y":100,"w":100,"h":100,"file":"a.png"},
                {"t":"i","id":"b","x":100,"y":250,"w":100,"h":100,"file":"b.png"},
                {"t":"i","id":"c","x":100,"y":400,"w":100,"h":100,"file":"c.png"}
            ]),
            Tool::Pen("FOUNTAIN"),
        );
        ed.stylus_only = true;
        ed.zoom = 1.0;
        ed.offset = Vec2::ZERO;
        ed
    }

    fn click(ed: &mut Editor, ctx: &egui::Context, pos: Pos2) {
        frame_with(ed, ctx, vec![], vec![mouse(Phase::Down, pos)]);
        frame_with(ed, ctx, vec![], vec![mouse(Phase::Up, pos)]);
    }

    #[test]
    fn mouse_clicks_select_objects_and_modifiers_extend_the_selection() {
        let mut ed = images();
        let ctx = egui::Context::default();
        click(&mut ed, &ctx, pos2(150.0, 150.0));
        assert_eq!(ed.sel, ["a"]);
        assert!(ed.elements().len() == 3 && !ed.dirty, "Maus zeichnet nicht");
        ed.pointer.mods = egui::Modifiers::SHIFT;
        assert_eq!(ed.click_selection("c", ed.sel.clone()), ["a", "b", "c"]);
        ed.pointer.mods = egui::Modifiers::COMMAND;
        assert_eq!(
            ed.click_selection("b", vec!["a".into(), "b".into(), "c".into()]),
            ["a", "c"]
        );
    }

    #[test]
    fn dragging_on_free_space_selects_with_a_rectangle_also_locked_objects() {
        let mut ed = images();
        if let Element::Image(image) = &mut ed.elements_mut()[2] {
            image.lk = Some(true);
        }
        let ctx = egui::Context::default();
        frame_with(
            &mut ed,
            &ctx,
            vec![],
            vec![mouse(Phase::Down, pos2(40.0, 220.0))],
        );
        frame_with(
            &mut ed,
            &ctx,
            vec![],
            vec![mouse(Phase::Move, pos2(300.0, 450.0))],
        );
        frame_with(
            &mut ed,
            &ctx,
            vec![],
            vec![mouse(Phase::Up, pos2(300.0, 450.0))],
        );
        assert_eq!(ed.sel, ["b", "c"]);
        // Unlock via the selection bar: everything in the selection.
        ed.lock_sel();
        assert!(ed.elements().iter().all(|e| !e.locked()));
        // A click on empty space sets the insertion caret and clears the selection.
        click(&mut ed, &ctx, pos2(500.0, 120.0));
        assert!(ed.sel.is_empty());
        let (x, y) = ed.caret_point().unwrap();
        assert!((x - 500.0).abs() < 1.0 && (y - 120.0).abs() < 1.0);
    }

    #[test]
    fn corner_drag_scales_the_whole_selection_around_the_opposite_corner() {
        let mut ed = images();
        ed.sel = vec!["a".into(), "b".into()];
        let ctx = egui::Context::default();
        // Drag the bottom right corner of the selection (including the 6 point margin) outward: the opposite corner
        // is the selection's own top left corner (100, 100), so doubling the distance from it gives 312, 612.
        let corner = pos2(206.0, 356.0);
        frame_with(&mut ed, &ctx, vec![], vec![mouse(Phase::Down, corner)]);
        frame_with(
            &mut ed,
            &ctx,
            vec![],
            vec![mouse(Phase::Move, pos2(312.0, 612.0))],
        );
        frame_with(
            &mut ed,
            &ctx,
            vec![],
            vec![mouse(Phase::Up, pos2(312.0, 612.0))],
        );
        let Element::Image(a) = &ed.elements()[0] else {
            panic!()
        };
        assert!((a.w - 200.0).abs() < 2.0, "{}", a.w);
        assert_eq!(
            (a.x, a.y),
            (100.0, 100.0),
            "the opposite corner stays where it is"
        );
        assert!(!ed.undo.is_empty());
    }

    #[test]
    fn dragging_a_corner_handle_keeps_the_opposite_corner_and_snaps_the_dragged_one_to_the_grid() {
        // A "component": a rectangle with its top-left corner on the grid (step 20), 2 points thick.
        let mut ed = editor_with(
            serde_json::json!([
                {"t":"f","id":"r","k":"RECT","pen":"BALLPOINT","c":0,"w":2,"p":[100,100,160,180]},
                {"t":"f","id":"s","k":"LINE","pen":"BALLPOINT","c":0,"w":2,"p":[160,140,180,140]}
            ]),
            Tool::Pen("FOUNTAIN"),
        );
        ed.stylus_only = true;
        ed.zoom = 1.0;
        ed.offset = Vec2::ZERO;
        ed.snap_enabled = true;
        ed.snap_resize = true;
        ed.snap_grid = 20.0;
        ed.sel = vec!["r".into(), "s".into()];
        let ctx = egui::Context::default();
        frame_with(&mut ed, &ctx, vec![], vec![]);
        let b = ed.sel_frame().unwrap();
        assert!(ed.start_sel_scale(Source::Stift, b.r as f32, b.b as f32));
        // Drag the bottom-right handle to about twice the size; the snap radius is a few points.
        assert!(ed.finish_sel_scale(
            (b.l + (b.r - b.l) * 2.0 + 3.0) as f32,
            (b.t + (b.b - b.t) * 2.0 + 3.0) as f32
        ));
        let Element::Shape(r) = &ed.elements()[0] else {
            panic!()
        };
        let grid = |v: f64| ((v / 20.0).round() * 20.0 - v).abs() < 0.2;
        // The fixed corner is exactly where it was.
        assert!(
            (r.p[0] - 100.0).abs() < 0.01 && (r.p[1] - 100.0).abs() < 0.01,
            "{:?}",
            r.p
        );
        // The dragged corner lies on a grid line in at least one direction.
        assert!(grid(r.p[2]) || grid(r.p[3]), "{:?}", r.p);
        // With the switch off nothing snaps and the corner is still fixed.
        ed.do_undo();
        ed.sel = vec!["r".into(), "s".into()];
        ed.snap_resize = false;
        frame_with(&mut ed, &ctx, vec![], vec![]);
        let b = ed.sel_frame().unwrap();
        assert!(ed.start_sel_scale(Source::Stift, b.r as f32, b.b as f32));
        assert!(ed.finish_sel_scale(
            (b.l + (b.r - b.l) * 2.0 + 3.0) as f32,
            (b.t + (b.b - b.t) * 2.0 + 3.0) as f32
        ));
        let Element::Shape(r) = &ed.elements()[0] else {
            panic!()
        };
        assert!(
            (r.p[0] - 100.0).abs() < 0.01 && (r.p[1] - 100.0).abs() < 0.01,
            "{:?}",
            r.p
        );
        assert!(!(grid(r.p[2]) && grid(r.p[3])), "{:?}", r.p);
    }
    #[test]
    fn a_side_handle_stretches_the_selection_in_one_direction() {
        let mut ed = images();
        ed.sel = vec!["a".into(), "b".into()];
        let ctx = egui::Context::default();
        frame_with(&mut ed, &ctx, vec![], vec![]);
        let b = ed.sel_frame().unwrap();
        let (mx, my) = b.center();
        let Element::Image(before) = ed.elements()[0].clone() else {
            panic!()
        };
        assert!(ed.start_sel_scale(Source::Stift, b.r as f32, my as f32));
        let left = ed.sel_bounds().unwrap().l;
        assert!(ed.finish_sel_scale((left + (b.r - left) * 0.5) as f32, my as f32));
        let Element::Image(after) = ed.elements()[0].clone() else {
            panic!()
        };
        assert!((after.w - before.w * 0.5).abs() < 0.1, "{}", after.w);
        assert_eq!(after.h, before.h);
        // Bottom side: only the height.
        let b = ed.sel_frame().unwrap();
        assert!(ed.start_sel_scale(Source::Stift, b.center().0 as f32, b.b as f32));
        let top = ed.sel_bounds().unwrap().t;
        assert!(ed.finish_sel_scale(mx as f32, (top + (b.b - top) * 1.5) as f32));
        let Element::Image(tall) = &ed.elements()[0] else {
            panic!()
        };
        assert_eq!(tall.w, after.w);
        assert!((tall.h - before.h * 1.5).abs() < 0.1, "{}", tall.h);
    }

    #[test]
    fn typing_after_a_click_on_free_space_starts_a_text_field_there() {
        let mut ed = images();
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        click(&mut ed, &ctx, pos2(400.0, 300.0));
        assert!(ed.caret_point().is_some());
        frame_with(
            &mut ed,
            &ctx,
            vec![egui::Event::Text("Hallo".into())],
            vec![],
        );
        let draft = ed.text_edit.as_ref().expect("Textfeld offen");
        assert_eq!(draft.value.text, "Hallo");
        assert!((draft.value.x - 400.0).abs() < 1.0);
        assert!(ed.tool == Tool::Text && ed.caret_point().is_none());
    }

    #[test]
    fn right_click_on_free_space_opens_the_paste_menu() {
        let mut ed = images();
        ed.secondary_click(pos2(600.0, 300.0), 600.0, 300.0, 1.0);
        assert!(ed.pointer.menu.is_some());
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        frame_with(&mut ed, &ctx, vec![], vec![]);
        assert!(
            ed.pointer.menu.is_some(),
            "Menü bleibt offen und wird gezeichnet"
        );
        ed.pointer.menu = None;
        ed.secondary_click(pos2(150.0, 150.0), 150.0, 150.0, 1.0);
        assert!(ed.object_context.is_some());
        assert_eq!(ed.sel, ["a"]);
    }

    /// Screen rectangle of the open canvas menu (the only foreground area in these tests).
    fn canvas_menu_rect(ctx: &egui::Context) -> Rect {
        ctx.memory(|m| {
            m.areas()
                .visible_layer_ids()
                .into_iter()
                .filter(|layer| layer.order == egui::Order::Foreground)
                .find_map(|layer| m.area_rect(layer.id))
        })
        .expect("Kontextmenü sichtbar")
    }

    /// Mouse click with egui events (the menu is an egui area, not the canvas).
    fn menu_click(ed: &mut Editor, ctx: &egui::Context, pos: Pos2) {
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame_with(
            ed,
            ctx,
            vec![egui::Event::PointerMoved(pos), button(true)],
            vec![],
        );
        frame_with(ed, ctx, vec![button(false)], vec![]);
    }

    /// Opens the canvas menu and draws it twice (the area knows its size from the second frame on).
    fn open_menu(ed: &mut Editor, ctx: &egui::Context) -> Rect {
        ed.secondary_click(pos2(300.0, 200.0), 300.0, 200.0, 1.0);
        frame_with(ed, ctx, vec![], vec![]);
        frame_with(ed, ctx, vec![], vec![]);
        canvas_menu_rect(ctx)
    }

    /// User request 2026-12-12: the frame clip is an icon in the top row of the canvas menu and arms the frame for
    /// the next drag on the page.
    #[test]
    fn frame_clip_icon_in_the_canvas_menu_arms_the_frame() {
        let mut ed = images();
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let menu = open_menu(&mut ed, &ctx);
        // Top row: paste, image, frame clip, select all; the frame clip is the second icon from the right.
        let icon_w = (menu.width() - 12.0 - 3.0 * 2.0) / 4.0;
        menu_click(
            &mut ed,
            &ctx,
            pos2(
                menu.right() - 6.0 - icon_w - 2.0 - icon_w / 2.0,
                menu.top() + 6.0 + 17.0,
            ),
        );
        assert_eq!(ed.clip_mode, super::super::quick_clip::ClipMode::Once);
        assert!(ed.pointer.menu.is_none(), "Menü schliesst sich");
    }

    /// The screen clip is a row of "Hier einfügen", and the menu passes it on to the app (before, the editor dropped
    /// every action but a toast, so the screen clip did nothing).
    #[test]
    fn screen_clip_row_in_the_canvas_menu_reaches_the_app() {
        let mut ed = images();
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let menu = open_menu(&mut ed, &ctx);
        // From the bottom (paper page, so no "PDF …"): "Hintergrund …", the separator, "Tabellen und Diagramme",
        // "Notizen und Bausteine", the separator, "Audio / Video", then the screen clip row. Rows are 34 high, 1
        // apart (`new_menu::scrolling`), a separator takes 9.
        let (row, gap, sep) = (34.0, 1.0, 9.0);
        let y = menu.bottom()
            - 6.0
            - row
            - gap
            - sep
            - 3.0 * gap
            - 2.0 * row
            - sep
            - 2.0 * gap
            - row
            - row / 2.0;
        menu_click(&mut ed, &ctx, pos2(menu.center().x, y));
        assert!(
            matches!(ed.pending_action, Some(EdAction::ScreenClip)),
            "Bildschirmausschnitt geht an die App"
        );
        assert!(ed.pointer.menu.is_none(), "Menü schliesst sich");
    }

    /// "Hintergrund …" (last row): a paper page opens the page background dialog, an endless canvas shows its
    /// templates and paper colors in the menu itself.
    #[test]
    fn background_row_opens_the_dialog_on_paper_and_the_templates_on_an_endless_canvas() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let mut ed = images();
        let menu = open_menu(&mut ed, &ctx);
        menu_click(
            &mut ed,
            &ctx,
            pos2(menu.center().x, menu.bottom() - 6.0 - 16.0),
        );
        assert!(ed.media.bg_dialog.is_some(), "Seitenhintergrund offen");
        assert!(ed.pointer.menu.is_none());

        let meta: kritzel_core::DocMeta = serde_json::from_value(serde_json::json!({
            "id": "e", "title": "Endlos", "pages": [kritzel_core::endless::new_page("ep".into())]
        }))
        .unwrap();
        let mut ed = Editor::new(kritzel_core::KritzelFile::new(meta), None);
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let menu = open_menu(&mut ed, &ctx);
        menu_click(
            &mut ed,
            &ctx,
            pos2(menu.center().x, menu.bottom() - 6.0 - 16.0),
        );
        assert!(
            ed.media.bg_dialog.is_none(),
            "kein Dialog auf der Endlosfläche"
        );
        assert!(
            ed.pointer.menu.as_ref().is_some_and(|m| m.background),
            "Menü zeigt die Vorlagen"
        );
        // The last chip of the template row ("Gepunktet") changes the canvas right away; the menu stays open.
        frame_with(&mut ed, &ctx, vec![], vec![]);
        let menu = canvas_menu_rect(&ctx);
        menu_click(
            &mut ed,
            &ctx,
            pos2(
                menu.left() + 6.0 + 8.0 + 3.0 * 60.0 + 28.0,
                menu.top() + 6.0 + 32.0 + 9.0 + 20.0 + 2.0 + 14.0,
            ),
        );
        assert_eq!(ed.endless_config().bg, "DOTS");
        assert!(
            ed.pointer.menu.is_some(),
            "Menü bleibt für weitere Wahl offen"
        );
    }

    /// User request 2026-12-12: resting the mouse on an icon of the top row shows its name as a tooltip.
    #[test]
    fn icons_in_the_canvas_menu_show_a_tooltip() {
        let mut ed = images();
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        ed.secondary_click(pos2(300.0, 200.0), 300.0, 200.0, 1.0);
        frame_at(&mut ed, &ctx, 1.0, vec![], vec![]);
        frame_at(&mut ed, &ctx, 1.05, vec![], vec![]);
        let menu = canvas_menu_rect(&ctx);
        let icon = pos2(menu.left() + 6.0 + 10.0, menu.top() + 6.0 + 17.0);
        frame_at(
            &mut ed,
            &ctx,
            1.1,
            vec![egui::Event::PointerMoved(icon)],
            vec![],
        );
        let mut shown = false;
        for t in (1200..=2600).step_by(100) {
            frame_at(&mut ed, &ctx, t as f64 / 1000.0, vec![], vec![]);
            shown |= ctx.memory(|m| {
                m.areas()
                    .visible_layer_ids()
                    .iter()
                    .any(|layer| layer.order == egui::Order::Tooltip)
            });
        }
        assert!(shown, "Tooltip erscheint");
    }

    /// A page imported from a PDF keeps its PDF as background: the menu has no "Hintergrund …" row there.
    #[test]
    fn pdf_pages_have_no_background_row() {
        let height = |src: bool| {
            let mut ed = images();
            if src {
                let id = ed.page_ref().id.clone();
                ed.file
                    .meta
                    .pages
                    .iter_mut()
                    .find(|p| p.id == id)
                    .unwrap()
                    .extra
                    .insert("src".into(), serde_json::json!("a.pdf"));
            }
            let ctx = egui::Context::default();
            crate::theme::install_fonts(&ctx);
            open_menu(&mut ed, &ctx).height()
        };
        assert!(height(true) + 32.0 < height(false));
    }

    /// User request 2026-12-02: a selected component has buttons for a quarter turn left and right and for mirroring.
    /// User request 2026-12-17: the free rotation handle stays, above the mirror button.
    #[test]
    fn a_selected_component_has_turn_and_mirror_buttons_below_the_rotation_handle() {
        let mut ed = editor_with(
            serde_json::json!([
                {"t":"s","id":"a","pen":"BALLPOINT","c":-16777216,"w":1.2,"p":[100,200,0.5,300,200,0.5],"part":"c1"},
                {"t":"s","id":"b","pen":"BALLPOINT","c":-16777216,"w":1.2,"p":[200,150,0.5,200,250,0.5],"part":"c1"},
                {"t":"s","id":"free","pen":"BALLPOINT","c":-16777216,"w":1.2,"p":[400,200,0.5,500,200,0.5]}
            ]),
            Tool::Lasso,
        );
        ed.zoom = 1.0;
        ed.offset = Vec2::ZERO;
        ed.sel = vec!["free".into()];
        assert!(ed.part_buttons().is_none() && ed.rot_handle().is_some());
        ed.sel = vec!["a".into(), "b".into()];
        let (hx, hy) = ed.rot_handle().expect("free rotation for components");
        let (mx, my) = ed.part_buttons().unwrap()[1];
        assert!(hx == mx && hy < my - 20.0, "handle above the mirror button");
        assert!(
            !ed.start_sel_rotate(mx as f32, my as f32),
            "the mirror button stays its own target"
        );
        assert!(!ed.start_part_button(hx as f32, hy as f32));
        let stroke = |ed: &Editor, id: &str| -> Vec<f64> {
            ed.elements()
                .iter()
                .find_map(|e| match e {
                    Element::Stroke(s) if s.id == id => Some(s.p.clone()),
                    _ => None,
                })
                .unwrap()
        };
        let press = |ed: &mut Editor, index: usize| {
            let (x, y) = ed.part_buttons().unwrap()[index];
            assert!(ed.start_part_button(x as f32, y as f32));
            assert!(ed.move_part_button());
            assert!(ed.finish_part_button(x as f32, y as f32));
        };
        // Right arrow: a quarter turn clockwise about the middle (200, 200).
        press(&mut ed, 2);
        let a = stroke(&ed, "a");
        assert!((a[0] - 200.0).abs() < 1e-6 && (a[1] - 100.0).abs() < 1e-6);
        assert_eq!(ed.undo.len(), 1, "one undo step");
        // Left arrow: back again.
        press(&mut ed, 0);
        let a = stroke(&ed, "a");
        assert!((a[0] - 100.0).abs() < 1e-6 && (a[1] - 200.0).abs() < 1e-6);
        assert_eq!(ed.undo.len(), 2);
        // Mirror in the middle: left and right swap.
        press(&mut ed, 1);
        let a = stroke(&ed, "a");
        assert!((a[0] - 300.0).abs() < 1e-6 && (a[3] - 100.0).abs() < 1e-6);
        // Beside the buttons nothing happens.
        let (x, y) = ed.part_buttons().unwrap()[2];
        assert!(!ed.start_part_button(x as f32 + 60.0, y as f32));
        // Lifting somewhere else does nothing.
        assert!(ed.start_part_button(x as f32, y as f32));
        assert!(ed.finish_part_button(x as f32 + 60.0, y as f32));
        assert_eq!(ed.undo.len(), 3);
        // The handle turns the whole component freely, as one undo step.
        let before = stroke(&ed, "a");
        let (hx, hy) = ed.rot_handle().unwrap();
        let (cx, cy) = (200.0, 200.0);
        assert!(ed.start_sel_rotate(hx as f32, hy as f32));
        let (sin, cos) = 40f64.to_radians().sin_cos();
        let r = cy - hy;
        let end = ((cx + r * sin) as f32, (cy - r * cos) as f32);
        assert!(ed.move_sel_rotate(end.0, end.1));
        assert!(ed.finish_sel_rotate(end.0, end.1));
        let a = stroke(&ed, "a");
        let (dx, dy) = (before[0] - cx, before[1] - cy);
        assert!(
            (a[0] - (cx + dx * cos - dy * sin)).abs() < 0.1
                && (a[1] - (cy + dx * sin + dy * cos)).abs() < 0.1,
            "{a:?}"
        );
        assert_eq!(ed.undo.len(), 4);
    }

    #[test]
    fn the_handle_above_the_selection_rotates_it_and_snaps_to_fifteen_degrees() {
        let mut ed = editor_with(
            serde_json::json!([
                {"t":"s","id":"a","pen":"BALLPOINT","c":-16777216,"w":1.2,"p":[100,200,0.5,300,200,0.5]}
            ]),
            Tool::Lasso,
        );
        ed.zoom = 1.0;
        ed.offset = Vec2::ZERO;
        ed.sel = vec!["a".into()];
        let (hx, hy) = ed.rot_handle().unwrap();
        assert!((hx - 200.0).abs() < 1.0 && hy < 190.0);
        assert!(
            !ed.start_sel_rotate(hx as f32 + 40.0, hy as f32),
            "neben dem Griff"
        );
        assert!(ed.start_sel_rotate(hx as f32, hy as f32));
        // Quarter circle to the right, just short of 90°: snaps.
        let (cx, cy) = ed.pointer.rotate.as_ref().unwrap().center;
        let r = cy - hy;
        let a = (91.5f64 - 90.0).to_radians();
        assert!(ed.move_sel_rotate((cx + r * a.cos()) as f32, (cy + r * a.sin()) as f32));
        assert_eq!(ed.pointer.rotate.as_ref().unwrap().degrees, 90.0);
        assert!(ed.finish_sel_rotate((cx + r * a.cos()) as f32, (cy + r * a.sin()) as f32));
        let Element::Stroke(stroke) = &ed.elements()[0] else {
            panic!("Strich fehlt")
        };
        // The horizontal stroke now stands vertically around the center.
        assert!((stroke.p[0] - 200.0).abs() < 0.5 && (stroke.p[3] - 200.0).abs() < 0.5);
        assert!((stroke.p[1] - 100.0).abs() < 0.5 && (stroke.p[4] - 300.0).abs() < 0.5);
        assert!(ed.can_undo());
        ed.do_undo();
        let Element::Stroke(stroke) = &ed.elements()[0] else {
            panic!("Strich fehlt")
        };
        assert_eq!(stroke.p[1], 200.0);
    }

    fn frame_at(
        ed: &mut Editor,
        ctx: &egui::Context,
        time: f64,
        events: Vec<egui::Event>,
        samples: Vec<Sample>,
    ) {
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))),
                time: Some(time),
                events,
                ..Default::default()
            },
            |ui| {
                ed.canvas(
                    ui,
                    &Theme::LIGHT,
                    &crate::pen::PenFrame {
                        samples: samples.clone(),
                        near: false,
                    },
                    false,
                    true,
                );
            },
        );
        out.textures_delta.clear();
    }

    fn finger(phase: egui::TouchPhase, pos: Pos2) -> egui::Event {
        egui::Event::Touch {
            device_id: egui::TouchDeviceId(1),
            id: egui::TouchId(1),
            phase,
            pos,
            force: None,
        }
    }

    fn touch(phase: Phase, pos: Pos2) -> Sample {
        Sample {
            src: Source::Touch,
            ..mouse(phase, pos)
        }
    }

    fn stylus(phase: Phase, pos: Pos2) -> Sample {
        Sample {
            src: Source::Stift,
            ..mouse(phase, pos)
        }
    }

    #[test]
    fn a_resting_hand_while_writing_never_opens_the_paste_menu() {
        let mut ed = editor_with(serde_json::json!([]), Tool::Pen("BALLPOINT"));
        ed.stylus_only = true;
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let palm = pos2(500.0, 500.0);
        // The hand rests first, then the pen writes a longer stroke.
        frame_at(
            &mut ed,
            &ctx,
            0.0,
            vec![finger(egui::TouchPhase::Start, palm)],
            vec![touch(Phase::Down, palm)],
        );
        frame_at(
            &mut ed,
            &ctx,
            0.1,
            vec![],
            vec![stylus(Phase::Down, pos2(100.0, 100.0))],
        );
        for i in 1..12 {
            let x = 100.0 + i as f32 * 20.0;
            frame_at(
                &mut ed,
                &ctx,
                0.1 + i as f64 * 0.1,
                vec![],
                vec![stylus(Phase::Move, pos2(x, 120.0))],
            );
        }
        assert!(ed.pointer.menu.is_none(), "kein Menü mitten im Strich");
        frame_at(
            &mut ed,
            &ctx,
            1.4,
            vec![],
            vec![stylus(Phase::Up, pos2(320.0, 120.0))],
        );
        // Shortly after the pen the hand touches down again: that is not a hold either.
        frame_at(
            &mut ed,
            &ctx,
            1.5,
            vec![finger(egui::TouchPhase::Move, palm)],
            vec![touch(Phase::Up, palm)],
        );
        frame_at(
            &mut ed,
            &ctx,
            1.6,
            vec![finger(egui::TouchPhase::Start, palm)],
            vec![touch(Phase::Down, palm)],
        );
        frame_at(&mut ed, &ctx, 2.4, vec![], vec![]);
        assert!(ed.pointer.menu.is_none());
        assert_eq!(ed.elements().len(), 1, "der Strich bleibt");
    }

    #[test]
    fn a_still_palm_seen_by_egui_as_long_press_does_not_open_the_menu_at_a_held_shape() {
        let mut ed = editor_with(serde_json::json!([]), Tool::Pen("BALLPOINT"));
        ed.stylus_only = true;
        ed.shape_recognition = true;
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let palm = pos2(600.0, 450.0);
        frame_at(
            &mut ed,
            &ctx,
            0.0,
            vec![egui::Event::PointerMoved(palm)],
            vec![],
        );
        // egui-winit reports the hand as a touch and additionally as a pressed pointer.
        frame_at(
            &mut ed,
            &ctx,
            0.01,
            vec![
                egui::Event::PointerMoved(palm),
                egui::Event::PointerButton {
                    pos: palm,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Default::default(),
                },
                finger(egui::TouchPhase::Start, palm),
            ],
            vec![touch(Phase::Down, palm)],
        );
        // Draw a square and hold still at the end so that it becomes a shape.
        let corners = [
            (100.0, 100.0),
            (300.0, 100.0),
            (300.0, 250.0),
            (100.0, 250.0),
            (100.0, 102.0),
        ];
        frame_at(
            &mut ed,
            &ctx,
            0.05,
            vec![],
            vec![stylus(Phase::Down, pos2(100.0, 100.0))],
        );
        let mut t = 0.05;
        for w in corners.windows(2) {
            for k in 1..=8 {
                let f = k as f32 / 8.0;
                let p = pos2(
                    w[0].0 + (w[1].0 - w[0].0) * f,
                    w[0].1 + (w[1].1 - w[0].1) * f,
                );
                t += 0.016;
                frame_at(&mut ed, &ctx, t, vec![], vec![stylus(Phase::Move, p)]);
            }
        }
        for _ in 0..60 {
            t += 0.02;
            frame_at(&mut ed, &ctx, t, vec![], vec![]);
        }
        assert!(
            ed.pointer.menu.is_none(),
            "kein Einfügemenü nach dem Halten am Formende"
        );
        frame_at(
            &mut ed,
            &ctx,
            t + 0.02,
            vec![],
            vec![stylus(Phase::Up, pos2(100.0, 102.0))],
        );
        assert!(ed.pointer.menu.is_none());
        assert_eq!(ed.elements().len(), 1);
    }

    #[test]
    fn holding_the_writing_pen_still_makes_a_thick_dot_without_a_menu() {
        let mut ed = editor_with(serde_json::json!([]), Tool::Pen("BALLPOINT"));
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let at = pos2(300.0, 300.0);
        frame_at(&mut ed, &ctx, 0.0, vec![], vec![stylus(Phase::Down, at)]);
        frame_at(&mut ed, &ctx, 1.5, vec![], vec![]);
        assert!(ed.pointer.menu.is_none(), "kein Menü beim Punkt");
        frame_at(&mut ed, &ctx, 1.6, vec![], vec![stylus(Phase::Up, at)]);
        assert!(ed.pointer.menu.is_none());
        assert_eq!(ed.elements().len(), 1, "der Punkt bleibt");
    }

    #[test]
    fn holding_the_pen_still_opens_the_paste_menu_and_drops_the_dot() {
        let mut ed = editor_with(serde_json::json!([]), Tool::Lasso);
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let at = pos2(300.0, 300.0);
        frame_at(&mut ed, &ctx, 0.0, vec![], vec![stylus(Phase::Down, at)]);
        frame_at(
            &mut ed,
            &ctx,
            0.3,
            vec![],
            vec![stylus(Phase::Move, at + vec2(1.0, 1.0))],
        );
        assert!(ed.pointer.menu.is_none());
        frame_at(&mut ed, &ctx, 0.7, vec![], vec![]);
        assert!(ed.pointer.menu.is_some(), "Stift still gehalten");
        assert!(ed.live.is_none());
        frame_at(&mut ed, &ctx, 0.8, vec![], vec![stylus(Phase::Up, at)]);
        assert!(ed.elements().is_empty(), "kein Punkt");
        assert!(ed.pointer.menu.is_some());
    }

    /// Visual check: `cargo test --lib transform_snapshot -- --ignored`, images under `target/onenote-qa/`.
    #[test]
    #[ignore]
    fn transform_snapshot() {
        use crate::qa_render;
        for (name, degrees, scale) in [
            ("auswahl-ruhe", None, None),
            ("auswahl-drehen", Some(30.0), None),
            ("auswahl-skalieren", None, Some(1.6)),
        ] {
            let ctx = egui::Context::default();
            crate::theme::install_fonts(&ctx);
            Theme::LIGHT.apply(&ctx);
            let mut ed = editor_with(
                serde_json::json!([
                    {"t":"s","id":"a","pen":"BALLPOINT","c":-16777216,"w":2.5,"p":[150,200,0.5,250,180,0.6,330,230,0.5]},
                    {"t":"f","id":"box","k":"RECT","pen":"BALLPOINT","c":-14575885,"w":2,"p":[180,240,300,320]},
                    {"t":"x","id":"t","text":"Notiz","x":160,"y":330,"size":22,"c":-16777216}
                ]),
                Tool::Lasso,
            );
            ed.zoom = 1.0;
            ed.offset = Vec2::ZERO;
            ed.sel = vec!["a".into(), "box".into(), "t".into()];
            if let Some(degrees) = degrees {
                let (hx, hy) = ed.rot_handle().unwrap();
                ed.start_sel_rotate(hx as f32, hy as f32);
                ed.pointer.rotate.as_mut().unwrap().degrees = degrees;
            }
            if let Some(scale) = scale {
                let b = ed.sel_frame().unwrap();
                assert!(ed.start_sel_scale(Source::Stift, b.r as f32, b.b as f32));
                ed.pointer.scale.as_mut().unwrap().factor = scale;
            }
            let mut output = None;
            for frame in 0..4 {
                if let Some(out) = output.as_mut() {
                    qa_render::upload(out);
                }
                output = Some(ctx.run_ui(qa_render::input(640.0, 480.0, frame), |ui| {
                    ed.canvas(
                        ui,
                        &Theme::LIGHT,
                        &crate::pen::PenFrame {
                            samples: vec![],
                            near: false,
                        },
                        false,
                        true,
                    );
                }));
            }
            qa_render::save(&ctx, output.unwrap(), 640.0, 480.0, name);
        }
    }

    /// Visual check of a rotated image: `cargo test --lib turned_image_snapshot -- --ignored`.
    #[test]
    #[ignore]
    fn turned_image_snapshot() {
        use crate::qa_render;
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        Theme::LIGHT.apply(&ctx);
        let mut ed = editor_with(serde_json::json!([]), Tool::Lasso);
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_fn(160, 100, |x, y| {
            if (x / 20 + y / 20) % 2 == 0 {
                image::Rgba([40, 110, 220, 255])
            } else {
                image::Rgba([250, 200, 60, 255])
            }
        })
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
        let page = ed.page_ref().id.clone();
        kritzel_core::assets::insert_image(
            &mut ed.file,
            &page,
            "bild",
            "png",
            png.into_inner(),
            (160, 100),
        )
        .unwrap();
        if let Element::Image(image) = &mut ed.elements_mut()[0] {
            (image.x, image.y, image.w, image.h) = (200.0, 150.0, 240.0, 150.0);
            image.set_rotation(30_f64.to_radians());
        }
        ed.zoom = 1.0;
        ed.offset = Vec2::ZERO;
        ed.sel = vec!["bild".into()];
        let mut output = None;
        for frame in 0..4 {
            if let Some(out) = output.as_mut() {
                qa_render::upload(out);
            }
            output = Some(ctx.run_ui(qa_render::input(640.0, 480.0, frame), |ui| {
                ed.canvas(
                    ui,
                    &Theme::LIGHT,
                    &crate::pen::PenFrame {
                        samples: vec![],
                        near: false,
                    },
                    false,
                    true,
                );
            }));
        }
        qa_render::save(&ctx, output.unwrap(), 640.0, 480.0, "bild-gedreht");
    }
}
