// Kritzel patch: nonblocking native surface handoff and timing instrumentation.
#![expect(clippy::missing_errors_doc)]
#![expect(clippy::undocumented_unsafe_blocks)]
#![expect(clippy::unwrap_used)] // TODO(emilk): avoid unwraps
#![expect(unsafe_code)]

use crate::SurfaceTiming;
use crate::{RenderState, SurfaceConfig, SurfaceErrorAction, WgpuConfiguration, renderer};
use crate::{RendererOptions, capture::CaptureState};
use core::num::NonZeroU32;
use egui::{Context, ViewportId, ViewportIdMap, ViewportIdSet};
use std::sync::Arc;
#[cfg(not(target_arch = "wasm32"))]
mod surface_worker;

/// Longest pause before an unchanged window is presented again where that can matter.
const EXPOSE_REFRESH: web_time::Duration = web_time::Duration::from_millis(250);

/// Kritzel patch: presents an image the present thread had acquired ahead, before the surface is reconfigured.
/// Dropping it instead makes the first acquire after the resize wait for the DX12 frame latency timeout (1 s, see
/// `SurfaceWorker::pause`). It shows the window as last drawn (`retained`) at the old size, so nothing flashes; only
/// without a matching retained image it is cleared to the background colour.
#[cfg(windows)]
fn present_parked(
    render_state: &RenderState,
    retained: &crate::retained::RetainedImage,
    frame: wgpu::SurfaceTexture,
    clear: [f32; 4],
) {
    let mut encoder = render_state
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("kritzel_parked"),
        });
    let copy = frame
        .texture
        .usage()
        .contains(wgpu::TextureUsages::COPY_DST)
        &&retained.texture().is_some_and(|image| {
            image.size() == frame.texture.size() && image.format() == frame.texture.format()
        });
    if copy {
        retained.copy_to(&mut encoder, &frame.texture);
    } else {
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("kritzel_parked"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: f64::from(clear[0]),
                        g: f64::from(clear[1]),
                        b: f64::from(clear[2]),
                        a: f64::from(clear[3]),
                    }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        }));
    }
    render_state.queue.submit([encoder.finish()]);
    render_state.queue.present(frame);
}

struct SurfaceState {
    // The worker comes first: Dropping it releases a parked image, which needs the surface to still exist.
    #[cfg(not(target_arch = "wasm32"))]
    worker: Option<surface_worker::SurfaceWorker>,
    surface: Arc<wgpu::Surface<'static>>,
    #[cfg(not(target_arch = "wasm32"))]
    worker_attempted: bool,
    /// A pass wanted an image and has not got one yet.
    unshown: bool,
    retained: crate::retained::RetainedImage,
    /// The late overlay drew on the image last presented, over what `retained` holds.
    overlay_shown: bool,
    last_present: Option<web_time::Instant>,
    alpha_mode: wgpu::CompositeAlphaMode,
    usage: wgpu::TextureUsages,
    width: u32,
    height: u32,
    resizing: bool,
    needs_reconfigure: bool,
    needs_recreate: bool,
}

/// Everything you need to paint egui with [`wgpu`] on [`winit`].
///
/// Alternatively you can use [`crate::Renderer`] directly.
///
/// NOTE: all egui viewports share the same painter.
pub struct Painter {
    context: Context,
    config: WgpuConfiguration,
    options: RendererOptions,
    support_transparent_backbuffer: bool,
    screen_capture_state: Option<CaptureState>,

    instance: wgpu::Instance,
    render_state: Option<RenderState>,

    // Per viewport/window:
    depth_texture_view: ViewportIdMap<wgpu::TextureView>,
    msaa_texture_view: ViewportIdMap<wgpu::TextureView>,
    surfaces: ViewportIdMap<SurfaceState>,
}

impl Painter {
    /// Manages [`wgpu`] state, including surface state, required to render egui.
    ///
    /// Only the [`wgpu::Instance`] is initialized here. Device selection and the initialization
    /// of render + surface state is deferred until the painter is given its first window target
    /// via [`set_window()`](Self::set_window). (Ensuring that a device that's compatible with the
    /// native window is chosen)
    ///
    /// Before calling [`paint_and_update_textures()`](Self::paint_and_update_textures) a
    /// [`wgpu::Surface`] must be initialized (and corresponding render state) by calling
    /// [`set_window()`](Self::set_window) once you have
    /// a [`winit::window::Window`] with a valid `.raw_window_handle()`
    /// associated.
    pub async fn new(
        context: Context,
        config: WgpuConfiguration,
        support_transparent_backbuffer: bool,
        options: RendererOptions,
    ) -> Self {
        let instance = config.wgpu_setup.new_instance().await;

        Self {
            context,
            config,
            options,
            support_transparent_backbuffer,
            screen_capture_state: None,

            instance,
            render_state: None,

            depth_texture_view: Default::default(),
            surfaces: Default::default(),
            msaa_texture_view: Default::default(),
        }
    }

