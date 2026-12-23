//! Own title bar on Windows and Linux (user request 2026-11-23): the window without the system frame, so the tabs sit
//! in the same row as the window buttons, like in Firefox or the Windows Explorer. On the left the Kritzel logo
//! (back to the library; library and classic view only, the OneNote view starts with the subject picker), on the
//! right minimize, maximize and close; empty parts of the bar move the window, a double click maximizes, the window
//! edges resize it.
//!
//! "Systemrahmen verwenden" (use system frame, settings › Darstellung) brings the system title bar back for desktops
//! where the own frame causes trouble. Android and the browser have no window frame: there this is never active.
//!
//! Speed: a few rectangles per frame, nothing that grows with the notebook. Moving and resizing are done by the
//! system (`StartDrag`, `BeginResize`; on Windows the edges are a native hit test, see `resize_edges`), the app only
//! starts them.
use crate::theme::{Theme, W, font};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, Pos2, Rect, Sense, Stroke, ViewportCommand, pos2, vec2,
};
use std::cell::{Cell, RefCell};

thread_local! {
    static CAPTION_RECTS: RefCell<Vec<[f32; 4]>> = const { RefCell::new(Vec::new()) };
    static RESIZE_EDGE_ACTIVE: Cell<bool> = const { Cell::new(false) };
}

fn resize_edge_active() -> bool {
    RESIZE_EDGE_ACTIVE.with(Cell::get)
}

/// Clears the active resize-edge flag when the custom frame is not shown.
pub fn clear_resize_edges() {
    RESIZE_EDGE_ACTIVE.with(|active| active.set(false));
}

/// Clears the empty title bar rectangles collected for the current frame.
pub fn begin_frame() {
    CAPTION_RECTS.with(|rects| rects.borrow_mut().clear());
}

/// Records an empty, non-interactive title bar area that moves the window natively on Windows
/// (`WM_NCHITTEST` -> `HTCAPTION`, which works for pen, touch and mouse alike).
pub fn add_caption_rect(rect: Rect) {
    if rect.is_finite() && rect.width() > 0.0 && rect.height() > 0.0 {
        CAPTION_RECTS.with(|rects| {
            rects
                .borrow_mut()
                .push([rect.min.x, rect.min.y, rect.max.x, rect.max.y]);
        });
    }
}

/// Publishes the frame's empty title bar rectangles to the native Windows hit-test hook.
/// Clears them whenever a dialog, settings page or popup is open so clicks there are never stolen.
pub fn commit_caption_rects(allow: bool) {
    CAPTION_RECTS.with(|rects| {
        if !allow {
            rects.borrow_mut().clear();
        }
        let rects = rects.borrow();
        #[cfg(windows)]
        {
            let slice: &[[f32; 4]] = if allow { &rects } else { &[] };
            winit::platform::windows::set_caption_rects(slice);
        }
        #[cfg(not(windows))]
        let _ = (allow, rects);
    });
}

#[cfg(test)]
fn take_caption_rects() -> Vec<[f32; 4]> {
    CAPTION_RECTS.with(|rects| rects.borrow().clone())
}

/// Width of one window button (as in Windows 11).
pub const CAPTION_W: f32 = 46.0;
/// Width of the three window buttons together.
pub const CAPTIONS_W: f32 = 3.0 * CAPTION_W;
/// Width of the resize band at the window edges (matches the Windows `WM_NCHITTEST` border).
const EDGE: f32 = 6.0;
/// Corner reach along each edge (matches the Windows `WM_NCHITTEST` corner).
const CORNER: f32 = 16.0;
/// Red of the close button under the pointer (Windows 11).
const CLOSE_RED: Color32 = Color32::from_rgb(0xC4, 0x2B, 0x1C);

/// Whether Kritzel draws the window frame itself.
pub fn custom_frame(settings: &kritzel_core::settings::Settings) -> bool {
    cfg!(any(windows, target_os = "linux")) && !settings.system_frame
}

/// The bar is shown: own frame and not in fullscreen (there the system hides every frame anyway).
pub fn shown(ctx: &egui::Context, settings: &kritzel_core::settings::Settings) -> bool {
    custom_frame(settings) && !ctx.input(|i| i.viewport().fullscreen.unwrap_or(false))
}

/// What a click in the bar wants from the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarAction {
    /// The Kritzel logo: back to the library, top level.
    Home,
}

