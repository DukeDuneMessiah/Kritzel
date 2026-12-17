//! Pictures and small animations in the settings (user request 2026-11-19): what a setting does is shown, not only
//! described. Picture tiles replace segments where the choice is about looks (color scheme, layout, page view,
//! endless canvas); short animations show writing aids (draw and hold, math mode, smoothing, prediction), the lasso,
//! pen effects and "only the pen draws".
//!
//! Everything is drawn with a few shapes, in the colors of the theme, without image files. An animation plays once
//! when its setting changes or the page opens and loops while the pointer rests on it; otherwise it shows its last
//! frame and asks for no further frames (no continuous loop). The settings block pen input, so nothing here touches
//! the pen path.

use crate::theme::{Theme, W, font};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, Painter, Pos2, Rect, Sense, Shape, Stroke, StrokeKind,
    pos2, vec2,
};
use std::f32::consts::TAU;

/// Static mock-ups for picture tiles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mock {
    ThemeSystem,
    ThemeLight,
    ThemeDark,
    Style(crate::theme::ThemeStyle),
    OneNote,
    NotebookNavigation,
    Classic,
    Flip,
    Scroll,
    Free,
    Bounded,
    /// Look of the Goodnotes tool row.
    RowClassic,
    RowModern,
    /// Own title bar with the tabs, or the system's frame above it.
    FrameOwn,
    FrameSystem,
    /// Library cards: all the same size, or in the format of the first page.
    PreviewSame,
    PreviewFormat,
    /// Library stack: task sheet or solution notebook in front.
    StackTask,
    StackNotebook,
    /// Guide lines while aligning a moved selection: edges and centers, centers only, none.
    GuidesAll,
    GuidesCenters,
    GuidesOff,
}

/// Animated previews with the value they show.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Anim {
    /// Smoothing level 0–3.
    Smoothing(u8),
    /// Prediction in ms, `None` off.
    Prediction(Option<u32>),
    DrawHold(bool),
    /// Pen wheel: rest the pen, a ring of pens opens, one is chosen.
    PenWheel(bool),
    Math(bool),
    /// Scribbling over a word erases it.
    ScribbleErase(bool),
    /// A stroke from a terminal becomes a right-angled wire.
    Schematic(bool),
    /// Lasso: 0 whole, 1 half, 2 touched.
    Lasso(u8),
    /// Pen effects 0 off, 1 subtle, 2 strong.
    InkStyle(u8),
    StylusOnly(bool),
    /// Paper pages: `false` flip, `true` scroll.
    PageView(bool),
    /// Endless canvas: `true` OneNote page (fixed at the top left), `false` all directions.
    CanvasMode(bool),
    /// The eraser grows when erasing quickly.
    EraserGrow(bool),
    /// Time window of a pen button double click in ms.
    DoubleClick(u32),
    /// Goodnotes style of the classic view: the tool row with pens, three presets and colors.
    Goodnotes(bool),
    /// Selection bar at the top center (`true`) or right above the selection.
    SelectionBar(bool),
}

/// Length of one run of an animation in seconds.
const PERIOD: f64 = 3.4;

fn paper(th: &Theme) -> Color32 {
    if th.dark {
        Color32::from_rgb(0x22, 0x24, 0x29)
    } else {
        Color32::WHITE
    }
}

fn ink(th: &Theme) -> Color32 {
    if th.dark {
        Color32::from_rgb(0x8E, 0xB8, 0xFF)
    } else {
        Color32::from_rgb(0x15, 0x65, 0xC0)
    }
}

fn smoothstep(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Deterministic small noise in −1..1.
fn noise(i: usize) -> f32 {
    let x = (i as f32 * 12.9898).sin() * 43_758.547;
    (x - x.floor()) * 2.0 - 1.0
}

/// Picture tiles instead of segments: every option shows what it looks like. `true` if the value changed.
pub(crate) fn tiles<T: PartialEq + Clone>(
    ui: &mut egui::Ui,
    th: &Theme,
    value: &mut T,
    options: &[(T, &str, Mock)],
) -> bool {
    tiles_sized(ui, th, value, options, None)
}

/// Like [`tiles`], across the full width with pictures of the given height (wide, low mock-ups).
pub(crate) fn tiles_wide<T: PartialEq + Clone>(
    ui: &mut egui::Ui,
    th: &Theme,
    value: &mut T,
    options: &[(T, &str, Mock)],
    height: f32,
) -> bool {
    tiles_sized(ui, th, value, options, Some(height))
}

fn tiles_sized<T: PartialEq + Clone>(
    ui: &mut egui::Ui,
    th: &Theme,
    value: &mut T,
    options: &[(T, &str, Mock)],
    height: Option<f32>,
) -> bool {
    let total = options.len().max(1);
    let gap = 10.0;
    let available = ui.available_width();
    // Wrap 4+ tiles into 2 columns on narrow windows/phones so every tile stays legible and tappable.
    let cols = if total >= 4 && available < 460.0 {
        2
    } else {
        total
    };
    let n = cols as f32;
    let (w, h) = match height {
        Some(h) => (((available - gap * (n - 1.0)) / n).max(96.0), h),
        None => {
            let w = ((available - gap * (n - 1.0)) / n).clamp(96.0, 200.0);
            (w, (w * 0.6).round())
        }
    };
    let mut changed = false;
    for (row_idx, chunk) in options.chunks(cols).enumerate() {
        if row_idx > 0 {
            ui.add_space(6.0);
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (option, label, mock) in chunk {
                let (rect, response) = ui.allocate_exact_size(vec2(w, h + 28.0), Sense::click());
                let on = value == option;
                let picture = Rect::from_min_size(rect.min, vec2(w, h));
                let p = ui.painter();
                p.rect_filled(picture, CornerRadius::same(10), th.surface2);
                draw_mock(&p.with_clip_rect(picture.shrink(1.0)), picture, *mock, th);
                p.rect_stroke(
                    picture,
                    CornerRadius::same(10),
                    if on {
                        Stroke::new(2.5, th.acc)
                    } else if response.hovered() {
                        Stroke::new(1.5, th.line2)
                    } else {
                        Stroke::new(1.0, th.line)
                    },
                    StrokeKind::Inside,
                );
                if on {
                    let badge = picture.right_top() + vec2(-14.0, 14.0);
                    p.circle_filled(badge, 9.0, th.acc);
                    p.line_segment(
                        [badge + vec2(-4.0, 0.0), badge + vec2(-1.0, 3.0)],
                        Stroke::new(2.0, th.onacc),
                    );
                    p.line_segment(
                        [badge + vec2(-1.0, 3.0), badge + vec2(4.0, -3.0)],
                        Stroke::new(2.0, th.onacc),
                    );
                }
                p.text(
                    pos2(rect.center().x, picture.bottom() + 14.0),
                    Align2::CENTER_CENTER,
                    crate::i18n::tx(label),
                    font(13.0, if on { W::Semi } else { W::Medium }),
                    if on { th.acc } else { th.ink },
                );
                let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
                if response.clicked() && !on {
                    *value = option.clone();
                    changed = true;
                }
            }
        });
    }
    changed
}

/// Small square picture of a switch tile (hovering pen card).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TilePic {
    /// Semi-transparent tool icon next to the hovering pen tip.
    ToolIcon,
    /// Marker under the hovering pen tip in the chosen look (`hoverStyle`).
    InkDot(crate::editor::HoverStyle),
    /// Progress ring filling at the resting pen tip.
    HoldRing,
    /// Modes: a scribble over ink, a tidied fraction, a right-angled wire, a finger moving the page.
    Scribble,
    Math,
    Schematic,
    StylusOnly,
    /// Parts of the magnet: 45° steps, snapping to other objects, resizing onto the grid, line ends on the grid.
    SnapAngle,
    SnapObjects,
    SnapResize,
    SnapLineGrid,
    /// Finger gestures: two and three tapping fingers (undo, redo), three fingers swiping up and down.
    FingerTap,
    FingerSwipe,
}

/// One switch shown as a tile: picture, short title and switch; `note` (may be empty) is a short line below the
/// title, the full explanation `help` appears on hover.
pub(crate) struct SwitchTile<'a> {
    pub value: &'a mut bool,
    pub title: &'a str,
    pub note: &'a str,
    pub help: &'a str,
    pub pic: TilePic,
}

/// What happened to a row of switch tiles in this frame.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct SwitchTilesOut {
    /// The tile whose value changed.
    pub changed: Option<usize>,
    /// The tile under the pointer.
    pub hovered: Option<usize>,
}

/// Switches side by side as tiles with a small square picture (user wish 2026-12-11). A tap anywhere on a tile
/// switches it (48 dp and more on the tablet). In a narrower window two per row, in a very narrow one below each
/// other. `opacity` (0..1) shows the hover opacity setting in the pictures.
pub(crate) fn switch_tiles(
    ui: &mut egui::Ui,
    th: &Theme,
    tiles: &mut [SwitchTile<'_>],
    opacity: f32,
) -> SwitchTilesOut {
    let n = tiles.len().max(1);
    let gap = 10.0;
    let width = ui.available_width();
    let fits = |c: usize| width >= 150.0 * c as f32 + gap * (c - 1) as f32;
    let columns = if fits(n) {
        n
    } else if n > 2 && fits(2) {
        2
    } else {
        1
    };
    let tile_w = (width - gap * (columns - 1) as f32) / columns as f32;
    let pic = 72.0;
    let pad = 10.0;
    // Picture top left, switch top right, the title (and the short note) below across the tile; both may wrap.
    let titles: Vec<_> = tiles
        .iter()
        .map(|tile| {
            ui.painter().layout(
                crate::i18n::tx(tile.title),
                font(13.5, W::Medium),
                th.ink,
                tile_w - 2.0 * pad,
            )
        })
        .collect();
    let notes: Vec<_> = tiles
        .iter()
        .map(|tile| {
            (!tile.note.is_empty()).then(|| {
                ui.painter().layout(
                    crate::i18n::tx(tile.note),
                    font(12.0, W::Regular),
                    th.muted,
                    tile_w - 2.0 * pad,
                )
            })
        })
        .collect();
    let title_h = titles.iter().map(|g| g.size().y).fold(0.0, f32::max);
    let note_h = notes
        .iter()
        .flatten()
        .map(|g| 3.0 + g.size().y)
        .fold(0.0, f32::max);
    let tile_h = pad + pic + 8.0 + title_h + note_h + pad;
    let mut out = SwitchTilesOut::default();
    let mut row_rect = Rect::NOTHING;
    for (i, ((tile, title), note)) in tiles.iter_mut().zip(titles).zip(notes).enumerate() {
        let col = i % columns;
        if col == 0 {
            if i > 0 {
                ui.add_space(gap);
            }
            row_rect = ui
                .allocate_exact_size(vec2(width, tile_h), Sense::hover())
                .0;
        }
        let r = Rect::from_min_size(
            row_rect.min + vec2(col as f32 * (tile_w + gap), 0.0),
            vec2(tile_w, tile_h),
        );
        let id = ui.scope_id().with(("switch_tile", tile.title));
        let response = ui
            .interact(r, id, Sense::click())
            .on_hover_text(crate::i18n::tx(tile.help))
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let keyboard = response.has_focus()
            && ui.input_mut(|i| {
                i.consume_key(egui::Modifiers::NONE, egui::Key::Space)
                    || i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)
            });
        if response.clicked() || keyboard {
            *tile.value = !*tile.value;
            out.changed = Some(i);
        }
        if response.hovered() {
            out.hovered = Some(i);
        }
        let on = *tile.value;
        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::Role::CheckBox,
                ui.is_enabled(),
                on,
                crate::i18n::tx(tile.title),
            )
        });
        let p = ui.painter();
        p.rect_filled(r, CornerRadius::same(10), th.surface2);
        p.rect_stroke(
            r,
            CornerRadius::same(10),
            if response.hovered() {
                Stroke::new(1.5, th.line2)
            } else {
                Stroke::new(1.0, th.line)
            },
            StrokeKind::Inside,
        );
        let picture = Rect::from_min_size(r.min + vec2(pad, pad), vec2(pic, pic));
        p.rect_filled(picture, CornerRadius::same(8), paper(th));
        draw_tile_pic(
            &p.with_clip_rect(picture.shrink(1.0)),
            picture,
            tile.pic,
            on,
            opacity,
            th,
        );
        p.rect_stroke(
            picture,
            CornerRadius::same(8),
            Stroke::new(1.0, th.line),
            StrokeKind::Inside,
        );
        let switch_center = pos2(r.right() - pad - 21.0, picture.top() + 14.0);
        let title_top = picture.bottom() + 8.0;
        let this_title_h = title.size().y;
        p.galley(pos2(r.left() + pad, title_top), title, th.ink);
        if let Some(note) = note {
            p.galley(
                pos2(r.left() + pad, title_top + this_title_h + 3.0),
                note,
                th.muted,
            );
        }
        crate::settings_ui::paint_toggle(ui, th, switch_center, id, on);
    }
    out
}

/// Hovering pen as in the editor: a slim stylus from the bottom right, its tip at `tip`.
fn hover_stylus(p: &Painter, tip: Pos2, th: &Theme) {
    let dir = vec2(1.0, 1.15).normalized();
    let normal = vec2(-dir.y, dir.x);
    let body = th.muted.gamma_multiply(0.55);
    let start = tip + dir * 9.0;
    p.add(Shape::convex_polygon(
        vec![tip, start + normal * 3.0, start - normal * 3.0],
        body,
        Stroke::NONE,
    ));
    p.line_segment([start, start + dir * 40.0], Stroke::new(6.0, body));
}

