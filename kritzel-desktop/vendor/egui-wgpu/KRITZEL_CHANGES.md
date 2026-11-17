# Kritzel changes to egui-wgpu 0.37.0

Source is the locked crates.io distribution. Its VCS metadata names upstream revision
`7c0b40402271e8d40cda69f87cf3c2617c2e4382`. The egui MIT and Apache license texts are included.

- `lib.rs` adds opt-in native surface options, call timing and a late overlay callback.
- `winit.rs` polls the primary surface slot and prepares draw buffers only when an image is ready.
  Texture deltas are processed on skipped draws. Window notifications, encoding and submission
  remain on the window thread. Surface reconfiguration waits for the worker to become idle.
- `winit/surface_worker.rs` owns acquire and present calls and permits one outstanding operation.
  The worker holds a strong surface reference only while calling the graphics API. Shutdown does
  not join on the window thread because native Present can depend on that message pump.
  The worker can submit a late overlay after the UI command buffer and before Present.
  Supported surfaces can also present an ink-only update from an idle acquired image.
  A pending UI redraw reserves the next image.
  The Linux ink-only experiment uses the retained UI image as its base when available.
  The worker can only replay while it owns a parked image, so the UI cannot update the base concurrently.
- `before_present` runs on the presenting thread right before each present. Wayland needs that for `wp_presentation`,
  whose feedback belongs to the next commit.
- `preferred_framebuffer_format` prefers BGRA on Linux, the only 8-bit format Intel can flip asynchronously.
- `paced_by_compositor` can skip `pre_present_notify`. On Wayland that call makes winit hold `RedrawRequested` back
  until the frame callback, so every pass would start just after the compositor's deadline.
- `present_delay` lets the host hold an image back on the presenting thread: before a newly acquired image is handed
  to the UI and before the late ink is drawn. Kritzel uses it on Wayland with variable refresh rate (VRR), so the
  compositor gets the image right when the panel may switch again. Without the callback nothing changes.

All other modules come from the distribution. Upstream defaults keep the synchronous behavior.
