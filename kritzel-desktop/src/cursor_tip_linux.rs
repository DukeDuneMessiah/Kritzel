//! Pen tip on the cursor plane, the counterpart to Delegated Ink on Windows.
//!
//! With KWin, a window frame must be finished 6–11 ms before the vblank. KWin, however, updates the cursor plane
//! with its own small commits shortly before the vblank, without recompositing. That is why the input thread draws the
//! latest points and the prediction into a separate cursor surface as soon as a raw report arrives. KWin places it with
//! the pen on the panel, and the window catches up with the stroke one frame later.
//!
//! Drawing is relative to the latest pen position, which KWin also uses for the cursor: the hotspot is in the center.
//! Only with the raw path, opaque pens and scale 1. **Off unless `KRITZEL_CURSOR_TIP=1`:** on the device the tip was
//! offset and flickered (2026-11-12). KWin sets the cursor position itself immediately on every report; our image for
//! that position arrives shortly after. If the vblank falls in between, the old image sits at the new position.
use crate::{
    ink,
    pen_direct::{DirectTarget, Reading},
};
use eframe::egui::{self, Color32, Pos2};
use kritzel_core::direct_pen::Calibration;
use resvg::tiny_skia::{
    Color, FillRule, LineCap, Mask, Paint, PathBuilder, PixmapMut, Rect, Stroke, Transform,
};
use std::{
    collections::VecDeque,
    os::fd::{AsFd, BorrowedFd, FromRawFd, OwnedFd},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use wayland_client::{
    Connection,
    protocol::{wl_buffer::WlBuffer, wl_surface::WlSurface},
};

/// Edge length of the surface. Intel's cursor plane supports 64, 128 and 256 (SIZE_HINTS).
pub const SIZE: u32 = 256;
pub const BUFFERS: usize = 3;
const HOTSPOT: i32 = SIZE as i32 / 2;
/// After lift-off, the stroke end stays on the cursor this long, until the window shows it.
const LIFT_HOLD: Duration = Duration::from_millis(60);
/// Data from the UI is valid only this long. After that the window alone draws again.
const FRESH: Duration = Duration::from_millis(250);

pub fn wanted() -> bool {
    std::env::var("KRITZEL_CURSOR_TIP").as_deref() == Ok("1")
}

/// Shared memory for the images, `memfd` plus `mmap`.
pub struct Memory {
    fd: OwnedFd,
    pointer: *mut u8,
    len: usize,
}

// SAFETY: The memory belongs solely to this object; accesses run under `SURFACE`.
unsafe impl Send for Memory {}

impl Memory {
    pub fn new(len: usize) -> Option<Self> {
        let fd = unsafe { libc::memfd_create(c"kritzel-cursor".as_ptr(), libc::MFD_CLOEXEC) };
        if fd < 0 {
            return None;
        }
        let fd = unsafe { OwnedFd::from_raw_fd(fd) };
        if unsafe { libc::ftruncate(std::os::fd::AsRawFd::as_raw_fd(&fd), len as libc::off_t) } != 0
        {
            return None;
        }
        let pointer = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                len,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                std::os::fd::AsRawFd::as_raw_fd(&fd),
                0,
            )
        };
        (pointer != libc::MAP_FAILED).then(|| Self {
            fd,
            pointer: pointer.cast(),
            len,
        })
    }

    pub fn fd(&self) -> BorrowedFd<'_> {
        self.fd.as_fd()
    }

    fn slice(&mut self, index: usize) -> &mut [u8] {
        let bytes = (SIZE * SIZE * 4) as usize;
        self.slot(index, bytes)
    }

    pub(crate) fn slot(&mut self, index: usize, bytes: usize) -> &mut [u8] {
        let start = index.checked_mul(bytes).expect("SHM buffer offset");
        assert!(bytes <= self.len && start <= self.len - bytes);
        unsafe { std::slice::from_raw_parts_mut(self.pointer.add(start), bytes) }
    }
}

impl Drop for Memory {
    fn drop(&mut self) {
        unsafe {
            libc::munmap(self.pointer.cast(), self.len);
        }
    }
}

pub struct CursorSurface {
    pub connection: Connection,
    pub surface: WlSurface,
    pub buffers: Vec<(WlBuffer, Arc<AtomicBool>)>,
    pub memory: Memory,
}

