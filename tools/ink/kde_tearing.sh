#!/usr/bin/env bash
# KDE Plasma (KWin): frame flips without waiting (tearing) for Kritzel in a normal window, as on Windows.
#
#   bash tools/ink/kde_tearing.sh an      # window rule "force tearing" for io.github.DukeDuneMessiah.Kritzel, VRR rule off
#   bash tools/ink/kde_tearing.sh aus     # remove the rule, VRR rule on again
#   bash tools/ink/kde_tearing.sh status
#
# Only works in a window with the patched KWin (docs/stift-latenz/kwin-6.8.2-window-tearing.patch,
# tools/ink/kwin_lab_session.sh). Unmodified KWin only honors the rule in fullscreen.
# Tearing and VRR together are untested on Intel, so "an" switches the VRR rule off.
set -euo pipefail
cd "$(dirname "$0")/../.."

RULES="${XDG_CONFIG_HOME:-$HOME/.config}/kwinrulesrc"
GROUP="kritzel-tearing"

qdbus_cmd() {
  if command -v qdbus6 >/dev/null; then qdbus6 "$@"; else qdbus "$@"; fi
}

order_without() {
  kreadconfig6 --file "$RULES" --group General --key Order | tr ',' '\n' | grep -v -x "$GROUP" | grep -v '^$' | paste -sd, - || true
}

case "${1:-status}" in
  an)
    bash tools/ink/kde_vrr.sh aus >/dev/null
    kwriteconfig6 --file "$RULES" --group "$GROUP" --key Description "Kritzel: Tearing im Fenster"
    kwriteconfig6 --file "$RULES" --group "$GROUP" --key wmclass "io.github.DukeDuneMessiah.Kritzel"
    kwriteconfig6 --file "$RULES" --group "$GROUP" --key wmclassmatch 1
    kwriteconfig6 --file "$RULES" --group "$GROUP" --key tearing true
    kwriteconfig6 --file "$RULES" --group "$GROUP" --key tearingrule 2
    rest="$(order_without)"
    kwriteconfig6 --file "$RULES" --group General --key Order "${GROUP}${rest:+,$rest}"
    qdbus_cmd org.kde.KWin /KWin reconfigure >/dev/null
    echo "Tearing für Kritzel eingeschaltet (VRR-Regel aus)."
    ;;
  aus)
    for key in Description wmclass wmclassmatch tearing tearingrule; do
      kwriteconfig6 --file "$RULES" --group "$GROUP" --key "$key" --delete
    done
    kwriteconfig6 --file "$RULES" --group General --key Order "$(order_without)"
    qdbus_cmd org.kde.KWin /KWin reconfigure >/dev/null
    bash tools/ink/kde_vrr.sh an >/dev/null
    echo "Tearing für Kritzel ausgeschaltet (VRR-Regel wieder an)."
    ;;
  status)
    if [ "$(kreadconfig6 --file "$RULES" --group "$GROUP" --key tearingrule)" = "2" ]; then
      echo "Tearing-Regel für Kritzel: an"
    else
      echo "Tearing-Regel für Kritzel: aus"
    fi
    bash tools/ink/kde_vrr.sh status
    ;;
  *)
    echo "Aufruf: $0 an|aus|status" >&2
    exit 2
    ;;
esac
