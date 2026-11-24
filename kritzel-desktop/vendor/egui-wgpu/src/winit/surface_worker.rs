//! Kritzel patch: a single native surface slot. The UI owns encoding and submission;
//! the worker owns the OS acquire/present waits. No queue of stale UI frames.
use super::*;
use crate::{NativeSurfaceOptions, SurfaceOverlay, SurfaceTiming};
use std::sync::{Condvar, Mutex};
use web_time::Instant;

#[derive(Default)]
struct Slot {
    command: Option<Command>,
    ready: Option<wgpu::CurrentSurfaceTexture>,
    busy: bool,
    wake_ui: bool,
    reserved_for_ui: bool,
    ink_requested: bool,
    overlay_ready: bool,
    paused: bool,
    closed: bool,
}

enum Command {
    Acquire,
    Present(
        wgpu::SurfaceTexture,
        Option<SurfaceOverlay>,
        Option<wgpu::Texture>,
    ),
    Replay(wgpu::SurfaceTexture),
}

impl Slot {
    fn can_replay(&self) -> bool {
        self.ink_requested
            && self.overlay_ready
            && !self.paused
            && !self.busy
            && !self.reserved_for_ui
            && matches!(self.ready, Some(wgpu::CurrentSurfaceTexture::Success(_)))
    }

    fn next_command(&mut self) -> Command {
        if let Some(command) = self.command.take() {
            return command;
        }
        self.ink_requested = false;
        self.busy = true;
        let Some(wgpu::CurrentSurfaceTexture::Success(frame)) = self.ready.take() else {
            unreachable!("an ink-only frame needs a valid parked image");
        };
        Command::Replay(frame)
    }
}

/// Result of [`SurfaceWorker::pause`].
pub(super) enum Paused {
    /// The worker is still acquiring or presenting; the UI is woken when it is done.
    Busy,
    /// Idle. The image it had parked, which the UI has to present before reconfiguring.
    Idle(Option<wgpu::SurfaceTexture>),
}

pub(super) struct SurfaceWorker {
    shared: Arc<(Mutex<Slot>, Condvar)>,
}