    /// Get the [`RenderState`].
    ///
    /// Will return [`None`] if the render state has not been initialized yet.
    pub fn render_state(&self) -> Option<RenderState> {
        self.render_state.clone()
    }

    /// The surface configuration (present mode, frame latency) the surfaces are configured with.
    pub fn surface_config(&self) -> SurfaceConfig {
        self.config.surface
    }

    /// Change the surface configuration (present mode, frame latency) at runtime.
    ///
    /// All surfaces are reconfigured before the next paint.
    ///
    /// This is cheap to call every frame.
    pub fn set_surface_config(&mut self, surface_config: SurfaceConfig) {
        if self.config.surface == surface_config {
            return;
        }

        self.config.surface = surface_config;

        #[expect(clippy::iter_over_hash_type)]
        for surface in self.surfaces.values_mut() {
            surface.needs_reconfigure = true;
        }
    }

    fn configure_surface(
        surface_state: &SurfaceState,
        render_state: &RenderState,
        config: &SurfaceConfig,
    ) {
        profiling::function_scope!();

        let SurfaceConfig {
            present_mode,
            desired_maximum_frame_latency,
        } = *config;

        // Transaction presentation can hold a drawable during AppKit live resize. Keep the
        // configured low-latency path normally, but use three Metal drawables while resizing.
        #[cfg(all(target_os = "macos", feature = "macos-window-resize-jitter-fix"))]
        let desired_maximum_frame_latency = if surface_state.resizing {
            Some(desired_maximum_frame_latency.unwrap_or(2).max(2))
        } else {
            desired_maximum_frame_latency
        };

        let width = surface_state.width;
        let height = surface_state.height;

        // KRITZEL_PATCH: an explicitly chosen mode (e.g. Mailbox) that the surface does not support falls back to
        // AutoNoVsync, instead of `configure` aborting with a validation error.
        let present_mode = match present_mode {
            wgpu::PresentMode::AutoVsync | wgpu::PresentMode::AutoNoVsync => present_mode,
            explicit => {
                let supported = surface_state
                    .surface
                    .get_capabilities(&render_state.adapter)
                    .present_modes;
                if supported.contains(&explicit) {
                    explicit
                } else {
                    wgpu::PresentMode::AutoNoVsync
                }
            }
        };

        let mut surf_config = wgpu::SurfaceConfiguration {
            usage: surface_state.usage,
            format: render_state.target_format,
            present_mode,
            alpha_mode: surface_state.alpha_mode,
            view_formats: vec![render_state.target_format],
            ..surface_state
                .surface
                .get_default_config(&render_state.adapter, width, height)
                .expect("The surface isn't supported by this adapter")
        };

        if let Some(desired_maximum_frame_latency) = desired_maximum_frame_latency {
            surf_config.desired_maximum_frame_latency = desired_maximum_frame_latency;
        }

        surface_state
            .surface
            .configure(&render_state.device, &surf_config);
    }

    /// Drop the existing [`wgpu::Surface`] for `viewport_id` and create a fresh one for the
    /// given window via [`wgpu::Instance::create_surface`], then configure it.
    ///
    /// Used to recover from [`wgpu::CurrentSurfaceTexture::Lost`], where reconfiguring the
    /// existing surface object cannot recover.
    fn recreate_surface(
        &mut self,
        viewport_id: ViewportId,
        window: &Arc<winit::window::Window>,
    ) -> Result<(), crate::WgpuError> {
        profiling::function_scope!();

        let Some(old_state) = self.surfaces.remove(&viewport_id) else {
            return Ok(());
        };

        let surface = self.instance.create_surface(Arc::clone(window))?;
        self.install_surface(
            surface,
            viewport_id,
            old_state.width,
            old_state.height,
            old_state.resizing,
        );
        Ok(())
    }

    /// Updates (or clears) the [`winit::window::Window`] associated with the [`Painter`]
    ///
    /// This creates a [`wgpu::Surface`] for the given Window (as well as initializing render
    /// state if needed) that is used for egui rendering.
    ///
    /// This must be called before trying to render via
    /// [`paint_and_update_textures`](Self::paint_and_update_textures)
    ///
    /// # Portability
    ///
    /// _In particular it's important to note that on Android a it's only possible to create
    /// a window surface between `Resumed` and `Paused` lifecycle events, and Winit will panic on
    /// attempts to query the raw window handle while paused._
    ///
    /// On Android [`set_window`](Self::set_window) should be called with `Some(window)` for each
    /// `Resumed` event and `None` for each `Paused` event. Currently, on all other platforms
    /// [`set_window`](Self::set_window) may be called with `Some(window)` as soon as you have a
    /// valid [`winit::window::Window`].
    ///
    /// # Errors
    /// If the provided wgpu configuration does not match an available device.
    pub async fn set_window(
        &mut self,
        viewport_id: ViewportId,
        window: Option<Arc<winit::window::Window>>,
    ) -> Result<(), crate::WgpuError> {
        profiling::scope!("Painter::set_window"); // profile_function gives bad names for async functions

        if let Some(window) = window {
            let size = window.inner_size();
            if !self.surfaces.contains_key(&viewport_id) {
                let surface = self.instance.create_surface(window)?;
                self.add_surface(surface, viewport_id, size).await?;
            }
        } else {
            log::warn!("No window - clearing all surfaces");
            self.surfaces.clear();
        }
        Ok(())
    }