/// Small dots of a grid every `step` points inside `r`.
fn grid_dots(p: &Painter, r: Rect, step: f32, th: &Theme) {
    let mut y = r.top() + step;
    while y < r.bottom() {
        let mut x = r.left() + step;
        while x < r.right() {
            p.circle_filled(pos2(x, y), 1.1, th.line2);
            x += step;
        }
        y += step;
    }
}

/// Pictures of the mode and magnet tiles. Off, the whole picture stays visible but faint.
fn draw_mode_pic(p: &Painter, r: Rect, pic: TilePic, th: &Theme) {
    let ink = ink(th);
    let acc = th.acc;
    let dashed = |points: &[Pos2], color: Color32| {
        p.extend(Shape::dashed_line(
            points,
            Stroke::new(1.2, color),
            4.0,
            3.0,
        ));
    };
    match pic {
        TilePic::Scribble => {
            // Two words of handwriting; the right one is scribbled over and fades away.
            let word = |x0: f32, x1: f32| -> Vec<Pos2> {
                (0..=16)
                    .map(|i| {
                        let t = i as f32 / 16.0;
                        pos2(
                            x0 + t * (x1 - x0),
                            r.center().y + (t * TAU * 2.2).sin() * 5.0,
                        )
                    })
                    .collect()
            };
            p.add(Shape::line(
                word(r.left() + 8.0, r.left() + 30.0),
                Stroke::new(2.0, ink),
            ));
            p.add(Shape::line(
                word(r.left() + 38.0, r.right() - 8.0),
                Stroke::new(2.0, ink.gamma_multiply(0.22)),
            ));
            let zigzag: Vec<Pos2> = (0..=7)
                .map(|i| {
                    pos2(
                        r.left() + 38.0 + i as f32 * 3.6,
                        r.center().y + if i % 2 == 0 { -11.0 } else { 11.0 },
                    )
                })
                .collect();
            p.add(Shape::line(zigzag, Stroke::new(1.6, th.muted)));
        }
        TilePic::Math => {
            let c = r.center();
            p.text(
                c - vec2(0.0, 13.0),
                Align2::CENTER_CENTER,
                "x+1",
                font(15.0, W::Medium),
                ink,
            );
            p.line_segment(
                [c + vec2(-20.0, 0.0), c + vec2(20.0, 0.0)],
                Stroke::new(2.0, ink),
            );
            p.text(
                c + vec2(0.0, 13.0),
                Align2::CENTER_CENTER,
                "2x",
                font(15.0, W::Medium),
                ink,
            );
        }
        TilePic::Schematic => {
            // A resistor and a lamp joined by a right-angled wire.
            let a = pos2(r.left() + 24.0, r.top() + 20.0);
            let b = pos2(r.right() - 18.0, r.bottom() - 20.0);
            let resistor = Rect::from_center_size(a - vec2(9.0, 0.0), vec2(14.0, 7.0));
            p.rect_stroke(
                resistor,
                CornerRadius::same(1),
                Stroke::new(1.6, th.ink),
                StrokeKind::Middle,
            );
            p.circle_stroke(b + vec2(7.0, 0.0), 6.0, Stroke::new(1.6, th.ink));
            let mid = (a.x + b.x) / 2.0;
            p.add(Shape::line(
                vec![a, pos2(mid, a.y), pos2(mid, b.y), b],
                Stroke::new(2.0, ink),
            ));
            p.circle_filled(a, 2.5, acc);
            p.circle_filled(b, 2.5, acc);
        }
        TilePic::StylusOnly => {
            // The pen writes at the top, a finger moves the page below.
            let end = pos2(r.right() - 22.0, r.top() + 22.0);
            let stroke: Vec<Pos2> = (0..=12)
                .map(|i| {
                    let t = i as f32 / 12.0;
                    pos2(
                        r.left() + 8.0 + t * (end.x - r.left() - 8.0),
                        end.y + (t * TAU).sin() * 4.0,
                    )
                })
                .collect();
            p.add(Shape::line(stroke, Stroke::new(2.0, ink)));
            hover_stylus(p, end, th);
            let finger = pos2(r.left() + 30.0, r.bottom() - 18.0);
            p.circle_stroke(finger, 11.0, Stroke::new(1.5, th.star.gamma_multiply(0.45)));
            p.circle_filled(finger, 7.0, th.star.gamma_multiply(0.9));
            for dir in [-1.0f32, 1.0] {
                let tip = finger + vec2(dir * 24.0, 0.0);
                let back = tip - vec2(dir * 7.0, 0.0);
                p.line_segment(
                    [finger + vec2(dir * 14.0, 0.0), tip],
                    Stroke::new(1.5, th.muted),
                );
                p.line_segment([tip, back + vec2(0.0, -4.0)], Stroke::new(1.5, th.muted));
                p.line_segment([tip, back + vec2(0.0, 4.0)], Stroke::new(1.5, th.muted));
            }
        }
        TilePic::SnapAngle => {
            let o = pos2(r.left() + 14.0, r.bottom() - 14.0);
            dashed(&[o, pos2(r.right() - 8.0, o.y)], th.muted);
            let dir = vec2(1.0, -1.0).normalized();
            p.line_segment([o, o + dir * 50.0], Stroke::new(2.2, ink));
            let arc: Vec<Pos2> = (0..=10)
                .map(|i| {
                    let a = -std::f32::consts::FRAC_PI_4 * i as f32 / 10.0;
                    o + vec2(a.cos(), a.sin()) * 24.0
                })
                .collect();
            p.add(Shape::line(arc, Stroke::new(1.6, acc)));
            for k in 0..2 {
                let a = -std::f32::consts::FRAC_PI_4 * k as f32;
                let d = vec2(a.cos(), a.sin());
                p.line_segment([o + d * 30.0, o + d * 35.0], Stroke::new(1.4, acc));
            }
            p.text(
                o + vec2(30.0, -9.0),
                Align2::LEFT_CENTER,
                "45°",
                font(10.5, W::Semi),
                acc,
            );
        }
        TilePic::SnapObjects => {
            let fixed = Rect::from_min_size(pos2(r.left() + 9.0, r.top() + 22.0), vec2(22.0, 28.0));
            let moved =
                Rect::from_min_size(pos2(r.left() + 41.0, r.top() + 22.0), vec2(22.0, 18.0));
            p.rect_filled(fixed, CornerRadius::same(2), th.surface2);
            p.rect_stroke(
                fixed,
                CornerRadius::same(2),
                Stroke::new(1.6, th.ink),
                StrokeKind::Middle,
            );
            p.rect_stroke(
                moved,
                CornerRadius::same(2),
                Stroke::new(1.8, acc),
                StrokeKind::Middle,
            );
            dashed(
                &[
                    pos2(r.left() + 4.0, fixed.top()),
                    pos2(r.right() - 4.0, fixed.top()),
                ],
                acc,
            );
            p.circle_filled(fixed.right_top(), 2.5, acc);
            p.circle_filled(moved.left_top(), 2.5, acc);
        }
        TilePic::SnapResize => {
            grid_dots(p, r, 12.0, th);
            let sel = Rect::from_min_max(
                pos2(r.left() + 12.0, r.top() + 12.0),
                pos2(r.left() + 48.0, r.top() + 48.0),
            );
            p.extend(Shape::dashed_line(
                &[
                    sel.left_top(),
                    sel.right_top(),
                    sel.right_bottom(),
                    sel.left_bottom(),
                    sel.left_top(),
                ],
                Stroke::new(1.3, acc),
                4.0,
                3.0,
            ));
            for corner in [sel.left_top(), sel.right_top(), sel.left_bottom()] {
                p.rect_filled(
                    Rect::from_center_size(corner, vec2(5.0, 5.0)),
                    1.0,
                    th.surface,
                );
                p.rect_stroke(
                    Rect::from_center_size(corner, vec2(5.0, 5.0)),
                    1.0,
                    Stroke::new(1.2, acc),
                    StrokeKind::Middle,
                );
            }
            let handle = sel.right_bottom();
            p.rect_filled(Rect::from_center_size(handle, vec2(8.0, 8.0)), 2.0, acc);
            let d = vec2(1.0, 1.0).normalized();
            p.line_segment(
                [handle + d * 7.0, handle + d * 15.0],
                Stroke::new(1.5, th.muted),
            );
        }
        TilePic::SnapLineGrid => {
            grid_dots(p, r, 12.0, th);
            let y = r.top() + 48.0;
            p.line_segment(
                [pos2(r.left() + 6.0, y), pos2(r.right() - 6.0, y)],
                Stroke::new(2.0, ink),
            );
            let end = pos2(r.left() + 48.0, y);
            p.line_segment(
                [pos2(r.left() + 14.0, r.top() + 12.0), end],
                Stroke::new(2.0, ink),
            );
            p.circle_stroke(end, 4.5, Stroke::new(1.6, acc));
        }
        TilePic::FingerTap => {
            // Two fingers tap: undo; three fingers tap: redo.
            for (row, count, ccw) in [(0, 2, true), (1, 3, false)] {
                let y = r.top() + 22.0 + row as f32 * 28.0;
                for k in 0..count {
                    fingertip(p, pos2(r.left() + 10.0 + k as f32 * 14.0, y), th);
                }
                turn_arrow(p, pos2(r.right() - 15.0, y), ccw, th.muted);
            }
        }
        TilePic::FingerSwipe => {
            let c = r.center();
            for k in -1..=1 {
                fingertip(p, c + vec2(k as f32 * 14.0, 0.0), th);
            }
            for dir in [-1.0f32, 1.0] {
                let from = c + vec2(0.0, dir * 13.0);
                let tip = c + vec2(0.0, dir * 30.0);
                let stroke = Stroke::new(1.6, th.muted);
                p.line_segment([from, tip], stroke);
                p.line_segment([tip, tip + vec2(-4.5, -dir * 5.0)], stroke);
                p.line_segment([tip, tip + vec2(4.5, -dir * 5.0)], stroke);
            }
        }
        TilePic::ToolIcon | TilePic::InkDot(_) | TilePic::HoldRing => {}
    }
}

/// A fingertip touching the page, as in the "only the pen draws" pictures.
fn fingertip(p: &Painter, at: Pos2, th: &Theme) {
    p.circle_stroke(at, 6.0, Stroke::new(1.2, th.star.gamma_multiply(0.45)));
    p.circle_filled(at, 4.0, th.star.gamma_multiply(0.9));
}

/// Small round arrow: counterclockwise for undo, clockwise for redo.
fn turn_arrow(p: &Painter, c: Pos2, ccw: bool, color: Color32) {
    let sign = if ccw { -1.0 } else { 1.0 };
    let points: Vec<Pos2> = (0..=12)
        .map(|i| {
            let a = -std::f32::consts::FRAC_PI_2 + sign * TAU * 0.7 * i as f32 / 12.0;
            c + vec2(a.cos(), a.sin()) * 7.0
        })
        .collect();
    let end = points[points.len() - 1];
    let before = points[points.len() - 2];
    let dir = (end - before).normalized();
    let normal = vec2(-dir.y, dir.x);
    p.add(Shape::line(points, Stroke::new(1.6, color)));
    p.line_segment(
        [end, end - dir * 4.5 + normal * 3.5],
        Stroke::new(1.6, color),
    );
    p.line_segment(
        [end, end - dir * 4.5 - normal * 3.5],
        Stroke::new(1.6, color),
    );
}

