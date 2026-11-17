//! Real pen points that arrived after the UI frame, on the present thread.
use crate::{
    ink,
    pen_direct::{ContactState, OverlayScope, Reading},
    render::GPU,
};
use eframe::{
    egui::{self, Color32, Pos2, Rect},
    egui_wgpu, wgpu,
};
use kritzel_core::ink_geometry::{self, Point};
use std::{
    cell::RefCell,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

thread_local! {
    static SCOPE: RefCell<Option<OverlayScope>>=const {RefCell::new(None)};
}
static PLAN: Mutex<Option<Plan>> = Mutex::new(None);
static RENDERER: Mutex<Option<WetGpu>> = Mutex::new(None);
static WAKE: Mutex<Option<egui_wgpu::OverlayWake>> = Mutex::new(None);
static POINTS: AtomicU64 = AtomicU64::new(0);
static REPLAYED: AtomicU64 = AtomicU64::new(0);
/// The present thread holds a base image and shows new points without the UI.
static REPLAYING: AtomicBool = AtomicBool::new(false);

struct WetGpu {
    renderer: egui_wgpu::Renderer,
    base: Option<wgpu::Texture>,
    serial: u64,
}

struct Plan {
    scope: OverlayScope,
    anchor: Point,
    clip: Rect,
    ppp: f32,
    pen: &'static str,
    width: f32,
    color: Color32,
    prediction: Option<egui::Mesh>,
    prediction_visible: bool,
    serial: Option<u64>,
    retained_base: Option<wgpu::Texture>,
    drawn: usize,
}

pub fn is_replaying() -> bool {
    REPLAYING.load(Ordering::Relaxed)
}

#[cfg(all(target_os = "linux", feature = "ink-lab"))]
pub(crate) fn set_subsurface_replaying(active: bool) {
    REPLAYING.store(active, Ordering::Relaxed);
}

pub fn begin_frame(scope: Option<OverlayScope>) {
    if scope.is_none() {
        REPLAYING.store(false, Ordering::Relaxed);
    }
    SCOPE.with(|slot| *slot.borrow_mut() = scope);
    PLAN.lock().unwrap_or_else(|e| e.into_inner()).take();
}

fn point(pos: Pos2, pressure: f32, pen: &str, width: f32) -> Point {
    // Without pen effects (`ink_style`): only the last points, which the normal path is about to replace.
    Point::new(
        pos.x,
        pos.y,
        (0.5 * width * ink_geometry::width_factor(pen, pressure)).max(0.35),
    )
}

pub fn offer(
    clip: Rect,
    ppp: f32,
    pos: Pos2,
    pressure: f32,
    pen: &'static str,
    width: f32,
    color: Color32,
) {
    if color.a() != 255
        || pen == "HIGHLIGHTER"
        || !clip.contains(pos)
        || width <= 0.
        || !width.is_finite()
    {
        return;
    }
    SCOPE.with(|scope| {
        let scope = scope.borrow();
        let Some(scope) = scope.as_ref() else {
            return;
        };
        // The editor accepted exactly this contact and drew the anchor.
        if scope.anchor.eraser
            || scope
                .position(scope.anchor)
                .is_none_or(|raw| raw.distance(pos) > 1.5)
        {
            return;
        }
        *PLAN.lock().unwrap_or_else(|e| e.into_inner()) = Some(Plan {
            scope: scope.clone(),
            anchor: point(pos, pressure, pen, width),
            clip,
            ppp,
            pen,
            width,
            color,
            prediction: None,
            prediction_visible: false,
            serial: None,
            retained_base: None,
            drawn: 0,
        });
    });
}

pub fn take() -> Option<egui_wgpu::SurfaceOverlay> {
    let plan = PLAN.lock().unwrap_or_else(|e| e.into_inner()).take()?;
    Some(Box::new(plan))
}

pub fn offer_prediction(mesh: egui::Mesh) -> Result<(), egui::Mesh> {
    let mut plan = PLAN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(plan) = plan.as_mut() {
        plan.prediction = Some(mesh);
        Ok(())
    } else {
        Err(mesh)
    }
}

pub fn count() -> u64 {
    POINTS.load(Ordering::Relaxed)
}

pub fn replay_count() -> u64 {
    REPLAYED.load(Ordering::Relaxed)
}

pub fn set_waker(wake: egui_wgpu::OverlayWake) {
    *WAKE.lock().unwrap_or_else(|e| e.into_inner()) = Some(wake);
}

pub fn wake() {
    #[cfg(all(target_os = "linux", feature = "ink-lab"))]
    if crate::native_present_linux::lab_surface::stroke_requested() {
        crate::native_present_linux::lab_surface::wake_stroke();
    }
    if let Some(wake) = WAKE.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        wake();
    }
}