impl SurfaceWorker {
    pub(super) fn start(
        surface: Arc<wgpu::Surface<'static>>,
        queue: wgpu::Queue,
        context: Context,
        viewport: ViewportId,
        options: NativeSurfaceOptions,
        window: std::sync::Weak<winit::window::Window>,
        can_replay: bool,
    ) -> std::io::Result<Self> {
        let shared = Arc::new((Mutex::new(Slot::default()), Condvar::new()));
        let worker = Arc::clone(&shared);
        let surface = Arc::downgrade(&surface);
        let set_overlay_waker = options.set_overlay_waker.clone();
        std::thread::Builder::new()
            .name("kritzel-present".into())
            .spawn(move || {
                let (lock, signal) = &*worker;
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    if let Some(init) = &options.init_thread {
                        init();
                    }
                    let mut last_overlay = None;
                    loop {
                        let command = {
                            let mut slot = signal
                                .wait_while(lock.lock().unwrap(), |slot| {
                                    slot.command.is_none() && !slot.closed && !slot.can_replay()
                                })
                                .unwrap();
                            if slot.closed {
                                break;
                            }
                            if slot.command.is_none()
                                && let Some(delay) = options.overlay_delay.as_ref()
                            {
                                let delay = delay();
                                if !delay.is_zero() {
                                    (slot, _) = signal
                                        .wait_timeout_while(slot, delay, |slot| {
                                            !slot.closed && slot.command.is_none() && slot.can_replay()
                                        })
                                        .unwrap();
                                    if slot.closed {
                                        break;
                                    }
                                    if slot.command.is_none() && !slot.can_replay() {
                                        continue;
                                    }
                                }
                            }
                            slot.next_command()
                        };
                        let Some(surface) = surface.upgrade() else {
                            break;
                        };
                        let unused = match command {
                            Command::Acquire => {
                                last_overlay = None;
                                None
                            }
                            Command::Present(frame, mut overlay, base) => {
                                hold_back(&options, false);
                                if let Some(overlay) = overlay.as_mut() {
                                    overlay.initial(&frame.texture, can_replay, base);
                                }
                                last_overlay = if can_replay { overlay } else { None };
                                present(&queue, frame, &options);
                                if let Some(after_present) = &options.after_present {
                                    after_present(&surface);
                                }
                                None
                            }
                            Command::Replay(frame) => {
                                hold_back(&options, false);
                                if let Some(window) = window.upgrade()
                                    && let Some(overlay) = last_overlay.as_mut()
                                    && overlay.replay(&frame.texture)
                                {
                                    if options
                                        .paced_by_compositor
                                        .as_ref()
                                        .is_none_or(|paced| paced())
                                    {
                                        window.pre_present_notify();
                                    }
                                    present(&queue, frame, &options);
                                    if let Some(after_present) = &options.after_present {
                                        after_present(&surface);
                                    }
                                    None
                                } else {
                                    Some(wgpu::CurrentSurfaceTexture::Success(frame))
                                }
                            }
                        };
                        let acquire = {
                            let slot = lock.lock().unwrap();
                            !slot.paused && !slot.closed
                        };
                        let fresh = unused.is_none() && acquire;
                        let frame = unused.or_else(|| {
                            acquire.then(|| {
                                let start = Instant::now();
                                let frame = surface.get_current_texture();
                                if let Some(timing) = &options.timing {
                                    timing(SurfaceTiming::Acquire(ms(start)));
                                }
                                frame
                            })
                        });
                        // A new image goes to the UI only shortly before it may be presented, so that the UI draws
                        // the newest state into it instead of one that waits.
                        if fresh {
                            hold_back(&options, true);
                        }
                        let wake = {
                            let mut slot = lock.lock().unwrap();
                            if slot.closed {
                                // Drop before marking idle.
                                drop(frame);
                                last_overlay = None;
                            } else if slot.paused {
                                // Parked for the UI, which presents it before it reconfigures (see `pause`).
                                slot.ready = frame;
                                slot.overlay_ready = false;
                                last_overlay = None;
                            } else {
                                slot.ready = frame;
                                slot.overlay_ready = last_overlay.is_some();
                            }
                            slot.busy = false;
                            let wake = std::mem::take(&mut slot.wake_ui) && !slot.closed;
                            slot.reserved_for_ui = wake && slot.ready.is_some();
                            wake
                        };
                        // Only after the image is gone or handed over: It needs the surface to exist when dropped.
                        drop(surface);
                        if wake {
                            // The parked image satisfies one waiting UI pass.
                            // Don't implicitly schedule a second frame.
                            context.request_repaint_after_for(
                                std::time::Duration::from_nanos(1),
                                viewport,
                            );
                        }
                    }
                }));
                if result.is_err() {
                    log::error!(
                        "Native surface worker stopped; falling back to synchronous presentation"
                    );
                    {
                        let mut slot = lock
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        slot.closed = true;
                        slot.busy = false;
                        slot.ready = None;
                        slot.command = None;
                    }
                    context.request_repaint_of(viewport);
                }
            })?;
        if can_replay && let Some(set_waker) = set_overlay_waker {
            let shared = Arc::downgrade(&shared);
            set_waker(Arc::new(move || {
                // Wait briefly instead of losing the report: the worker only holds the lock for state changes.
                if let Some(shared) = shared.upgrade() {
                    let mut slot = shared
                        .0
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    if !slot.closed && !slot.paused && slot.overlay_ready {
                        slot.ink_requested = true;
                        shared.1.notify_one();
                    }
                }
            }));
        }
        Ok(Self { shared })
    }

    /// Err means the worker exited. None means the next image is still pending.
    pub(super) fn take_or_request(&self) -> Result<Option<wgpu::CurrentSurfaceTexture>, ()> {
        let (lock, signal) = &*self.shared;
        let mut slot = lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if slot.closed {
            return Err(());
        }
        slot.paused = false;
        if let Some(frame) = slot.ready.take() {
            slot.reserved_for_ui = false;
            return Ok(Some(frame));
        }
        slot.wake_ui = true;
        if !slot.busy {
            slot.busy = true;
            slot.command = Some(Command::Acquire);
            signal.notify_one();
        }
        Ok(None)
    }

    /// Prevent a new acquire before resize/configure and hand over the parked image.
    ///
    /// The parked image must be presented, not dropped: on DX12 every acquire waits on the frame latency object, and
    /// only a present gives that wait back. An image dropped unpresented makes the next acquire after the resize wait
    /// for the full timeout (measured 1005 ms after every maximize, restore and minimize).
    pub(super) fn pause(&self) -> Paused {
        let mut slot = self
            .shared
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        slot.paused = true;
        slot.ink_requested = false;
        slot.overlay_ready = false;
        slot.reserved_for_ui = false;
        slot.wake_ui |= slot.busy;
        if slot.busy {
            return Paused::Busy;
        }
        Paused::Idle(match slot.ready.take() {
            Some(
                wgpu::CurrentSurfaceTexture::Success(frame)
                | wgpu::CurrentSurfaceTexture::Suboptimal(frame),
            ) => Some(frame),
            _ => None,
        })
    }

    pub(super) fn present(
        &self,
        frame: wgpu::SurfaceTexture,
        overlay: Option<SurfaceOverlay>,
        base: Option<wgpu::Texture>,
    ) {
        let (lock, signal) = &*self.shared;
        let mut slot = lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !slot.closed {
            debug_assert!(!slot.busy && slot.ready.is_none());
            slot.busy = true;
            slot.command = Some(Command::Present(frame, overlay, base));
            signal.notify_one();
        }
    }
}