/// Registers the whole bar as the area that moves the window. Call first: widgets drawn afterwards lie on top and
/// win the click, only the empty parts move the window.
pub fn drag_area(ui: &egui::Ui, bar: Rect) {
    if resize_edge_active() {
        return;
    }
    let id = ui.scope_id().with("title_bar_drag");
    let response = ui.interact(bar, id, Sense::click_and_drag());
    let sent_id = id.with("start_drag_sent");
    let (primary_pressed, decidedly_dragging, focused) = ui.input(|i| {
        (
            i.pointer.primary_pressed(),
            i.pointer.is_decidedly_dragging(),
            i.focused,
        )
    });
    if !response.dragged_by(egui::PointerButton::Primary) || primary_pressed {
        ui.ctx().data_mut(|d| d.insert_temp(sent_id, false));
    }
    if response.double_clicked() {
        toggle_maximized(ui.ctx());
    } else if response.drag_started_by(egui::PointerButton::Primary)
        || (response.dragged_by(egui::PointerButton::Primary)
            && decidedly_dragging
            && !ui
                .ctx()
                .data(|d| d.get_temp::<bool>(sent_id).unwrap_or(false)))
    {
        // Only mark `sent` once the window has focus: `egui-winit` ignores `StartDrag` while
        // `!window.has_focus()`, so an unfocused click-and-drag retries as soon as focus arrives.
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
        if focused {
            ui.ctx().data_mut(|d| d.insert_temp(sent_id, true));
        }
    }
}

fn toggle_maximized(ctx: &egui::Context) {
    let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
}

/// Kritzel logo at the left end of the bar, with the name or (`named` off: the bar has a title of its own) alone.
/// Returns its width and whether it was clicked.
pub(crate) fn logo(ui: &egui::Ui, bar: Rect, th: &Theme, named: bool) -> (f32, Option<BarAction>) {
    let name = if named { "Kritzel" } else { "" };
    let text_w = ui
        .painter()
        .layout_no_wrap(name.into(), font(13.0, W::Semi), th.ink)
        .size()
        .x
        + 8.0;
    let w = if named {
        12.0 + 18.0 + text_w + 10.0
    } else {
        42.0
    };
    let rect = Rect::from_min_size(bar.min, vec2(w, bar.height()));
    let edge_hit = resize_edge_active();
    let response = ui
        .interact(
            rect,
            ui.scope_id().with("title_bar_logo"),
            if edge_hit {
                Sense::hover()
            } else {
                Sense::click()
            },
        )
        .on_hover_text(crate::i18n::t("Zur Bibliothek"));
    if response.hovered() && !edge_hit {
        ui.painter()
            .rect_filled(rect, CornerRadius::ZERO, th.hover());
    }
    let cy = rect.center().y;
    let at = pos2(rect.left() + 21.0, cy);
    match app_icon(ui.ctx()) {
        Some(icon) => {
            let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
            ui.painter().image(
                icon,
                Rect::from_center_size(at, vec2(20.0, 20.0)),
                uv,
                Color32::WHITE,
            );
        }
        None => crate::notebook_tabs::paint_notebook(ui.painter(), at, th.star),
    }
    ui.painter().text(
        pos2(rect.left() + 38.0, cy),
        Align2::LEFT_CENTER,
        name,
        font(13.0, W::Semi),
        th.ink,
    );
    (w, response.clicked().then_some(BarAction::Home))
}

/// The app icon (`assets/icon.png`, the same as the window and start menu icon) as a small texture: decoded and
/// uploaded once on the first frame, then reused. `None` if it cannot be read (the drawn notebook stands in).
fn app_icon(ctx: &egui::Context) -> Option<egui::TextureId> {
    let id = egui::Id::unique("kritzel_app_icon");
    if let Some(icon) = ctx.data(|d| d.get_temp::<Option<egui::TextureHandle>>(id)) {
        return icon.map(|t| t.id());
    }
    // 48 pixels: sharp at 20 points also on screens with 2x scaling.
    let icon = image::load_from_memory_with_format(
        include_bytes!("../assets/icon.png"),
        image::ImageFormat::Png,
    )
    .ok()
    .map(|image| {
        let image = image
            .resize_exact(48, 48, image::imageops::FilterType::Lanczos3)
            .to_rgba8();
        let pixels = egui::ColorImage::from_rgba_unmultiplied([48, 48], image.as_raw());
        ctx.load_texture("kritzel_app_icon", pixels, egui::TextureOptions::LINEAR)
    });
    ctx.data_mut(|d| d.insert_temp(id, icon.clone()));
    icon.map(|t| t.id())
}