    /// Updates (or clears) the [`winit::window::Window`] associated with the [`Painter`] without taking ownership of the window.
    ///
    /// Like [`set_window`](Self::set_window) except:
    ///
    /// # Safety
    /// The user is responsible for ensuring that the window is alive for as long as it is set.
    pub async unsafe fn set_window_unsafe(
        &mut self,
        viewport_id: ViewportId,
        window: Option<&winit::window::Window>,
    ) -> Result<(), crate::WgpuError> {
        profiling::scope!("Painter::set_window_unsafe"); // profile_function gives bad names for async functions

        if let Some(window) = window {
            let size = window.inner_size();
            if !self.surfaces.contains_key(&viewport_id) {
                let surface = unsafe {
                    self.instance
                        .create_surface_unsafe(wgpu::SurfaceTargetUnsafe::from_window(&window)?)?
                };
                self.add_surface(surface, viewport_id, size).await?;
            }
        } else {
            log::warn!("No window - clearing all surfaces");
            self.surfaces.clear();
        }
        Ok(())
    }

    async fn add_surface(
        &mut self,
        surface: wgpu::Surface<'static>,
        viewport_id: ViewportId,
        size: winit::dpi::PhysicalSize<u32>,
    ) -> Result<(), crate::WgpuError> {
        if self.render_state.is_none() {
            let render_state =
                RenderState::create(&self.config, &self.instance, Some(&surface), self.options)
                    .await?;
            self.render_state = Some(render_state);
        }
        self.install_surface(surface, viewport_id, size.width, size.height, false);
        Ok(())
    }

    /// Inserts a freshly created surface into [`Self::surfaces`] and configures it.
    ///
    /// Render state must already be initialised before calling this.
    // NOTE: The same assumption is already required by `resize_and_generate_depth_texture_view_and_msaa_view`.
    fn install_surface(
        &mut self,
        surface: wgpu::Surface<'static>,
        viewport_id: ViewportId,
        width: u32,
        height: u32,
        resizing: bool,
    ) {
        let (alpha_mode, usage) = {
            // Panic: We use the same failure mode as `resize_and_generate_depth_texture_view_and_msaa_view`
            let render_state = self
                .render_state
                .as_ref()
                .expect("install_surface called before render_state initialization");
            let caps = surface.get_capabilities(&render_state.adapter);
            let alpha_mode = if self.support_transparent_backbuffer {
                let supported_alpha_modes = &caps.alpha_modes;
                // Prefer pre multiplied over post multiplied!
                if supported_alpha_modes.contains(&wgpu::CompositeAlphaMode::PreMultiplied) {
                    wgpu::CompositeAlphaMode::PreMultiplied
                } else if supported_alpha_modes.contains(&wgpu::CompositeAlphaMode::PostMultiplied)
                {
                    wgpu::CompositeAlphaMode::PostMultiplied
                } else {
                    log::warn!(
                        "Transparent window was requested, but the active wgpu surface does not support a `CompositeAlphaMode` with transparency."
                    );
                    wgpu::CompositeAlphaMode::Auto
                }
            } else {
                wgpu::CompositeAlphaMode::Auto
            };
            let mut usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
            let copy = wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST;
            if self.config.native_surface.worker
                && self.config.native_surface.set_overlay_waker.is_some()
                && viewport_id == ViewportId::ROOT
                && caps.usages.contains(copy)
            {
                usage |= copy;
            }
            if self.config.native_surface.retained
                && viewport_id == ViewportId::ROOT
                && caps.usages.contains(wgpu::TextureUsages::COPY_DST)
            {
                usage |= wgpu::TextureUsages::COPY_DST;
            }
            (alpha_mode, usage)
        };
        self.surfaces.insert(
            viewport_id,
            SurfaceState {
                surface: Arc::new(surface),
                unshown: false,
                retained: Default::default(),
                overlay_shown: false,
                last_present: None,
                #[cfg(not(target_arch = "wasm32"))]
                worker: None,
                #[cfg(not(target_arch = "wasm32"))]
                worker_attempted: false,
                width,
                height,
                alpha_mode,
                usage,
                resizing,
                needs_reconfigure: false,
                needs_recreate: false,
            },
        );
        let Some(width) = NonZeroU32::new(width) else {
            log::debug!("The window width was zero; skipping generate textures");
            return;
        };
        let Some(height) = NonZeroU32::new(height) else {
            log::debug!("The window height was zero; skipping generate textures");
            return;
        };
        self.resize_and_generate_depth_texture_view_and_msaa_view(viewport_id, width, height);
    }

