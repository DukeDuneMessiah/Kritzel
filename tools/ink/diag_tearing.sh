#!/usr/bin/env bash
# Diagnosis with root: why does KWin not flip without waiting (tearing) in fullscreen, although Kritzel requests it?
#
#   bash tools/ink/diag_tearing.sh
#
# Asks for the sudo password once. Opens a Kritzel fullscreen window four times for about 8 s that replays recorded
# pen data (do not touch anything). Briefly enables the kernel's DRM messages and, in two runs, disables PSR
# (panel self refresh). At the end everything is as before. Result: target/diag-tearing/<time>/summary.txt
set -uo pipefail
cd "$(dirname "$0")/../.."

BIN=target/lab/release/kritzel-desktop
REC=trainingsdaten/vergleich/linux/20261112-220339-fenster-standard.log
[ -x "$BIN" ] || { echo "Fehlt: $BIN (cargo build --release -p kritzel-desktop --features ink-lab --target-dir target/lab)"; exit 1; }
OUT="target/diag-tearing/$(date +%Y%m%d-%H%M%S)"
mkdir -p "$OUT"
SUM="$OUT/summary.txt"
sudo -v || exit 1

DRM_DEBUG=/sys/module/drm/parameters/debug
OLD_DEBUG="$(sudo cat "$DRM_DEBUG")"
PSR_DEBUG="$(sudo find /sys/kernel/debug/dri -maxdepth 3 \( -name i915_edp_psr_debug -o -name i915_psr_debug \) 2>/dev/null | head -1)"
VRR_RULE="$(bash tools/ink/kde_vrr.sh status | grep -c 'Fensterregel für Kritzel: an')"
FOLLOW=""

restore() {
  [ -n "$FOLLOW" ] && sudo kill "$FOLLOW" 2>/dev/null
  sudo sh -c "echo $OLD_DEBUG > $DRM_DEBUG"
  [ -n "$PSR_DEBUG" ] && sudo sh -c "echo 0x0 > '$PSR_DEBUG'"
  [ "$VRR_RULE" = "1" ] && bash tools/ink/kde_vrr.sh an >/dev/null
}
trap restore EXIT

{
  echo "== System =="
  uname -r
  kwin_wayland --version
  cat /proc/cmdline
  echo "== i915-Parameter =="
  sudo grep -H . /sys/module/i915/parameters/{enable_psr,enable_psr2_sel_fetch,enable_panel_replay,psr_safest_params,enable_fbc,enable_dc,enable_dsb,enable_flipq} 2>&1
  echo "== PSR =="
  echo "Schalter: ${PSR_DEBUG:-nicht gefunden}"
  sudo find /sys/kernel/debug/dri -maxdepth 3 \( -name i915_edp_psr_status -o -name i915_psr_status \) 2>/dev/null | while read -r file; do
    echo "-- $file"
    sudo cat "$file"
  done
  echo "== FBC =="
  sudo find /sys/kernel/debug/dri -maxdepth 4 -name i915_fbc_status 2>/dev/null | head -2 | while read -r file; do
    echo "-- $file"
    sudo cat "$file"
  done
} > "$SUM" 2>&1

# The comparison is about pure tearing: VRR off for the duration.
[ "$VRR_RULE" = "1" ] && bash tools/ink/kde_vrr.sh aus >/dev/null

run_case() {
  local name="$1" mode="$2"
  echo "KRITZEL-DIAG $name start" | sudo tee /dev/kmsg >/dev/null
  sudo sh -c "dmesg -w > '$OUT/$name.dmesg'" &
  FOLLOW=$!
  sudo sh -c "echo 0x14 > $DRM_DEBUG"
  python3 tools/ink/window_lab.py "$REC" "$mode" --seconds 6 --binary "$BIN" > "$OUT/$name.lab" 2>&1
  sudo sh -c "echo $OLD_DEBUG > $DRM_DEBUG"
  sleep 0.5
  sudo pkill -P "$FOLLOW" dmesg 2>/dev/null
  sudo kill "$FOLLOW" 2>/dev/null
  FOLLOW=""
  local work
  work="$(head -1 "$OUT/$name.lab")"
  {
    echo
    echo "== Lauf $name ($mode) =="
    grep -v Gleiche "$OUT/$name.lab" | tail -n +2
    if [ -f "$work/01-$mode/present.log" ]; then
      cp "$work/01-$mode/present.log" "$OUT/$name.present.log"
      awk '$1=="PS" { total++; if ($5=="0") tear++; if ($6=="1") zero++ }
           END { printf "Bilder %d, ohne Warten (Tearing) %d, ohne Kopie %d\n", total, tear, zero }' "$work/01-$mode/present.log"
    fi
    echo "-- Kernel (ab Marke, ohne Zeitstempel, nach Häufigkeit)"
    awk -v mark="KRITZEL-DIAG $name start" 'index($0, mark) { on = 1; next } on' "$OUT/$name.dmesg" \
      | grep -iE 'async|tear|psr|selective|not support|reject|invalid|fail|EINVAL|modifier|can.t' \
      | sed -E 's/^\[[^]]*\] *//; s/0x[0-9a-f]+/0xN/g; s/[0-9]+/N/g' | sort | uniq -c | sort -rn | head -40
    echo "-- Zeilen im Mitschnitt: $(wc -l < "$OUT/$name.dmesg")"
  } >> "$SUM" 2>&1
}

run_case 1-psr-an-ohne-ccs full-tear
run_case 2-psr-an-mit-ccs full-tear-ccs
if [ -n "$PSR_DEBUG" ]; then
  sudo sh -c "echo 0x1 > '$PSR_DEBUG'"
  sleep 1
  run_case 3-psr-aus-ohne-ccs full-tear
  run_case 4-psr-aus-mit-ccs full-tear-ccs
  sudo sh -c "echo 0x0 > '$PSR_DEBUG'"
fi

echo
cat "$SUM"
echo
echo "Fertig: $SUM"
