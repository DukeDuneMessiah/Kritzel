#!/bin/bash
# Starts Kritzel while recording pen data and frame times. Closing the app ends the recording.
#   bash tools/ink/aufnahme_linux.sh [short-name]
# Storage, evaluation and comparison with Windows: trainingsdaten/vergleich/README.md
set -u
cd "$(dirname "$0")/../.."
stem="trainingsdaten/vergleich/linux/$(date +%Y%m%d-%H%M%S)${1:+-$1}"
node=$(grep -ls 'HID_ID=.*:0000056A:00004A00' /sys/class/hidraw/*/device/uevent | head -1 | cut -d/ -f5)
if [ -n "$node" ] && [ -r "/dev/$node" ]; then
  echo "Rohberichte: /dev/$node ist lesbar, beide Datenströme werden aufgezeichnet."
else
  echo "Rohberichte: /dev/${node:-hidraw?} ist NICHT lesbar, nur der Compositor-Weg wird aufgezeichnet."
fi
echo "Aufnahme: $stem.log und .csv. Zum Beenden die App schliessen."
# What sits on the GPU's planes meanwhile, read-only. Shows whether the cursor tip lands on the hardware plane.
python3 tools/ink/ebenen_mitschnitt.py "$PWD/$stem.ebenen.txt" 2>/dev/null &
planes=$!
KRITZEL_PEN_LOG="$PWD/$stem.log" KRITZEL_TRACE="$PWD/$stem.csv" ./target/release/kritzel-desktop
kill "$planes" 2>/dev/null; wait "$planes" 2>/dev/null
[ -f "$stem.ebenen.txt" ] && cat "$stem.ebenen.txt"
echo "Aufnahme beendet. Eintrag in trainingsdaten/vergleich/README.md ergänzen und mitpushen: $stem.*"