    /// Returns the maximum texture dimension supported if known
    ///
    /// This API will only return a known dimension after `set_window()` has been called
    /// at least once, since the underlying device and render state are initialized lazily
    /// once we have a window (that may determine the choice of adapter/device).
    pub fn max_texture_side(&self) -> Option<usize> {
        self.render_state
            .as_ref()
            .map(|rs| rs.device.limits().max_texture_dimension_2d as usize)
    }

    fn resize_and_generate_depth_texture_view_and_msaa_view(
        &mut self,
        viewport_id: ViewportId,
        width_in_pixels: NonZeroU32,
        height_in_pixels: NonZeroU32,
    ) {
        profiling::function_scope!();

        let width = width_in_pixels.get();
        let height = height_in_pixels.get();

        let render_state = self.render_state.as_ref().unwrap();
        let surface_state = self.surfaces.get_mut(&viewport_id).unwrap();

        surface_state.width = width;
        surface_state.height = height;

        #[cfg(not(target_arch = "wasm32"))]
        let configure_now = surface_state.worker.is_none();
        #[cfg(target_arch = "wasm32")]
        let configure_now = true;
        if configure_now {
            Self::configure_surface(surface_state, render_state, &self.config.surface);
        } else {
            surface_state.needs_reconfigure = true;
        }

        if let Some(depth_format) = self.options.depth_stencil_format {
            self.depth_texture_view.insert(
                viewport_id,
                render_state
                    .device
                    .create_texture(&wgpu::TextureDescriptor {
                        label: Some("egui_depth_texture"),
                        size: wgpu::Extent3d {
                            width,
                            height,
                            depth_or_array_layers: 1,
                        },
                        mip_level_count: 1,
                        sample_count: self.options.msaa_samples.max(1),
                        dimension: wgpu::TextureDimension::D2,
                        format: depth_format,
                        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                            | wgpu::TextureUsages::TEXTURE_BINDING,
                        view_formats: &[depth_format],
                    })
                    .create_view(&wgpu::TextureViewDescriptor::default()),
            );
        }

        if let Some(render_state) = (self.options.msaa_samples > 1)
            .then_some(self.render_state.as_ref())
            .flatten()
        {
            let texture_format = render_state.target_format;
            self.msaa_texture_view.insert(
                viewport_id,
                render_state
                    .device
                    .create_texture(&wgpu::TextureDescriptor {
                        label: Some("egui_msaa_texture"),
                        size: wgpu::Extent3d {
                            width,
                            height,
                            depth_or_array_layers: 1,
                        },
                        mip_level_count: 1,
                        sample_count: self.options.msaa_samples.max(1),
                        dimension: wgpu::TextureDimension::D2,
                        format: texture_format,
                        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                        view_formats: &[texture_format],
                    })
                    .create_view(&wgpu::TextureViewDescriptor::default()),
            );
        }
    }

    /// Handles changes of the resizing state.
    ///
    /// Should be called prior to the first [`Painter::on_window_resized`] call and after the last in
    /// the chain. Used to apply platform-specific logic, e.g. OSX Metal window resize jitter fix.
    pub fn on_window_resize_state_change(&mut self, viewport_id: ViewportId, resizing: bool) {
        profiling::function_scope!();

        let Some(state) = self.surfaces.get_mut(&viewport_id) else {
            return;
        };
        if state.resizing == resizing {
            if resizing {
                log::debug!(
                    "Painter::on_window_resize_state_change() redundant call while resizing"
                );
            } else {
                log::debug!(
                    "Painter::on_window_resize_state_change() redundant call after resizing"
                );
            }
            return;
        }

        // Set before reconfiguring so macOS live resize uses the temporary latency bump above.
        state.resizing = resizing;

        // Resizing is a bit tricky on macOS.
        // It requires enabling ["present_with_transaction"](https://developer.apple.com/documentation/quartzcore/cametallayer/presentswithtransaction)
        // flag to avoid jittering during the resize. Even though resize jittering on macOS
        // is common across rendering backends, the solution for wgpu/metal is known.
        //
        // See https://github.com/emilk/egui/issues/903
        #[cfg(all(target_os = "macos", feature = "macos-window-resize-jitter-fix"))]
        {
            // SAFETY: `as_hal::<Metal>()` returns `None` unless this surface is backed by wgpu's
            // Metal backend.
            unsafe {
                if let (Some(render_state), Some(hal_surface)) = (
                    self.render_state.as_ref(),
                    state.surface.as_hal::<wgpu::hal::api::Metal>(),
                ) {
                    hal_surface
                        .render_layer()
                        .lock()
                        .setPresentsWithTransaction(resizing);

                    Self::configure_surface(state, render_state, &self.config.surface);
                }
            }
        }
    }