/// Waits on the presenting thread until the host wants the next image to be drawn and presented. Asks again in
/// short steps, because what the host waits for (a compositor feedback) can arrive meanwhile. Never more than 50 ms.
fn hold_back(options: &NativeSurfaceOptions, for_ui: bool) {
    let Some(delay) = options.present_delay.as_ref() else {
        return;
    };
    let start = Instant::now();
    loop {
        let wait = delay(for_ui);
        if wait.is_zero() || start.elapsed() > std::time::Duration::from_millis(50) {
            return;
        }
        std::thread::sleep(wait.min(std::time::Duration::from_millis(1)));
    }
}

fn present(queue: &wgpu::Queue, frame: wgpu::SurfaceTexture, options: &NativeSurfaceOptions) {
    if let Some(before_present) = &options.before_present {
        before_present();
    }
    let start = Instant::now();
    queue.present(frame);
    if let Some(timing) = &options.timing {
        timing(SurfaceTiming::Present(ms(start)));
    }
}

impl Drop for SurfaceWorker {
    fn drop(&mut self) {
        let (lock, signal) = &*self.shared;
        let mut slot = lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        slot.closed = true;
        slot.ready = None;
        slot.command = None;
        signal.notify_one();
        // Never join from the window thread: DXGI Present can need that message pump.
        // The worker owns an Arc<Surface>, which in turn keeps its native window alive.
    }
}

fn ms(start: Instant) -> f32 {
    start.elapsed().as_secs_f32() * 1000.
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_ui_polls_keep_one_request_and_resize_discards_old_output() {
        let worker = SurfaceWorker {
            shared: Arc::new((Mutex::new(Slot::default()), Condvar::new())),
        };
        assert!(matches!(worker.take_or_request(), Ok(None)));
        assert!(matches!(
            worker.shared.0.lock().unwrap().command.take(),
            Some(Command::Acquire)
        ));
        // The operation is still running. An arbitrary number of UI updates cannot queue frames.
        for _ in 0..100 {
            assert!(matches!(worker.take_or_request(), Ok(None)));
        }
        assert!(worker.shared.0.lock().unwrap().command.is_none());
        assert!(matches!(worker.pause(), Paused::Busy));
        {
            let mut slot = worker.shared.0.lock().unwrap();
            slot.busy = false;
            slot.ready = Some(wgpu::CurrentSurfaceTexture::Timeout);
        }
        // An image that is no success is not handed over (nothing to present).
        assert!(matches!(worker.pause(), Paused::Idle(None)));
        assert!(worker.shared.0.lock().unwrap().ready.is_none());
        assert!(matches!(worker.take_or_request(), Ok(None)));
        assert!(matches!(
            worker.shared.0.lock().unwrap().command.take(),
            Some(Command::Acquire)
        ));
    }
}