pub fn warm() {
    let Some(gpu) = GPU.get() else {
        return;
    };
    let mut guard = RENDERER.lock().unwrap_or_else(|e| e.into_inner());
    guard.get_or_insert_with(|| {
        let mut renderer =
            egui_wgpu::Renderer::new(&gpu.device, gpu.target_format, Default::default());
        renderer.update_texture(
            &gpu.device,
            &gpu.queue,
            egui::TextureId::Managed(0),
            &egui::epaint::ImageDelta::full(
                egui::ColorImage::filled([1, 1], Color32::WHITE),
                egui::TextureOptions::NEAREST,
            ),
        );
        WetGpu {
            renderer,
            base: None,
            serial: 0,
        }
    });
}

impl egui_wgpu::Overlay for Plan {
    fn initial(&mut self, target: &wgpu::Texture, can_replay: bool, base: Option<wgpu::Texture>) {
        #[cfg(all(target_os = "linux", feature = "ink-lab"))]
        crate::native_present_linux::lab_point(self.scope.anchor, false);
        #[cfg(all(target_os = "linux", feature = "ink-lab"))]
        if self.ppp == 1. && crate::native_present_linux::lab_surface::stroke_requested() {
            let draft = Plan {
                scope: self.scope.clone(),
                anchor: self.anchor,
                clip: self.clip,
                ppp: self.ppp,
                pen: self.pen,
                width: self.width,
                color: self.color,
                prediction: self.prediction.clone(),
                prediction_visible: false,
                serial: None,
                retained_base: None,
                drawn: 0,
            };
            if crate::native_present_linux::lab_surface::prepare_stroke(
                target.width(),
                target.height(),
                [self.anchor.x, self.anchor.y],
                move || draft.stroke_frame(),
            ) {
                return;
            }
        }
        // An error here would take down the whole program. Without read permission there is simply no base image.
        let readable = target.usage().contains(wgpu::TextureUsages::COPY_SRC);
        self.retained_base = base.filter(|base| {
            can_replay
                && base.size() == target.size()
                && base.format() == target.format()
                && base.usage().contains(wgpu::TextureUsages::COPY_SRC)
        });
        self.draw(target, can_replay && readable, false);
    }

    fn replay(&mut self, target: &wgpu::Texture) -> bool {
        self.draw(target, false, true)
    }
}

impl Plan {
    #[cfg(all(target_os = "linux", feature = "ink-lab"))]
    fn stroke_frame(
        &self,
    ) -> Result<Option<crate::native_present_linux::lab_surface::StrokeFrame>, ()> {
        use crate::native_present_linux::lab_surface::StrokeFrame;
        let mut readings = [self.scope.anchor; 64];
        let suffix = self.scope.successors(&mut readings);
        if suffix.contact == ContactState::Busy {
            return Err(());
        }
        let ended = suffix.contact == ContactState::Ended;
        let mut points = [self.anchor; 65];
        let mut count = 1;
        for &reading in &readings[..suffix.len] {
            let Some(pos) = self.scope.position(reading) else {
                break;
            };
            points[count] = point(pos, reading.pressure, self.pen, self.width);
            count += 1;
        }
        let last = count
            .checked_sub(2)
            .map_or(self.scope.anchor, |i| readings[i]);
        let mut mesh = if count > 1 {
            let line = ink_geometry::centerline(&points[..count]);
            ink::core_mesh(
                ink_geometry::tessellate_span(&line, 0, line.len() - 1, false, true),
                self.color,
            )
        } else {
            egui::Mesh::default()
        };
        if !ended
            && let Some(tail) = self
                .tail(last, suffix.size_mm)
                .or_else(|| self.prediction.clone())
        {
            mesh.append(tail);
        }
        Ok((!mesh.indices.is_empty()).then_some(StrokeFrame {
            mesh,
            clip: self.clip,
            point: last,
            ended,
        }))
    }