/// Minimize, maximize/restore and close at the right end of `bar`. Returns their left edge.
pub fn caption_buttons(ui: &egui::Ui, bar: Rect, th: &Theme) -> f32 {
    let ctx = ui.ctx();
    let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    let left = bar.right() - CAPTIONS_W;
    let glyph = th.ink;
    let buttons: [(&str, &'static str); 3] = [
        ("min", "Minimieren"),
        (
            "max",
            if maximized {
                "Wiederherstellen"
            } else {
                "Maximieren"
            },
        ),
        ("close", "Schliessen"),
    ];
    let edge_hit = resize_edge_active();
    for (i, (kind, tip)) in buttons.into_iter().enumerate() {
        let rect = Rect::from_min_size(
            pos2(left + i as f32 * CAPTION_W, bar.top()),
            vec2(CAPTION_W, bar.height()),
        );
        let response = ui
            .interact(
                rect,
                ui.scope_id().with(("title_bar_caption", kind)),
                if edge_hit {
                    Sense::hover()
                } else {
                    Sense::click()
                },
            )
            .on_hover_text(crate::i18n::t(tip));
        let hot = !edge_hit && (response.hovered() || response.is_pointer_button_down_on());
        let close = kind == "close";
        if hot {
            let fill = if close { CLOSE_RED } else { th.hover() };
            ui.painter().rect_filled(rect, CornerRadius::ZERO, fill);
        }
        let color = if close && hot { Color32::WHITE } else { glyph };
        paint_glyph(ui.painter(), rect.center(), kind, maximized, color);
        if !edge_hit && response.clicked() {
            match kind {
                "min" => ctx.send_viewport_cmd(ViewportCommand::Minimized(true)),
                "max" => toggle_maximized(ctx),
                _ => ctx.send_viewport_cmd(ViewportCommand::Close),
            }
        }
    }
    left
}

/// The glyphs of the window buttons in 10-point boxes, like the system's.
fn paint_glyph(p: &egui::Painter, c: Pos2, kind: &str, maximized: bool, color: Color32) {
    let stroke = Stroke::new(1.0, color);
    let h = 5.0;
    match kind {
        "min" => {
            p.line_segment([pos2(c.x - h, c.y), pos2(c.x + h, c.y)], stroke);
        }
        "max" if maximized => {
            // Two overlapping windows: restore.
            let back =
                Rect::from_min_max(pos2(c.x - h + 2.0, c.y - h), pos2(c.x + h, c.y + h - 2.0));
            let front =
                Rect::from_min_max(pos2(c.x - h, c.y - h + 2.0), pos2(c.x + h - 2.0, c.y + h));
            p.line_segment([back.left_top(), back.right_top()], stroke);
            p.line_segment([back.right_top(), back.right_bottom()], stroke);
            p.rect_stroke(
                front,
                CornerRadius::same(1),
                stroke,
                egui::StrokeKind::Inside,
            );
        }
        "max" => {
            let r = Rect::from_center_size(c, vec2(2.0 * h, 2.0 * h));
            p.rect_stroke(r, CornerRadius::same(1), stroke, egui::StrokeKind::Inside);
        }
        _ => {
            p.line_segment([pos2(c.x - h, c.y - h), pos2(c.x + h, c.y + h)], stroke);
            p.line_segment([pos2(c.x - h, c.y + h), pos2(c.x + h, c.y - h)], stroke);
        }
    }
}

/// A simple title bar (classic view; a library without tabs has it in its own header): logo on the left, window buttons on the right, the rest moves the
/// window. `middle` draws into the space in between (e.g. the tabs of the classic view). Without `frame` (system
/// title bar above it) only a row with logo and `middle`. Returns the body below.
pub fn plain_bar(
    ui: &mut egui::Ui,
    th: &Theme,
    height: f32,
    frame: bool,
    middle: impl FnOnce(&mut egui::Ui, Rect),
) -> (egui::Ui, Option<BarAction>) {
    let rect = ui.max_rect();
    let bar = Rect::from_min_size(rect.min, vec2(rect.width(), height));
    ui.painter().rect_filled(bar, 0.0, th.head);
    if frame {
        drag_area(ui, bar);
    }
    let (logo_w, action) = logo(ui, bar, th, true);
    let right = if frame {
        caption_buttons(ui, bar, th)
    } else {
        bar.right()
    };
    let inner = Rect::from_min_max(
        pos2(bar.left() + logo_w, bar.top()),
        pos2(right, bar.bottom()),
    );
    if inner.width() > 0.0 {
        let mut row = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("title_bar_middle")
                .max_rect(inner),
        );
        row.set_clip_rect(ui.clip_rect().intersect(inner));
        middle(&mut row, inner);
    }
    let body = ui.new_child(egui::UiBuilder::new().id_salt("title_bar_body").max_rect(
        Rect::from_min_max(pos2(rect.left(), bar.bottom()), rect.max),
    ));
    (body, action)
}