fn draw_tile_pic(p: &Painter, r: Rect, pic: TilePic, on: bool, opacity: f32, th: &Theme) {
    if !matches!(
        pic,
        TilePic::ToolIcon | TilePic::InkDot(_) | TilePic::HoldRing
    ) {
        let mut faded = p.clone();
        if !on {
            faded.multiply_opacity(0.35);
        }
        draw_mode_pic(&faded, r, pic, th);
        return;
    }
    let ink = ink(th);
    // Off: the effect stays visible as a faint outline, so the picture still tells what the switch does.
    let strength = if on { opacity.clamp(0.15, 1.0) } else { 0.18 };
    match pic {
        TilePic::ToolIcon => {
            let tip = r.center() + vec2(-8.0, 4.0);
            hover_stylus(p, tip + vec2(0.0, -2.0), th);
            // Small pen icon up right of the tip, like `paint_hover_marker`.
            let c = tip + vec2(15.0, -15.0);
            let dir = vec2(1.0, -1.0).normalized();
            let normal = vec2(-dir.y, dir.x);
            let color = ink.gamma_multiply(0.75 * strength);
            p.add(Shape::convex_polygon(
                vec![
                    c - dir * 9.0,
                    c - dir * 5.0 + normal * 2.5,
                    c - dir * 5.0 - normal * 2.5,
                ],
                color,
                Stroke::NONE,
            ));
            p.line_segment([c - dir * 5.0, c + dir * 8.0], Stroke::new(5.0, color));
        }
        TilePic::InkDot(style) => {
            use crate::editor::HoverStyle;
            let tip = r.center() + vec2(-6.0, 2.0);
            hover_stylus(p, tip + vec2(0.0, -2.0), th);
            let paper = paper(th);
            // The same three looks as `Editor::paint_hover_marker`, a little larger.
            match style {
                HoverStyle::Ring => {
                    p.circle_stroke(tip, 6.5, Stroke::new(2.0, paper.gamma_multiply(0.8)));
                    p.circle_stroke(
                        tip,
                        6.0,
                        Stroke::new(1.4, ink.gamma_multiply(0.9 * strength)),
                    );
                    p.circle_filled(tip, 1.2, ink.gamma_multiply(strength));
                }
                HoverStyle::Dot => {
                    p.circle_filled(tip, 3.4, paper.gamma_multiply(0.8));
                    p.circle_filled(tip, 2.4, ink.gamma_multiply(strength));
                }
                HoverStyle::Cross => {
                    for dir in [
                        vec2(1.0, 0.0),
                        vec2(-1.0, 0.0),
                        vec2(0.0, 1.0),
                        vec2(0.0, -1.0),
                    ] {
                        p.line_segment(
                            [tip + dir * 3.5, tip + dir * 12.0],
                            Stroke::new(1.5, ink.gamma_multiply(strength)),
                        );
                    }
                    p.circle_filled(tip, 1.3, ink.gamma_multiply(strength));
                }
            }
        }
        TilePic::HoldRing => {
            let tip = r.center() + vec2(4.0, 4.0);
            // A stroke that ends where the pen rests.
            let stroke: Vec<Pos2> = (0..=12)
                .map(|i| {
                    let t = i as f32 / 12.0;
                    pos2(
                        r.left() + 8.0 + t * (tip.x - r.left() - 8.0),
                        tip.y + (t * TAU * 0.75).sin() * 6.0 * (1.0 - t),
                    )
                })
                .collect();
            p.add(Shape::line(stroke, Stroke::new(2.0, ink)));
            let color = Color32::from_rgb(255, 64, 129);
            let alpha = if on { 1.0 } else { 0.25 };
            p.circle_stroke(
                tip,
                11.0,
                Stroke::new(1.0, color.gamma_multiply(0.25 * alpha)),
            );
            let progress = 0.7;
            let steps = 18;
            let arc: Vec<Pos2> = (0..=steps)
                .map(|i| {
                    let a = -std::f32::consts::FRAC_PI_2 + TAU * progress * i as f32 / steps as f32;
                    tip + vec2(a.cos(), a.sin()) * 11.0
                })
                .collect();
            p.add(Shape::line(
                arc,
                Stroke::new(2.5, color.gamma_multiply(alpha)),
            ));
            hover_stylus(p, tip, th);
        }
        // Drawn by `draw_mode_pic`.
        _ => {}
    }
}

/// Mini window: header bar, ribbon and page in the colors of `t`.
fn mini_window(p: &Painter, r: Rect, t: &Theme, one_note: bool) {
    p.rect_filled(r, CornerRadius::same(8), t.bg);
    let head = Rect::from_min_size(r.min, vec2(r.width(), r.height() * 0.13));
    p.rect_filled(head, CornerRadius::ZERO, t.head);
    if one_note {
        for (i, w) in [0.18f32, 0.14, 0.16].iter().enumerate() {
            let x = r.left() + r.width() * (0.06 + i as f32 * 0.2);
            let pill = Rect::from_min_size(
                pos2(x, head.top() + head.height() * 0.22),
                vec2(r.width() * w, head.height() * 0.56),
            );
            p.rect_filled(
                pill,
                CornerRadius::same(6),
                if i == 0 { t.acc } else { t.line2 },
            );
        }
    }
    let ribbon = Rect::from_min_size(
        pos2(r.left(), head.bottom()),
        vec2(r.width(), r.height() * 0.13),
    );
    p.rect_filled(ribbon, CornerRadius::ZERO, t.toolbar);
    for i in 0..6 {
        let x = ribbon.left() + r.width() * (0.08 + i as f32 * 0.07);
        p.line_segment(
            [
                pos2(x, ribbon.top()),
                pos2(x, ribbon.top() + ribbon.height() * 0.7),
            ],
            Stroke::new(
                r.width() * 0.025,
                [t.ink, t.err, t.acc, t.add, t.star, t.muted][i],
            ),
        );
    }
    let page = Rect::from_min_max(
        pos2(
            r.left() + r.width() * 0.1,
            ribbon.bottom() + r.height() * 0.06,
        ),
        pos2(r.right() - r.width() * 0.1, r.bottom() + 4.0),
    );
    p.rect_filled(page, CornerRadius::same(3), t.surface);
    for i in 1..5 {
        let y = page.top() + page.height() * i as f32 * 0.2;
        p.line_segment(
            [pos2(page.left() + 6.0, y), pos2(page.right() - 6.0, y)],
            Stroke::new(1.0, t.line2),
        );
    }
}

fn mini_notebook_navigation(p: &Painter, r: Rect, th: &Theme) {
    let split = r.left() + r.width() * 0.49;
    let top = r.top() + r.height() * 0.14;
    let editor = Rect::from_min_max(pos2(split, top), r.max);
    mini_window(&p.with_clip_rect(editor), editor, th, false);
    p.rect_filled(
        Rect::from_min_max(r.min, pos2(r.right(), top)),
        CornerRadius::same(3),
        th.head,
    );
    let section_width = (split - r.left()) * 0.53;
    let divider = r.left() + section_width;
    let sections = Rect::from_min_max(pos2(r.left(), top), pos2(divider, r.bottom()));
    let pages = Rect::from_min_max(pos2(divider, top), pos2(split, r.bottom()));
    p.rect_filled(sections, 0.0, th.surface);
    p.rect_filled(pages, 0.0, th.surface2);
    p.line_segment(
        [sections.right_top(), sections.right_bottom()],
        Stroke::new(1.0, th.line2),
    );
    for (column, label) in [(sections, "Abschnitte"), (pages, "Seiten")] {
        let header = column.left_top() + vec2(5.0, 9.0);
        p.with_clip_rect(column.shrink(2.0)).text(
            header,
            Align2::LEFT_CENTER,
            crate::i18n::t(label),
            font(9.0, W::Semi),
            th.ink,
        );
    }
    let row_h = (sections.height() - 20.0) / 5.0;
    for i in 0..5 {
        let y = top + 20.0 + i as f32 * row_h;
        let row = |column: Rect| {
            Rect::from_min_size(
                pos2(column.left() + 3.0, y),
                vec2(column.width() - 6.0, row_h - 2.0),
            )
        };
        let left = row(sections);
        let right = row(pages);
        for (rect, selected) in [(left, i == 2), (right, i == 1)] {
            if selected {
                p.rect_filled(rect, 3.0, th.accc);
            }
            let indent = if rect == left && i > 0 { 10.0 } else { 4.0 };
            let x = rect.left() + indent;
            let center = rect.center().y;
            if rect == left {
                let color = [th.muted, th.star, th.acc, th.add, th.err][i];
                p.rect_filled(
                    Rect::from_center_size(pos2(x, center), vec2(3.0, 7.0)),
                    1.0,
                    color,
                );
            }
            let start = x + if rect == left { 5.0 } else { 0.0 };
            let end = rect.right() - 4.0 - (i % 3) as f32 * 3.0;
            if end > start {
                p.line_segment(
                    [pos2(start, center), pos2(end, center)],
                    Stroke::new(2.0, if selected { th.acc } else { th.muted }),
                );
            }
        }
    }
}

/// Mini workspace preview for a theme style: header bar, sidebar with colored dots, floating cards and palette strip.
fn mini_theme_style(p: &Painter, r: Rect, style: crate::theme::ThemeStyle, dark: bool) {
    let t = style.theme(dark);
    p.rect_filled(r, CornerRadius::same(8), t.bg);
    let head_h = (r.height() * 0.19).max(12.0);
    let head = Rect::from_min_size(r.min, vec2(r.width(), head_h));
    p.rect_filled(head, CornerRadius::ZERO, t.head);
    p.hline(head.x_range(), head.bottom(), Stroke::new(0.8, t.line));
    // Two pill tabs in the header.
    let tab1 = Rect::from_min_size(
        pos2(head.left() + 6.0, head.top() + head_h * 0.24),
        vec2(r.width() * 0.24, head_h * 0.52),
    );
    let tab2 = Rect::from_min_size(
        pos2(tab1.right() + 4.0, tab1.top()),
        vec2(r.width() * 0.18, tab1.height()),
    );
    p.rect_filled(tab1, CornerRadius::same(4), t.acc);
    p.rect_filled(tab2, CornerRadius::same(4), t.line2);

    // Body: left mini sidebar + right cards.
    let body = Rect::from_min_max(
        pos2(r.left() + 6.0, head.bottom() + 6.0),
        r.max - vec2(6.0, 6.0),
    );
    let side_w = (body.width() * 0.30).max(24.0);
    let side = Rect::from_min_size(body.min, vec2(side_w, body.height()));
    if t.is_expressive() {
        p.rect_filled(side, CornerRadius::same(5), t.surface);
        p.rect_stroke(
            side,
            CornerRadius::same(5),
            Stroke::new(0.8, t.line),
            StrokeKind::Inside,
        );
    }
    let row_step = ((side.height() - 8.0) / 3.0).clamp(8.0, 14.0);
    for i in 0..3 {
        let row = Rect::from_min_size(
            pos2(side.left() + 3.0, side.top() + 4.0 + i as f32 * row_step),
            vec2(side.width() - 6.0, (row_step - 2.0).max(5.0)),
        );
        if i == 0 {
            p.rect_filled(row, CornerRadius::same(3), t.accc);
        }
        let dot_c = pos2(row.left() + 4.5, row.center().y);
        let dot_col = if t.is_expressive() {
            t.section_accent(i)
        } else if i == 0 {
            t.acc
        } else {
            t.muted
        };
        p.circle_filled(dot_c, 2.2, dot_col);
        let line_end = (row.right() - 3.0).max(dot_c.x + 5.0);
        p.line_segment(
            [
                pos2(dot_c.x + 4.5, row.center().y),
                pos2(line_end, row.center().y),
            ],
            Stroke::new(
                1.8,
                if i == 0 {
                    t.acc
                } else {
                    t.muted.gamma_multiply(0.75)
                },
            ),
        );
    }

    // Right: two rounded cards with text lines and an active toggle pill.
    let content = Rect::from_min_max(pos2(side.right() + 6.0, body.top()), body.max);
    let card_h = (content.height() - 5.0) * 0.52;
    let card1 = Rect::from_min_size(content.min, vec2(content.width(), card_h));
    let card2 = Rect::from_min_max(pos2(content.left(), card1.bottom() + 5.0), content.max);
    for (idx, card) in [card1, card2].into_iter().enumerate() {
        p.rect_filled(card, CornerRadius::same(5), t.surface);
        p.rect_stroke(
            card,
            CornerRadius::same(5),
            Stroke::new(0.8, t.line),
            StrokeKind::Inside,
        );
        let y1 = card.top() + card.height() * 0.38;
        let y2 = card.top() + card.height() * 0.70;
        p.line_segment(
            [
                pos2(card.left() + 6.0, y1),
                pos2(card.left() + card.width() * 0.56, y1),
            ],
            Stroke::new(2.0, t.ink.gamma_multiply(0.85)),
        );
        p.line_segment(
            [
                pos2(card.left() + 6.0, y2),
                pos2(card.left() + card.width() * 0.42, y2),
            ],
            Stroke::new(1.5, t.muted.gamma_multiply(0.75)),
        );
        if idx == 0 {
            // Active mini toggle pill on the right.
            let pill =
                Rect::from_center_size(pos2(card.right() - 12.0, card.center().y), vec2(14.0, 8.0));
            p.rect_filled(pill, CornerRadius::same(4), t.acc);
            p.circle_filled(pos2(pill.right() - 4.0, pill.center().y), 2.5, t.onacc);
        } else {
            // Three cheerful palette dots at the bottom right.
            let swatches = t.swatch_preview();
            for (k, col) in swatches.into_iter().enumerate() {
                let cx = card.right() - 7.0 - (2 - k) as f32 * 8.5;
                p.circle_filled(pos2(cx, card.center().y), 3.0, col);
            }
        }
    }
    p.rect_stroke(
        r,
        CornerRadius::same(8),
        Stroke::new(0.8, t.line),
        StrokeKind::Inside,
    );
}