    /// Tip from the newest real point for exactly this frame. The input thread computed the path.
    fn tail(&self, last: Reading, size_mm: [f64; 2]) -> Option<egui::Mesh> {
        #[cfg(windows)]
        if crate::ink_trail::active() {
            return None;
        }
        let cap = f64::from(crate::editor::PREDICT_MS.load(Ordering::Relaxed));
        let age = last.captured.elapsed().as_secs_f64() * 1000.;
        // The digitizer is fixed to the panel: its y axis gives the position in the scanout.
        let latency = crate::native_latency::photon_in_ms(f64::from(last.unit[1])).min(cap);
        let start = self.scope.position(last)?;
        let (points, count, lead) = ink::fill_tail(&last.tail, age, latency, start, |(dx, dy)| {
            let mut ahead = last;
            ahead.unit[0] += (dx / size_mm[0]) as f32;
            ahead.unit[1] += (dy / size_mm[1]) as f32;
            // Outside the input area the tip ends.
            self.scope.position(ahead)
        })?;
        if crate::pen_log::enabled() {
            crate::pen_log::tail(crate::native_latency::monotonic_ms(), age, latency, lead);
        }
        if points[count - 1].0.distance(start) <= 0.5 {
            return None;
        }
        let radius = point(start, last.pressure, self.pen, self.width).radius;
        Some(ink::tail_mesh(&points[..count], radius, self.color))
    }

    fn draw(&mut self, target: &wgpu::Texture, save_base: bool, replay: bool) -> bool {
        let Some(gpu) = GPU.get() else {
            return false;
        };
        let plan = self;
        let expected = plan.scope.target.viewport.size() * plan.ppp;
        if target.format() != gpu.target_format
            || (target.width() as f32 - expected.x).abs() > 1.
            || (target.height() as f32 - expected.y).abs() > 1.
        {
            return false;
        }
        let mut readings = [plan.scope.anchor; 64];
        let suffix = plan.scope.successors(&mut readings);
        let len = suffix.len;
        let last = if len > 0 {
            readings[len - 1]
        } else {
            plan.scope.anchor
        };
        // Real points and the tip belong in the same frame. Otherwise the tip is missing in every second frame.
        let fallback = plan.prediction.take();
        let prediction = (suffix.contact == ContactState::Open)
            .then(|| plan.tail(last, suffix.size_mm).or(fallback))
            .flatten();
        let ended = suffix.contact == ContactState::Ended;
        let clear_prediction = replay && ended && plan.prediction_visible;
        let save_base = save_base && !ended;
        if !save_base && len <= plan.drawn && (replay || prediction.is_none()) && !clear_prediction
        {
            return false;
        }
        let mut points = [plan.anchor; 65];
        let mut count = 1;
        for &reading in &readings[..len] {
            let Some(pos) = plan.scope.position(reading) else {
                break;
            };
            points[count] = point(pos, reading.pressure, plan.pen, plan.width);
            count += 1;
        }
        let new_points = (count - 1).saturating_sub(plan.drawn);
        if new_points == 0 && !save_base && (replay || prediction.is_none()) && !clear_prediction {
            return false;
        }
        if save_base && plan.retained_base.is_some() && count == 1 && prediction.is_none() {
            REPLAYING.store(true, Ordering::Relaxed);
            return false;
        }
        let Ok(mut guard) = RENDERER.try_lock() else {
            return false;
        };
        let Some(wet) = guard.as_mut() else {
            return false;
        };
        if replay && plan.retained_base.is_none() && plan.serial != Some(wet.serial) {
            return false;
        }
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("kritzel-late-wet"),
            });
        if save_base && plan.retained_base.is_none() {
            if wet
                .base
                .as_ref()
                .is_none_or(|base| base.size() != target.size())
            {
                wet.base = Some(gpu.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("kritzel-wet-base"),
                    size: target.size(),
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: target.format(),
                    usage: wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                }));
            }
            let base = wet.base.as_ref().unwrap();
            encoder.copy_texture_to_texture(
                target.as_image_copy(),
                base.as_image_copy(),
                target.size(),
            );
            wet.serial = wet.serial.wrapping_add(1);
            plan.serial = Some(wet.serial);
        } else if replay {
            let Some(base) = plan
                .retained_base
                .as_ref()
                .or(wet.base.as_ref())
                .filter(|base| base.size() == target.size())
            else {
                return false;
            };
            encoder.copy_texture_to_texture(
                base.as_image_copy(),
                target.as_image_copy(),
                target.size(),
            );
        }
        plan.prediction_visible = prediction.is_some();
        let real = (count > 1).then(|| {
            let line = ink_geometry::centerline(&points[..count]);
            ink::core_mesh(
                ink_geometry::tessellate_span(&line, 0, line.len() - 1, false, true),
                plan.color,
            )
        });
        let mesh = match (real, prediction) {
            (Some(mut real), Some(tail)) => {
                real.append(tail);
                Some(real)
            }
            (real, tail) => real.or(tail),
        };
        let mut uploads = mesh.map_or_else(Vec::new, |mesh| {
            draw_tail(gpu, &mut wet.renderer, &mut encoder, target, plan, mesh)
        });
        uploads.push(encoder.finish());
        gpu.queue.submit(uploads);
        if save_base {
            REPLAYING.store(true, Ordering::Relaxed);
        }
        POINTS.fetch_add(new_points as u64, Ordering::Relaxed);
        plan.drawn = count - 1;
        if replay {
            REPLAYED.fetch_add(1, Ordering::Relaxed);
        }
        #[cfg(all(target_os = "linux", feature = "ink-lab"))]
        if let Some(&point) = count.checked_sub(2).and_then(|index| readings.get(index)) {
            crate::native_present_linux::lab_point(point, replay);
        }
        true
    }
}

