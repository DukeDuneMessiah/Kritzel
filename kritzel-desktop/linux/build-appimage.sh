#!/bin/sh
# Builds Kritzel-x86_64.AppImage from an already built release binary: the native build (no sandbox), so the pen path is
# the same as in the AUR package once the udev rule is installed (an AppImage cannot install it).
#   kritzel-desktop/linux/build-appimage.sh [binary] [output file]
# Needs `appimagetool` in PATH, or APPIMAGETOOL=<path>. Without it only the AppDir is staged (AppDir in $TMPDIR/kritzel-appdir).
# The window system libraries (Wayland, X11, Vulkan) are loaded at run time from the host, not bundled.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../.." && pwd)
id=io.github.DukeDuneMessiah.Kritzel
bin="${1:-$repo/target/release/kritzel-desktop}"
out="${2:-$repo/release/Kritzel-x86_64.AppImage}"
[ -x "$bin" ] || { echo "Programm fehlt: $bin (zuerst: cargo build --release -p kritzel-desktop)" >&2; exit 1; }
app="${TMPDIR:-/tmp}/kritzel-appdir"
rm -rf "$app"
mkdir -p "$app/usr/bin" "$app/usr/share/metainfo" "$app/usr/share/icons/hicolor/256x256/apps"
cp "$bin" "$app/usr/bin/kritzel-desktop"
sed 's|@BIN@|kritzel-desktop|g' "$here/$id.desktop" > "$app/$id.desktop"
cp "$here/$id.metainfo.xml" "$app/usr/share/metainfo/$id.appdata.xml"
cp "$repo/kritzel-desktop/assets/icon.png" "$app/$id.png"
cp "$repo/kritzel-desktop/assets/icon.png" "$app/usr/share/icons/hicolor/256x256/apps/$id.png"
ln -s "$id.png" "$app/.DirIcon"
ln -s usr/bin/kritzel-desktop "$app/AppRun"
tool="${APPIMAGETOOL:-$(command -v appimagetool || true)}"
if [ -z "$tool" ]; then
    echo "AppDir bereit: $app (appimagetool fehlt, kein AppImage gebaut)"
    exit 0
fi
mkdir -p "$(dirname "$out")"
ARCH=x86_64 "$tool" --appimage-extract-and-run "$app" "$out" 2>/dev/null || ARCH=x86_64 "$tool" "$app" "$out"
echo "AppImage: $out"