fn draw_mock(p: &Painter, r: Rect, mock: Mock, th: &Theme) {
    let inner = r.shrink(10.0);
    match mock {
        Mock::ThemeLight => mini_window(p, inner, &th.style.theme(false), true),
        Mock::ThemeDark => mini_window(p, inner, &th.style.theme(true), true),
        Mock::ThemeSystem => {
            mini_window(p, inner, &th.style.theme(false), true);
            // Right half dark: follows the system.
            let half = Rect::from_min_max(pos2(inner.center().x, inner.top()), inner.max);
            mini_window(&p.with_clip_rect(half), inner, &th.style.theme(true), true);
            p.line_segment(
                [
                    pos2(inner.center().x, inner.top()),
                    pos2(inner.center().x, inner.bottom()),
                ],
                Stroke::new(1.5, th.acc),
            );
        }
        Mock::Style(style) => mini_theme_style(p, r.shrink(6.0), style, th.dark),
        Mock::OneNote => mini_window(p, inner, th, true),
        Mock::NotebookNavigation => mini_notebook_navigation(p, inner, th),
        Mock::Classic => {
            p.rect_filled(inner, CornerRadius::same(8), th.bg);
            let bar = Rect::from_min_size(inner.min, vec2(inner.width(), inner.height() * 0.16));
            p.rect_filled(bar, CornerRadius::ZERO, th.toolbar);
            let page = Rect::from_min_max(
                pos2(inner.left() + inner.width() * 0.08, bar.bottom() + 6.0),
                pos2(inner.right() - inner.width() * 0.08, inner.bottom() + 4.0),
            );
            p.rect_filled(page, CornerRadius::same(3), th.surface);
            // Floating bar with favorites on the left.
            let float = Rect::from_min_size(
                pos2(inner.left() + 6.0, bar.bottom() + 10.0),
                vec2(inner.width() * 0.09, inner.height() * 0.6),
            );
            p.rect_filled(float, CornerRadius::same(5), th.toolbar);
            p.rect_stroke(
                float,
                CornerRadius::same(5),
                Stroke::new(1.0, th.line2),
                StrokeKind::Inside,
            );
            for i in 0..4 {
                p.circle_filled(
                    pos2(
                        float.center().x,
                        float.top() + 8.0 + i as f32 * float.height() * 0.24,
                    ),
                    float.width() * 0.22,
                    [th.ink, th.err, th.acc, th.add][i],
                );
            }
        }
        Mock::RowClassic | Mock::RowModern => {
            let modern = mock == Mock::RowModern;
            p.rect_filled(inner, CornerRadius::same(8), th.bg);
            let head = Rect::from_min_size(inner.min, vec2(inner.width(), inner.height() * 0.16));
            p.rect_filled(head, CornerRadius::ZERO, th.toolbar);
            let page = Rect::from_min_max(
                pos2(inner.left() + inner.width() * 0.08, head.bottom() + 6.0),
                pos2(inner.right() - inner.width() * 0.08, inner.bottom() + 4.0),
            );
            p.rect_filled(page, CornerRadius::same(3), th.surface);
            // The tool row below the header: light and square-ish, or translucent and round with labels.
            let h = if modern { 30.0 } else { 20.0 };
            let row = Rect::from_center_size(
                pos2(inner.center().x, head.bottom() + 8.0 + h / 2.0),
                vec2(inner.width() * 0.78, h),
            );
            if modern {
                p.rect_filled(
                    row,
                    CornerRadius::same(15),
                    th.surface2.gamma_multiply(0.75),
                );
                p.rect_stroke(
                    row,
                    CornerRadius::same(15),
                    Stroke::new(1.0, th.line2),
                    StrokeKind::Inside,
                );
            } else {
                p.rect_filled(
                    row.translate(vec2(0.0, 2.0)),
                    CornerRadius::same(6),
                    Color32::from_black_alpha(30),
                );
                p.rect_filled(row, CornerRadius::same(6), th.surface2);
            }
            let cy = row.center().y - if modern { 5.0 } else { 0.0 };
            let colors = [th.ink, th.err, th.acc, th.add, th.star, th.muted];
            for i in 0..3 {
                let x = row.left() + 12.0 + i as f32 * 12.0;
                p.line_segment(
                    [pos2(x - 3.0, cy + 4.0), pos2(x + 3.0, cy - 4.0)],
                    Stroke::new(1.6, th.ink),
                );
                if modern {
                    p.line_segment(
                        [
                            pos2(x - 4.0, row.bottom() - 6.0),
                            pos2(x + 4.0, row.bottom() - 6.0),
                        ],
                        Stroke::new(1.5, th.muted),
                    );
                }
            }
            for (i, c) in colors.iter().enumerate() {
                let at = pos2(row.left() + 58.0 + i as f32 * 11.0, cy);
                p.circle_filled(at, 4.0, *c);
            }
            if modern {
                p.line_segment(
                    [
                        pos2(row.left() + 66.0, row.bottom() - 6.0),
                        pos2(row.left() + 104.0, row.bottom() - 6.0),
                    ],
                    Stroke::new(1.5, th.muted),
                );
            }
        }
        Mock::FrameOwn | Mock::FrameSystem => {
            // Kritzel's own title bar (tabs and window buttons in one bar, in the app's colors) or the plain grey
            // title bar of the system above it (user wish 2026-12-01: make the difference clear).
            let system = mock == Mock::FrameSystem;
            p.rect_filled(inner, CornerRadius::same(6), th.bg);
            let mut top = inner.top();
            let glyphs = |p: &Painter, right: f32, cy: f32, c: Color32| {
                let s = Stroke::new(1.3, c);
                p.line_segment([pos2(right - 46.0, cy), pos2(right - 40.0, cy)], s);
                p.rect_stroke(
                    Rect::from_center_size(pos2(right - 27.0, cy), vec2(6.0, 6.0)),
                    CornerRadius::ZERO,
                    s,
                    StrokeKind::Inside,
                );
                p.line_segment(
                    [pos2(right - 13.0, cy - 3.0), pos2(right - 7.0, cy + 3.0)],
                    s,
                );
                p.line_segment(
                    [pos2(right - 13.0, cy + 3.0), pos2(right - 7.0, cy - 3.0)],
                    s,
                );
            };
            if system {
                // Plain system bar: flat grey, app icon and title text, square buttons.
                let title = Rect::from_min_size(inner.min, vec2(inner.width(), 16.0));
                let grey = if th.dark {
                    Color32::from_rgb(0x2B, 0x2B, 0x2B)
                } else {
                    Color32::from_rgb(0xE6, 0xE6, 0xE6)
                };
                let text = if th.dark {
                    Color32::from_rgb(0xC8, 0xC8, 0xC8)
                } else {
                    Color32::from_rgb(0x30, 0x30, 0x30)
                };
                p.rect_filled(title, CornerRadius::ZERO, grey);
                p.rect_filled(
                    Rect::from_center_size(
                        pos2(title.left() + 9.0, title.center().y),
                        vec2(7.0, 7.0),
                    ),
                    CornerRadius::same(1),
                    th.acc,
                );
                p.text(
                    pos2(title.left() + 18.0, title.center().y),
                    Align2::LEFT_CENTER,
                    "Kritzel",
                    font(9.0, W::Regular),
                    text,
                );
                glyphs(p, title.right() - 4.0, title.center().y, text);
                top = title.bottom();
            }
            // The app's bar with the tabs; with its own round window buttons only without the system frame.
            let bar = Rect::from_min_max(pos2(inner.left(), top), pos2(inner.right(), top + 18.0));
            p.rect_filled(bar, CornerRadius::ZERO, th.toolbar);
            for k in 0..3 {
                let tab = Rect::from_min_size(
                    pos2(bar.left() + 6.0 + k as f32 * 40.0, bar.top() + 4.0),
                    vec2(36.0, 11.0),
                );
                p.rect_filled(
                    tab,
                    CornerRadius::same(5),
                    if k == 0 { th.accc } else { th.surface2 },
                );
            }
            if !system {
                glyphs(p, bar.right() - 26.0, bar.center().y, th.ink);
            }
            let page = Rect::from_min_max(
                pos2(inner.left() + inner.width() * 0.18, bar.bottom() + 5.0),
                pos2(inner.right() - inner.width() * 0.18, inner.bottom() + 4.0),
            );
            p.rect_filled(page, CornerRadius::same(3), paper_sheet(th));
        }
        Mock::PreviewSame | Mock::PreviewFormat => {
            // Three notebook cards: a portrait page, a landscape page, a long page.
            let format = mock == Mock::PreviewFormat;
            let w = (inner.width() - 16.0) / 3.0;
            let ratios = [1.41_f32, 0.66, 2.2];
            for (k, ratio) in ratios.iter().enumerate() {
                let h = if format {
                    (w * ratio).clamp(w * 0.45, w * 1.5)
                } else {
                    w * 1.2
                };
                let card = Rect::from_min_size(
                    pos2(inner.left() + k as f32 * (w + 8.0), inner.top() + 4.0),
                    vec2(w, h.min(inner.height() - 4.0)),
                );
                p.rect_filled(card, CornerRadius::same(5), th.surface2);
                let sheet = card.shrink(4.0);
                p.rect_filled(sheet, CornerRadius::same(2), paper_sheet(th));
                if k == 1 {
                    // A picture: sky, sun and hills; cut to the card in "same size".
                    let pic = p.with_clip_rect(sheet);
                    pic.rect_filled(
                        sheet,
                        CornerRadius::same(2),
                        Color32::from_rgb(0x8E, 0xC5, 0xF0),
                    );
                    pic.circle_filled(
                        sheet.left_top() + vec2(sheet.width() * 0.72, sheet.height() * 0.3),
                        sheet.width() * 0.11,
                        Color32::from_rgb(0xFF, 0xD3, 0x4D),
                    );
                    let ground = sheet.top() + sheet.height() * 0.62;
                    pic.add(Shape::convex_polygon(
                        vec![
                            pos2(sheet.left() - 4.0, sheet.bottom()),
                            pos2(
                                sheet.left() + sheet.width() * 0.32,
                                ground - sheet.height() * 0.28,
                            ),
                            pos2(sheet.left() + sheet.width() * 0.7, sheet.bottom()),
                        ],
                        Color32::from_rgb(0x4C, 0x9A, 0x5B),
                        Stroke::NONE,
                    ));
                    pic.add(Shape::convex_polygon(
                        vec![
                            pos2(sheet.left() + sheet.width() * 0.35, sheet.bottom()),
                            pos2(
                                sheet.left() + sheet.width() * 0.72,
                                ground - sheet.height() * 0.12,
                            ),
                            pos2(sheet.right() + 6.0, sheet.bottom()),
                        ],
                        Color32::from_rgb(0x37, 0x7D, 0x48),
                        Stroke::NONE,
                    ));
                    continue;
                }
                // Writing on the page; in "same size" long pages are cut off.
                let lines = (sheet.height() / 7.0) as usize;
                for l in 0..lines.min(8) {
                    let y = sheet.top() + 6.0 + l as f32 * 7.0;
                    p.line_segment(
                        [
                            pos2(sheet.left() + 4.0, y),
                            pos2(sheet.right() - 4.0 - (l % 3) as f32 * 5.0, y),
                        ],
                        Stroke::new(1.2, th.muted),
                    );
                }
            }
        }
        Mock::GuidesAll | Mock::GuidesCenters | Mock::GuidesOff => {
            // A fixed object on the left, the moved selection (dashed, accent) on the right.
            let h = inner.height() * 0.7;
            let w = inner.width() * 0.26;
            let fixed = Rect::from_center_size(
                pos2(inner.left() + inner.width() * 0.28, inner.center().y),
                vec2(w, h),
            );
            let (moved_h, shift) = match mock {
                Mock::GuidesAll => (h, 0.0),
                Mock::GuidesCenters => (h * 0.55, 0.0),
                _ => (h * 0.8, h * 0.16),
            };
            let moved = Rect::from_center_size(
                pos2(
                    inner.left() + inner.width() * 0.72,
                    inner.center().y + shift,
                ),
                vec2(w, moved_h),
            );
            p.rect_filled(fixed, CornerRadius::same(3), th.surface);
            p.rect_stroke(
                fixed,
                CornerRadius::same(3),
                Stroke::new(1.5, th.line2),
                StrokeKind::Middle,
            );
            p.extend(Shape::dashed_line(
                &[
                    moved.left_top(),
                    moved.right_top(),
                    moved.right_bottom(),
                    moved.left_bottom(),
                    moved.left_top(),
                ],
                Stroke::new(1.5, th.acc),
                5.0,
                3.0,
            ));
            let ys: &[f32] = match mock {
                Mock::GuidesAll => &[fixed.top(), fixed.center().y, fixed.bottom()],
                Mock::GuidesCenters => &[fixed.center().y],
                _ => &[],
            };
            for &y in ys {
                p.extend(Shape::dashed_line(
                    &[pos2(inner.left(), y), pos2(inner.right(), y)],
                    Stroke::new(1.0, Color32::from_rgb(0xff, 0x40, 0x81)),
                    4.0,
                    3.0,
                ));
            }
        }
        Mock::StackTask | Mock::StackNotebook => {
            // A stack: the task sheet and two solution notebooks; the chosen one lies in front.
            let notebook_front = mock == Mock::StackNotebook;
            let size = vec2(inner.width() * 0.46, inner.height() * 0.78);
            let base = pos2(inner.center().x - size.x * 0.5 - 8.0, inner.top() + 2.0);
            let task = |p: &Painter, r: Rect| {
                p.rect_filled(r, CornerRadius::same(4), paper_sheet(th));
                p.rect_filled(
                    Rect::from_min_size(r.min + vec2(5.0, 5.0), vec2(r.width() * 0.5, 4.0)),
                    CornerRadius::same(1),
                    th.ink,
                );
                for l in 0..5 {
                    let y = r.top() + 16.0 + l as f32 * 7.0;
                    p.line_segment(
                        [pos2(r.left() + 5.0, y), pos2(r.right() - 5.0, y)],
                        Stroke::new(1.2, th.muted),
                    );
                }
            };
            let notebook = |p: &Painter, r: Rect| {
                p.rect_filled(r, CornerRadius::same(4), paper_sheet(th));
                for l in 0..4 {
                    let y = r.top() + 10.0 + l as f32 * 9.0;
                    let pts: Vec<Pos2> = (0..14)
                        .map(|i| {
                            let x = r.left() + 5.0 + i as f32 * (r.width() - 14.0) / 13.0;
                            pos2(x, y + ((i as f32 + l as f32) * 1.7).sin() * 2.0)
                        })
                        .collect();
                    p.add(Shape::line(pts, Stroke::new(1.3, th.acc)));
                }
            };
            for k in (0..3).rev() {
                let r = Rect::from_min_size(base + vec2(k as f32 * 8.0, k as f32 * 4.0), size);
                p.rect_stroke(
                    r,
                    CornerRadius::same(4),
                    Stroke::new(1.0, th.line2),
                    StrokeKind::Outside,
                );
                let front = k == 0;
                if front == notebook_front {
                    notebook(p, r);
                } else {
                    task(p, r);
                }
            }
        }
        Mock::Flip => {
            let page = Rect::from_center_size(
                inner.center(),
                vec2(inner.height() * 0.62, inner.height() * 0.9),
            );
            p.rect_filled(page, CornerRadius::same(3), paper(th));
            p.rect_stroke(
                page,
                CornerRadius::same(3),
                Stroke::new(1.0, th.line2),
                StrokeKind::Inside,
            );
            for (dx, glyph) in [(-1.0f32, "‹"), (1.0, "›")] {
                p.text(
                    pos2(
                        inner.center().x + dx * (page.width() * 0.5 + 16.0),
                        inner.center().y,
                    ),
                    Align2::CENTER_CENTER,
                    glyph,
                    font(26.0, W::Semi),
                    th.muted,
                );
            }
        }
        Mock::Scroll => {
            let w = inner.height() * 0.5;
            for i in 0..3 {
                let page = Rect::from_min_size(
                    pos2(
                        inner.center().x - w / 2.0,
                        inner.top() - 18.0 + i as f32 * (w * 1.35 + 6.0),
                    ),
                    vec2(w, w * 1.35),
                );
                p.rect_filled(page, CornerRadius::same(3), paper(th));
                p.rect_stroke(
                    page,
                    CornerRadius::same(3),
                    Stroke::new(1.0, th.line2),
                    StrokeKind::Inside,
                );
            }
            let track = Rect::from_min_size(
                pos2(inner.right() - 6.0, inner.top()),
                vec2(3.0, inner.height()),
            );
            p.rect_filled(track, CornerRadius::same(2), th.line);
            p.rect_filled(
                Rect::from_min_size(
                    track.min + vec2(0.0, inner.height() * 0.3),
                    vec2(3.0, inner.height() * 0.3),
                ),
                CornerRadius::same(2),
                th.muted,
            );
        }
        Mock::Free | Mock::Bounded => {
            p.rect_filled(inner, CornerRadius::same(6), paper(th));
            for i in 0..12 {
                for j in 0..8 {
                    p.circle_filled(
                        pos2(
                            inner.left() + 6.0 + i as f32 * inner.width() / 12.0,
                            inner.top() + 6.0 + j as f32 * inner.height() / 8.0,
                        ),
                        1.0,
                        th.line2,
                    );
                }
            }
            let origin = inner.left_top() + vec2(inner.width() * 0.32, inner.height() * 0.35);
            if mock == Mock::Bounded {
                // Edge at the top and on the left.
                p.line_segment(
                    [origin, pos2(inner.right(), origin.y)],
                    Stroke::new(2.0, th.acc),
                );
                p.line_segment(
                    [origin, pos2(origin.x, inner.bottom())],
                    Stroke::new(2.0, th.acc),
                );
                p.rect_filled(
                    Rect::from_min_max(inner.min, pos2(inner.right(), origin.y)),
                    CornerRadius::ZERO,
                    th.bg.gamma_multiply(0.7),
                );
                p.rect_filled(
                    Rect::from_min_max(
                        pos2(inner.left(), origin.y),
                        pos2(origin.x, inner.bottom()),
                    ),
                    CornerRadius::ZERO,
                    th.bg.gamma_multiply(0.7),
                );
                for (a, b) in [
                    (vec2(1.0, 0.0), vec2(0.0, 0.0)),
                    (vec2(0.0, 1.0), vec2(0.0, 0.0)),
                ] {
                    let tip = origin + (a * inner.width() * 0.55 + a * 0.0) * 0.9 + b;
                    p.text(
                        tip,
                        Align2::CENTER_CENTER,
                        if a.x > 0.0 { "→" } else { "↓" },
                        font(16.0, W::Semi),
                        th.acc,
                    );
                }
            } else {
                for (glyph, d) in [
                    ("←", vec2(-1.0, 0.0)),
                    ("→", vec2(1.0, 0.0)),
                    ("↑", vec2(0.0, -1.0)),
                    ("↓", vec2(0.0, 1.0)),
                ] {
                    p.text(
                        origin + d * vec2(inner.width() * 0.22, inner.height() * 0.28),
                        Align2::CENTER_CENTER,
                        glyph,
                        font(16.0, W::Semi),
                        th.acc,
                    );
                }
            }
            p.circle_filled(origin, 3.5, th.acc);
        }
    }
}