/// Resize bands at the window edges (without a system frame the window has no other). Only when the window is
/// neither maximized nor in fullscreen, and not while a real stylus is near: writing at the edge never resizes.
///
/// Windows answers the edges natively instead (`WM_NCHITTEST` in `vendor/winit`, 2026-11-24): `BeginResize` from
/// egui did not resize there, and the native band also gives the system cursor, live resizing and snapping. Pen and
/// touch keep the client area there as well.
fn pending_resize_id() -> egui::Id {
    egui::Id::unique("title_bar_resize_pending")
}

/// Computes the resize edge under the mouse/touch/stylus pointer, or `None` when maximized, fullscreen,
/// actively writing a stroke on the canvas, or inside the window.
fn edge_direction(ctx: &egui::Context, writing: bool) -> Option<egui::ResizeDirection> {
    if cfg!(windows) {
        return None;
    }
    let (maximized, fullscreen, screen, pos) = ctx.input(|i| {
        (
            i.viewport().maximized.unwrap_or(false),
            i.viewport().fullscreen.unwrap_or(false),
            i.viewport_rect(),
            i.pointer.hover_pos().or_else(|| i.pointer.interact_pos()),
        )
    });
    if maximized || fullscreen || writing {
        return None;
    }
    edge_at(screen, pos?)
}

/// Checks window resize edges at the start of the frame (before title bar buttons, drag area and editor canvas)
/// so pressing a window edge or corner (with mouse, touch, or stylus) starts `BeginResize` instead of triggering
/// Close, `StartDrag`, or drawing. Ignored while actively writing a stroke (`writing == true`) so strokes near the
/// edge never resize the window.
pub fn begin_resize_edges(ctx: &egui::Context, writing: bool) -> bool {
    if cfg!(windows) {
        clear_resize_edges();
        return false;
    }
    let dir = edge_direction(ctx, writing);
    let (primary_pressed, primary_down, focused) = ctx.input(|i| {
        (
            i.pointer.primary_pressed(),
            i.pointer.primary_down(),
            i.focused,
        )
    });
    let pending_id = pending_resize_id();
    let mut pending: Option<(egui::ResizeDirection, bool)> =
        ctx.data(|d| d.get_temp(pending_id)).unwrap_or(None);

    if writing || !primary_down {
        pending = None;
    }
    if primary_pressed {
        if let Some(d) = dir {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(d));
            pending = Some((d, focused));
        } else {
            pending = None;
        }
    } else if primary_down
        && let Some((d, sent_focused)) = pending
        && !sent_focused
        && focused
    {
        // Retry once focus arrives after clicking an edge of an unfocused Wayland window.
        ctx.send_viewport_cmd(ViewportCommand::BeginResize(d));
        pending = Some((d, true));
    }

    ctx.data_mut(|d| d.insert_temp(pending_id, pending));
    let active = dir.is_some() || pending.is_some();
    RESIZE_EDGE_ACTIVE.with(|flag| flag.set(active));
    active
}

/// Applies the resize cursor icon at the end of the frame (after pen cursor hiding) so nothing overwrites it.
pub fn paint_resize_cursor(ctx: &egui::Context, writing: bool) {
    if cfg!(windows) {
        return;
    }
    let pending_dir = ctx
        .data(|d| d.get_temp::<Option<(egui::ResizeDirection, bool)>>(pending_resize_id()))
        .flatten()
        .map(|(d, _)| d);
    if let Some(direction) = edge_direction(ctx, writing).or(pending_dir) {
        ctx.set_cursor_icon(cursor(direction));
    }
}

