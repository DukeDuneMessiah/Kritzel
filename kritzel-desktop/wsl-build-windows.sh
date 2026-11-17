#!/usr/bin/env bash
# Build the Windows version of the desktop app from WSL and copy it to Windows.
#
# Requirements (once):
#   rustup target add x86_64-pc-windows-gnu
#   sudo apt install -y gcc-mingw-w64-x86-64
#
# Usage (from the repo):
#   kritzel-desktop/wsl-build-windows.sh                       # to C:\dev\Git\Krizel\distribution
#   kritzel-desktop/wsl-build-windows.sh /mnt/c/other/folder   # different target folder
#   KRITZEL_WIN_DIST=/mnt/c/... kritzel-desktop/wsl-build-windows.sh
#
# The current working state is built, including uncommitted changes.
# The release build takes about 15 minutes because of LTO. The .exe only needs Windows system DLLs.
set -euo pipefail
cd "$(dirname "$0")/.."

if ! command -v cargo >/dev/null && [[ -f "$HOME/.cargo/env" ]]; then
  # shellcheck disable=SC1091
  source "$HOME/.cargo/env"
fi

TARGET=x86_64-pc-windows-gnu
DEST="${1:-${KRITZEL_WIN_DIST:-/mnt/c/dev/Git/Krizel/distribution}}"

if ! command -v x86_64-w64-mingw32-gcc >/dev/null; then
  echo "Fehler: MinGW-Linker fehlt. Installieren mit: sudo apt install -y gcc-mingw-w64-x86-64" >&2
  exit 1
fi
if ! rustup target list --installed | grep -qx "$TARGET"; then
  echo "Rust-Ziel $TARGET fehlt, wird installiert …"
  rustup target add "$TARGET"
fi

echo "Baue kritzel-desktop für Windows ($(git rev-parse --short HEAD)$(git diff --quiet HEAD || echo ', mit lokalen Änderungen')) …"
start=$SECONDS
cargo build --release --target "$TARGET" -p kritzel-desktop

EXE="target/$TARGET/release/kritzel-desktop.exe"
mkdir -p "$DEST"
if ! cp "$EXE" "$DEST/"; then
  echo "Fehler: Kopieren nach $DEST fehlgeschlagen. Läuft kritzel-desktop.exe noch? Erst schliessen." >&2
  exit 1
fi

echo "Fertig in $(( (SECONDS - start) / 60 )) min: $(wslpath -w "$DEST")\\kritzel-desktop.exe"
