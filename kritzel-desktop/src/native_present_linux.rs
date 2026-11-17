//! When a frame became visible under Wayland: `wp_presentation`, the counterpart to the DXGI statistics.
//!
//! The answers run via the tablet thread. A separate reading thread would only be ballast: libwayland makes all
//! readers of the same connection wait for each other, and the pen report would be stuck in that queue too.
use crate::native_latency;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use wayland_backend::client::{Backend, ObjectId};
#[cfg(feature = "ink-lab")]
use wayland_client::protocol::{
    wl_region::WlRegion, wl_subcompositor::WlSubcompositor, wl_subsurface::WlSubsurface,
};
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum,
    protocol::{
        wl_buffer::{self, WlBuffer},
        wl_compositor::WlCompositor,
        wl_registry::{self, WlRegistry},
        wl_shm::{self, WlShm},
        wl_shm_pool::WlShmPool,
        wl_surface::WlSurface,
    },
};
use wayland_protocols::wp::alpha_modifier::v1::client::{
    wp_alpha_modifier_surface_v1::WpAlphaModifierSurfaceV1, wp_alpha_modifier_v1::WpAlphaModifierV1,
};
#[cfg(feature = "ink-lab")]
use wayland_protocols::wp::linux_dmabuf::zv1::client::{
    zwp_linux_buffer_params_v1::ZwpLinuxBufferParamsV1,
    zwp_linux_dmabuf_v1::{self, ZwpLinuxDmabufV1},
};
use wayland_protocols::wp::presentation_time::client::{
    wp_presentation::{self, WpPresentation},
    wp_presentation_feedback::{self, Kind, WpPresentationFeedback},
};
#[cfg(feature = "ink-lab")]
#[path = "wayland_lab_surface.rs"]
pub(crate) mod lab_surface;

/// What the present thread needs for a request.
struct Requester {
    presentation: WpPresentation,
    surface: WlSurface,
    handle: QueueHandle<State>,
    next: u32,
}

static REQUESTER: Mutex<Option<Requester>> = Mutex::new(None);

/// A per-process experiment for normal Wayland windows, without changing compositor settings.
pub(crate) fn fast_window_requested() -> bool {
    static FAST_WINDOW: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *FAST_WINDOW.get_or_init(|| std::env::var("KRITZEL_FAST_WINDOW").as_deref() == Ok("1"))
}

#[cfg(feature = "ink-lab")]
thread_local! {
    static LAB_POINT: std::cell::Cell<Option<(crate::pen_direct::Reading, bool)>> =
        const { std::cell::Cell::new(None) };
}

/// Only the lab annotates the newest confirmed point in a particular surface commit.
#[cfg(feature = "ink-lab")]
pub(crate) fn lab_point(point: crate::pen_direct::Reading, replay: bool) {
    LAB_POINT.set(Some((point, replay)));
}

struct State {
    surface: WlSurface,
    connection: Connection,
    compositor: Option<WlCompositor>,
    shm: Option<WlShm>,
    alpha_modifier: Option<WpAlphaModifierSurfaceV1>,
    #[cfg(feature = "ink-lab")]
    subcompositor: Option<WlSubcompositor>,
    #[cfg(feature = "ink-lab")]
    dmabuf: Option<ZwpLinuxDmabufV1>,
    #[cfg(feature = "ink-lab")]
    dmabuf_linear_argb: bool,
}

/// Answer for a cursor-tip frame, separate from the window's frames.
struct CursorFrame(u32);

/// Lives on the tablet thread and drains its queue there.
pub struct PresentClock {
    queue: EventQueue<State>,
    state: State,
}

impl PresentClock {
    /// # Safety
    /// Both pointers must stay valid as long as this object lives.
    pub unsafe fn new(display: *mut (), surface: *mut ()) -> Option<Self> {
        let backend = unsafe { Backend::from_foreign_display(display.cast()) };
        let connection = Connection::from_backend(backend);
        let id = unsafe { ObjectId::from_ptr(WlSurface::interface(), surface.cast()) }.ok()?;
        let surface = WlSurface::from_id(&connection, id).ok()?;
        let queue = connection.new_event_queue();
        // The answer comes with the next read. If the protocol is missing, the assumption stays.
        connection.display().get_registry(&queue.handle(), ());
        Some(Self {
            queue,
            state: State {
                surface,
                connection,
                compositor: None,
                shm: None,
                alpha_modifier: None,
                #[cfg(feature = "ink-lab")]
                subcompositor: None,
                #[cfg(feature = "ink-lab")]
                dmabuf: None,
                #[cfg(feature = "ink-lab")]
                dmabuf_linear_argb: false,
            },
        })
    }