/// Edge or corner under the pointer; the corners are a little larger to hit.
fn edge_at(screen: Rect, pos: Pos2) -> Option<egui::ResizeDirection> {
    use egui::ResizeDirection as D;
    // Allow 2 logical points of slack for fractional-scale rounding at the outer surface edge on Wayland.
    if !pos.is_finite() || !screen.expand(2.0).contains(pos) {
        return None;
    }
    let left = pos.x - screen.left() < EDGE;
    let right = screen.right() - pos.x < EDGE;
    let top = pos.y - screen.top() < EDGE;
    let bottom = screen.bottom() - pos.y < EDGE;
    let near_left = pos.x - screen.left() < CORNER;
    let near_right = screen.right() - pos.x < CORNER;
    let near_top = pos.y - screen.top() < CORNER;
    let near_bottom = screen.bottom() - pos.y < CORNER;
    Some(match () {
        _ if (top && near_left) || (left && near_top) => D::NorthWest,
        _ if (top && near_right) || (right && near_top) => D::NorthEast,
        _ if (bottom && near_left) || (left && near_bottom) => D::SouthWest,
        _ if (bottom && near_right) || (right && near_bottom) => D::SouthEast,
        _ if top => D::North,
        _ if bottom => D::South,
        _ if left => D::West,
        _ if right => D::East,
        _ => return None,
    })
}