static SURFACE: Mutex<Option<CursorSurface>> = Mutex::new(None);

pub fn install(surface: CursorSurface) {
    use wayland_client::Proxy;
    octotablet::set_cursor_surface(surface.surface.id().as_ptr() as usize, (HOTSPOT, HOTSPOT));
    *SURFACE.lock().unwrap_or_else(|e| e.into_inner()) = Some(surface);
}

pub fn uninstall() {
    octotablet::set_cursor_surface(0, (0, 0));
    SURFACE.lock().unwrap_or_else(|e| e.into_inner()).take();
}

/// How the UI maps raw points onto the window. Set only while the raw path is drawing.
#[derive(Clone, Copy)]
pub struct Mapping {
    pub target: DirectTarget,
    pub calibration: Calibration,
    pub pixels_per_point: f32,
}

/// Pen and canvas as the editor currently uses them.
#[derive(Clone, Copy)]
pub struct Style {
    pub clip: egui::Rect,
    pub pen: &'static str,
    /// Width in points, with zoom.
    pub width: f32,
    pub color: Color32,
}

static MAPPING: Mutex<Option<(Mapping, Instant)>> = Mutex::new(None);
static STYLE: Mutex<Option<(Style, Instant)>> = Mutex::new(None);
static SHOWS_HOVER: AtomicBool = AtomicBool::new(false);
static ACTIVE: AtomicBool = AtomicBool::new(false);

/// From the window thread, once per pass.
pub fn set_mapping(mapping: Option<Mapping>) {
    *MAPPING.lock().unwrap_or_else(|e| e.into_inner()) = mapping.map(|m| (m, Instant::now()));
}

/// From the editor while it is drawing. `None`: no tool that can display the tip.
pub fn offer_style(style: Option<Style>) {
    *STYLE.lock().unwrap_or_else(|e| e.into_inner()) = style.map(|s| (s, Instant::now()));
}

/// The hover pen pointer currently sits on the cursor plane. The UI then does not draw its own.
pub fn shows_hover() -> bool {
    SHOWS_HOVER.load(Ordering::Relaxed)
}

/// For F12: the tip last went through the cursor plane.
pub fn active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

fn fresh<T: Copy>(slot: &Mutex<Option<(T, Instant)>>) -> Option<T> {
    let guard = slot.lock().unwrap_or_else(|e| e.into_inner());
    guard
        .as_ref()
        .filter(|(_, at)| at.elapsed() < FRESH)
        .map(|(value, _)| *value)
}

#[derive(Clone, Copy, PartialEq)]
enum Shown {
    Hidden,
    Hover,
    Ink,
}

/// Lives in the input thread of the raw path.
pub struct Tip {
    points: VecDeque<Reading>,
    lifted: Option<Instant>,
    shown: Shown,
    frame: u32,
    size_mm: [f64; 2],
    enabled: bool,
}

impl Tip {
    pub fn new(size_mm: [f64; 2]) -> Self {
        Self {
            points: VecDeque::with_capacity(96),
            lifted: None,
            shown: Shown::Hidden,
            frame: 0,
            size_mm,
            enabled: wanted(),
        }
    }