fn draw_tail(
    gpu: &egui_wgpu::RenderState,
    renderer: &mut egui_wgpu::Renderer,
    encoder: &mut wgpu::CommandEncoder,
    target: &wgpu::Texture,
    plan: &Plan,
    mesh: egui::Mesh,
) -> Vec<wgpu::CommandBuffer> {
    let jobs = [egui::epaint::ClippedPrimitive {
        clip_rect: plan.clip,
        primitive: egui::epaint::Primitive::Mesh(mesh),
    }];
    let screen = egui_wgpu::ScreenDescriptor {
        size_in_pixels: [target.width(), target.height()],
        pixels_per_point: plan.ppp,
    };
    let uploads = renderer.update_buffers(&gpu.device, &gpu.queue, encoder, &jobs, &screen);
    let view = target.create_view(&Default::default());
    {
        let mut pass = encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("kritzel-late-wet"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            })
            .forget_lifetime();
        renderer.render(&mut pass, &jobs, &screen);
    }
    uploads
}

#[cfg(test)]
pub(crate) fn test_submit(target: &wgpu::Texture, replay_target: &wgpu::Texture) {
    warm();
    let size = egui::vec2(target.width() as f32, target.height() as f32);
    let clip = Rect::from_min_size(Pos2::ZERO, size);
    let scope = OverlayScope::fixture(clip);
    let (scope, advance) = scope.delayed_fixture(2);
    let before = count();
    let mut overlay = test_overlay(scope, clip);
    overlay.initial(target, true, None);
    assert_eq!(count() - before, 1);
    assert!(!overlay.replay(replay_target));
    advance();
    let replays = replay_count();
    assert!(overlay.replay(replay_target));
    assert_eq!(replay_count() - replays, 1);
    assert_eq!(count() - before, 2);
    assert!(!overlay.replay(replay_target));
    begin_frame(None);
}