    pub fn on_window_resized(
        &mut self,
        viewport_id: ViewportId,
        width_in_pixels: NonZeroU32,
        height_in_pixels: NonZeroU32,
    ) {
        profiling::function_scope!();

        if self.surfaces.contains_key(&viewport_id) {
            self.resize_and_generate_depth_texture_view_and_msaa_view(
                viewport_id,
                width_in_pixels,
                height_in_pixels,
            );
        } else {
            log::warn!(
                "Ignoring window resize notification with no surface created via Painter::set_window()"
            );
        }
    }

    /// Returns two things:
    ///
    /// The approximate number of seconds spent on vsync-waiting (if any),
    /// and the captures captured screenshot if it was requested.
    ///
    /// If `capture_data` isn't empty, a screenshot will be captured.
    #[expect(clippy::too_many_arguments)]
    pub fn paint_and_update_textures(
        &mut self,
        viewport_id: ViewportId,
        pixels_per_point: f32,
        clear_color: [f32; 4],
        clipped_primitives: &[epaint::ClippedPrimitive],
        textures_delta: &mut epaint::textures::TexturesDelta,
        capture_data: Vec<egui::ScreenshotCallback>,
        window: &Arc<winit::window::Window>,
    ) -> f32 {
        profiling::function_scope!();

        /// Guard to ensure that commands are always submitted to the renderer queue
        /// so that calls to [`write_buffer()`](https://docs.rs/wgpu/latest/wgpu/struct.Queue.html#method.write_buffer)
        /// are completed even if we take a codepath which doesn't submit commands and avoids
        /// internal buffers growing indefinitely.
        ///
        /// This may happen, for example, if no output frame is resolved.
        /// See <https://github.com/emilk/egui/pull/7928> for full context.
        struct RendererQueueGuard<'q> {
            queue: &'q wgpu::Queue,
            commands_submitted: bool,
        }

