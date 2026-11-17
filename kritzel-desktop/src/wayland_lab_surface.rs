//! Small child surface for measuring the independent Wayland presentation path.
use super::*;
use crate::{cursor_tip_linux::Memory, pen_direct::Reading};
use eframe::egui;
use std::os::fd::AsFd;
use wayland_protocols::wp::linux_dmabuf::zv1::client::zwp_linux_buffer_params_v1::Flags;

#[path = "wayland_lab_gbm.rs"]
mod gbm;

const WIDTH: i32 = 640;
const HEIGHT: i32 = 384;
const BUFFERS: usize = 4;
const STROKE_SIZE: [i32; 2] = [384, 384];

type Stroke = Box<dyn FnMut() -> Result<Option<StrokeFrame>, ()> + Send>;

pub(crate) struct StrokeFrame {
    pub mesh: egui::Mesh,
    pub clip: egui::Rect,
    pub point: Reading,
    pub ended: bool,
}

#[derive(Clone, Copy)]
struct Region {
    min: [i32; 2],
    max: [i32; 2],
}

impl Region {
    fn from_rect(rect: egui::Rect, size: [i32; 2]) -> Option<Self> {
        let min = [rect.min.x.floor() as i32, rect.min.y.floor() as i32];
        let max = [rect.max.x.ceil() as i32, rect.max.y.ceil() as i32];
        let min = std::array::from_fn(|i| min[i].clamp(0, size[i]));
        let max = std::array::from_fn(|i| max[i].clamp(0, size[i]));
        (min[0] < max[0] && min[1] < max[1]).then_some(Self { min, max })
    }

    fn clear(self, pixels: &mut [u8], stride: usize) {
        for y in self.min[1]..self.max[1] {
            let row = y as usize * stride;
            pixels[row + self.min[0] as usize * 4..row + self.max[0] as usize * 4].fill(0);
        }
    }

    fn damage(self, surface: &WlSurface) {
        surface.damage_buffer(
            self.min[0],
            self.min[1],
            self.max[0] - self.min[0],
            self.max[1] - self.min[1],
        );
    }
}

#[derive(Clone, Copy)]
struct Dot {
    x: i32,
    y: i32,
    r: i32,
}

impl Dot {
    fn rows(self, pixels: &mut [u8], stride: usize) {
        for y in self.y - self.r..=self.y + self.r {
            let start = y as usize * stride + ((self.x - self.r) * 4) as usize;
            let end = start + ((2 * self.r + 1) * 4) as usize;
            let row = &mut pixels[start..end];
            for (i, pixel) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let dx = i as i32 - self.r;
                let dy = y - self.y;
                if dx * dx + dy * dy <= self.r * self.r {
                    pixel[3] = 255;
                }
            }
        }
    }

    fn region(self) -> Region {
        Region {
            min: [self.x - self.r, self.y - self.r],
            max: [self.x + self.r + 1, self.y + self.r + 1],
        }
    }
}

struct Buffer {
    proxy: WlBuffer,
    busy: Arc<AtomicBool>,
    old: Option<Region>,
}

enum Backing {
    Shm(Memory),
    Dma(gbm::Pool),
}

struct LabSurface {
    connection: Connection,
    surface: WlSurface,
    role: WlSubsurface,
    backing: Backing,
    buffers: Vec<Buffer>,
    shown: Option<Region>,
    count: u32,
    size: [i32; 2],
    origin: egui::Vec2,
    stroke_mode: bool,
    stroke: Option<Stroke>,
    parent_pending: bool,
    last_stroke: Option<(u64, bool)>,
}

static SURFACE: Mutex<Option<LabSurface>> = Mutex::new(None);

fn shm_buffers(
    shm: &WlShm,
    handle: &QueueHandle<State>,
    size: [i32; 2],
) -> Option<(Backing, Vec<Buffer>)> {
    let [width, height] = size;
    let bytes = (width * height * 4) as usize;
    let memory = Memory::new(bytes * BUFFERS)?;
    let pool = shm.create_pool(memory.fd(), (bytes * BUFFERS) as i32, handle, ());
    let buffers = (0..BUFFERS)
        .map(|index| {
            let busy = Arc::new(AtomicBool::new(false));
            let proxy = pool.create_buffer(
                (index * bytes) as i32,
                width,
                height,
                width * 4,
                wl_shm::Format::Argb8888,
                handle,
                busy.clone(),
            );
            Buffer {
                proxy,
                busy,
                old: None,
            }
        })
        .collect();
    pool.destroy();
    Some((Backing::Shm(memory), buffers))
}

