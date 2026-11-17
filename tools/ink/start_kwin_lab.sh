#!/usr/bin/env bash
# Start a nested KWin with a normal Kritzel window and an isolated notebook.
set -euo pipefail
cd "$(dirname "$0")/../.."
repo=$PWD
build="$repo/target/kwin-lab/bin"
app="$repo/target/release/kritzel-desktop"
[[ -x "$build/kwin_wayland" && -x "$app" ]] || { echo "KWin-Labor oder Kritzel-Build fehlt." >&2; exit 1; }
work=$(mktemp -d "$repo/target/kwin-lab/session.XXXXXXXX")
cp "$repo/claude/beispiele/beispiel-endlosblatt-web-v79.kritzel" "$work/KWin-Test.kritzel"
echo "$work"
parent="${WAYLAND_DISPLAY:?Wayland-Sitzung fehlt}"
export XDG_CONFIG_HOME="$work/config" XDG_DATA_HOME="$work/data"
export LD_LIBRARY_PATH="$build${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
export QT_PLUGIN_PATH="$build${QT_PLUGIN_PATH:+:$QT_PLUGIN_PATH}"
export QML_IMPORT_PATH="$build${QML_IMPORT_PATH:+:$QML_IMPORT_PATH}"
export KRITZEL_FAST_WINDOW=1 KRITZEL_CURSOR_TIP=0
export KRITZEL_PEN_LOG="$work/present.log" KRITZEL_TRACE="$work/trace.csv"
export KWIN_LAB_VARIANCE_DECAY_MS=350 KWIN_LAB_LATE_RECOVERY=1 KWIN_LAB_DRM_RETRY=1
export KWIN_LOG_PERFORMANCE_DATA=1
cat > "$work/start-app" <<'APP'
#!/usr/bin/env bash
exec "$KRITZEL_LAB_APP" "$KRITZEL_LAB_BOOK"
APP
chmod +x "$work/start-app"
export KRITZEL_LAB_APP="$app" KRITZEL_LAB_BOOK="$work/KWin-Test.kritzel"
cd "$work"
exec dbus-run-session -- "$build/kwin_wayland" --wayland-display "$parent" --socket "kritzel-kwin-$$" --width 1600 --height 1000 --no-kactivities --exit-with-session "$work/start-app"