    /// After every batch of raw reports, once they have received their prediction.
    pub fn update(&mut self, batch: &[Reading]) {
        let Some(&last) = batch.last() else {
            return;
        };
        for reading in batch {
            if reading.gap || !reading.near || reading.eraser {
                self.points.clear();
                self.lifted = None;
            } else if reading.down {
                if self.lifted.take().is_some() {
                    self.points.clear();
                }
                if self.points.len() == 96 {
                    self.points.pop_front();
                }
                self.points.push_back(*reading);
            } else if !self.points.is_empty() && self.lifted.is_none() {
                self.lifted = Some(reading.received);
            }
        }
        if self.lifted.is_some_and(|at| at.elapsed() > LIFT_HOLD) {
            self.points.clear();
            self.lifted = None;
        }
        let scene = self.enabled.then(|| Scene::new(last)).flatten();
        let want = match &scene {
            None => Shown::Hidden,
            Some(_) if !self.points.is_empty() => Shown::Ink,
            Some(scene) if scene.hover.is_some() => Shown::Hover,
            Some(_) => Shown::Hidden,
        };
        // While hovering, KWin moves the cursor itself. A new image is only needed when its content changes.
        if want == self.shown && want != Shown::Ink {
            return;
        }
        let Some(mut guard) = SURFACE.try_lock().ok() else {
            return;
        };
        let Some(cursor) = guard.as_mut() else {
            return;
        };
        if want == Shown::Hidden {
            cursor.surface.attach(None, 0, 0);
            cursor.surface.commit();
            let _ = cursor.connection.flush();
            self.shown = Shown::Hidden;
            SHOWS_HOVER.store(false, Ordering::Relaxed);
            ACTIVE.store(false, Ordering::Relaxed);
            return;
        }
        let Some(index) = cursor
            .buffers
            .iter()
            .position(|(_, busy)| !busy.load(Ordering::Acquire))
        else {
            return;
        };
        let scene = scene.expect("Ohne Szene ist nichts sichtbar");
        let pixels = cursor.memory.slice(index);
        pixels.fill(0);
        if let Some(mut pixmap) = PixmapMut::from_bytes(pixels, SIZE, SIZE) {
            if want == Shown::Ink {
                // It targets the vblank this surface can still reach, not the window's.
                let cap = f64::from(crate::editor::PREDICT_MS.load(Ordering::Relaxed));
                let latency =
                    crate::native_latency::cursor_photon_in_ms(f64::from(last.unit[1])).min(cap);
                scene.ink(&mut pixmap, &self.points, last, self.size_mm, latency);
            } else if let Some(color) = scene.hover {
                hover_dot(&mut pixmap, color, scene.mapping.pixels_per_point);
            }
        }
        let (buffer, busy) = &cursor.buffers[index];
        busy.store(true, Ordering::Release);
        cursor.surface.attach(Some(buffer), 0, 0);
        cursor.surface.damage_buffer(0, 0, SIZE as i32, SIZE as i32);
        self.frame = self.frame.wrapping_add(1);
        crate::native_latency::cursor_present_called(self.frame);
        crate::native_present_linux::cursor_feedback(&cursor.surface, self.frame);
        if crate::pen_log::enabled() {
            crate::pen_log::cursor_called(crate::native_latency::monotonic_ms(), self.frame);
        }
        cursor.surface.commit();
        let _ = cursor.connection.flush();
        self.shown = want;
        SHOWS_HOVER.store(want == Shown::Hover, Ordering::Relaxed);
        ACTIVE.store(want == Shown::Ink, Ordering::Relaxed);
    }
}

/// What to draw, from the point of view of the latest raw report.
struct Scene {
    mapping: Mapping,
    style: Option<Style>,
    /// Pen position in the window, in points. It sits on the hotspot.
    origin: Pos2,
    /// Color of the hover pen pointer.
    hover: Option<Color32>,
}

impl Scene {
    fn new(last: Reading) -> Option<Self> {
        if !last.near || last.eraser {
            return None;
        }
        let mapping = fresh(&MAPPING)?;
        // With a different scale, hotspot and pixels no longer match.
        if (mapping.pixels_per_point - 1.).abs() > f32::EPSILON {
            return None;
        }
        let origin = mapping.target.position(mapping.calibration, last)?;
        let style = fresh(&STYLE).filter(|style| style.clip.contains(origin));
        let hover = style.map(|style| style.color).filter(|_| !last.down);
        Some(Self {
            mapping,
            style: style.filter(|style| style.color.a() == 255 && style.pen != "HIGHLIGHTER"),
            origin,
            hover,
        })
    }

    /// Pixel on the surface, hotspot in the center.
    fn place(&self, reading: Reading) -> Option<Pos2> {
        let at = self
            .mapping
            .target
            .position(self.mapping.calibration, reading)?;
        let ppp = self.mapping.pixels_per_point;
        Some(Pos2::new(HOTSPOT as f32, HOTSPOT as f32) + (at - self.origin) * ppp)
    }

    fn radius(&self, style: &Style, pressure: f32) -> f32 {
        (0.5 * style.width * ink::width_factor(style.pen, pressure)).max(0.35)
            * self.mapping.pixels_per_point
    }