/// Animated preview over the full width. Plays when its value changes or the page opens and loops while the
/// pointer rests on it.
pub(crate) fn animated(ui: &mut egui::Ui, th: &Theme, anim: Anim) {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, 112.0), Sense::click());
    let id = response.id.with("preview");
    let now = ui.input(|i| i.time);
    let key = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        anim.hash(&mut h);
        h.finish()
    };
    let (stored, start) = ui
        .data(|d| d.get_temp::<(u64, f64)>(id))
        .unwrap_or((key ^ 1, now));
    // A tap plays it again (the tablet has no pointer resting on it).
    let start = if stored != key || response.clicked() {
        now
    } else {
        start
    };
    ui.data_mut(|d| d.insert_temp(id, (key, start)));
    let elapsed = now - start;
    let hovered = response.hovered();
    let phase = if hovered {
        ((elapsed % PERIOD) / PERIOD) as f32
    } else if elapsed < PERIOD {
        (elapsed / PERIOD) as f32
    } else {
        1.0
    };
    if hovered || elapsed < PERIOD {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(33));
    }
    let p = ui.painter().with_clip_rect(rect);
    p.rect_filled(rect, CornerRadius::same(10), paper(th));
    p.rect_stroke(
        rect,
        CornerRadius::same(10),
        Stroke::new(1.0, th.line),
        StrokeKind::Inside,
    );
    let caption = draw_anim(&p, rect.shrink2(vec2(16.0, 12.0)), anim, phase, th);
    let caption = p.text(
        rect.left_bottom() + vec2(12.0, -10.0),
        Align2::LEFT_BOTTOM,
        crate::i18n::tx(caption),
        font(11.5, W::Medium),
        th.muted,
    );
    if !hovered {
        // The hint only where it does not run into the caption (narrow window, long caption).
        let hint = p.layout_no_wrap(
            crate::i18n::t(if cfg!(target_os = "android") {
                "Antippen: nochmal zeigen"
            } else {
                "Klick oder Maus darauf: nochmal zeigen"
            })
            .to_string(),
            font(10.5, W::Regular),
            th.muted.gamma_multiply(0.7),
        );
        let at = rect.right_bottom() + vec2(-12.0 - hint.size().x, -10.0 - hint.size().y);
        if at.x > caption.right() + 16.0 {
            p.galley(at, hint, th.muted);
        }
    }
}

/// Points of a wavy line across `r` with a little tremor, as from a hand.
fn wave(r: Rect, n: usize, tremor: f32) -> Vec<Pos2> {
    (0..=n)
        .map(|i| {
            let t = i as f32 / n as f32;
            pos2(
                r.left() + t * r.width(),
                r.center().y - 4.0 + (t * TAU * 1.4).sin() * r.height() * 0.28 + noise(i) * tremor,
            )
        })
        .collect()
}

/// Moving average over `window` neighbours (the line keeps its ends).
fn smoothed(points: &[Pos2], window: usize) -> Vec<Pos2> {
    if window <= 1 {
        return points.to_vec();
    }
    (0..points.len())
        .map(|i| {
            let a = i.saturating_sub(window / 2);
            let b = (i + window / 2 + 1).min(points.len());
            let n = (b - a) as f32;
            let sum = points[a..b]
                .iter()
                .fold(vec2(0.0, 0.0), |s, p| s + p.to_vec2());
            if i == 0 || i == points.len() - 1 {
                points[i]
            } else {
                (sum / n).to_pos2()
            }
        })
        .collect()
}

fn lerp_points(a: &[Pos2], b: &[Pos2], t: f32) -> Vec<Pos2> {
    a.iter().zip(b).map(|(p, q)| p.lerp(*q, t)).collect()
}

fn pen_tip(p: &Painter, at: Pos2, th: &Theme) {
    p.circle_filled(at, 5.0, th.ink.gamma_multiply(0.85));
    p.circle_stroke(at, 8.0, Stroke::new(1.0, th.ink.gamma_multiply(0.3)));
}

