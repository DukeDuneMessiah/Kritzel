# Local changes to octotablet 0.1.0 (MIT)

Source: https://github.com/Fuzzyzilla/octotablet. The existing license is kept.

- Before this pass: maximum Wayland tablet manager version 1, public evdev key codes.
- 2026-11-05: `Builder::build_wayland_raw` for construction directly in the reader thread, without claiming
  `Manager: Send`. The host must stop and join the thread before the surface/display is destroyed.
- `Manager::wait_timeout`: fd-driven waiting with libwayland prepare/read/cancel coordination,
  WouldBlock/disconnect handling and a finite shutdown interval. The timeout is not a sample period.
- Surface matching in the tool dispatch: events for other windows on the same connection are not treated as
  input for this canvas.

Kritzel uses these changes on Linux/Wayland. Windows still uses the separate WM_POINTER adapter.
The historical RTS async backend code is not presented as an optimized sync path.
Wayland compilation verified; a real compositor/tablet/shutdown test is still pending.
