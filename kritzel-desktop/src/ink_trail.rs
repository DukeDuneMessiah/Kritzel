//! Compositor ink on Windows (Delegated Ink): the system draws the live trail only when composing
//! the frame. Compared to drawing our own frame this saves about one frame of waiting in the compositor, so a
//! much shorter prediction is enough. Enable with `KRITZEL_INK_TRAIL=1`; status: not yet accepted on the device.
//!
//! The trail lives on its own DirectComposition target above the window. The raw reader adds each report
//! immediately. As soon as the UI has drawn a point itself, it removes it from the trail again.
use crate::pen_direct::{DirectTarget, Reading};
use eframe::egui::{Color32, Rect};
use kritzel_core::{direct_pen::Calibration, ink_geometry};
use std::{
    collections::VecDeque,
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering::Relaxed},
    },
};
use windows::{
    Win32::{
        Foundation::HWND,
        Graphics::{
            Direct2D::Common::{D2D_RECT_F, D2D1_COLOR_F},
            DirectComposition::*,
            Dxgi::IDXGISwapChain3,
        },
    },
    core::Interface,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const TICK_MESSAGE: u32 = WM_APP + 1;
/// From adding to light, when the system draws the trail. An assumption, no device measurement yet.
const LATENCY_MS: f64 = 12.;
const TAIL_POINTS: usize = 4;

static ACTIVE: AtomicBool = AtomicBool::new(false);
static CONFIRMED: AtomicU64 = AtomicU64::new(0);
static READER_WINDOW: AtomicIsize = AtomicIsize::new(0);
static SHARED: Mutex<Shared> = Mutex::new(Shared {
    window: 0,
    style: None,
    offered: false,
    mapping: None,
    chain: None,
});

struct SendChain(IDXGISwapChain3);
// DXGI objects are free-threaded. The raw reader uses the chain only to bind the trail to it.
unsafe impl Send for SendChain {}

#[derive(Clone, Copy)]
struct Style {
    clip: Rect,
    pen: &'static str,
    width: f32,
    color: Color32,
}

#[derive(Clone, Copy)]
struct Mapping {
    target: DirectTarget,
    calibration: Calibration,
    ppp: f32,
}

struct Shared {
    window: isize,
    style: Option<Style>,
    offered: bool,
    mapping: Option<Mapping>,
    chain: Option<SendChain>,
}

fn shared() -> std::sync::MutexGuard<'static, Shared> {
    SHARED.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn requested() -> bool {
    static REQUESTED: OnceLock<bool> = OnceLock::new();
    *REQUESTED.get_or_init(|| std::env::var("KRITZEL_INK_TRAIL").as_deref() == Ok("1"))
}

/// While the system draws the tip, the app draws none of its own. Otherwise there would be two tips.
pub fn active() -> bool {
    ACTIVE.load(Relaxed)
}

pub fn set_window(window: isize) {
    if requested() {
        shared().window = window;
    }
}

pub fn set_mapping(target: DirectTarget, calibration: Calibration, ppp: f32) {
    if requested() {
        shared().mapping = Some(Mapping {
            target,
            calibration,
            ppp,
        });
    }
}

pub fn set_swap_chain(chain: &IDXGISwapChain3) {
    if requested() {
        let mut shared = shared();
        if shared
            .chain
            .as_ref()
            .is_none_or(|old| old.0.as_raw() != chain.as_raw())
        {
            shared.chain = Some(SendChain(chain.clone()));
        }
    }
}

pub fn begin_frame() {
    if requested() {
        shared().offered = false;
    }
}

/// The editor confirms for this frame: a new contact in `clip` becomes normal opaque ink.
pub fn offer_style(clip: Rect, pen: &'static str, width: f32, color: Color32) {
    if !requested() || color.a() != 255 || pen == "HIGHLIGHTER" || width <= 0. {
        return;
    }
    let mut shared = shared();
    shared.style = Some(Style {
        clip,
        pen,
        width,
        color,
    });
    shared.offered = true;
}

pub fn end_frame() {
    if requested() {
        let mut shared = shared();
        if !shared.offered {
            shared.style = None;
        }
    }
}

/// The UI has drawn all points up to `seq` itself.
pub fn confirm(seq: u64) {
    if !requested() || CONFIRMED.swap(seq, Relaxed) == seq {
        return;
    }
    let window = READER_WINDOW.load(Relaxed);
    if window != 0 {
        unsafe {
            PostMessageW(window as _, TICK_MESSAGE, 0, 0);
        }
    }
}

struct Contact {
    style: Style,
    mapping: Mapping,
}

/// Lives on the raw reader thread. The COM objects stay there.
pub struct TrailHost {
    device: IDCompositionDesktopDevice,
    ink: IDCompositionInkTrailDevice,
    visual: IDCompositionVisual2,
    trail: IDCompositionDelegatedInkTrail,
    _target: IDCompositionTarget,
    bound_chain: usize,
    clip: Option<Rect>,
    contact: Option<Contact>,
    skipping: bool,
    points: VecDeque<(u64, u32)>,
}

fn color_f(color: Color32) -> D2D1_COLOR_F {
    let [r, g, b, _] = color.to_array();
    D2D1_COLOR_F {
        r: f32::from(r) / 255.,
        g: f32::from(g) / 255.,
        b: f32::from(b) / 255.,
        a: 1.,
    }
}

impl TrailHost {
    /// Only on the raw reader thread. `None` if the system does not offer the interface.
    pub fn create(reader_window: isize) -> Option<Self> {
        let (window, chain) = {
            let shared = shared();
            (shared.window, shared.chain.as_ref().map(|c| c.0.clone()))
        };
        if !requested() || window == 0 {
            return None;
        }
        let host = (|| -> windows::core::Result<Self> {
            let device: IDCompositionDesktopDevice =
                unsafe { DCompositionCreateDevice2(None::<&windows::core::IUnknown>) }?;
            let ink: IDCompositionInkTrailDevice = device.cast()?;
            let target = unsafe { device.CreateTargetForHwnd(HWND(window as _), true) }?;
            let visual = unsafe { device.CreateVisual() }?;
            let (trail, bound_chain) = make_trail(&ink, chain.as_ref())?;
            unsafe {
                visual.SetContent(&trail)?;
                target.SetRoot(&visual)?;
                device.Commit()?;
            }
            Ok(Self {
                device,
                ink,
                visual,
                trail,
                _target: target,
                bound_chain,
                clip: None,
                contact: None,
                skipping: false,
                points: VecDeque::with_capacity(256),
            })
        })();
        match host {
            Ok(host) => {
                READER_WINDOW.store(reader_window, Relaxed);
                ACTIVE.store(true, Relaxed);
                Some(host)
            }
            Err(error) => {
                eprintln!("Delegated Ink nicht verfügbar: {error}");
                None
            }
        }
    }

    pub fn observe(&mut self, readings: &[Reading], size_mm: [f64; 2]) {
        for reading in readings {
            if !reading.down || reading.eraser || reading.gap {
                self.contact = None;
                self.skipping = false;
                continue;
            }
            if self.contact.is_none() && !self.skipping {
                self.start();
            }
            if let Some(contact) = &self.contact
                && let Some(point) = contact.point(reading)
            {
                let tail = contact.tail(reading, size_mm, point);
                let result = unsafe {
                    if tail.1 > 0 {
                        self.trail
                            .AddTrailPointsWithPrediction(&[point], &tail.0[..tail.1])
                    } else {
                        self.trail.AddTrailPoints(&[point])
                    }
                };
                if let Ok(generation) = result {
                    if self.points.len() == 256 {
                        self.points.pop_front();
                    }
                    self.points.push_back((reading.seq, generation));
                }
            }
        }
        self.tick();
    }

    fn start(&mut self) {
        let (style, mapping, chain) = {
            let shared = shared();
            (
                shared.style,
                shared.mapping,
                shared.chain.as_ref().map(|c| c.0.clone()),
            )
        };
        let (Some(style), Some(mapping)) = (style, mapping) else {
            self.skipping = true;
            return;
        };
        if chain
            .as_ref()
            .is_some_and(|chain| chain.as_raw() as usize != self.bound_chain)
            && let Ok((trail, bound)) = make_trail(&self.ink, chain.as_ref())
            && unsafe { self.visual.SetContent(&trail) }.is_ok()
        {
            self.trail = trail;
            self.bound_chain = bound;
            let _ = unsafe { self.device.Commit() };
        }
        if self.clip != Some(style.clip) {
            let rect = D2D_RECT_F {
                left: style.clip.min.x * mapping.ppp,
                top: style.clip.min.y * mapping.ppp,
                right: style.clip.max.x * mapping.ppp,
                bottom: style.clip.max.y * mapping.ppp,
            };
            if unsafe { self.visual.SetClip2(&rect) }.is_ok() {
                self.clip = Some(style.clip);
                let _ = unsafe { self.device.Commit() };
            }
        }
        if unsafe { self.trail.StartNewTrail(&color_f(style.color)) }.is_ok() {
            self.points.clear();
            self.contact = Some(Contact { style, mapping });
        } else {
            self.skipping = true;
        }
    }

    /// Remove points already drawn by the app from the trail.
    pub fn tick(&mut self) {
        let confirmed = CONFIRMED.load(Relaxed);
        let mut last = None;
        while let Some(&(seq, generation)) = self.points.front() {
            if seq > confirmed {
                break;
            }
            last = Some(generation);
            self.points.pop_front();
        }
        if let Some(generation) = last {
            let _ = unsafe { self.trail.RemoveTrailPoints(generation) };
            // Without a swapchain binding, the removal takes effect only with the next commit.
            if self.bound_chain == 0 {
                let _ = unsafe { self.device.Commit() };
            }
        }
    }
}

fn make_trail(
    ink: &IDCompositionInkTrailDevice,
    chain: Option<&IDXGISwapChain3>,
) -> windows::core::Result<(IDCompositionDelegatedInkTrail, usize)> {
    if let Some(chain) = chain
        && let Ok(trail) = unsafe { ink.CreateDelegatedInkTrailForSwapChain(chain) }
    {
        return Ok((trail, chain.as_raw() as usize));
    }
    Ok((unsafe { ink.CreateDelegatedInkTrail() }?, 0))
}

impl Contact {
    fn point(&self, reading: &Reading) -> Option<DCompositionInkTrailPoint> {
        let pos = self
            .mapping
            .target
            .position(self.mapping.calibration, *reading)?;
        if !self.style.clip.contains(pos) {
            return None;
        }
        let radius =
            0.5 * self.style.width * ink_geometry::width_factor(self.style.pen, reading.pressure);
        Some(DCompositionInkTrailPoint {
            x: pos.x * self.mapping.ppp,
            y: pos.y * self.mapping.ppp,
            radius: radius.max(0.35) * self.mapping.ppp,
        })
    }

    fn tail(
        &self,
        reading: &Reading,
        size_mm: [f64; 2],
        start: DCompositionInkTrailPoint,
    ) -> ([DCompositionInkTrailPoint; TAIL_POINTS], usize) {
        let mut points = [start; TAIL_POINTS];
        let age = reading.captured.elapsed().as_secs_f64() * 1000.;
        let lead = reading.tail.lead_ms(age, LATENCY_MS);
        if lead <= 0. {
            return (points, 0);
        }
        let mut count = 0;
        for slot in &mut points {
            let f = (count + 1) as f64 / TAIL_POINTS as f64;
            let (dx, dy) = reading.tail.displacement(lead * f);
            let mut ahead = *reading;
            ahead.unit[0] += (dx / size_mm[0]) as f32;
            ahead.unit[1] += (dy / size_mm[1]) as f32;
            let Some(point) = self.point(&ahead) else {
                break;
            };
            *slot = point;
            count += 1;
        }
        (points, count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "benötigt Windows 11 mit DirectComposition, öffnet kein Fenster"]
    fn the_system_offers_the_ink_trail_and_accepts_points_in_this_call_layout() {
        unsafe {
            let device: IDCompositionDesktopDevice =
                DCompositionCreateDevice2(None::<&windows::core::IUnknown>).unwrap();
            let ink: IDCompositionInkTrailDevice = device.cast().unwrap();
            let trail = ink.CreateDelegatedInkTrail().unwrap();
            trail.StartNewTrail(&color_f(Color32::BLACK)).unwrap();
            let point = DCompositionInkTrailPoint {
                x: 10.,
                y: 10.,
                radius: 2.,
            };
            let first = trail.AddTrailPoints(&[point]).unwrap();
            let second = trail
                .AddTrailPointsWithPrediction(&[point], &[point])
                .unwrap();
            assert_ne!(first, second);
            trail.RemoveTrailPoints(first).unwrap();
        }
    }
}