/// Draws one frame and returns the caption.
fn draw_anim(p: &Painter, r: Rect, anim: Anim, t: f32, th: &Theme) -> &'static str {
    let ink = ink(th);
    let line = |points: Vec<Pos2>, w: f32, c: Color32| {
        if points.len() >= 2 {
            p.add(Shape::line(points, Stroke::new(w, c)));
        }
    };
    let area = Rect::from_min_max(r.min, pos2(r.right(), r.bottom() - 16.0));
    match anim {
        Anim::Smoothing(level) => {
            let raw = wave(area, 90, 3.2);
            let soft = smoothed(&raw, [1, 4, 8, 14][level.min(3) as usize]);
            let draw = (t / 0.5).min(1.0);
            if t < 0.5 {
                let n = ((raw.len() as f32) * draw) as usize;
                line(raw[..n.max(2)].to_vec(), 2.6, ink);
                pen_tip(p, raw[n.max(1) - 1], th);
                "Beim Schreiben: die Spitze folgt dem Stift direkt"
            } else {
                let k = smoothstep((t - 0.55) / 0.3);
                line(lerp_points(&raw, &soft, k), 2.6, ink);
                match level {
                    0 => "Aus: der Strich bleibt genau, wie er gezeichnet wurde",
                    1 => "Leicht: kleines Zittern verschwindet nach dem Abheben",
                    2 => "Mittel: ruhiger Strich nach dem Abheben",
                    _ => "Stark: sehr glatt, feine Details werden weicher",
                }
            }
        }
        Anim::Prediction(ms) => {
            // The pen moves straight from left to right; the drawn line lags one frame behind it. With prediction
            // a lighter piece reaches ahead towards the tip.
            let y = area.center().y - 4.0;
            let (x0, x1) = (area.left() + 20.0, area.right() - 40.0);
            let tip_x = x0 + (x1 - x0) * smoothstep(t.min(0.85) / 0.85);
            let lag = 46.0;
            let drawn = (tip_x - lag).max(x0);
            let wave = |x: f32| y + ((x - x0) * 0.05).sin() * 9.0;
            let path = |a: f32, b: f32| -> Vec<Pos2> {
                let n = ((b - a) / 3.0).max(1.0) as usize;
                (0..=n)
                    .map(|i| {
                        let x = a + (b - a) * i as f32 / n as f32;
                        pos2(x, wave(x))
                    })
                    .collect()
            };
            if drawn > x0 + 1.0 {
                line(path(x0, drawn), 2.8, ink);
            }
            if let Some(ms) = ms {
                let ahead = (lag * (ms as f32 / 45.0).min(1.0) * 0.92).min(tip_x - drawn);
                if ahead > 1.0 {
                    line(path(drawn, drawn + ahead), 2.8, ink.gamma_multiply(0.45));
                }
            }
            pen_tip(p, pos2(tip_x, wave(tip_x)), th);
            match ms {
                None => "Aus: der Strich hängt ein kleines Stück hinter der Stiftspitze",
                Some(ms) if ms < 25 => "Wenig voraus: ruhig, ein kleines Stück fehlt noch",
                Some(ms) if ms < 50 => "Die Vorhersage zeichnet das fehlende Stück bis zur Spitze",
                Some(_) => "Viel voraus: ganz nah am Stift, in Kurven etwas unruhiger",
            }
        }
        Anim::DrawHold(on) => {
            let c = area.center() - vec2(area.width() * 0.18, 0.0);
            let radius = area.height() * 0.42;
            let rough: Vec<Pos2> = (0..=60)
                .map(|i| {
                    let s = i as f32 / 60.0 * TAU * 1.04 - 1.4;
                    let rr = radius * (1.0 + 0.09 * (s * 3.0).sin() + noise(i) * 0.025);
                    pos2(c.x + rr * s.cos() * 1.15, c.y + rr * s.sin())
                })
                .collect();
            let perfect: Vec<Pos2> = (0..=60)
                .map(|i| {
                    let s = i as f32 / 60.0 * TAU - 1.4;
                    pos2(c.x + radius * 1.1 * s.cos(), c.y + radius * s.sin())
                })
                .collect();
            if t < 0.42 {
                let n = ((rough.len() as f32) * t / 0.42) as usize;
                line(rough[..n.max(2)].to_vec(), 2.6, ink);
                pen_tip(p, rough[n.max(1) - 1], th);
                "Kreis zeichnen …"
            } else if t < 0.68 {
                line(rough.clone(), 2.6, ink);
                let end = *rough.last().expect("Punkte");
                let k = (t - 0.42) / 0.26;
                let arc: Vec<Pos2> = (0..=24)
                    .map(|i| {
                        let s = -TAU / 4.0 + i as f32 / 24.0 * TAU * k;
                        end + vec2(s.cos(), s.sin()) * 13.0
                    })
                    .collect();
                line(arc, 2.5, th.acc);
                pen_tip(p, end, th);
                if on {
                    "… und den Stift kurz ruhig halten"
                } else {
                    "Stift halten …"
                }
            } else if on {
                let k = smoothstep((t - 0.68) / 0.18);
                line(lerp_points(&rough, &perfect, k), 2.6, ink);
                "Ein: daraus wird ein sauberer Kreis (auch Linie, Rechteck, Pfeil …)"
            } else {
                line(rough, 2.6, ink);
                "Aus: der Strich bleibt Handschrift"
            }
        }
        Anim::PenWheel(on) => {
            let c = area.center();
            let ring = area.height() * 0.36;
            pen_tip(p, c, th);
            if !on {
                "Aus: Stift ruhig halten tut nichts, ein Punkt entsteht"
            } else if t < 0.35 {
                let arc: Vec<Pos2> = (0..=24)
                    .map(|i| {
                        let s = -TAU / 4.0 + i as f32 / 24.0 * TAU * (t / 0.35);
                        c + vec2(s.cos(), s.sin()) * 13.0
                    })
                    .collect();
                line(arc, 2.5, th.acc);
                "Stift ruhig halten …"
            } else {
                let k = smoothstep((t - 0.35) / 0.2);
                let colors = [
                    Color32::from_rgb(0x1e, 0x88, 0xe5),
                    Color32::from_rgb(0xe5, 0x39, 0x35),
                    Color32::from_rgb(0x43, 0xa0, 0x47),
                    Color32::from_rgb(0xfb, 0x8c, 0x00),
                    Color32::from_rgb(0x8e, 0x24, 0xaa),
                    Color32::from_rgb(0x30, 0x30, 0x30),
                ];
                // The pen slides to the third pen at the end.
                let chosen = if t > 0.7 { Some(2) } else { None };
                for (i, color) in colors.iter().enumerate() {
                    let a = TAU * i as f32 / colors.len() as f32 - TAU / 4.0;
                    let at = c + vec2(a.cos(), a.sin()) * ring * k;
                    let r = if chosen == Some(i) { 11.0 } else { 8.0 } * k;
                    p.circle_filled(at, r, *color);
                    if chosen == Some(i) {
                        p.circle_stroke(at, r, Stroke::new(2.0, th.acc));
                    }
                }
                if chosen.is_some() {
                    "… zum Stift gleiten und abheben: er ist gewählt"
                } else {
                    "Ein Ring mit den Lieblingsstiften öffnet sich"
                }
            }
        }
        Anim::Math(on) => {
            // Real strokes, tidied by the real math mode (`editor::math_demo`): fraction, equals sign, root and
            // double underline.
            let (before, after) = crate::editor::math_demo();
            let bounds = before
                .iter()
                .chain(after.iter())
                .filter_map(kritzel_core::selection::bounds)
                .reduce(kritzel_core::geom::Bounds::union);
            if let Some(b) = bounds {
                let (w, h) = ((b.r - b.l) as f32, (b.b - b.t) as f32);
                let k = (area.width() / w).min(area.height() / h) * 0.95;
                let origin = area.center() - vec2(w, h) * k / 2.0;
                let (l, top) = (b.l as f32, b.t as f32);
                let to_screen = move |x: f32, y: f32| origin + vec2(x - l, y - top) * k;
                let textures = Default::default();
                let draw = |list: &[kritzel_core::model::Element], count: usize, alpha: f32| {
                    let mut painter = p.clone();
                    painter.multiply_opacity(alpha);
                    for e in list.iter().take(count) {
                        painter.add(crate::render::element(
                            e, k, &to_screen, &painter, &textures,
                        ));
                    }
                };
                if t < 0.55 {
                    let count = ((before.len() as f32) * t / 0.5).ceil() as usize;
                    draw(before, count.min(before.len()), 1.0);
                } else if on {
                    let fade = smoothstep((t - 0.6) / 0.2);
                    draw(before, before.len(), 1.0 - fade);
                    draw(after, after.len(), fade);
                } else {
                    draw(before, before.len(), 1.0);
                }
            }
            if t < 0.55 {
                "Schnell und schief von Hand geschrieben …"
            } else if on {
                "Ein: Bruchstrich, Gleichheitszeichen, Wurzel und Doppelstrich werden sauber"
            } else {
                "Aus: alles bleibt, wie gezeichnet"
            }
        }
        Anim::ScribbleErase(on) => {
            // Two written words; the pen scribbles over the right one. On, the word and the scribble fade away.
            let word = |x0: f32, x1: f32| -> Vec<Pos2> {
                (0..=40)
                    .map(|i| {
                        let f = i as f32 / 40.0;
                        pos2(
                            x0 + f * (x1 - x0),
                            area.center().y
                                + (f * TAU * 3.0).sin() * area.height() * 0.18
                                + noise(i),
                        )
                    })
                    .collect()
            };
            let left = word(area.center().x - 150.0, area.center().x - 30.0);
            let right = word(area.center().x + 10.0, area.center().x + 130.0);
            let zigzag: Vec<Pos2> = (0..=11)
                .map(|i| {
                    pos2(
                        area.center().x + 14.0 + i as f32 * 10.0,
                        area.center().y
                            + if i % 2 == 0 { -22.0 } else { 22.0 }
                            + noise(i + 50) * 3.0,
                    )
                })
                .collect();
            let fade = if on {
                1.0 - smoothstep((t - 0.62) / 0.15)
            } else {
                1.0
            };
            line(left, 2.6, ink);
            line(right, 2.6, ink.gamma_multiply(fade));
            if t > 0.2 {
                let k = ((t - 0.2) / 0.35).min(1.0);
                let n = ((zigzag.len() as f32) * k).ceil() as usize;
                line(
                    zigzag[..n.clamp(2, zigzag.len())].to_vec(),
                    2.4,
                    ink.gamma_multiply(fade),
                );
                if t < 0.55 {
                    pen_tip(p, zigzag[n.clamp(1, zigzag.len()) - 1], th);
                }
            }
            if t < 0.58 {
                "Mehrmals eng über ein Wort kritzeln …"
            } else if on {
                "Ein: das Wort und das Gekritzel verschwinden"
            } else {
                "Aus: das Gekritzel bleibt als Strich stehen"
            }
        }
        Anim::Schematic(on) => {
            // A resistor and a lamp; a freehand stroke from one terminal to the other becomes a right-angled wire.
            let a = area.center() + vec2(-90.0, -area.height() * 0.3);
            let b = area.center() + vec2(90.0, area.height() * 0.3);
            let resistor = Rect::from_center_size(a - vec2(22.0, 0.0), vec2(34.0, 14.0));
            p.rect_stroke(
                resistor,
                CornerRadius::same(2),
                Stroke::new(2.0, th.ink),
                StrokeKind::Middle,
            );
            let lamp = b + vec2(16.0, 0.0);
            p.circle_stroke(lamp, 14.0, Stroke::new(2.0, th.ink));
            let d = 14.0 / std::f32::consts::SQRT_2;
            p.line_segment(
                [lamp + vec2(-d, -d), lamp + vec2(d, d)],
                Stroke::new(1.6, th.ink),
            );
            p.line_segment(
                [lamp + vec2(-d, d), lamp + vec2(d, -d)],
                Stroke::new(1.6, th.ink),
            );
            let n = 48;
            let rough: Vec<Pos2> = (0..=n)
                .map(|i| {
                    let f = i as f32 / n as f32;
                    let base = a.lerp(b, f);
                    base + vec2(0.0, (f * TAU * 0.5).sin() * -22.0 + noise(i) * 1.5)
                })
                .collect();
            // The right-angled wire with the same number of points, evenly along its three pieces.
            let mid = (a.x + b.x) / 2.0;
            let corners = [a, pos2(mid, a.y), pos2(mid, b.y), b];
            let lengths: Vec<f32> = corners.windows(2).map(|w| (w[1] - w[0]).length()).collect();
            let total: f32 = lengths.iter().sum();
            let wire: Vec<Pos2> = (0..=n)
                .map(|i| {
                    let mut s = total * i as f32 / n as f32;
                    for (k, len) in lengths.iter().enumerate() {
                        if s <= *len || k == lengths.len() - 1 {
                            return corners[k].lerp(corners[k + 1], (s / len).min(1.0));
                        }
                        s -= len;
                    }
                    b
                })
                .collect();
            if t < 0.5 {
                let k = ((rough.len() as f32) * t / 0.5) as usize;
                line(rough[..k.clamp(2, rough.len())].to_vec(), 2.6, ink);
                pen_tip(p, rough[k.clamp(1, rough.len()) - 1], th);
            } else if on {
                line(
                    lerp_points(&rough, &wire, smoothstep((t - 0.55) / 0.2)),
                    2.6,
                    ink,
                );
            } else {
                line(rough, 2.6, ink);
            }
            p.circle_filled(a, 4.0, th.acc);
            p.circle_filled(b, 4.0, th.acc);
            if t < 0.5 {
                "Von einem Anschluss zum anderen zeichnen …"
            } else if on {
                "Ein: beim Abheben wird daraus eine rechtwinklige Leitung"
            } else {
                "Aus: der Strich bleibt Handschrift"
            }
        }
        Anim::Lasso(mode) => {
            let c = area.center();
            let circle = c + vec2(-70.0, 0.0);
            let square = Rect::from_center_size(c + vec2(22.0, 2.0), vec2(46.0, 46.0));
            let dash = [c + vec2(4.0, -30.0), c + vec2(90.0, -44.0)];
            // Lasso around the circle, through the middle of the square, just grazing the line.
            let loop_points: Vec<Pos2> = (0..=50)
                .map(|i| {
                    let s = i as f32 / 50.0 * TAU;
                    c + vec2(-58.0 + 82.0 * s.cos(), 38.0 * s.sin())
                })
                .collect();
            let shown = if t < 0.55 {
                ((loop_points.len() as f32) * t / 0.55) as usize
            } else {
                loop_points.len()
            };
            let selected = t >= 0.6;
            let picks = [true, mode >= 1, mode >= 2];
            let color = |i: usize| if selected && picks[i] { th.acc } else { th.ink };
            p.circle_stroke(circle, 18.0, Stroke::new(2.4, color(0)));
            p.rect_stroke(
                square,
                CornerRadius::same(2),
                Stroke::new(2.4, color(1)),
                StrokeKind::Middle,
            );
            p.line_segment(dash, Stroke::new(2.4, color(2)));
            if selected {
                for (i, b) in [
                    Rect::from_center_size(circle, vec2(40.0, 40.0)),
                    square.expand(4.0),
                    Rect::from_two_pos(dash[0], dash[1]).expand(4.0),
                ]
                .iter()
                .enumerate()
                {
                    if picks[i] {
                        p.rect_stroke(
                            *b,
                            CornerRadius::same(3),
                            Stroke::new(1.0, th.acc),
                            StrokeKind::Middle,
                        );
                    }
                }
            }
            p.extend(Shape::dashed_line(
                &loop_points[..shown.max(2)],
                Stroke::new(1.6, th.muted),
                6.0,
                4.0,
            ));
            match mode {
                0 => "Ganz: nur was vollständig im Lasso liegt",
                1 => "Zur Hälfte: was mindestens zur Hälfte darin liegt",
                _ => "Berührt: alles, was das Lasso streift",
            }
        }
        Anim::InkStyle(level) => {
            let pts = wave(area.shrink2(vec2(10.0, 4.0)), 70, 0.0);
            let n = ((pts.len() as f32) * (t / 0.7).min(1.0)) as usize;
            let strength = [0.0, 0.7, 1.6][level.min(2) as usize];
            for i in 1..n.max(2).min(pts.len()) {
                let speed = (pts[i] - pts[i - 1]).length();
                let w = (2.4 + strength * (2.6 - speed * 0.55)).clamp(1.2, 5.5);
                p.line_segment([pts[i - 1], pts[i]], Stroke::new(w, ink));
                p.circle_filled(pts[i], w / 2.0, ink);
            }
            if level > 0 {
                p.circle_filled(pts[0], 2.4 + strength * 1.2, ink);
            }
            if t < 0.7 {
                pen_tip(p, pts[n.max(1).min(pts.len()) - 1], th);
            }
            match level {
                0 => "Aus: gleich breiter, glatter Strich",
                1 => "Dezent: langsam etwas breiter, Tintenpunkt am Anfang",
                _ => "Kräftig: deutlicher Wechsel von breit und schlank",
            }
        }
        Anim::StylusOnly(on) => {
            let shift = if on { smoothstep(t) * 60.0 } else { 0.0 };
            for i in 0..14 {
                let x = area.left() + ((i as f32 * 26.0 + shift) % (area.width() + 26.0));
                p.line_segment(
                    [pos2(x, area.top()), pos2(x, area.bottom())],
                    Stroke::new(1.0, th.line2),
                );
            }
            let from = area.left_center() + vec2(area.width() * 0.25, 0.0);
            let finger = from + vec2(smoothstep(t) * 60.0, -smoothstep(t) * 6.0);
            if !on {
                line(vec![from, finger], 4.0, ink);
            }
            // Fingertip with a touch ring.
            p.circle_stroke(finger, 17.0, Stroke::new(2.0, th.star.gamma_multiply(0.45)));
            p.circle_filled(finger, 11.0, th.star.gamma_multiply(0.9));
            p.text(
                finger - vec2(0.0, 26.0),
                Align2::CENTER_CENTER,
                crate::i18n::t("Finger"),
                font(11.0, W::Semi),
                th.muted,
            );
            if on {
                "Ein: der Finger verschiebt die Seite, nur der Stift schreibt"
            } else {
                "Aus: auch der Finger zeichnet"
            }
        }
        Anim::PageView(scroll) => {
            // Small sheets with ruling: flipping slides one sheet out and the next in, scrolling moves the whole
            // stack up.
            let (pw, ph) = (area.height() * 0.72, area.height() * 1.02);
            let sheet = |r: Rect, n: usize| {
                p.rect_filled(r, CornerRadius::same(3), paper_sheet(th));
                p.rect_stroke(
                    r,
                    CornerRadius::same(3),
                    Stroke::new(1.0, th.line2),
                    StrokeKind::Inside,
                );
                for k in 1..6 {
                    let y = r.top() + r.height() * k as f32 / 6.0;
                    p.line_segment(
                        [pos2(r.left() + 5.0, y), pos2(r.right() - 5.0, y)],
                        Stroke::new(0.8, th.line),
                    );
                }
                p.text(
                    r.center_bottom() - vec2(0.0, 6.0),
                    Align2::CENTER_BOTTOM,
                    format!("{n}"),
                    font(10.0, W::Semi),
                    th.muted,
                );
            };
            let cx = area.center().x;
            if scroll {
                let shift = smoothstep(t) * (ph + 10.0) * 1.4;
                for n in 0..4 {
                    let top = area.top() + 2.0 + n as f32 * (ph + 10.0) - shift;
                    sheet(
                        Rect::from_min_size(pos2(cx - pw / 2.0, top), vec2(pw, ph)),
                        n + 1,
                    );
                }
                "Scrollen: alle Seiten fortlaufend untereinander"
            } else {
                let k = smoothstep((t - 0.35) / 0.4);
                let out = cx - pw / 2.0 - k * (area.width() / 2.0 + pw);
                let into = cx - pw / 2.0 + (1.0 - k) * (area.width() / 2.0 + pw);
                sheet(
                    Rect::from_min_size(pos2(out, area.top() + 2.0), vec2(pw, ph)),
                    1,
                );
                sheet(
                    Rect::from_min_size(pos2(into, area.top() + 2.0), vec2(pw, ph)),
                    2,
                );
                "Blättern: Seite für Seite wie in einem Heft"
            }
        }
        Anim::CanvasMode(one_note) => {
            // The same notes zoom out: a OneNote page stays pinned to its top left corner and grows to the right and
            // down; the free canvas zooms around its middle and has room on every side.
            let zoom = 1.0 - 0.45 * smoothstep(t.min(0.8) / 0.8);
            let origin = if one_note {
                area.left_top() + vec2(6.0, 4.0)
            } else {
                area.center()
            };
            let place = |x: f32, y: f32| {
                let base = if one_note {
                    vec2(x, y)
                } else {
                    vec2(x - 120.0, y - 34.0)
                };
                origin + base * zoom
            };
            if one_note {
                p.line_segment(
                    [area.left_top(), area.left_bottom()],
                    Stroke::new(2.0, th.acc),
                );
                p.line_segment(
                    [area.left_top(), area.right_top()],
                    Stroke::new(2.0, th.acc),
                );
            }
            let lines: [(f32, f32, f32); 4] = [
                (10.0, 14.0, 120.0),
                (10.0, 34.0, 160.0),
                (10.0, 54.0, 90.0),
                (180.0, 70.0, 110.0),
            ];
            for (x, y, w) in lines {
                line(
                    (0..=12)
                        .map(|i| {
                            let f = i as f32 / 12.0;
                            place(x + f * w, y + (f * 9.0).sin() * 2.0)
                        })
                        .collect(),
                    2.0,
                    ink,
                );
            }
            let sticky = Rect::from_two_pos(place(230.0, 6.0), place(290.0, 46.0));
            p.rect_filled(
                sticky,
                CornerRadius::same(2),
                Color32::from_rgb(0xFF, 0xE0, 0x82),
            );
            if !one_note && t > 0.8 {
                let a = smoothstep((t - 0.8) / 0.2);
                for (dir, at) in [
                    (vec2(-1.0, 0.0), area.left_center() + vec2(14.0, 0.0)),
                    (vec2(1.0, 0.0), area.right_center() - vec2(14.0, 0.0)),
                    (vec2(0.0, -1.0), area.center_top() + vec2(0.0, 10.0)),
                    (vec2(0.0, 1.0), area.center_bottom() - vec2(0.0, 10.0)),
                ] {
                    p.arrow(
                        at - dir * 8.0,
                        dir * 12.0,
                        Stroke::new(2.0, th.acc.gamma_multiply(a)),
                    );
                }
            }
            if one_note {
                "Oben links fest: startet oben links, wächst nach rechts und unten"
            } else {
                "Alle Richtungen: Platz auf jeder Seite, Herauszoomen um die Mitte"
            }
        }
        Anim::SelectionBar(top) => {
            // A word on the page is selected; the bar appears at the top center or right above it.
            let word = Rect::from_min_size(
                pos2(
                    area.left() + area.width() * 0.18,
                    area.top() + area.height() * 0.5,
                ),
                vec2(area.width() * 0.34, area.height() * 0.3),
            );
            let pts: Vec<Pos2> = (0..40)
                .map(|i| {
                    let x = word.left() + 6.0 + i as f32 * (word.width() - 12.0) / 39.0;
                    pos2(
                        x,
                        word.center().y + (i as f32 * 0.9).sin() * word.height() * 0.28,
                    )
                })
                .collect();
            line(pts, 2.2, ink);
            if t > 0.15 {
                // Selection frame.
                let a = smoothstep(((t - 0.15) / 0.12).min(1.0));
                p.rect_stroke(
                    word,
                    CornerRadius::same(3),
                    Stroke::new(1.2, th.acc.gamma_multiply(a)),
                    StrokeKind::Outside,
                );
            }
            if t > 0.32 {
                let a = smoothstep(((t - 0.32) / 0.14).min(1.0));
                let size = vec2(area.width() * 0.3, 14.0);
                let at = if top {
                    pos2(area.center().x, area.top() + 9.0)
                } else {
                    pos2(word.center().x, word.top() - 12.0)
                };
                let bar = Rect::from_center_size(at, size);
                p.rect_filled(bar, CornerRadius::same(7), th.surface2.gamma_multiply(a));
                p.rect_stroke(
                    bar,
                    CornerRadius::same(7),
                    Stroke::new(1.0, th.line2.gamma_multiply(a)),
                    StrokeKind::Inside,
                );
                for k in 0..4 {
                    p.circle_filled(
                        pos2(
                            bar.left() + 10.0 + k as f32 * (bar.width() - 20.0) / 3.0,
                            bar.center().y,
                        ),
                        2.5,
                        th.ink.gamma_multiply(a),
                    );
                }
            }
            if top {
                "Die Leiste erscheint oben in der Mitte"
            } else {
                "Die Leiste erscheint direkt über der Auswahl"
            }
        }
        Anim::Goodnotes(on) => {
            // Mini header bar at the top; the page below with a sample stroke.
            let bar = Rect::from_min_size(area.min, vec2(area.width(), 18.0));
            p.rect_filled(bar, CornerRadius::same(5), th.surface2);
            let pen_icon = |at: Pos2, c: Color32, w: f32| {
                p.line_segment(
                    [at + vec2(-4.0, 5.0), at + vec2(4.0, -5.0)],
                    Stroke::new(w, c),
                );
            };
            pen_icon(bar.left_center() + vec2(14.0, 0.0), th.ink, 2.0);
            pen_icon(bar.left_center() + vec2(30.0, 0.0), th.star, 4.0);
            // The pen colors of the OneNote view (`mini_window`): ink, red, light blue, green, yellow, grey.
            let colors = [th.ink, th.err, th.acc, th.add, th.star, th.muted];
            // Steps: 1 a color, 2 a thicker preset, 3 another pen; each keeps the others.
            let step = if t < 0.22 {
                0
            } else if t < 0.48 {
                1
            } else if t < 0.74 {
                2
            } else {
                3
            };
            let color = if step >= 1 { colors[1] } else { colors[0] };
            let width = if step >= 2 { 4.5 } else { 2.0 };
            let calligraphy = step >= 3;
            let page_top = bar.bottom() + 8.0;
            let caption = if on {
                // The row slides in below the header.
                let slide = smoothstep((t / 0.12).min(1.0));
                let row = Rect::from_center_size(
                    pos2(area.center().x, bar.bottom() + 4.0 + 11.0 * slide),
                    vec2(area.width() * 0.78, 20.0),
                );
                p.rect_filled(
                    row,
                    CornerRadius::same(7),
                    th.surface2.gamma_multiply(slide),
                );
                let x0 = row.left() + 10.0;
                // Pens: the third is the calligraphy nib, chosen in the last step.
                for k in 0..3 {
                    let at = pos2(x0 + k as f32 * 16.0, row.center().y);
                    if k == if calligraphy { 2 } else { 0 } {
                        p.rect_filled(
                            Rect::from_center_size(at, vec2(14.0, 16.0)),
                            CornerRadius::same(4),
                            th.accc,
                        );
                    }
                    pen_icon(at, color, if k == 2 { 3.0 } else { 1.6 });
                }
                // Presets: the middle one, then the thick one.
                let px = x0 + 58.0;
                let chosen_preset = if step >= 2 { 2 } else { 1 };
                for k in 0..3 {
                    let at = pos2(px + k as f32 * 22.0, row.center().y);
                    if k == chosen_preset {
                        p.rect_filled(
                            Rect::from_center_size(at, vec2(20.0, 16.0)),
                            CornerRadius::same(4),
                            th.accc,
                        );
                    }
                    p.line_segment(
                        [at - vec2(7.0, 0.0), at + vec2(7.0, 0.0)],
                        Stroke::new([1.0, 2.0, 3.5][k], th.ink),
                    );
                }
                // Colors: black, then red.
                let cx = px + 76.0;
                let chosen_color = if step >= 1 { 1 } else { 0 };
                for (k, c) in colors.iter().enumerate() {
                    let at = pos2(cx + k as f32 * 16.0, row.center().y);
                    p.circle_filled(at, 5.5, *c);
                    if k == chosen_color {
                        p.circle_stroke(at, 7.5, Stroke::new(1.5, th.acc));
                    }
                }
                // The pointer moves to what changes next.
                let target = match step {
                    0 | 1 => pos2(cx + 16.0, row.center().y),
                    2 => pos2(px + 44.0, row.center().y),
                    _ => pos2(x0 + 32.0, row.center().y),
                };
                p.circle_filled(target + vec2(5.0, 7.0), 3.5, th.acc.gamma_multiply(0.85));
                "Farbe, Dicke, Stift: jede Wahl lässt die anderen"
            } else {
                // Before: one pill with color and width; its menu opens for every change.
                let pill = Rect::from_min_size(bar.left_top() + vec2(44.0, 3.0), vec2(30.0, 12.0));
                p.rect_filled(pill, CornerRadius::same(6), th.line2);
                p.circle_filled(pill.left_center() + vec2(7.0, 0.0), 3.5, color);
                if (0.15..0.7).contains(&t) {
                    let menu =
                        Rect::from_min_size(pill.left_bottom() + vec2(0.0, 4.0), vec2(110.0, 30.0));
                    p.rect_filled(menu, CornerRadius::same(6), th.surface2);
                    for (k, c) in colors.iter().enumerate() {
                        p.circle_filled(
                            menu.left_top() + vec2(12.0 + k as f32 * 16.0, 10.0),
                            5.0,
                            *c,
                        );
                    }
                    p.line_segment(
                        [
                            menu.left_bottom() + vec2(8.0, -8.0),
                            menu.right_bottom() + vec2(-8.0, -8.0),
                        ],
                        Stroke::new(2.0, th.muted),
                    );
                }
                "Aus: Farbe und Dicke im Menü neben dem Stift"
            };
            // Sample stroke in the current pen, color and width.
            let wave: Vec<Pos2> = (0..40)
                .map(|i| {
                    let f = i as f32 / 39.0;
                    pos2(
                        area.right() - area.width() * 0.34 + f * area.width() * 0.3,
                        page_top + 34.0 + (f * TAU * 1.5).sin() * 9.0,
                    )
                })
                .collect();
            if calligraphy {
                for pair in wave.windows(2) {
                    let d = pair[1] - pair[0];
                    let w = width * (0.4 + 0.9 * (d.y / d.length().max(0.01)).abs());
                    line(pair.to_vec(), w, color);
                }
            } else {
                line(wave, width, color);
            }
            caption
        }
        Anim::EraserGrow(grow) => {
            // Three lines; the eraser runs over them slowly, then fast. With "grows" its circle gets bigger at speed.
            for k in 0..3 {
                let y = area.top() + 14.0 + k as f32 * 22.0;
                line(
                    vec![pos2(area.left() + 10.0, y), pos2(area.right() - 10.0, y)],
                    3.0,
                    ink,
                );
            }
            let speed = (t * TAU).sin().abs();
            let x = area.left() + 20.0 + (area.width() - 40.0) * t;
            let y = area.top() + 36.0 + (t * TAU * 3.0).sin() * 24.0;
            let radius = if grow { 8.0 + speed * 14.0 } else { 9.0 };
            // The trail is erased: paper over the lines, as wide as the eraser was.
            let steps = (t * 60.0) as usize;
            for i in 0..steps {
                let f = i as f32 / 60.0;
                let sp = (f * TAU).sin().abs();
                let r = if grow { 8.0 + sp * 14.0 } else { 9.0 };
                let at = pos2(
                    area.left() + 20.0 + (area.width() - 40.0) * f,
                    area.top() + 36.0 + (f * TAU * 3.0).sin() * 24.0,
                );
                p.circle_filled(at, r, paper(th));
            }
            p.circle_stroke(pos2(x, y), radius, Stroke::new(1.5, th.muted));
            if grow {
                "Wächst: wer schnell radiert, nimmt mehr mit"
            } else {
                "Aus: der Radierer bleibt immer gleich gross"
            }
        }
        Anim::DoubleClick(ms) => {
            // Time axis 0–1200 ms: the window after the first press is blue. A fast second press lands inside
            // (double click), a slow one outside (two single presses).
            let span = 1200.0;
            let x_of = |v: f32| area.left() + 10.0 + (area.width() - 20.0) * (v / span);
            let y = area.center().y + 6.0;
            p.line_segment(
                [pos2(x_of(0.0), y), pos2(x_of(span), y)],
                Stroke::new(1.5, th.line2),
            );
            let band =
                Rect::from_min_max(pos2(x_of(0.0), y - 16.0), pos2(x_of(ms as f32), y + 16.0));
            p.rect_filled(band, CornerRadius::same(6), th.acc.gamma_multiply(0.22));
            p.text(
                band.right_top() + vec2(-4.0, -4.0),
                Align2::RIGHT_BOTTOM,
                format!("{ms} ms"),
                font(11.0, W::Semi),
                th.acc,
            );
            p.circle_filled(pos2(x_of(0.0), y), 6.0, th.ink);
            let second = if t < 0.5 { 260.0 } else { 760.0 };
            let k = smoothstep(((t % 0.5) / 0.5 - 0.15) / 0.5);
            if k > 0.0 {
                let inside = second <= ms as f32;
                let at = pos2(x_of(second), y);
                p.circle_filled(at, 6.0 * k, if inside { th.acc } else { th.err });
                p.text(
                    at + vec2(0.0, 22.0),
                    Align2::CENTER_CENTER,
                    crate::i18n::t(if inside { "Doppelklick" } else { "2× einzeln" }),
                    font(11.0, W::Semi),
                    if inside { th.acc } else { th.err },
                );
            }
            "Zweiter Druck im blauen Bereich: Doppelklick"
        }
    }
}

