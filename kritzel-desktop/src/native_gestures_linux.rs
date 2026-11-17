//! Two-finger zoom on the touchpad under Wayland. winit reports pinch gestures only on macOS, so
//! Kritzel reads `zwp_pointer_gestures_v1` itself on the tablet thread (same connection, own queue)
//! and passes the factor to the UI as an ordinary `egui::Event::Zoom`.
use std::sync::Mutex;
use wayland_backend::client::Backend;
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum,
    protocol::{
        wl_pointer::{self, WlPointer},
        wl_registry::{self, WlRegistry},
        wl_seat::{self, WlSeat},
    },
};
use wayland_protocols::wp::pointer_gestures::zv1::client::{
    zwp_pointer_gesture_pinch_v1::{self, ZwpPointerGesturePinchV1},
    zwp_pointer_gestures_v1::{self, ZwpPointerGesturesV1},
};

/// Zoom factor not yet fetched (multiplicative).
static PINCH: Mutex<Option<f32>> = Mutex::new(None);

/// Factor since the last fetch, `None` without a gesture.
pub fn take_pinch() -> Option<f32> {
    PINCH.lock().unwrap_or_else(|e| e.into_inner()).take()
}

fn add_pinch(factor: f32) {
    if !factor.is_finite() || factor <= 0.0 {
        return;
    }
    let mut pending = PINCH.lock().unwrap_or_else(|e| e.into_inner());
    *pending = Some(pending.unwrap_or(1.0) * factor);
}

#[derive(Default)]
struct State {
    gestures: Option<ZwpPointerGesturesV1>,
    /// Seats, with whether they have a pointer.
    seats: Vec<(WlSeat, bool)>,
    /// One pointer with a pinch gesture per seat.
    pinches: Vec<(WlSeat, WlPointer, ZwpPointerGesturePinchV1)>,
    /// Last total factor of the running gesture.
    scale: f64,
    changed: bool,
}

impl State {
    fn connect(&mut self, handle: &QueueHandle<Self>) {
        let Some(gestures) = &self.gestures else {
            return;
        };
        for (seat, pointer) in &self.seats {
            if !pointer || self.pinches.iter().any(|(owner, _, _)| owner == seat) {
                continue;
            }
            let wl_pointer = seat.get_pointer(handle, ());
            let pinch = gestures.get_pinch_gesture(&wl_pointer, handle, ());
            self.pinches.push((seat.clone(), wl_pointer, pinch));
        }
    }
}

/// Lives on the tablet thread and drains its queue there.
pub struct PinchReader {
    queue: EventQueue<State>,
    state: State,
}

impl PinchReader {
    /// # Safety
    /// The pointer must stay valid as long as this object lives.
    pub unsafe fn new(display: *mut ()) -> Self {
        let backend = unsafe { Backend::from_foreign_display(display.cast()) };
        let connection = Connection::from_backend(backend);
        let queue = connection.new_event_queue();
        connection.display().get_registry(&queue.handle(), ());
        Self {
            queue,
            state: State {
                scale: 1.0,
                ..Default::default()
            },
        }
    }

    /// Accepts events already read. `Some(true)` if the zoom changed; `None` on error.
    pub fn dispatch(&mut self) -> Option<bool> {
        self.queue.dispatch_pending(&mut self.state).ok()?;
        Some(std::mem::take(&mut self.state.changed))
    }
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
        if let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        {
            if interface == ZwpPointerGesturesV1::interface().name {
                state.gestures = Some(registry.bind(name, version.min(3), handle, ()));
                state.connect(handle);
            } else if interface == WlSeat::interface().name {
                state
                    .seats
                    .push((registry.bind(name, version.min(5), handle, ()), false));
            }
        }
    }
}

impl Dispatch<WlSeat, ()> for State {
    fn event(
        state: &mut Self,
        seat: &WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        handle: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(capabilities),
        } = event
        {
            let pointer = capabilities.contains(wl_seat::Capability::Pointer);
            if let Some(entry) = state.seats.iter_mut().find(|(known, _)| known == seat) {
                entry.1 = pointer;
            }
            if pointer {
                state.connect(handle);
            }
        }
    }
}

impl Dispatch<WlPointer, ()> for State {
    fn event(
        _: &mut Self,
        _: &WlPointer,
        _: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        // Motion arrives via winit; only the gestures here.
    }
}

impl Dispatch<ZwpPointerGesturesV1, ()> for State {
    fn event(
        _: &mut Self,
        _: &ZwpPointerGesturesV1,
        _: zwp_pointer_gestures_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwpPointerGesturePinchV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ZwpPointerGesturePinchV1,
        event: zwp_pointer_gesture_pinch_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwp_pointer_gesture_pinch_v1::Event::Begin { .. } => state.scale = 1.0,
            zwp_pointer_gesture_pinch_v1::Event::Update { scale, .. } => {
                if scale > 0.0 && state.scale > 0.0 {
                    add_pinch((scale / state.scale) as f32);
                    state.changed = true;
                }
                state.scale = scale;
            }
            zwp_pointer_gesture_pinch_v1::Event::End { .. } => state.scale = 1.0,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinch_factors_multiply_until_they_are_taken() {
        let _ = take_pinch();
        add_pinch(1.1);
        add_pinch(1.1);
        add_pinch(f32::NAN);
        add_pinch(0.0);
        let factor = take_pinch().unwrap();
        assert!((factor - 1.21).abs() < 1e-5);
        assert_eq!(take_pinch(), None);
    }
}