fn dma_buffers(
    dmabuf: &ZwpLinuxDmabufV1,
    handle: &QueueHandle<State>,
) -> Option<(Backing, Vec<Buffer>)> {
    let pool = gbm::Pool::new(WIDTH as u32, HEIGHT as u32, BUFFERS)?;
    let exports = (0..BUFFERS)
        .map(|index| pool.export(index).filter(|(_, _, modifier)| *modifier == 0))
        .collect::<Option<Vec<_>>>()?;
    let buffers = exports
        .into_iter()
        .map(|(fd, stride, _)| {
            let busy = Arc::new(AtomicBool::new(false));
            let params = dmabuf.create_params(handle, ());
            params.add(fd.as_fd(), 0, 0, stride, 0, 0);
            let proxy = params.create_immed(
                WIDTH,
                HEIGHT,
                u32::from_le_bytes(*b"AR24"),
                Flags::empty(),
                handle,
                busy.clone(),
            );
            params.destroy();
            Buffer {
                proxy,
                busy,
                old: None,
            }
        })
        .collect();
    Some((Backing::Dma(pool), buffers))
}

pub(in crate::native_present_linux) fn install_if_requested(
    state: &State,
    handle: &QueueHandle<State>,
) {
    let dma = match std::env::var("KRITZEL_INK_LAB_SUBSURFACE").as_deref() {
        Ok("1" | "stroke") => false,
        Ok("dma") if state.dmabuf_linear_argb => true,
        _ => return,
    };
    let stroke_mode = stroke_requested();
    let size = if stroke_mode {
        STROKE_SIZE
    } else {
        [WIDTH, HEIGHT]
    };
    let (Some(compositor), Some(shm), Some(subcompositor)) =
        (&state.compositor, &state.shm, &state.subcompositor)
    else {
        return;
    };
    let mut slot = SURFACE.lock().unwrap_or_else(|e| e.into_inner());
    if slot.is_some() {
        return;
    }
    let buffers = if dma {
        state
            .dmabuf
            .as_ref()
            .and_then(|manager| dma_buffers(manager, handle))
    } else {
        shm_buffers(shm, handle, size)
    };
    let Some((backing, buffers)) = buffers else {
        return;
    };
    let surface = compositor.create_surface(handle, ());
    let role = subcompositor.get_subsurface(&surface, &state.surface, handle, ());
    role.set_desync();
    let input = compositor.create_region(handle, ());
    surface.set_input_region(Some(&input));
    input.destroy();
    *slot = Some(LabSurface {
        connection: state.connection.clone(),
        surface,
        role,
        backing,
        buffers,
        shown: None,
        count: 1 << 31,
        size,
        origin: egui::Vec2::ZERO,
        stroke_mode,
        stroke: None,
        parent_pending: false,
        last_stroke: None,
    });
}

pub(in crate::native_present_linux) fn uninstall() {
    if let Some(surface) = SURFACE.lock().unwrap_or_else(|e| e.into_inner()).take() {
        surface.role.destroy();
        surface.surface.destroy();
        for buffer in surface.buffers {
            buffer.proxy.destroy();
        }
    }
}

pub(crate) fn submit(sample: u64, reading: Reading) {
    let Ok(mut slot) = SURFACE.try_lock() else {
        return;
    };
    let Some(lab) = slot.as_mut() else {
        return;
    };
    if !reading.down {
        lab.clear();
        return;
    }
    let dot = Dot {
        x: 12 + (reading.unit[0] * (WIDTH - 24) as f32) as i32,
        y: 12 + (reading.unit[1] * (HEIGHT - 24) as f32) as i32,
        r: 2 + (reading.pressure * 4.) as i32,
    };
    lab.paint(sample, reading, dot.region(), |pixels, stride| {
        dot.rows(pixels, stride)
    });
}

impl LabSurface {
    fn clear(&mut self) {
        if self.shown.take().is_some() {
            self.surface.attach(None, 0, 0);
            self.surface.commit();
            let _ = self.connection.flush();
        }
    }