/// Paper of a small sheet in the page previews (a little lighter than the preview's own paper).
fn paper_sheet(th: &Theme) -> Color32 {
    if th.dark {
        Color32::from_rgb(0x2C, 0x2F, 0x36)
    } else {
        Color32::from_rgb(0xFB, 0xFB, 0xFD)
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn previews_restart_when_their_value_changes_and_stop_afterwards() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let run = |time: f64, anim: Anim| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    time: Some(time),
                    ..Default::default()
                },
                |ui| animated(ui, &Theme::DARK, anim),
            );
            out.textures_delta.clear();
            out.viewport_output
                .values()
                .any(|v| v.repaint_delay < std::time::Duration::from_secs(1))
        };
        assert!(run(0.0, Anim::DrawHold(true)), "plays when shown");
        assert!(run(1.0, Anim::DrawHold(true)));
        assert!(!run(10.0, Anim::DrawHold(true)), "then rests");
        assert!(
            run(11.0, Anim::DrawHold(false)),
            "plays again after a change"
        );
        // Every animation draws every phase without panicking.
        for anim in [
            Anim::Smoothing(0),
            Anim::Smoothing(3),
            Anim::Prediction(None),
            Anim::Prediction(Some(40)),
            Anim::DrawHold(false),
            Anim::Math(true),
            Anim::Math(false),
            Anim::ScribbleErase(true),
            Anim::ScribbleErase(false),
            Anim::Schematic(true),
            Anim::Schematic(false),
            Anim::Lasso(0),
            Anim::Lasso(2),
            Anim::InkStyle(2),
            Anim::StylusOnly(true),
            Anim::StylusOnly(false),
            Anim::SelectionBar(true),
            Anim::SelectionBar(false),
        ] {
            for k in 0..12 {
                run(20.0 + k as f64 * 0.3, anim);
            }
        }
    }

    #[test]
    fn switch_tiles_sit_side_by_side_and_a_tap_toggles() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let (mut a, mut b, mut c) = (true, true, false);
        let run = |events: Vec<egui::Event>, a: &mut bool, b: &mut bool, c: &mut bool| {
            let mut span = (0.0, 0.0);
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(640.0, 400.0))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let top = ui.cursor().top();
                    switch_tiles(
                        ui,
                        &Theme::DARK,
                        &mut [
                            SwitchTile {
                                value: a,
                                title: "A",
                                note: "",
                                help: "a",
                                pic: TilePic::ToolIcon,
                            },
                            SwitchTile {
                                value: b,
                                title: "B",
                                note: "",
                                help: "b",
                                pic: TilePic::InkDot(crate::editor::HoverStyle::Ring),
                            },
                            SwitchTile {
                                value: c,
                                title: "C",
                                note: "",
                                help: "c",
                                pic: TilePic::HoldRing,
                            },
                        ],
                        1.0,
                    );
                    span = (top, ui.cursor().top());
                },
            );
            out.textures_delta.clear();
            span
        };
        let (top, bottom) = run(vec![], &mut a, &mut b, &mut c);
        assert!(
            bottom - top < 140.0,
            "one row of tiles, not three rows: {}",
            bottom - top
        );
        // Tap on the third tile (right third of the width).
        let at = pos2(560.0, top + 40.0);
        let press = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        run(
            vec![egui::Event::PointerMoved(at), press(true)],
            &mut a,
            &mut b,
            &mut c,
        );
        run(vec![press(false)], &mut a, &mut b, &mut c);
        assert!(a && b && c, "only the tapped switch changes");
    }

    /// The hovering pen tiles, light and dark:
    /// `cargo test -p kritzel-desktop --lib switch_tiles_snapshot -- --ignored`.
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme; benötigt lokalen wgpu-Adapter"]
    fn switch_tiles_snapshot() {
        use crate::qa_render;
        for (name, th) in [
            ("switch-tiles-light", Theme::LIGHT),
            ("switch-tiles-dark", Theme::DARK),
        ] {
            let ctx = egui::Context::default();
            crate::theme::install_fonts(&ctx);
            th.apply(&ctx);
            let (mut a, mut b, mut c) = (true, false, true);
            let mut output = None;
            for frame in 0..3 {
                if let Some(out) = output.as_mut() {
                    qa_render::upload(out);
                }
                output = Some(ctx.run_ui(qa_render::input(640.0, 160.0, frame), |ui| {
                    ui.painter().rect_filled(ui.max_rect(), 0.0, th.surface);
                    ui.add_space(16.0);
                    ui.horizontal(|ui| {
                        ui.add_space(16.0);
                        ui.vertical(|ui| {
                            ui.set_width(600.0);
                            switch_tiles(
                                ui,
                                &th,
                                &mut [
                                    SwitchTile {
                                        value: &mut a,
                                        title: "Werkzeugsymbol an der Stiftspitze",
                                        note: "",
                                        help: "",
                                        pic: TilePic::ToolIcon,
                                    },
                                    SwitchTile {
                                        value: &mut b,
                                        title: "Tintenpunkt unter dem Stift",
                                        note: "",
                                        help: "",
                                        pic: TilePic::InkDot(crate::editor::HoverStyle::Ring),
                                    },
                                    SwitchTile {
                                        value: &mut c,
                                        title: "Halte-Animation",
                                        note: "",
                                        help: "",
                                        pic: TilePic::HoldRing,
                                    },
                                ],
                                1.0,
                            );
                        });
                    });
                }));
            }
            qa_render::save(&ctx, output.unwrap(), 640.0, 160.0, name);
        }
    }

    /// Frames of the scribble and circuit animations, on and off:
    /// `cargo test -p kritzel-desktop --lib mode_animations_snapshot -- --ignored`.
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme; benötigt lokalen wgpu-Adapter"]
    fn mode_animations_snapshot() {
        use crate::qa_render;
        let th = Theme::DARK;
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        th.apply(&ctx);
        let anims = [
            Anim::ScribbleErase(true),
            Anim::ScribbleErase(false),
            Anim::Schematic(true),
            Anim::Schematic(false),
        ];
        let phases = [0.3f32, 0.5, 1.0];
        let mut output = None;
        for frame in 0..3 {
            if let Some(out) = output.as_mut() {
                qa_render::upload(out);
            }
            output = Some(ctx.run_ui(qa_render::input(1376.0, 512.0, frame), |ui| {
                ui.painter().rect_filled(ui.max_rect(), 0.0, th.bg);
                for (row, anim) in anims.iter().enumerate() {
                    for (col, phase) in phases.iter().enumerate() {
                        let r = Rect::from_min_size(
                            pos2(8.0 + col as f32 * 456.0, 8.0 + row as f32 * 124.0),
                            vec2(448.0, 112.0),
                        );
                        let p = ui.painter().with_clip_rect(r);
                        p.rect_filled(r, CornerRadius::same(10), paper(&th));
                        let caption =
                            draw_anim(&p, r.shrink2(vec2(16.0, 12.0)), *anim, *phase, &th);
                        p.text(
                            r.left_bottom() + vec2(12.0, -10.0),
                            Align2::LEFT_BOTTOM,
                            caption,
                            font(11.5, W::Medium),
                            th.muted,
                        );
                    }
                }
            }));
        }
        qa_render::save(&ctx, output.unwrap(), 1376.0, 512.0, "modi-animationen");
    }

    /// Frames of the Goodnotes-style animation (on: four steps, off: two):
    /// `cargo test -p kritzel-desktop --lib goodnotes_preview_snapshot -- --ignored`.
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme; benötigt lokalen wgpu-Adapter"]
    fn goodnotes_preview_snapshot() {
        use crate::qa_render;
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        Theme::LIGHT.apply(&ctx);
        let mut output = None;
        for frame in 0..3 {
            if let Some(out) = output.as_mut() {
                qa_render::upload(out);
            }
            output = Some(ctx.run_ui(qa_render::input(1024.0, 640.0, frame), |ui| {
                let th = &Theme::LIGHT;
                ui.painter().rect_filled(ui.max_rect(), 0.0, th.bg);
                // The tiles of the row style below.
                let mut modern = true;
                ui.scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(Rect::from_min_size(pos2(12.0, 380.0), vec2(700.0, 250.0))),
                    |ui| {
                        tiles(
                            ui,
                            th,
                            &mut modern,
                            &[
                                (false, "Klassisch", Mock::RowClassic),
                                (true, "Modern", Mock::RowModern),
                            ],
                        );
                    },
                );
                for (i, (on, t)) in [
                    (true, 0.1),
                    (true, 0.35),
                    (true, 0.6),
                    (true, 0.9),
                    (false, 0.1),
                    (false, 0.4),
                ]
                .into_iter()
                .enumerate()
                {
                    let r = Rect::from_min_size(
                        pos2(12.0 + (i % 3) as f32 * 336.0, 12.0 + (i / 3) as f32 * 180.0),
                        vec2(324.0, 112.0),
                    );
                    let p = ui.painter().with_clip_rect(r);
                    p.rect_filled(r, CornerRadius::same(10), paper(th));
                    let caption =
                        draw_anim(&p, r.shrink2(vec2(16.0, 12.0)), Anim::Goodnotes(on), t, th);
                    p.text(
                        r.left_bottom() + vec2(12.0, -10.0),
                        Align2::LEFT_BOTTOM,
                        caption,
                        font(11.5, W::Medium),
                        th.muted,
                    );
                }
            }));
        }
        qa_render::save(&ctx, output.unwrap(), 1024.0, 640.0, "goodnotes-vorschau");
    }

    /// Windowless picture of the reworked settings pages:
    /// `cargo test -p kritzel-desktop --lib settings_preview_snapshot -- --ignored`.
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme; benötigt lokalen wgpu-Adapter"]
    fn settings_preview_snapshot() {
        use crate::qa_render;
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        Theme::DARK.apply(&ctx);
        let mut output = None;
        let mut value = 2;
        let mut layout = true;
        let mut navigation = true;
        for frame in 0..4 {
            if let Some(out) = output.as_mut() {
                qa_render::upload(out);
            }
            output = Some(ctx.run_ui(qa_render::input(704.0, 640.0, frame), |ui| {
                ui.painter().rect_filled(ui.max_rect(), 0.0, Theme::DARK.bg);
                ui.vertical(|ui| {
                    tiles(
                        ui,
                        &Theme::DARK,
                        &mut value,
                        &[
                            (0, "Wie das System", Mock::ThemeSystem),
                            (1, "Hell", Mock::ThemeLight),
                            (2, "Dunkel", Mock::ThemeDark),
                        ],
                    );
                    tiles(
                        ui,
                        &Theme::DARK,
                        &mut layout,
                        &[
                            (true, "Ribbon-Ansicht", Mock::OneNote),
                            (false, "Klassisch", Mock::Classic),
                        ],
                    );
                    tiles_wide(
                        ui,
                        &Theme::DARK,
                        &mut navigation,
                        &[
                            (false, "Heft-Tabs", Mock::OneNote),
                            (true, "Abschnitte und Seiten", Mock::NotebookNavigation),
                        ],
                        126.0,
                    );
                    animated(ui, &Theme::DARK, Anim::DrawHold(true));
                    animated(ui, &Theme::DARK, Anim::Lasso(1));
                });
            }));
        }
        qa_render::save(
            &ctx,
            output.unwrap(),
            704.0,
            640.0,
            "einstellungen-vorschau",
        );
    }
}