    /// Accepts everything any thread of this connection has already read. Never blocks.
    pub fn dispatch(&mut self) -> bool {
        self.queue.dispatch_pending(&mut self.state).is_ok()
    }
}

impl Drop for PresentClock {
    fn drop(&mut self) {
        crate::cursor_tip_linux::uninstall();
        #[cfg(feature = "ink-lab")]
        lab_surface::uninstall();
        if let Some(modifier) = self.state.alpha_modifier.take() {
            modifier.destroy();
        }
        *REQUESTER.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

/// Asks when a cursor-tip frame became visible. As with the window, it belongs to the next commit.
pub fn cursor_feedback(surface: &WlSurface, count: u32) {
    if let Some(requester) = REQUESTER.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        requester
            .presentation
            .feedback(surface, &requester.handle, CursorFrame(count));
    }
}

/// Creates the cursor surface as soon as the compositor and shared memory are known.
fn make_cursor(state: &State, handle: &QueueHandle<State>) {
    let (Some(compositor), Some(shm)) = (&state.compositor, &state.shm) else {
        return;
    };
    if !crate::cursor_tip_linux::wanted() {
        return;
    }
    let size = crate::cursor_tip_linux::SIZE as usize;
    let bytes = size * size * 4;
    let count = crate::cursor_tip_linux::BUFFERS;
    let Some(memory) = crate::cursor_tip_linux::Memory::new(bytes * count) else {
        return;
    };
    let pool = shm.create_pool(memory.fd(), (bytes * count) as i32, handle, ());
    let buffers = (0..count)
        .map(|index| {
            let busy = Arc::new(AtomicBool::new(false));
            let buffer = pool.create_buffer(
                (index * bytes) as i32,
                size as i32,
                size as i32,
                (size * 4) as i32,
                wl_shm::Format::Argb8888,
                handle,
                busy.clone(),
            );
            (buffer, busy)
        })
        .collect();
    pool.destroy();
    crate::cursor_tip_linux::install(crate::cursor_tip_linux::CursorSurface {
        connection: state.connection.clone(),
        surface: compositor.create_surface(handle, ()),
        buffers,
        memory,
    });
}

/// On the present thread right before the present: the answer belongs to the next commit, which the driver makes there.
pub fn before_present() {
    #[cfg(feature = "ink-lab")]
    if lab_surface::stroke_requested() {
        lab_surface::before_parent();
    }
    #[cfg(feature = "ink-lab")]
    let lab_point = LAB_POINT.take();
    let mut guard = REQUESTER.lock().unwrap_or_else(|e| e.into_inner());
    let Some(requester) = guard.as_mut() else {
        return;
    };
    let count = requester.next;
    requester.next = count.wrapping_add(1);
    native_latency::present_called(count);
    if crate::pen_log::enabled() {
        crate::pen_log::present_called(native_latency::monotonic_ms(), count);
        #[cfg(feature = "ink-lab")]
        if let Some((point, replay)) = lab_point {
            let captured =
                native_latency::monotonic_ms() - point.captured.elapsed().as_secs_f64() * 1000.;
            crate::pen_log::lab_present(count, point.seq, captured, replay);
        }
    }
    requester
        .presentation
        .feedback(&requester.surface, &requester.handle, count);
}

impl Dispatch<WlRegistry, ()> for State {
    fn event(
        state: &mut Self,
        registry: &WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        handle: &QueueHandle<Self>,
    ) {
        let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        else {
            return;
        };
        if interface == WpAlphaModifierV1::interface().name && state.alpha_modifier.is_none() {
            const NEAR_OPAQUE: u32 = u32::MAX - 65_536;
            let multiplier = fast_window_requested().then_some(NEAR_OPAQUE);
            #[cfg(feature = "ink-lab")]
            let multiplier = multiplier.or(
                match std::env::var("KRITZEL_INK_LAB_COMPOSITE").as_deref() {
                    Ok("1") => Some(u32::MAX / 100 * 99),
                    Ok("near-opaque") => Some(NEAR_OPAQUE),
                    _ => None,
                },
            );
            if let Some(multiplier) = multiplier {
                let manager = registry.bind::<WpAlphaModifierV1, _, _>(name, 1, handle, ());
                let modifier = manager.get_surface(&state.surface, handle, ());
                // KWin excludes surfaces with surface-wide opacity from hardware planes.
                // Apply on the next Vulkan commit, like other double-buffered surface state.
                modifier.set_multiplier(multiplier);
                state.alpha_modifier = Some(modifier);
                manager.destroy();
            }
        }
        if interface == WpPresentation::interface().name {
            *REQUESTER.lock().unwrap_or_else(|e| e.into_inner()) = Some(Requester {
                presentation: registry.bind(name, 1, handle, ()),
                surface: state.surface.clone(),
                handle: handle.clone(),
                next: 0,
            });
        } else if interface == WlCompositor::interface().name && version >= 4 {
            // `damage_buffer` exists from version 4.
            state.compositor = Some(registry.bind(name, 4, handle, ()));
            make_cursor(state, handle);
        } else if interface == WlShm::interface().name {
            state.shm = Some(registry.bind(name, 1, handle, ()));
            make_cursor(state, handle);
        }
        #[cfg(feature = "ink-lab")]
        {
            if interface == WlSubcompositor::interface().name {
                state.subcompositor = Some(registry.bind(name, 1, handle, ()));
            }
            if interface == ZwpLinuxDmabufV1::interface().name
                && version >= 3
                && std::env::var("KRITZEL_INK_LAB_SUBSURFACE").as_deref() == Ok("dma")
            {
                state.dmabuf = Some(registry.bind(name, 3, handle, ()));
            }
            lab_surface::install_if_requested(state, handle);
        }
    }
}

impl Dispatch<WlBuffer, Arc<AtomicBool>> for State {
    fn event(
        _: &mut Self,
        _: &WlBuffer,
        event: wl_buffer::Event,
        busy: &Arc<AtomicBool>,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if matches!(event, wl_buffer::Event::Release) {
            busy.store(false, Ordering::Release);
        }
    }
}

wayland_client::delegate_noop!(State: ignore WlCompositor);
wayland_client::delegate_noop!(State: ignore WlShm);
wayland_client::delegate_noop!(State: ignore WlShmPool);
wayland_client::delegate_noop!(State: ignore WlSurface);
wayland_client::delegate_noop!(State: ignore WpAlphaModifierV1);
wayland_client::delegate_noop!(State: ignore WpAlphaModifierSurfaceV1);
#[cfg(feature = "ink-lab")]
wayland_client::delegate_noop!(State: ignore WlSubcompositor);
#[cfg(feature = "ink-lab")]
wayland_client::delegate_noop!(State: ignore WlSubsurface);
#[cfg(feature = "ink-lab")]
wayland_client::delegate_noop!(State: ignore WlRegion);
#[cfg(feature = "ink-lab")]
wayland_client::delegate_noop!(State: ignore ZwpLinuxBufferParamsV1);

#[cfg(feature = "ink-lab")]
impl Dispatch<ZwpLinuxDmabufV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ZwpLinuxDmabufV1,
        event: zwp_linux_dmabuf_v1::Event,
        _: &(),
        _: &Connection,
        handle: &QueueHandle<Self>,
    ) {
        if let zwp_linux_dmabuf_v1::Event::Modifier {
            format,
            modifier_hi: 0,
            modifier_lo: 0,
        } = event
            && format == u32::from_le_bytes(*b"AR24")
        {
            state.dmabuf_linear_argb = true;
            lab_surface::install_if_requested(state, handle);
        }
    }
}