    fn paint(
        &mut self,
        sample: u64,
        reading: Reading,
        region: Region,
        draw: impl FnOnce(&mut [u8], usize),
    ) -> bool {
        let request = REQUESTER
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map(|requester| (requester.presentation.clone(), requester.handle.clone()));
        let Some((presentation, handle)) = request else {
            return false;
        };
        let Some((index, buffer)) = self
            .buffers
            .iter_mut()
            .enumerate()
            .find(|(_, b)| !b.busy.load(Ordering::Acquire))
        else {
            return false;
        };
        let paint = |pixels: &mut [u8], stride| {
            if let Some(old) = buffer.old {
                old.clear(pixels, stride);
            }
            draw(pixels, stride);
        };
        match &mut self.backing {
            Backing::Shm(memory) => {
                let stride = self.size[0] as usize * 4;
                paint(memory.slot(index, stride * self.size[1] as usize), stride);
            }
            Backing::Dma(pool) => {
                if pool.write(index, paint).is_none() {
                    return false;
                }
            }
        }
        buffer.old = Some(region);
        buffer.busy.store(true, Ordering::Release);
        self.surface.attach(Some(&buffer.proxy), 0, 0);
        if let Some(old) = self.shown.replace(region) {
            old.damage(&self.surface);
        }
        region.damage(&self.surface);
        let count = self.count;
        self.count += 1;
        let now = native_latency::monotonic_ms();
        let captured = now - reading.captured.elapsed().as_secs_f64() * 1000.;
        crate::pen_log::present_called(now, count);
        crate::pen_log::lab_present(count, sample, captured, false);
        presentation.feedback(&self.surface, &handle, LabFrame(count));
        self.surface.commit();
        let _ = self.connection.flush();
        true
    }

    fn render_stroke(&mut self) -> bool {
        let frame = self.stroke.as_mut().map_or(Ok(None), |generate| generate());
        let Ok(frame) = frame else {
            return false;
        };
        let Some(frame) = frame else {
            self.clear();
            self.last_stroke = None;
            return true;
        };
        let key = (frame.point.seq, frame.ended);
        if self.last_stroke == Some(key) {
            return true;
        }
        let origin = self.origin;
        let Some(region) = Region::from_rect(
            frame
                .mesh
                .calc_bounds()
                .intersect(frame.clip)
                .translate(-origin),
            self.size,
        ) else {
            self.clear();
            return true;
        };
        if !self.paint(frame.point.seq, frame.point, region, |pixels, stride| {
            raster_mesh(&frame.mesh, region, pixels, stride, origin);
        }) {
            return false;
        }
        self.last_stroke = Some(key);
        true
    }
}

fn raster_mesh(
    mesh: &egui::Mesh,
    region: Region,
    pixels: &mut [u8],
    stride: usize,
    origin: egui::Vec2,
) {
    for indices in mesh.indices.as_chunks::<3>().0 {
        let [a, b, c] = [indices[0], indices[1], indices[2]].map(|i| mesh.vertices[i as usize]);
        let ab = b.pos - a.pos;
        let ac = c.pos - a.pos;
        let det = ab.x * ac.y - ab.y * ac.x;
        if det.abs() < 0.0001 {
            continue;
        }
        let inv = det.recip();
        let colors = [a.color, b.color, c.color].map(|color| color.to_array().map(f32::from));
        let points = [a.pos, b.pos, c.pos].map(|p| p - origin);
        let min_x = (points
            .iter()
            .map(|p| p.x)
            .fold(f32::INFINITY, f32::min)
            .floor() as i32)
            .max(region.min[0]);
        let max_x = (points
            .iter()
            .map(|p| p.x)
            .fold(f32::NEG_INFINITY, f32::max)
            .ceil() as i32)
            .min(region.max[0]);
        let min_y = (points
            .iter()
            .map(|p| p.y)
            .fold(f32::INFINITY, f32::min)
            .floor() as i32)
            .max(region.min[1]);
        let max_y = (points
            .iter()
            .map(|p| p.y)
            .fold(f32::NEG_INFINITY, f32::max)
            .ceil() as i32)
            .min(region.max[1]);
        for y in min_y..max_y {
            for x in min_x..max_x {
                let p = egui::pos2(x as f32 + 0.5, y as f32 + 0.5) + origin - a.pos;
                let wb = (p.x * ac.y - p.y * ac.x) * inv;
                let wc = (ab.x * p.y - ab.y * p.x) * inv;
                let wa = 1. - wb - wc;
                if wa < 0. || wb < 0. || wc < 0. {
                    continue;
                }
                let rgba = |i: usize| colors[0][i] * wa + colors[1][i] * wb + colors[2][i] * wc;
                let offset = y as usize * stride + x as usize * 4;
                let pixel = &mut pixels[offset..offset + 4];
                let rest = 1. - rgba(3) / 255.;
                for (byte, channel) in pixel.iter_mut().zip([2, 1, 0, 3]) {
                    *byte = (rgba(channel) + f32::from(*byte) * rest).round() as u8;
                }
            }
        }
    }
}

pub(crate) fn stroke_requested() -> bool {
    static REQUESTED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *REQUESTED
        .get_or_init(|| std::env::var("KRITZEL_INK_LAB_SUBSURFACE").as_deref() == Ok("stroke"))
}