fn cursor(direction: egui::ResizeDirection) -> egui::CursorIcon {
    use egui::{CursorIcon as C, ResizeDirection as D};
    match direction {
        D::North => C::ResizeNorth,
        D::South => C::ResizeSouth,
        D::East => C::ResizeEast,
        D::West => C::ResizeWest,
        D::NorthEast => C::ResizeNorthEast,
        D::NorthWest => C::ResizeNorthWest,
        D::SouthEast => C::ResizeSouthEast,
        D::SouthWest => C::ResizeSouthWest,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edges_and_corners_resize_in_the_right_direction() {
        use egui::ResizeDirection as D;
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0));
        assert_eq!(edge_at(screen, pos2(500.0, 1.0)), Some(D::North));
        assert_eq!(edge_at(screen, pos2(500.0, 698.0)), Some(D::South));
        assert_eq!(edge_at(screen, pos2(1.0, 300.0)), Some(D::West));
        assert_eq!(edge_at(screen, pos2(998.0, 300.0)), Some(D::East));
        assert_eq!(edge_at(screen, pos2(2.0, 2.0)), Some(D::NorthWest));
        // Corners are wider than the edge band.
        assert_eq!(edge_at(screen, pos2(10.0, 1.0)), Some(D::NorthWest));
        assert_eq!(edge_at(screen, pos2(996.0, 690.0)), Some(D::SouthEast));
        // Inside nothing happens.
        assert_eq!(edge_at(screen, pos2(500.0, 300.0)), None);
        assert_eq!(edge_at(screen, pos2(6.0, 300.0)), None);
        // Fractional-scale rounding right outside the surface still hits the edge.
        assert_eq!(edge_at(screen, pos2(1000.5, 300.0)), Some(D::East));
        assert_eq!(edge_at(screen, pos2(500.0, 700.5)), Some(D::South));
    }

    /// Pen test: dragging the empty area of the custom title bar with the exact event sequence
    /// `pen.rs::tablet_widgets` generates (Touch + PointerMoved + PointerButton) starts a window drag,
    /// even when a click-only background layer (like `classic_tab_bg`) sits above it.
    #[test]
    fn pen_drag_on_empty_title_bar_starts_window_drag_and_buttons_do_not() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0));
        let run = |events: Vec<egui::Event>, with_click_bg: bool| -> Vec<ViewportCommand> {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| {
                    clear_resize_edges();
                    begin_frame();
                    let _ = plain_bar(ui, &Theme::LIGHT, 40.0, true, |row, inner| {
                        if with_click_bg {
                            let _ = row.interact(
                                inner,
                                row.scope_id().with("classic_tab_bg"),
                                Sense::click(),
                            );
                        }
                        add_caption_rect(inner);
                    });
                },
            );
            out.textures_delta.clear();
            out.viewport_output
                .get(&egui::ViewportId::ROOT)
                .map(|v| v.commands.clone())
                .unwrap_or_default()
        };
        // Warm up layout.
        run(vec![], true);
        // Stylus touches down on the empty middle area of the title bar and drags 6 px.
        let p0 = pos2(500.0, 20.0);
        let p1 = pos2(506.0, 22.0);
        let mut cmds = run(
            vec![
                egui::Event::Touch {
                    device_id: egui::TouchDeviceId(u64::MAX),
                    id: egui::TouchId(1),
                    phase: egui::TouchPhase::Start,
                    pos: p0,
                    force: Some(0.5),
                },
                egui::Event::PointerMoved(p0),
                egui::Event::PointerButton {
                    pos: p0,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            true,
        );
        cmds.extend(run(
            vec![
                egui::Event::Touch {
                    device_id: egui::TouchDeviceId(u64::MAX),
                    id: egui::TouchId(1),
                    phase: egui::TouchPhase::Move,
                    pos: p1,
                    force: Some(0.5),
                },
                egui::Event::PointerMoved(p1),
            ],
            true,
        ));
        assert!(
            cmds.iter().any(|c| matches!(c, ViewportCommand::StartDrag)),
            "pen drag on empty title bar must emit StartDrag: {cmds:?}"
        );
        // Release stylus.
        run(
            vec![
                egui::Event::Touch {
                    device_id: egui::TouchDeviceId(u64::MAX),
                    id: egui::TouchId(1),
                    phase: egui::TouchPhase::End,
                    pos: p1,
                    force: Some(0.0),
                },
                egui::Event::PointerButton {
                    pos: p1,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            true,
        );
        // Caption rect covers the empty middle area, NOT the logo on the left or caption buttons on the right.
        let rects = CAPTION_RECTS.with(|r| r.borrow().clone());
        assert_eq!(rects.len(), 1);
        let r = rects[0];
        assert!(500.0 >= r[0] && 500.0 <= r[2], "middle is draggable: {r:?}");
        assert!(15.0 < r[0], "logo stays outside caption rect: {r:?}");
        assert!(
            980.0 > r[2],
            "close button stays outside caption rect: {r:?}"
        );
        // Pen tapping the close button emits Close, not StartDrag.
        let close_pos = pos2(980.0, 20.0);
        let mut close_cmds = run(
            vec![
                egui::Event::PointerMoved(close_pos),
                egui::Event::PointerButton {
                    pos: close_pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            true,
        );
        close_cmds.extend(run(
            vec![egui::Event::PointerButton {
                pos: close_pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            true,
        ));
        assert!(
            !close_cmds
                .iter()
                .any(|c| matches!(c, ViewportCommand::StartDrag)),
            "caption buttons must not start window drag"
        );
        assert!(
            close_cmds
                .iter()
                .any(|c| matches!(c, ViewportCommand::Close)),
            "close button must still close the window"
        );
    }

    /// Pen pentest: modal/popup state clears caption rects so native dragging never hijacks dialogs;
    /// adversarial non-finite coordinates and rapid cancel sequences never panic.
    #[test]
    fn pen_pentest_modal_clears_caption_rects_and_bad_coords_do_not_panic() {
        begin_frame();
        add_caption_rect(Rect::from_min_max(pos2(100.0, 0.0), pos2(500.0, 40.0)));
        assert_eq!(take_caption_rects().len(), 1);
        begin_frame();
        add_caption_rect(Rect::from_min_max(pos2(100.0, 0.0), pos2(500.0, 40.0)));
        commit_caption_rects(false);
        assert!(
            take_caption_rects().is_empty(),
            "disallowing native caption (e.g. open modal) must clear rects"
        );
        // Degenerate/inverted/non-finite rects are ignored safely.
        begin_frame();
        add_caption_rect(Rect::from_min_max(pos2(10.0, 10.0), pos2(10.0, 10.0)));
        add_caption_rect(Rect::from_min_max(
            pos2(f32::NAN, 0.0),
            pos2(100.0, f32::INFINITY),
        ));
        let rects = take_caption_rects();
        assert!(
            rects
                .iter()
                .all(|r| r.iter().all(|v| v.is_finite()) && r[2] > r[0] && r[3] > r[1])
        );
        // Non-finite pointer position in edge_at never panics.
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0));
        assert_eq!(edge_at(screen, pos2(f32::NAN, f32::NAN)), None);
        assert_eq!(
            edge_at(screen, pos2(f32::INFINITY, f32::NEG_INFINITY)),
            None
        );
    }

    /// Regression test: after a compositor-driven drag leaves the window (`PointerGone`) without
    /// delivering a `PointerButton` release, subsequent drag attempts must still emit `StartDrag`.
    #[test]
    fn consecutive_drags_succeed_even_when_compositor_swallows_release() {
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0));
        let bar = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 36.0));
        let run = |events: Vec<egui::Event>, focused: bool| -> Vec<ViewportCommand> {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    focused,
                    ..Default::default()
                },
                |ui| {
                    clear_resize_edges();
                    drag_area(ui, bar);
                },
            );
            out.textures_delta.clear();
            out.viewport_output
                .get(&egui::ViewportId::ROOT)
                .map(|v| v.commands.clone())
                .unwrap_or_default()
        };
        run(vec![], true);
        let p0 = pos2(400.0, 18.0);
        let p1 = pos2(420.0, 18.0);
        for attempt in 1..=3 {
            let mut cmds = run(
                vec![
                    egui::Event::PointerMoved(p0),
                    egui::Event::PointerButton {
                        pos: p0,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                true,
            );
            cmds.extend(run(vec![egui::Event::PointerMoved(p1)], true));
            assert!(
                cmds.iter().any(|c| matches!(c, ViewportCommand::StartDrag)),
                "drag attempt #{attempt} must emit StartDrag, got {cmds:?}"
            );
            // Simulate Wayland compositor taking the pointer grab without sending button release.
            run(vec![egui::Event::PointerGone], true);
            run(vec![egui::Event::PointerMoved(p0)], true);
        }
    }

    /// Regression test: clicking and dragging an unfocused window retries `StartDrag` as soon as
    /// window focus arrives on a subsequent frame (since `egui-winit` ignores `StartDrag` while unfocused).
    #[test]
    fn unfocused_window_drag_retries_once_focus_arrives() {
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0));
        let bar = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 36.0));
        let run = |events: Vec<egui::Event>, focused: bool| -> Vec<ViewportCommand> {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    focused,
                    ..Default::default()
                },
                |ui| {
                    clear_resize_edges();
                    drag_area(ui, bar);
                },
            );
            out.textures_delta.clear();
            out.viewport_output
                .get(&egui::ViewportId::ROOT)
                .map(|v| v.commands.clone())
                .unwrap_or_default()
        };
        run(vec![], false);
        let p0 = pos2(400.0, 18.0);
        let p1 = pos2(420.0, 18.0);
        run(
            vec![
                egui::Event::PointerMoved(p0),
                egui::Event::PointerButton {
                    pos: p0,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            false,
        );
        // Drag starts while still unfocused (egui-winit would drop this StartDrag).
        let _ = run(vec![egui::Event::PointerMoved(p1)], false);
        // Focus arrives on the next frame while pointer is still dragging: must retry StartDrag.
        let retry_cmds = run(vec![egui::Event::PointerMoved(pos2(425.0, 18.0))], true);
        assert!(
            retry_cmds
                .iter()
                .any(|c| matches!(c, ViewportCommand::StartDrag)),
            "focused retry frame must emit StartDrag, got {retry_cmds:?}"
        );
    }

    /// Regression test (Wayland custom frame): pressing the left mouse button on a window edge sets
    /// `PenFrame::near = true` (because `mouse_down = true`), while `PenInput::stylus_near()` stays
    /// `false`. Edge resizing must still emit `BeginResize` and set the resize cursor, without letting
    /// the Close button or `drag_area` steal the click.
    #[cfg(not(windows))]
    #[test]
    fn mouse_press_on_resize_edges_starts_resize_without_triggering_caption_or_drag() {
        use egui::ResizeDirection as D;
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0));
        let mut pen_input = crate::pen::PenInput::empty();

        let run = |pen_input: &mut crate::pen::PenInput,
                   events: Vec<egui::Event>,
                   focused: bool,
                   writing: bool|
         -> (Vec<ViewportCommand>, egui::CursorIcon, bool, bool) {
            let mut pen_near = false;
            let mut stylus_near = false;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    focused,
                    ..Default::default()
                },
                |ui| {
                    let frame = pen_input.poll(ui.ctx());
                    pen_near = frame.near;
                    stylus_near = pen_input.stylus_near();
                    let _ = begin_resize_edges(ui.ctx(), writing);
                    begin_frame();
                    let _ = plain_bar(ui, &Theme::LIGHT, 40.0, true, |_, inner| {
                        add_caption_rect(inner);
                    });
                    paint_resize_cursor(ui.ctx(), writing);
                },
            );
            out.textures_delta.clear();
            let cmds = out
                .viewport_output
                .get(&egui::ViewportId::ROOT)
                .map(|v| v.commands.clone())
                .unwrap_or_default();
            (cmds, out.platform_output.cursor_icon, pen_near, stylus_near)
        };

        run(&mut pen_input, vec![], true, false);

        // 1. Right edge press: PenFrame::near becomes true on mouse_down, yet BeginResize(East) must fire.
        let right_edge = pos2(998.0, 350.0);
        let (cmds, icon, pen_near, stylus_near) = run(
            &mut pen_input,
            vec![
                egui::Event::PointerMoved(right_edge),
                egui::Event::PointerButton {
                    pos: right_edge,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            true,
            false,
        );
        assert!(pen_near, "mouse_down marks PenFrame::near as true");
        assert!(!stylus_near, "mouse_down must not mark stylus_near as true");
        assert_eq!(icon, egui::CursorIcon::ResizeEast);
        assert!(
            cmds.iter()
                .any(|c| matches!(c, ViewportCommand::BeginResize(D::East))),
            "pressing right edge must emit BeginResize(East), got {cmds:?}"
        );
        run(
            &mut pen_input,
            vec![egui::Event::PointerButton {
                pos: right_edge,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            true,
            false,
        );

        // 2. Top-right corner press & release: must emit BeginResize(NorthEast), NEVER Close or StartDrag.
        let top_right = pos2(998.0, 2.0);
        let (mut cmds, icon, _, _) = run(
            &mut pen_input,
            vec![
                egui::Event::PointerMoved(top_right),
                egui::Event::PointerButton {
                    pos: top_right,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            true,
            false,
        );
        assert_eq!(icon, egui::CursorIcon::ResizeNorthEast);
        let (rel_cmds, _, _, _) = run(
            &mut pen_input,
            vec![egui::Event::PointerButton {
                pos: top_right,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            true,
            false,
        );
        cmds.extend(rel_cmds);
        assert!(
            cmds.iter()
                .any(|c| matches!(c, ViewportCommand::BeginResize(D::NorthEast))),
            "top-right corner must emit BeginResize(NorthEast), got {cmds:?}"
        );
        assert!(
            !cmds
                .iter()
                .any(|c| matches!(c, ViewportCommand::Close | ViewportCommand::StartDrag)),
            "top-right resize must never close or start window drag, got {cmds:?}"
        );

        // 3. Unfocused bottom-edge click retries BeginResize once focus arrives.
        let bottom = pos2(500.0, 698.0);
        let _ = run(
            &mut pen_input,
            vec![
                egui::Event::PointerMoved(bottom),
                egui::Event::PointerButton {
                    pos: bottom,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            false,
            false,
        );
        let (retry_cmds, _, _, _) = run(
            &mut pen_input,
            vec![egui::Event::PointerMoved(pos2(500.0, 699.0))],
            true,
            false,
        );
        assert!(
            retry_cmds
                .iter()
                .any(|c| matches!(c, ViewportCommand::BeginResize(D::South))),
            "unfocused edge press must retry BeginResize(South) when focus arrives, got {retry_cmds:?}"
        );
        run(
            &mut pen_input,
            vec![egui::Event::PointerButton {
                pos: bottom,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            true,
            false,
        );

        // 4. Stylus pressing an edge while NOT writing starts BeginResize(East),
        //    whereas actively writing mid-stroke (`writing = true`) never triggers a resize.
        pen_input.inject(vec![], true);
        let (stylus_cmds, stylus_icon, _, stylus_near) = run(
            &mut pen_input,
            vec![
                egui::Event::PointerMoved(right_edge),
                egui::Event::PointerButton {
                    pos: right_edge,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            true,
            false,
        );
        assert!(stylus_near);
        assert_eq!(stylus_icon, egui::CursorIcon::ResizeEast);
        assert!(
            stylus_cmds
                .iter()
                .any(|c| matches!(c, ViewportCommand::BeginResize(D::East))),
            "stylus press on edge when not writing must emit BeginResize(East), got {stylus_cmds:?}"
        );
        run(
            &mut pen_input,
            vec![egui::Event::PointerButton {
                pos: right_edge,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            true,
            false,
        );
        let (writing_cmds, _, _, _) = run(
            &mut pen_input,
            vec![
                egui::Event::PointerMoved(right_edge),
                egui::Event::PointerButton {
                    pos: right_edge,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            true,
            true,
        );
        assert!(
            !writing_cmds
                .iter()
                .any(|c| matches!(c, ViewportCommand::BeginResize(_))),
            "actively writing near edge must not emit BeginResize, got {writing_cmds:?}"
        );
    }
}