    fn ink(
        &self,
        pixmap: &mut PixmapMut<'_>,
        points: &VecDeque<Reading>,
        last: Reading,
        size_mm: [f64; 2],
        latency: f64,
    ) {
        let Some(style) = self.style else {
            return;
        };
        let ppp = self.mapping.pixels_per_point;
        let clip = Rect::from_ltrb(
            HOTSPOT as f32 + (style.clip.left() - self.origin.x) * ppp,
            HOTSPOT as f32 + (style.clip.top() - self.origin.y) * ppp,
            HOTSPOT as f32 + (style.clip.right() - self.origin.x) * ppp,
            HOTSPOT as f32 + (style.clip.bottom() - self.origin.y) * ppp,
        );
        let mask = clip.and_then(|clip| {
            let mut mask = Mask::new(SIZE, SIZE)?;
            mask.fill_path(
                &PathBuilder::from_rect(clip),
                FillRule::Winding,
                false,
                Transform::identity(),
            );
            Some(mask)
        });
        // The bytes are stored as BGRA. tiny-skia writes RGBA, so pass red and blue swapped.
        let paint = |alpha: f32| {
            let mut paint = Paint::default();
            paint.set_color(
                Color::from_rgba8(style.color.b(), style.color.g(), style.color.r(), 255)
                    .tap_alpha(alpha),
            );
            paint
        };
        let line =
            |pixmap: &mut PixmapMut<'_>, a: Pos2, b: Pos2, width: f32, alpha: f32, cap: LineCap| {
                let mut path = PathBuilder::new();
                path.move_to(a.x, a.y);
                path.line_to(b.x, b.y);
                if let Some(path) = path.finish() {
                    let stroke = Stroke {
                        width,
                        line_cap: cap,
                        ..Stroke::default()
                    };
                    pixmap.stroke_path(
                        &path,
                        &paint(alpha),
                        &stroke,
                        Transform::identity(),
                        mask.as_ref(),
                    );
                }
            };
        let near = |p: Pos2| {
            p.x > -64. && p.y > -64. && p.x < SIZE as f32 + 64. && p.y < SIZE as f32 + 64.
        };
        let mut previous: Option<(Pos2, f32)> = None;
        for &reading in points.iter() {
            let Some(at) = self.place(reading) else {
                previous = None;
                continue;
            };
            let radius = self.radius(&style, reading.pressure);
            if let Some((before, before_radius)) = previous
                && (near(at) || near(before))
            {
                line(
                    pixmap,
                    before,
                    at,
                    before_radius + radius,
                    1.,
                    LineCap::Round,
                );
            }
            previous = Some((at, radius));
        }
        // Prediction only while in contact.
        if !last.down || points.back().is_none_or(|p| p.seq != last.seq) {
            return;
        }
        let Some((start, radius)) = previous else {
            return;
        };
        let age = last.captured.elapsed().as_secs_f64() * 1000.;
        let Some((tail, count, _)) = ink::fill_tail(&last.tail, age, latency, start, |(dx, dy)| {
            let mut ahead = last;
            ahead.unit[0] += (dx / size_mm[0]) as f32;
            ahead.unit[1] += (dy / size_mm[1]) as f32;
            self.place(ahead)
        }) else {
            return;
        };
        for pair in tail[..count].windows(2) {
            line(
                pixmap,
                pair[0].0,
                pair[1].0,
                2. * radius,
                pair[1].1,
                LineCap::Round,
            );
        }
    }
}

fn hover_dot(pixmap: &mut PixmapMut<'_>, color: Color32, pixels_per_point: f32) {
    let center = HOTSPOT as f32;
    let Some(circle) = PathBuilder::from_circle(center, center, 2.5 * pixels_per_point) else {
        return;
    };
    let mut fill = Paint::default();
    fill.set_color_rgba8(color.b(), color.g(), color.r(), 255);
    pixmap.fill_path(
        &circle,
        &fill,
        FillRule::Winding,
        Transform::identity(),
        None,
    );
    // Same outline as the UI's pointer.
    let light = color.r().max(color.g()).max(color.b()) > 160;
    let mut outline = Paint::default();
    if light {
        outline.set_color_rgba8(0, 0, 0, 160);
    } else {
        outline.set_color_rgba8(255, 255, 255, 160);
    }
    let stroke = Stroke {
        width: 0.75 * pixels_per_point,
        ..Stroke::default()
    };
    pixmap.stroke_path(&circle, &outline, &stroke, Transform::identity(), None);
}