pub(crate) fn prepare_stroke(
    width: u32,
    height: u32,
    anchor: [f32; 2],
    stroke: impl FnMut() -> Result<Option<StrokeFrame>, ()> + Send + 'static,
) -> bool {
    let mut slot = SURFACE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(lab) = slot.as_mut().filter(|lab| {
        lab.stroke_mode && width >= lab.size[0] as u32 && height >= lab.size[1] as u32
    }) else {
        return false;
    };
    // The next parent commit and the new anchor's pixels arrive atomically.
    lab.role.set_sync();
    let x = (anchor[0].round() as i32 - lab.size[0] / 2).clamp(0, width as i32 - lab.size[0]);
    let y = (anchor[1].round() as i32 - lab.size[1] / 2).clamp(0, height as i32 - lab.size[1]);
    let origin = egui::vec2(x as f32, y as f32);
    if origin != lab.origin {
        lab.role.set_position(x, y);
        lab.origin = origin;
    }
    lab.parent_pending = true;
    lab.last_stroke = None;
    lab.stroke = Some(Box::new(stroke));
    if !lab.render_stroke() {
        lab.clear();
        lab.stroke = None;
        crate::native_wet::set_subsurface_replaying(false);
        return false;
    }
    if std::env::var("KRITZEL_INK_LAB_CHILD_THROTTLE").as_deref() == Ok("1") {
        crate::native_wet::set_subsurface_replaying(true);
    }
    true
}

pub(crate) fn before_parent() {
    let mut slot = SURFACE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(lab) = slot
        .as_mut()
        .filter(|lab| lab.stroke_mode && !lab.parent_pending)
    {
        lab.role.set_sync();
        lab.parent_pending = true;
        lab.stroke = None;
        lab.clear();
        crate::native_wet::set_subsurface_replaying(false);
    }
}

pub(crate) fn after_parent(_: &eframe::wgpu::Surface<'_>) {
    let mut slot = SURFACE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(lab) = slot
        .as_mut()
        .filter(|lab| lab.stroke_mode && lab.parent_pending)
    {
        lab.role.set_desync();
        lab.parent_pending = false;
        let _ = lab.render_stroke();
    }
}

pub(crate) fn wake_stroke() {
    if let Ok(mut slot) = SURFACE.try_lock()
        && let Some(lab) = slot
            .as_mut()
            .filter(|lab| lab.stroke_mode && !lab.parent_pending)
    {
        let _ = lab.render_stroke();
    }
}

struct LabFrame(u32);

impl Dispatch<WpPresentationFeedback, LabFrame> for State {
    fn event(
        _: &mut Self,
        _: &WpPresentationFeedback,
        event: wp_presentation_feedback::Event,
        frame: &LabFrame,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wp_presentation_feedback::Event::Presented {
                tv_sec_hi,
                tv_sec_lo,
                tv_nsec,
                refresh,
                flags,
                ..
            } => {
                let secs = (u64::from(tv_sec_hi) << 32) | u64::from(tv_sec_lo);
                let ms = secs as f64 * 1000. + f64::from(tv_nsec) / 1_000_000.;
                let flags = match flags {
                    WEnum::Value(flags) => flags,
                    WEnum::Unknown(_) => Kind::empty(),
                };
                crate::pen_log::present_shown(
                    frame.0,
                    ms,
                    refresh,
                    flags.contains(Kind::Vsync),
                    flags.contains(Kind::ZeroCopy),
                );
            }
            wp_presentation_feedback::Event::Discarded => {
                crate::pen_log::present_discarded(native_latency::monotonic_ms(), frame.0);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn child_pixels_are_clipped_and_in_wayland_byte_order() {
        let mut mesh = egui::Mesh::default();
        mesh.add_colored_rect(
            egui::Rect::from_min_max(egui::pos2(0., 0.), egui::pos2(4., 4.)),
            egui::Color32::from_rgb(20, 40, 60),
        );
        let region = Region {
            min: [1, 1],
            max: [3, 3],
        };
        let mut pixels = [0; 64];
        raster_mesh(&mesh, region, &mut pixels, 16, egui::Vec2::ZERO);
        for y in 0..4 {
            for x in 0..4 {
                let start = (y * 4 + x) * 4;
                let expected = if (1..3).contains(&x) && (1..3).contains(&y) {
                    [60, 40, 20, 255]
                } else {
                    [0; 4]
                };
                assert_eq!(pixels[start..start + 4], expected);
            }
        }
        region.clear(&mut pixels, 16);
        assert_eq!(pixels, [0; 64]);
    }
}
