#!/usr/bin/env bash
# KDE Plasma (KWin): variable refresh rate (VRR, "Adaptive Sync") only for Kritzel in a normal window.
#
#   bash tools/ink/kde_vrr.sh an      # window rule for io.github.DukeDuneMessiah.Kritzel, outputs with VRR set to "Automatic"
#   bash tools/ink/kde_vrr.sh aus     # remove the window rule, outputs back as before
#   bash tools/ink/kde_vrr.sh status
#
# Why: with a fixed refresh, KWin takes a window's frame about 7–9 ms before the frame flip. With VRR the panel flips
# as soon as Kritzel's frame is there. Kritzel detects VRR itself and submits its frames accordingly (docs/stift-latenz/LINUX_VRR_2026-11-14.md).
# "Automatic" in KWin means: VRR only for windows that want it. Without a rule only a fullscreen game wants it; with the rule
# also Kritzel in a window, and only while Kritzel is the active window. Other programs keep the fixed refresh.
set -euo pipefail

RULES="${XDG_CONFIG_HOME:-$HOME/.config}/kwinrulesrc"
STATE="${XDG_STATE_HOME:-$HOME/.local/state}/kritzel/kde_vrr_vorher.txt"
GROUP="kritzel-vrr"

need() { command -v "$1" >/dev/null || { echo "Fehlt: $1" >&2; exit 1; }; }
need kwriteconfig6
need kreadconfig6
need kscreen-doctor

qdbus_cmd() {
  if command -v qdbus6 >/dev/null; then qdbus6 "$@"; else qdbus "$@"; fi
}

# Outputs with a VRR-capable connector and their current setting (Never/Automatic/Always).
outputs() {
  kscreen-doctor -o | sed 's/\x1b\[[0-9;]*m//g' | awk '
    /^Output:/ { name = $3 }
    /Vrr:/ { print name, $2 }'
}

order_without() {
  kreadconfig6 --file "$RULES" --group General --key Order | tr ',' '\n' | grep -v -x "$GROUP" | grep -v '^$' | paste -sd, - || true
}

case "${1:-status}" in
  an)
    mkdir -p "$(dirname "$STATE")"
    [ -f "$STATE" ] || outputs > "$STATE"
    kwriteconfig6 --file "$RULES" --group "$GROUP" --key Description "Kritzel: Adaptive Sync im Fenster"
    kwriteconfig6 --file "$RULES" --group "$GROUP" --key wmclass "io.github.DukeDuneMessiah.Kritzel"
    kwriteconfig6 --file "$RULES" --group "$GROUP" --key wmclassmatch 1
    kwriteconfig6 --file "$RULES" --group "$GROUP" --key adaptivesync true
    kwriteconfig6 --file "$RULES" --group "$GROUP" --key adaptivesyncrule 2
    rest="$(order_without)"
    kwriteconfig6 --file "$RULES" --group General --key Order "${GROUP}${rest:+,$rest}"
    while read -r name policy; do
      [ "$policy" = "Never" ] && kscreen-doctor "output.$name.vrrpolicy.automatic" >/dev/null
    done < <(outputs)
    qdbus_cmd org.kde.KWin /KWin reconfigure >/dev/null
    echo "VRR für Kritzel eingeschaltet."
    ;;
  aus)
    kwriteconfig6 --file "$RULES" --group "$GROUP" --key Description --delete
    for key in wmclass wmclassmatch adaptivesync adaptivesyncrule; do
      kwriteconfig6 --file "$RULES" --group "$GROUP" --key "$key" --delete
    done
    kwriteconfig6 --file "$RULES" --group General --key Order "$(order_without)"
    if [ -f "$STATE" ]; then
      while read -r name policy; do
        case "$policy" in
          Never) kscreen-doctor "output.$name.vrrpolicy.never" >/dev/null ;;
          Always) kscreen-doctor "output.$name.vrrpolicy.always" >/dev/null ;;
          Automatic) kscreen-doctor "output.$name.vrrpolicy.automatic" >/dev/null ;;
        esac
      done < "$STATE"
      rm -f "$STATE"
    fi
    qdbus_cmd org.kde.KWin /KWin reconfigure >/dev/null
    echo "VRR für Kritzel ausgeschaltet."
    ;;
  status)
    outputs | sed 's/^/Ausgabe: /'
    if [ "$(kreadconfig6 --file "$RULES" --group "$GROUP" --key adaptivesyncrule)" = "2" ]; then
      echo "Fensterregel für Kritzel: an"
    else
      echo "Fensterregel für Kritzel: aus"
    fi
    ;;
  *)
    echo "Aufruf: $0 an|aus|status" >&2
    exit 2
    ;;
esac