trait TapAlpha {
    fn tap_alpha(self, alpha: f32) -> Self;
}

impl TapAlpha for Color {
    fn tap_alpha(mut self, alpha: f32) -> Self {
        self.set_alpha(alpha.clamp(0., 1.));
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kritzel_core::predict::{PenPredictor, Trajectory};

    fn reading(seq: u64, x: f32, down: bool, received: Instant) -> Reading {
        Reading {
            seq,
            unit: [x, 0.5],
            pressure: 0.6,
            near: true,
            down,
            eraser: false,
            barrel: false,
            secondary: false,
            time_ms: seq as f64 * 7.5,
            received,
            captured: received,
            gap: false,
            tail: Trajectory::default(),
        }
    }

    fn scene() -> Scene {
        let display = egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(1000., 500.));
        Scene {
            mapping: Mapping {
                target: DirectTarget {
                    viewport: display,
                    display,
                },
                calibration: Calibration::default(),
                pixels_per_point: 1.,
            },
            style: Some(Style {
                clip: display,
                pen: "BALLPOINT",
                width: 4.,
                color: Color32::from_rgb(200, 20, 10),
            }),
            origin: Pos2::new(500., 250.),
            hover: None,
        }
    }

    /// Bytes in the surface's format, BGRA.
    fn at(pixels: &[u8], x: u32, y: u32) -> [u8; 4] {
        let i = ((y * SIZE + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    }

    #[test]
    fn the_newest_point_lies_on_the_hotspot_and_older_ones_behind_it_in_true_colors() {
        let now = Instant::now();
        let mut points = VecDeque::new();
        for i in 0..6u64 {
            points.push_back(reading(i, 0.45 + i as f32 * 0.01, true, now));
        }
        let scene = Scene {
            origin: Pos2::new(500., 250.),
            ..scene()
        };
        let mut pixels = vec![0u8; (SIZE * SIZE * 4) as usize];
        let mut pixmap = PixmapMut::from_bytes(&mut pixels, SIZE, SIZE).unwrap();
        // The latest raw point at x = 0.5 corresponds to the pen position.
        let last = reading(6, 0.5, false, now);
        points.push_back(last);
        scene.ink(&mut pixmap, &points, last, [311., 194.], 26.);
        assert_eq!(
            at(&pixels, 128, 128),
            [10, 20, 200, 255],
            "Spitze unter dem Hotspot, als BGRA"
        );
        assert_eq!(
            at(&pixels, 98, 128)[3],
            255,
            "Der Strich davor liegt links davon"
        );
        assert_eq!(
            at(&pixels, 160, 128)[3],
            0,
            "Rechts der Spitze liegt ohne Vorhersage nichts"
        );
        assert_eq!(at(&pixels, 128, 140)[3], 0, "Nur in Strichbreite");
    }

    #[test]
    fn in_contact_the_prediction_runs_ahead_of_the_hotspot() {
        let now = Instant::now();
        let mut predictor = PenPredictor::new(1.);
        predictor.begin_stroke();
        let mut points = VecDeque::new();
        for i in 0..40u64 {
            predictor.push_sample(7.5, i as f64 * 1.5, 0., 0.5);
            let mut r = reading(i, 0.5 - (39 - i) as f32 * 0.0048, true, now);
            r.tail = predictor.trajectory();
            points.push_back(r);
        }
        // Keep the test report fresh even when another test preempts this thread before rendering.
        points.back_mut().unwrap().captured = Instant::now() + Duration::from_secs(60);
        let last = *points.back().unwrap();
        let mut pixels = vec![0u8; (SIZE * SIZE * 4) as usize];
        let mut pixmap = PixmapMut::from_bytes(&mut pixels, SIZE, SIZE).unwrap();
        scene().ink(&mut pixmap, &points, last, [311., 194.], 26.);
        let ahead = (129..SIZE)
            .rev()
            .find(|x| at(&pixels, *x, 128)[3] > 0)
            .unwrap_or(128);
        assert!(
            ahead > 136,
            "Die Spitze reicht über den Stift hinaus: {ahead}"
        );
    }

    #[test]
    fn nothing_is_drawn_outside_the_canvas() {
        let now = Instant::now();
        let mut points = VecDeque::new();
        for i in 0..6u64 {
            points.push_back(reading(i, 0.45 + i as f32 * 0.01, true, now));
        }
        let last = *points.back().unwrap();
        let mut style = scene().style.unwrap();
        // The canvas ends 10 points to the left of the tip.
        style.clip = egui::Rect::from_min_max(Pos2::new(490., 0.), Pos2::new(1000., 500.));
        let scene = Scene {
            style: Some(style),
            origin: Pos2::new(500., 250.),
            ..scene()
        };
        let mut pixels = vec![0u8; (SIZE * SIZE * 4) as usize];
        let mut pixmap = PixmapMut::from_bytes(&mut pixels, SIZE, SIZE).unwrap();
        scene.ink(&mut pixmap, &points, last, [311., 194.], 26.);
        assert_eq!(at(&pixels, 128, 128)[3], 255);
        assert_eq!(at(&pixels, 100, 128)[3], 0);
    }

    /// What one tip image costs in the input thread: 96 points, prediction, clearing the surface.
    #[test]
    #[ignore = "Messstand, im Release laufen lassen"]
    fn cursor_tip_render_cost() {
        let now = Instant::now();
        let mut predictor = PenPredictor::new(1.);
        predictor.begin_stroke();
        let mut points = VecDeque::new();
        for i in 0..96u64 {
            predictor.push_sample(7.5, i as f64 * 1.5, (i as f64 * 0.3).sin() * 4., 0.5);
            let mut r = reading(i, 0.5 - (95 - i) as f32 * 0.0012, true, now);
            r.tail = predictor.trajectory();
            points.push_back(r);
        }
        points.back_mut().unwrap().captured = Instant::now();
        let last = *points.back().unwrap();
        let scene = scene();
        let mut pixels = vec![0u8; (SIZE * SIZE * 4) as usize];
        let mut times = Vec::new();
        for _ in 0..2000 {
            let start = Instant::now();
            pixels.fill(0);
            let mut pixmap = PixmapMut::from_bytes(&mut pixels, SIZE, SIZE).unwrap();
            scene.ink(&mut pixmap, &points, last, [311., 194.], 26.);
            times.push(start.elapsed().as_secs_f64() * 1000.);
        }
        times.sort_by(f64::total_cmp);
        eprintln!(
            "Cursor-Spitze je Bericht: p50 {:.3} ms, p99 {:.3} ms",
            times[times.len() / 2],
            times[times.len() * 99 / 100]
        );
    }

    #[test]
    fn the_hover_dot_sits_on_the_hotspot() {
        let mut pixels = vec![0u8; (SIZE * SIZE * 4) as usize];
        let mut pixmap = PixmapMut::from_bytes(&mut pixels, SIZE, SIZE).unwrap();
        hover_dot(&mut pixmap, Color32::from_rgb(0, 0, 255), 1.);
        assert_eq!(at(&pixels, 128, 128), [255, 0, 0, 255]);
        assert_eq!(at(&pixels, 140, 128)[3], 0);
    }

    #[test]
    fn a_lifted_stroke_stays_briefly_and_a_new_contact_starts_fresh() {
        // These reports exercise the hold before expiry, independent of test scheduling.
        let now = Instant::now() + Duration::from_secs(60);
        let mut tip = Tip::new([311., 194.]);
        tip.enabled = false;
        tip.update(&[reading(1, 0.5, true, now), reading(2, 0.51, true, now)]);
        assert_eq!(tip.points.len(), 2);
        tip.update(&[reading(3, 0.52, false, now)]);
        assert_eq!(
            tip.points.len(),
            2,
            "Das Strichende bleibt, bis das Fenster es zeigt"
        );
        tip.update(&[reading(4, 0.6, true, now)]);
        assert_eq!(tip.points.len(), 1, "Ein neuer Kontakt beginnt neu");
        let mut away = reading(5, 0.6, false, now);
        away.near = false;
        tip.update(&[away]);
        assert!(tip.points.is_empty());
    }
}
