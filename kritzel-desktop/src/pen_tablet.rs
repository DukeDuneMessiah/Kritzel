//! Own Wayland event queue on an input thread. No UI/GPU work in the reader.
use web_time::Instant;

#[derive(Clone, Debug)]
pub enum Event {
    In {
        wacom: bool,
    },
    Down,
    Up,
    Out,
    Removed,
    Pose {
        position: [f32; 2],
        pressure: f32,
        tilt: Option<[f32; 2]>,
    },
    Button {
        signal: String,
        pressed: bool,
    },
    Frame(Option<u32>),
}

#[derive(Clone, Debug)]
pub struct Packet {
    pub tool: u64,
    pub eraser: bool,
    pub received_at: Instant,
    pub event: Event,
}

/// `true`: these events only move a hovering pen. `touching` remembers the contact across batches.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn only_hover<'a>(events: impl Iterator<Item = &'a Event>, touching: &mut bool) -> bool {
    let mut hover = !*touching;
    for event in events {
        match event {
            Event::Pose { .. } | Event::Frame(_) => {}
            Event::Down => {
                *touching = true;
                hover = false;
            }
            Event::Up | Event::Out | Event::Removed => {
                *touching = false;
                hover = false;
            }
            _ => hover = false,
        }
    }
    hover
}

#[cfg(test)]
mod hover_tests {
    use super::*;

    fn pose() -> Event {
        Event::Pose {
            position: [1., 2.],
            pressure: 0.,
            tilt: None,
        }
    }

    #[test]
    fn only_a_floating_pen_may_wait_for_the_next_refresh() {
        let mut touching = false;
        assert!(only_hover(
            [pose(), Event::Frame(None)].iter(),
            &mut touching
        ));
        assert!(
            !only_hover([pose(), Event::Down].iter(), &mut touching),
            "Aufsetzen weckt sofort"
        );
        assert!(
            !only_hover([pose(), Event::Frame(None)].iter(), &mut touching),
            "Im Kontakt weckt jeder Punkt sofort"
        );
        assert!(
            !only_hover([Event::Up].iter(), &mut touching),
            "Abheben weckt sofort"
        );
        assert!(only_hover([pose()].iter(), &mut touching));
        assert!(!only_hover([Event::Out].iter(), &mut touching));
        assert!(
            !only_hover(
                [Event::Button {
                    signal: "BTN:PRIMARY".into(),
                    pressed: true,
                }]
                .iter(),
                &mut touching
            ),
            "Tasten wecken sofort"
        );
    }
}

#[cfg(target_os = "linux")]
mod reader {
    use super::*;
    use kritzel_core::ink_input::InputBuffer;
    use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
    use std::{
        sync::{
            Arc, Mutex,
            atomic::{AtomicBool, Ordering},
        },
        thread::JoinHandle,
        time::Duration,
    };

