#!/usr/bin/env bash
# Start the desktop app under WSL2 (WSLg): via X11 instead of Wayland.
#
# Why: under WSLg + Wayland the connection to the window system breaks as soon as you click
# "Maximize" in the title bar ("Io error: Broken pipe", "WinitEventLoop(ExitFailure(1))"). Via X11 this does not happen.
# Drawback: WSLg then draws a light Windows frame, even when the app is dark (appearance only).
# Only affects WSL; on Windows and on real Linux, start the app normally.
#
# Usage (from the repo):
#   kritzel-desktop/wsl-start.sh                  # library
#   kritzel-desktop/wsl-start.sh heft.kritzel     # open a notebook
#   kritzel-desktop/wsl-start.sh --release …      # optimized build (first build takes about 12 minutes)
# Log: target/kritzel-wsl.log
set -euo pipefail
cd "$(dirname "$0")/.."

# Find Rust from rustup even in shells without a loaded environment (e.g. started from tools).
if ! command -v cargo >/dev/null && [[ -f "$HOME/.cargo/env" ]]; then
  # shellcheck disable=SC1091
  source "$HOME/.cargo/env"
fi

profile=()
if [[ "${1:-}" == "--release" ]]; then
  profile=(--release)
  shift
fi

if [[ -z "${WSL_DISTRO_NAME:-}" ]]; then
  echo "Hinweis: Das ist kein WSL. Die App direkt starten: cargo run -p kritzel-desktop" >&2
fi

cargo build "${profile[@]}" -p kritzel-desktop
bin=target/debug/kritzel-desktop
[[ ${#profile[@]} -gt 0 ]] && bin=target/release/kritzel-desktop

# Without WAYLAND_DISPLAY, winit chooses X11 (WSLg provides DISPLAY).
echo "Start über X11, Protokoll: target/kritzel-wsl.log"
WAYLAND_DISPLAY= RUST_BACKTRACE=1 "$bin" "$@" >target/kritzel-wsl.log 2>&1