        impl Drop for RendererQueueGuard<'_> {
            fn drop(&mut self) {
                // Only submit an empty command buffer array if no commands were
                // explicitly submitted.
                if !self.commands_submitted {
                    self.queue.submit([]);
                }
            }
        }

        let capture = !capture_data.is_empty();
        let mut vsync_sec = 0.0;

        // If the previous frame produced `CurrentSurfaceTexture::Lost`, the action match
        // below set `needs_recreate`. Recreate the surface now, before re-borrowing
        // `self.render_state` / `self.surfaces` for the rest of the paint.
        if self
            .surfaces
            .get(&viewport_id)
            .is_some_and(|s| s.needs_recreate)
            && let Err(err) = self.recreate_surface(viewport_id, window)
        {
            log::error!("Failed to recreate surface for {viewport_id:?}: {err}");
            return vsync_sec;
        }

        let Some(render_state) = self.render_state.as_mut() else {
            return vsync_sec;
        };

        let mut render_queue_guard = RendererQueueGuard {
            queue: &render_state.queue,
            commands_submitted: true,
        };

        let Some(surface_state) = self.surfaces.get_mut(&viewport_id) else {
            return vsync_sec;
        };

        // Upload all resources for the GPU.
        let screen_descriptor = renderer::ScreenDescriptor {
            size_in_pixels: [surface_state.width, surface_state.height],
            pixels_per_point,
        };

        #[cfg(not(target_arch = "wasm32"))]
        if self.config.native_surface.worker
            && viewport_id == ViewportId::ROOT
            && !surface_state.worker_attempted
        {
            surface_state.worker_attempted = true;
            match surface_worker::SurfaceWorker::start(
                Arc::clone(&surface_state.surface),
                render_state.queue.clone(),
                self.context.clone(),
                viewport_id,
                self.config.native_surface.clone(),
                Arc::downgrade(window),
                crate::retained::replay_possible(
                    surface_state.usage,
                    self.config.native_surface.set_overlay_waker.is_some(),
                ),
            ) {
                Ok(worker) => surface_state.worker = Some(worker),
                Err(error) => log::warn!("Could not start surface worker: {error}"),
            }
        }

        #[cfg(not(target_arch = "wasm32"))]
        let may_configure = !surface_state.needs_reconfigure
            || match surface_state
                .worker
                .as_ref()
                .map(surface_worker::SurfaceWorker::pause)
            {
                None => true,
                Some(surface_worker::Paused::Busy) => false,
                Some(surface_worker::Paused::Idle(parked)) => {
                    if let Some(frame) = parked {
                        // On Windows/DX12 dropping a parked image triggers a 1 s frame-latency
                        // timeout; on Vulkan/Wayland/Metal dropping it is instant, whereas
                        // presenting a stale/cleared image right before resize flashes black.
                        #[cfg(windows)]
                        present_parked(render_state, &surface_state.retained, frame, clear_color);
                        #[cfg(not(windows))]
                        drop(frame);
                    }
                    true
                }
            };
        #[cfg(target_arch = "wasm32")]
        let may_configure = true;
        #[cfg(not(target_arch = "wasm32"))]
        let mut reconfigured_direct = false;
        if surface_state.needs_reconfigure && may_configure {
            Self::configure_surface(surface_state, render_state, &self.config.surface);
            surface_state.needs_reconfigure = false;
            crate::retained::invalidate(None);
            // On non-Windows (Wayland/KWin) the compositor expects a buffer at the new size
            // in this very pass after configure; acquire and present synchronously while the
            // worker stays paused so live resizing never skips a frame or flashes black.
            #[cfg(all(not(target_arch = "wasm32"), not(windows)))]
            {
                reconfigured_direct = true;
            }
        }
        if !textures_delta.set.is_empty() {
            crate::retained::invalidate(None);
        }
        #[cfg(not(target_arch = "wasm32"))]
        let overlay = (viewport_id == ViewportId::ROOT)
            .then_some(&self.config.native_surface.take_overlay)
            .and_then(Option::as_ref)
            .and_then(|capture| capture());
        #[cfg(not(target_arch = "wasm32"))]
        let overlay_now = overlay.is_some();
        #[cfg(target_arch = "wasm32")]
        let overlay_now = false;
        let retained_change = (self.config.native_surface.retained
            && viewport_id == ViewportId::ROOT
            && !capture
            && self.options.msaa_samples <= 1
            && self.options.depth_stencil_format.is_none()
            && surface_state.usage.contains(wgpu::TextureUsages::COPY_DST)
            && surface_state.width > 0
            && surface_state.height > 0)
            .then(|| {
                surface_state.retained.change(
                    clipped_primitives,
                    &screen_descriptor,
                    render_state.target_format,
                    clear_color,
                )
            });
        #[cfg(not(target_arch = "wasm32"))]
        let forced_reconfigure = reconfigured_direct;
        #[cfg(target_arch = "wasm32")]
        let forced_reconfigure = false;
        // Reconfiguring, new textures and captures always need an image. So does an earlier pass that got none.
        surface_state.unshown |= viewport_id != ViewportId::ROOT
            || capture
            || !textures_delta.set.is_empty()
            || surface_state.needs_reconfigure
            || forced_reconfigure
            || self
                .config
                .native_surface
                .wants_image
                .as_ref()
                .is_none_or(|wants| wants());
        // The same picture needs no new image, since the compositor keeps the last one. Without a compositor an
        // exposed window can depend on another present, so outside Windows one follows after a pause.
        if retained_change == Some(crate::retained::Change::Nothing)
            && !overlay_now
            && !surface_state.overlay_shown
        {
            let since = surface_state
                .last_present
                .map_or(EXPOSE_REFRESH, |last| last.elapsed());
            if cfg!(windows) {
                surface_state.unshown = false;
            } else if since < EXPOSE_REFRESH {
                surface_state.unshown = false;
                self.context
                    .request_repaint_after_for(EXPOSE_REFRESH - since, viewport_id);
            }
        }
        let output_frame = if !may_configure || !surface_state.unshown {
            None
        } else {
            #[cfg(not(target_arch = "wasm32"))]
            let worker_frame = if reconfigured_direct {
                None
            } else {
                surface_state
                    .worker
                    .as_ref()
                    .map(|worker| worker.take_or_request())
            };
            #[cfg(target_arch = "wasm32")]
            let worker_frame: Option<Result<Option<wgpu::CurrentSurfaceTexture>, ()>> = None;
            match worker_frame {
                Some(Ok(frame)) => frame,
                _ => {
                    #[cfg(not(target_arch = "wasm32"))]
                    if !reconfigured_direct {
                        surface_state.worker = None;
                        // The worker may have taken a finished image down with it.
                        crate::retained::invalidate(None);
                    }
                    #[cfg(target_arch = "wasm32")]
                    crate::retained::invalidate(None);
                    let start = web_time::Instant::now();
                    let frame = surface_state.surface.get_current_texture();
                    let seconds = start.elapsed().as_secs_f32();
                    vsync_sec += seconds;
                    if let Some(timing) = &self.config.native_surface.timing {
                        timing(SurfaceTiming::Acquire(seconds * 1000.));
                    }
                    Some(frame)
                }
            }
        };

        // While no image is ready, apply deltas even when skipping the draw. Future
        // frames can reference texture IDs allocated by this egui pass.
        let output_frame = match output_frame {
            Some(wgpu::CurrentSurfaceTexture::Success(frame)) => Some(frame),
            Some(wgpu::CurrentSurfaceTexture::Suboptimal(frame)) => {
                surface_state.needs_reconfigure = true;
                Some(frame)
            }
            Some(other) => {
                match (*self.config.on_surface_status)(&other) {
                    SurfaceErrorAction::Reconfigure => {
                        surface_state.needs_reconfigure = true;
                        self.context.request_repaint_of(viewport_id);
                    }
                    SurfaceErrorAction::RecreateSurface => {
                        surface_state.needs_recreate = true;
                        self.context.request_repaint_of(viewport_id);
                    }
                    SurfaceErrorAction::SkipFrame => {}
                }
                None
            }
            None => None,
        };
        if output_frame.is_some() {
            surface_state.unshown = false;
        }
        // A surface image of another size or format cannot take the copy. It gets a full frame of its own.
        let retained_change = retained_change.filter(|_| {
            output_frame
                .as_ref()
                .is_some_and(|frame: &wgpu::SurfaceTexture| {
                    frame.texture.format() == render_state.target_format
                        && frame
                            .texture
                            .usage()
                            .contains(wgpu::TextureUsages::COPY_DST)
                        && frame.texture.width() == surface_state.width
                        && frame.texture.height() == surface_state.height
                })
        });

        let mut encoder;
        let user_cmd_bufs = {
            let mut renderer = render_state.renderer.write();
            render_queue_guard.commands_submitted = textures_delta.set.is_empty();
            #[expect(clippy::iter_over_hash_type)]
            for (id, image_deltas) in textures_delta.set.drain() {
                for image_delta in image_deltas {
                    renderer.update_texture(
                        &render_state.device,
                        &render_state.queue,
                        id,
                        &image_delta,
                    );
                }
            }
            if output_frame.is_none() && !capture {
                for id in textures_delta.free.drain() {
                    renderer.free_texture(&id);
                }
                return vsync_sec;
            }
            // Prepare drawing as late as possible, after the image is available.
            encoder = render_state
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("encoder"),
                });
            render_queue_guard.commands_submitted = false;
            if let Some(change) = retained_change {
                surface_state.retained.draw(
                    &render_state.device,
                    &render_state.queue,
                    &mut renderer,
                    &mut encoder,
                    clipped_primitives,
                    change,
                    &screen_descriptor,
                    render_state.target_format,
                    clear_color,
                )
            } else {
                renderer.update_buffers(
                    &render_state.device,
                    &render_state.queue,
                    &mut encoder,
                    clipped_primitives,
                    &screen_descriptor,
                )
            }
        };

        let mut capture_buffer = None;
        if retained_change.is_some() {
            if let Some(frame) = &output_frame {
                surface_state.retained.copy_to(&mut encoder, &frame.texture);
            }
        } else {
            let renderer = render_state.renderer.read();

            let target_texture = if capture {
                // The frame we would have presented decides the capture, when there is one.
                // Without it we have only the surface we configured, which is the same thing
                // as long as no resize is in flight.
                let (size, format) = match &output_frame {
                    Some(output_frame) => {
                        (output_frame.texture.size(), output_frame.texture.format())
                    }
                    None => (
                        wgpu::Extent3d {
                            width: surface_state.width,
                            height: surface_state.height,
                            depth_or_array_layers: 1,
                        },
                        render_state.target_format,
                    ),
                };
                if size.width == 0 || size.height == 0 {
                    log::warn!("Cannot capture a screenshot of a zero-sized surface");
                    return vsync_sec;
                }

                let capture_state = self
                    .screen_capture_state
                    .get_or_insert_with(|| CaptureState::new(&render_state.device, size, format));
                capture_state.update(&render_state.device, size);

                &capture_state.texture
            } else if let Some(output_frame) = &output_frame {
                &output_frame.texture
            } else {
                // Unreachable: without a frame to present to, and with nothing to capture,
                // we returned above.
                return vsync_sec;
            };
            let target_view = target_texture.create_view(&wgpu::TextureViewDescriptor::default());

            let (view, resolve_target) = (self.options.msaa_samples > 1)
                .then_some(self.msaa_texture_view.get(&viewport_id))
                .flatten()
                .map_or((&target_view, None), |texture_view| {
                    (texture_view, Some(&target_view))
                });

            let render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("egui_render"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    resolve_target,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: clear_color[0] as f64,
                            g: clear_color[1] as f64,
                            b: clear_color[2] as f64,
                            a: clear_color[3] as f64,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: self.depth_texture_view.get(&viewport_id).map(|view| {
                    wgpu::RenderPassDepthStencilAttachment {
                        view,
                        depth_ops: self
                            .options
                            .depth_stencil_format
                            .is_some_and(|depth_stencil_format| {
                                depth_stencil_format.has_depth_aspect()
                            })
                            .then_some(wgpu::Operations {
                                load: wgpu::LoadOp::Clear(1.0),
                                // It is very unlikely that the depth buffer is needed after egui finished rendering
                                // so no need to store it. (this can improve performance on tiling GPUs like mobile chips or Apple Silicon)
                                store: wgpu::StoreOp::Discard,
                            }),
                        stencil_ops: self
                            .options
                            .depth_stencil_format
                            .is_some_and(|depth_stencil_format| {
                                depth_stencil_format.has_stencil_aspect()
                            })
                            .then_some(wgpu::Operations {
                                load: wgpu::LoadOp::Clear(0),
                                store: wgpu::StoreOp::Discard,
                            }),
                    }
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });

            // Forgetting the pass' lifetime means that we are no longer compile-time protected from
            // runtime errors caused by accessing the parent encoder before the render pass is dropped.
            // Since we don't pass it on to the renderer, we should be perfectly safe against this mistake here!
            renderer.render(
                &mut render_pass.forget_lifetime(),
                clipped_primitives,
                &screen_descriptor,
            );

            if capture && let Some(capture_state) = &mut self.screen_capture_state {
                capture_buffer = Some(capture_state.copy_textures(
                    &render_state.device,
                    output_frame.as_ref(),
                    &mut encoder,
                ));
            }
        }

        let encoded = {
            profiling::scope!("CommandEncoder::finish");
            encoder.finish()
        };

        // Submit the commands: both the main buffer and user-defined ones.
        {
            profiling::scope!("Queue::submit");
            // wgpu doesn't document where vsync can happen. Maybe here?
            let start = web_time::Instant::now();
            render_state
                .queue
                .submit(core::iter::chain(user_cmd_bufs, [encoded]));
            let seconds = start.elapsed().as_secs_f32();
            vsync_sec += seconds;
            if let Some(timing) = &self.config.native_surface.timing {
                timing(SurfaceTiming::Submit(seconds * 1000.));
            }
        };

        // Ensure that the queue guard does not do unnecessary work when dropped
        render_queue_guard.commands_submitted = true;

        // Free textures marked for destruction **after** queue submit since they might still be used in the current frame.
        // Calling `wgpu::Texture::destroy` on a texture that is still in use would invalidate the command buffer(s) it is used in.
        // However, once we called `wgpu::Queue::submit`, it is up for wgpu to determine how long the underlying gpu resource has to live.
        {
            let mut renderer = render_state.renderer.write();
            #[expect(clippy::iter_over_hash_type)] // Order doesn't matter here
            for id in textures_delta.free.drain() {
                renderer.free_texture(&id);
            }
        }

        if let Some(capture_buffer) = capture_buffer
            && let Some(screen_capture_state) = &mut self.screen_capture_state
        {
            screen_capture_state.read_screen_rgba(capture_buffer, capture_data);
        }

        if let Some(output_frame) = output_frame {
            if self
                .config
                .native_surface
                .paced_by_compositor
                .as_ref()
                .is_none_or(|paced| paced())
            {
                window.pre_present_notify();
            }
            surface_state.overlay_shown = overlay_now;
            surface_state.last_present = Some(web_time::Instant::now());

            #[cfg(not(target_arch = "wasm32"))]
            if !reconfigured_direct
                && let Some(worker) = &surface_state.worker
            {
                // The UI can update this texture only after taking a surface image from the
                // worker. That excludes replay until the next UI image is submitted.
                let base = if cfg!(target_os = "linux")
                    && overlay.is_some()
                    && retained_change.is_some()
                    && crate::retained::replay_possible(
                        surface_state.usage,
                        self.config.native_surface.set_overlay_waker.is_some(),
                    ) {
                    surface_state.retained.texture().cloned()
                } else {
                    None
                };
                worker.present(output_frame, overlay, base);
                return vsync_sec;
            }
            #[cfg(not(target_arch = "wasm32"))]
            if let Some(mut overlay) = overlay {
                overlay.initial(&output_frame.texture, false, None);
            }

            profiling::scope!("present");
            #[cfg(not(target_arch = "wasm32"))]
            if viewport_id == ViewportId::ROOT
                && let Some(before_present) = &self.config.native_surface.before_present
            {
                before_present();
            }
            // wgpu doesn't document where vsync can happen. Maybe here?
            let start = web_time::Instant::now();
            render_state.queue.present(output_frame);
            let seconds = start.elapsed().as_secs_f32();
            vsync_sec += seconds;
            if let Some(timing) = &self.config.native_surface.timing {
                timing(SurfaceTiming::Present(seconds * 1000.));
            }
        }

        vsync_sec
    }

    pub fn gc_viewports(&mut self, active_viewports: &ViewportIdSet) {
        self.surfaces.retain(|id, _| active_viewports.contains(id));
        self.depth_texture_view
            .retain(|id, _| active_viewports.contains(id));
        self.msaa_texture_view
            .retain(|id, _| active_viewports.contains(id));
    }

    #[expect(clippy::needless_pass_by_ref_mut, clippy::unused_self)]
    pub fn destroy(&mut self) {
        // TODO(emilk): something here?
    }
}