#[cfg(test)]
pub(crate) fn test_lift(
    target: &wgpu::Texture,
    replay_target: &wgpu::Texture,
    base: Option<wgpu::Texture>,
) {
    let size = egui::vec2(target.width() as f32, target.height() as f32);
    let clip = Rect::from_min_size(Pos2::ZERO, size);
    let (scope, lift) = OverlayScope::lift_fixture(clip);
    let before = count();
    let mut overlay = test_overlay(scope, clip);
    overlay.initial(target, true, base);
    assert!(!overlay.replay(replay_target));
    lift();
    assert!(overlay.replay(replay_target));
    assert_eq!(count(), before);
    assert!(!overlay.replay(replay_target));
    begin_frame(None);
}

#[cfg(test)]
fn test_overlay(scope: OverlayScope, clip: Rect) -> egui_wgpu::SurfaceOverlay {
    let pos = scope.position(scope.anchor).unwrap();
    begin_frame(Some(scope));
    offer(clip, 1., pos, 0.5, "BALLPOINT", 6., Color32::BLACK);
    let mut speculative = egui::Mesh::default();
    speculative.add_colored_rect(
        Rect::from_min_max(Pos2::new(60., 40.), Pos2::new(80., 50.)),
        Color32::RED,
    );
    offer_prediction(speculative).unwrap();
    take().unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(scope: OverlayScope) -> Plan {
        Plan {
            anchor: point(Pos2::new(200., 300.), 0.5, "BALLPOINT", 6.),
            clip: Rect::EVERYTHING,
            ppp: 1.,
            pen: "BALLPOINT",
            width: 6.,
            color: Color32::BLACK,
            prediction: None,
            prediction_visible: false,
            serial: None,
            retained_base: None,
            drawn: 0,
            scope,
        }
    }

    #[test]
    fn present_thread_computes_the_tip_for_its_own_frame_from_the_input_thread() {
        let screen = Rect::from_min_size(Pos2::ZERO, egui::vec2(1920., 1200.));
        let scope = OverlayScope::fixture(screen).with_live_tail();
        let anchor = scope.anchor;
        let start = scope.position(anchor).unwrap();
        let mesh = plan(scope).tail(anchor, [311., 194.]).expect("Spitze");
        let right = mesh.vertices.iter().map(|v| v.pos.x).fold(0., f32::max);
        // About 200 mm/s over about 25 ms: 5 mm, i.e. clearly more than its own width.
        assert!(right > start.x + 12., "{right} {}", start.x);
        assert!(mesh.vertices.iter().all(|v| v.pos.is_finite()));
    }

    /// The surface image may only be the target of a copy. Late drawing must not want to read from it.
    #[test]
    #[ignore = "Expliziter fensterloser GPU-Test; benötigt lokalen wgpu-Adapter"]
    fn late_ink_never_reads_from_a_surface_image_without_copy_source() {
        use crate::render::GPU;
        use eframe::egui_wgpu;
        let config = egui_wgpu::WgpuConfiguration::default();
        let gpu = pollster::block_on(async {
            let instance = config.wgpu_setup.new_instance().await;
            egui_wgpu::RenderState::create(&config, &instance, None, Default::default())
                .await
                .unwrap()
        });
        assert!(GPU.set(gpu).is_ok());
        let gpu = GPU.get().unwrap();
        warm();
        let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("wie das Surface-Bild"),
            size: wgpu::Extent3d {
                width: 1920,
                height: 1200,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: gpu.target_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let screen = Rect::from_min_size(Pos2::ZERO, egui::vec2(1920., 1200.));
        let scope = OverlayScope::fixture(screen)
            .with_live_tail()
            .with_open_contact();
        let mut plan = plan(scope);
        egui_wgpu::Overlay::initial(&mut plan, &target, true, None);
        assert!(plan.drawn > 0, "Der Test muss wirklich einzeichnen");
        gpu.device
            .poll(wgpu::PollType::wait_indefinitely())
            .unwrap();
    }

    #[test]
    fn a_reading_without_a_live_trajectory_has_no_tip() {
        let screen = Rect::from_min_size(Pos2::ZERO, egui::vec2(1920., 1200.));
        let scope = OverlayScope::fixture(screen);
        let anchor = scope.anchor;
        assert!(plan(scope).tail(anchor, [311., 194.]).is_none());
    }
}
