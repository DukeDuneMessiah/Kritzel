#!/bin/sh
# Installs Kritzel for the current user as an app with its icon: start menu, task bar (under Wayland the compositor
# finds the icon through the app ID `ch.kritzel.desktop`) and the action "Bildschirmausschnitt in Kritzel", which can
# be put on a key or a pen button in the desktop settings.
#   kritzel-desktop/linux/install-desktop-entry.sh [path to the kritzel-desktop program]
# Remove again: kritzel-desktop/linux/install-desktop-entry.sh --remove
set -eu
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../.." && pwd)
data="${XDG_DATA_HOME:-$HOME/.local/share}"
entry="$data/applications/ch.kritzel.desktop.desktop"
svg="$data/icons/hicolor/scalable/apps/ch.kritzel.desktop.svg"
png="$data/icons/hicolor/256x256/apps/ch.kritzel.desktop.png"
if [ "${1:-}" = "--remove" ]; then
    rm -f "$entry" "$svg" "$png"
    echo "Kritzel-Starter entfernt."
    exit 0
fi
bin="${1:-$repo/target/release/kritzel-desktop}"
bin=$(cd "$(dirname "$bin")" && pwd)/$(basename "$bin")
if [ ! -x "$bin" ]; then
    echo "Programm fehlt: $bin (zuerst: cargo build --release -p kritzel-desktop)" >&2
    exit 1
fi
mkdir -p "$(dirname "$entry")" "$(dirname "$svg")" "$(dirname "$png")"
cp "$repo/kritzel-desktop/assets/icon.svg" "$svg"
cp "$repo/kritzel-desktop/assets/icon.png" "$png"
sed "s|@BIN@|$bin|g" "$here/ch.kritzel.desktop.desktop" > "$entry"
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$data/applications" >/dev/null 2>&1 || true
command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -q -t "$data/icons/hicolor" >/dev/null 2>&1 || true
echo "Kritzel ist im Startmenü: $entry"