impl Dispatch<WpPresentationFeedback, CursorFrame> for State {
    fn event(
        _: &mut Self,
        _: &WpPresentationFeedback,
        event: wp_presentation_feedback::Event,
        frame: &CursorFrame,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wp_presentation_feedback::Event::Presented {
            tv_sec_hi,
            tv_sec_lo,
            tv_nsec,
            ..
        } = event
        {
            let seconds = (i64::from(tv_sec_hi) << 32) | i64::from(tv_sec_lo);
            let shown = seconds * 1_000_000_000 + i64::from(tv_nsec);
            native_latency::cursor_present_shown(frame.0, shown);
            if crate::pen_log::enabled() {
                crate::pen_log::cursor_shown(frame.0, shown as f64 / 1_000_000.);
            }
        }
    }
}

impl Dispatch<WpPresentation, ()> for State {
    fn event(
        _: &mut Self,
        _: &WpPresentation,
        event: wp_presentation::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wp_presentation::Event::ClockId { clk_id } = event {
            native_latency::set_present_clock(clk_id as libc::clockid_t);
        }
    }
}

impl Dispatch<WpPresentationFeedback, u32> for State {
    fn event(
        _: &mut Self,
        _: &WpPresentationFeedback,
        event: wp_presentation_feedback::Event,
        count: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wp_presentation_feedback::Event::Presented {
            tv_sec_hi,
            tv_sec_lo,
            tv_nsec,
            refresh,
            flags,
            ..
        } = &event
        {
            let (tv_sec_hi, tv_sec_lo, tv_nsec, refresh, flags) =
                (*tv_sec_hi, *tv_sec_lo, *tv_nsec, *refresh, *flags);
            let seconds = (i64::from(tv_sec_hi) << 32) | i64::from(tv_sec_lo);
            let shown = seconds * 1_000_000_000 + i64::from(tv_nsec);
            let flags = match flags {
                WEnum::Value(flags) => flags,
                WEnum::Unknown(_) => Kind::empty(),
            };
            native_latency::present_shown(
                *count,
                shown,
                refresh,
                immediate_scanout(flags),
                flags.contains(Kind::ZeroCopy),
            );
            if crate::pen_log::enabled() {
                crate::pen_log::present_shown(
                    *count,
                    shown as f64 / 1_000_000.,
                    refresh,
                    flags.contains(Kind::Vsync),
                    flags.contains(Kind::ZeroCopy),
                );
            }
        } else if matches!(event, wp_presentation_feedback::Event::Discarded) {
            if crate::pen_log::enabled() {
                crate::pen_log::present_discarded(native_latency::monotonic_ms(), *count);
            }
            #[cfg(test)]
            DISCARDED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
    }
}

fn immediate_scanout(flags: Kind) -> bool {
    // A virtual output can omit VSync without any physical retrace to race: it reports no hardware completion.
    // Tearing does not need zero copy. KWin can composite the window and still switch without waiting.
    flags.contains(Kind::HwClock | Kind::HwCompletion) && !flags.contains(Kind::Vsync)
}

#[cfg(test)]
static DISCARDED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::atomic::Ordering,
        time::{Duration, Instant},
    };
    use wayland_client::{
        delegate_noop,
        globals::{GlobalListContents, registry_queue_init},
        protocol::{wl_compositor::WlCompositor, wl_surface},
    };

    struct Host;
    impl Dispatch<WlRegistry, GlobalListContents> for Host {
        fn event(
            _: &mut Self,
            _: &WlRegistry,
            _: wl_registry::Event,
            _: &GlobalListContents,
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
        }
    }
    delegate_noop!(Host: ignore WlCompositor);
    delegate_noop!(Host: ignore wl_surface::WlSurface);

    #[test]
    fn missing_vsync_without_hardware_scanout_does_not_select_the_beam_model() {
        let hardware = Kind::HwClock | Kind::HwCompletion | Kind::ZeroCopy;
        assert!(immediate_scanout(hardware));
        // Tearing with composition in the compositor (normal window).
        assert!(immediate_scanout(Kind::HwClock | Kind::HwCompletion));
        assert!(!immediate_scanout(Kind::HwCompletion));
        assert!(!immediate_scanout(Kind::empty()));
        assert!(!immediate_scanout(hardware | Kind::Vsync));
    }

    /// Against the running compositor, but without a window: the surface never gets a role and never a buffer.
    #[test]
    #[ignore = "Braucht eine laufende Wayland-Sitzung"]
    fn the_real_compositor_answers_on_a_foreign_connection_without_a_window() {
        let connection = Connection::connect_to_env().expect("Wayland-Sitzung");
        let (globals, mut queue) = registry_queue_init::<Host>(&connection).unwrap();
        let handle = queue.handle();
        let compositor: WlCompositor = globals.bind(&handle, 1..=4, ()).unwrap();
        let surface = compositor.create_surface(&handle, ());
        queue.roundtrip(&mut Host).unwrap();
        let mut clock = unsafe {
            PresentClock::new(
                connection.backend().display_ptr().cast(),
                surface.id().as_ptr().cast(),
            )
        }
        .expect("Fläche über fremde Verbindung");
        let until = Instant::now() + Duration::from_secs(3);
        let mut commits = 0;
        while DISCARDED.load(Ordering::Relaxed) == 0 {
            assert!(Instant::now() < until, "Keine Antwort vom Compositor");
            queue.roundtrip(&mut Host).unwrap();
            assert!(clock.dispatch());
            if REQUESTER.lock().unwrap().is_some() {
                before_present();
                surface.commit();
                commits += 1;
            }
        }
        assert!(commits >= 1);
        println!(
            "Antwort nach {commits} Commits. Uhr {}.",
            native_latency::present_clock_id()
        );
        drop(clock);
        assert!(REQUESTER.lock().unwrap().is_none());
        surface.destroy();
        queue.roundtrip(&mut Host).unwrap();
    }
}