    struct Shared {
        packets: InputBuffer<Packet>,
        devices: (usize, usize),
        error: Option<String>,
    }
    pub struct TabletReader {
        shared: Arc<Mutex<Shared>>,
        stop: Arc<AtomicBool>,
        thread: Option<JoinHandle<()>>,
    }
    impl TabletReader {
        /// The owner must drop/join this reader before the native window/display.
        pub fn new(cc: &eframe::CreationContext<'_>) -> Result<Self, String> {
            let RawDisplayHandle::Wayland(display) =
                cc.display_handle().map_err(|e| e.to_string())?.as_raw()
            else {
                return Err("X11: winit-Eingabe; separater Tablet-Leser benötigt Wayland.".into());
            };
            let RawWindowHandle::Wayland(window) =
                cc.window_handle().map_err(|e| e.to_string())?.as_raw()
            else {
                return Err("Kein Wayland-Fenster.".into());
            };
            let display = display.display.as_ptr() as usize;
            let surface = window.surface.as_ptr() as usize;
            let shared = Arc::new(Mutex::new(Shared {
                packets: InputBuffer::new(4096),
                devices: (0, 0),
                error: None,
            }));
            let stop = Arc::new(AtomicBool::new(false));
            let output = shared.clone();
            let stopping = stop.clone();
            let ctx = cc.egui_ctx.clone();
            let thread = std::thread::Builder::new()
                .name("kritzel-tablet".into())
                .spawn(move || {
                    crate::native_latency::boost_reader();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                        || -> Result<(), String> {
                            // Manager is !Send: create, pump and destroy it on this thread.
                            // App::on_exit / TabletReader::drop join before eframe destroys the handles.
                            let mut manager = unsafe {
                                octotablet::Builder::new()
                                    .build_wayland_raw(display as *mut (), surface as *mut ())
                            };
                            // This thread is ended before eframe tears down the window and connection.
                            let mut present_clock = unsafe {
                                crate::native_present_linux::PresentClock::new(
                                    display as *mut (),
                                    surface as *mut (),
                                )
                            };
                            let mut pinch = Some(unsafe {
                                crate::native_gestures_linux::PinchReader::new(display as *mut ())
                            });
                            let mut ids = Vec::new();
                            let mut next_id = 0u64;
                            let mut batch = Vec::with_capacity(256);
                            let mut touching = false;
                            while !stopping.load(Ordering::Acquire) {
                                batch.clear();
                                let events = manager.pump().map_err(|e| e.to_string())?;
                                // Keep winit's Wayland drag serial in sync with the active stylus grab so
                                // dragging the custom title bar works with a pen on KWin/Mutter/etc.
                                winit::platform::wayland::set_tablet_down_serial(
                                    octotablet::wayland_down_serial(),
                                );
                                let received_at = Instant::now();
                                for event in events {
                                    use octotablet::events::ToolEvent;
                                    let octotablet::events::Event::Tool { tool, event } = event
                                    else {
                                        continue;
                                    };
                                    let id = tool.id();
                                    let index = ids
                                        .iter()
                                        .position(|(known, _)| *known == id)
                                        .unwrap_or_else(|| {
                                            next_id += 1;
                                            ids.push((id, next_id));
                                            ids.len() - 1
                                        });
                                    let tool_id = ids[index].1;
                                    let event = match event {
                                        ToolEvent::In { tablet } => Event::In {
                                            wacom: tablet.usb_id.is_some_and(|id| {
                                                (id.vid, id.pid) == (0x056a, 0x4a00)
                                            }) || tablet.name.as_deref().is_some_and(
                                                |name| {
                                                    name.contains("WCOM4A00")
                                                        || name.contains("Wacom HID 4A00")
                                                },
                                            ),
                                        },
                                        ToolEvent::Down => Event::Down,
                                        ToolEvent::Up => Event::Up,
                                        ToolEvent::Out => Event::Out,
                                        ToolEvent::Removed => {
                                            ids.swap_remove(index);
                                            Event::Removed
                                        }
                                        ToolEvent::Pose(pose) => Event::Pose {
                                            position: pose.position,
                                            pressure: pose.pressure.get().unwrap_or(0.5),
                                            tilt: pose.tilt,
                                        },
                                        ToolEvent::Frame(time) => Event::Frame(time.map(|t| {
                                            (t - octotablet::events::FrameTimestamp::epoch())
                                                .as_millis()
                                                as u32
                                        })),
                                        ToolEvent::Button { button_id, pressed } => {
                                            let signal = match button_id.evdev_code() {
                                                Some(331) => "BTN:PRIMARY".into(),
                                                Some(332) => "BTN:SECONDARY".into(),
                                                Some(code) => format!("TABLET:EVDEV:{code}"),
                                                None => format!("TABLET:{button_id:?}"),
                                            };
                                            Event::Button { signal, pressed }
                                        }
                                        _ => continue,
                                    };
                                    if crate::pen_log::enabled() {
                                        crate::pen_log::wayland(
                                            crate::native_latency::monotonic_ms(),
                                            &event,
                                        );
                                    }
                                    batch.push(Packet {
                                        tool: tool_id,
                                        eraser: matches!(
                                            tool.tool_type,
                                            Some(octotablet::tool::Type::Eraser)
                                        ),
                                        received_at,
                                        event,
                                    });
                                }
                                let changed = !batch.is_empty();
                                let hover = only_hover(
                                    batch.iter().map(|packet: &Packet| &packet.event),
                                    &mut touching,
                                );
                                let motion = batch.iter().all(|packet: &Packet| {
                                    matches!(packet.event, Event::Pose { .. } | Event::Frame(_))
                                });
                                {
                                    let mut output =
                                        output.lock().unwrap_or_else(|e| e.into_inner());
                                    output.devices =
                                        (manager.tablets().len(), manager.tools().len());
                                    for packet in batch.drain(..) {
                                        output.packets.push(packet);
                                    }
                                }
                                let raw_covers = motion && crate::native_latency::raw_pen_active();
                                if changed && !raw_covers {
                                    if hover {
                                        crate::host::wake_hover(&ctx);
                                    } else {
                                        crate::host::wake_input(&ctx);
                                    }
                                }
                                if present_clock
                                    .as_mut()
                                    .is_some_and(|clock| !clock.dispatch())
                                {
                                    present_clock = None;
                                }
                                match pinch.as_mut().map(|reader| reader.dispatch()) {
                                    Some(Some(true)) => crate::host::wake_input(&ctx),
                                    Some(None) => pinch = None,
                                    _ => {}
                                }
                                // Deadline is only for shutdown, not a 50-ms input polling interval.
                                manager
                                    .wait_timeout(Duration::from_millis(50))
                                    .map_err(|e| e.to_string())?;
                            }
                            Ok(())
                        },
                    ));
                    let error = match result {
                        Ok(Ok(())) => None,
                        Ok(Err(error)) => Some(error),
                        Err(_) => Some(
                            "Wayland-Stiftleser wurde nach einem internen Fehler beendet.".into(),
                        ),
                    };
                    if let Some(error) = error {
                        output.lock().unwrap_or_else(|e| e.into_inner()).error = Some(error);
                        ctx.request_repaint();
                    }
                })
                .map_err(|e| e.to_string())?;
            Ok(Self {
                shared,
                stop,
                thread: Some(thread),
            })
        }
        pub fn drain(&self, packets: &mut Vec<Packet>) -> (bool, Option<String>) {
            let mut shared = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            (shared.packets.take_into(packets), shared.error.take())
        }
        pub fn devices(&self) -> (usize, usize) {
            self.shared
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .devices
        }
    }
    impl Drop for TabletReader {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Release);
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
            winit::platform::wayland::set_tablet_down_serial(None);
        }
    }
}
#[cfg(target_os = "linux")]
pub use reader::TabletReader;
