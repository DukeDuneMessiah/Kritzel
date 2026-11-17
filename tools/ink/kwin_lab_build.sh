#!/usr/bin/env bash
# Builds the patched KWin 6.8.2 (tearing in a normal window via window rule, workaround for the i915 bug) into a
# separate folder. Nothing on the system is changed. Sources: target/kwin-lab/source, patch:
# docs/stift-latenz/kwin-6.8.2-window-tearing.patch. Result: target/kwin-lab/prefix.
#
# Needs once: sudo pacman -S --needed cmake extra-cmake-modules ninja kdoctools plasma-wayland-protocols \
#   wayland-protocols vulkan-headers
set -euo pipefail
cd "$(dirname "$0")/../.."
SRC="$PWD/target/kwin-lab/source"
BUILD="$PWD/target/kwin-lab/build"
PREFIX="$PWD/target/kwin-lab/prefix"
[ -d "$SRC/.git" ] || { echo "Fehlt: $SRC (KWin v6.8.2, Commit f130ab33)"; exit 1; }
for tool in cmake ninja; do
  command -v "$tool" >/dev/null || { echo "Fehlt: $tool (siehe Kopf dieses Skripts)"; exit 1; }
done
grep -q "forcedTearingItem" "$SRC/src/compositor.cpp" \
  || git -C "$SRC" apply "$PWD/docs/stift-latenz/kwin-6.8.2-window-tearing.patch"

cmake -S "$SRC" -B "$BUILD" -G Ninja \
  -DCMAKE_BUILD_TYPE=RelWithDebInfo \
  -DCMAKE_INSTALL_PREFIX="$PREFIX" \
  -DCMAKE_INSTALL_RPATH="$PREFIX/lib" \
  -DCMAKE_INSTALL_LIBDIR=lib \
  -DBUILD_TESTING=OFF
ninja -C "$BUILD"
ninja -C "$BUILD" install >/dev/null
echo "Gebaut: $PREFIX/bin/kwin_wayland"
"$PREFIX/bin/kwin_wayland" --version
