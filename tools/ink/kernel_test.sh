#!/usr/bin/env bash
# Test the i915 kernel fix, in two passes with the same command:
#
#   bash tools/ink/kernel_test.sh
#
# 1st call: installs the patched graphics module and selects the unmodified KWin. Then reboot.
# 2nd call (after the reboot): checks in fullscreen whether it tears, shows the result and restores everything
#    (original module, patched KWin). Then reboot once more.
#
# Emergency exit with a black screen: Ctrl+Alt+F3, log in,
#   sudo rm /usr/lib/modules/$(uname -r)/updates/i915.ko && sudo depmod -a
# and reboot.
set -uo pipefail
cd "$(dirname "$0")/../.."
MODULE="target/kernel-lab/i915.ko"
[ -f "$MODULE" ] || { echo "Fehlt: $MODULE (bash tools/ink/kernel_lab_build.sh)"; exit 1; }
built="$(modinfo -F srcversion "$MODULE")"
loaded="$(cat /sys/module/i915/srcversion 2>/dev/null || true)"

if [ "$loaded" != "$built" ]; then
  echo "Durchgang 1: gepatchtes Grafikmodul einsetzen."
  bash tools/ink/kwin_lab_session.sh aus >/dev/null
  bash tools/ink/kernel_lab_build.sh an || exit 1
  echo
  echo "Jetzt neu starten. Danach denselben Befehl noch einmal ausführen:"
  echo "  bash tools/ink/kernel_test.sh"
  exit 0
fi

echo "Durchgang 2: Das gepatchte Grafikmodul läuft. Prüfe Tearing im Vollbild mit dem unveränderten KWin."
echo "Es öffnet sich viermal kurz ein Kritzel-Vollbild, bitte nichts anfassen."
bash tools/ink/diag_tearing.sh > /dev/null 2>&1
summary="$(ls -t target/diag-tearing/*/summary.txt 2>/dev/null | head -1)"
if [ -z "$summary" ]; then
  echo "Die Diagnose hat kein Ergebnis geschrieben."
else
  echo
  echo "Ergebnis ($summary):"
  grep -E "^== Lauf|^Bilder " "$summary"
  rejected="$(grep -c "async flip not supported" "$summary")"
  torn="$(grep -E "^Bilder " "$summary" | awk '{ sub(",", "", $6); sum += $6 } END { print sum + 0 }')"
  echo
  if [ "$torn" -gt 0 ] && [ "$rejected" -eq 0 ]; then
    echo "DER KERNEL-FIX WIRKT: $torn Bilder ohne Warten, keine Ablehnung durch den Treiber."
  elif [ "$torn" -gt 0 ]; then
    echo "Teilweise: $torn Bilder ohne Warten, aber der Treiber lehnt noch Commits ab."
  else
    echo "DER KERNEL-FIX WIRKT NICHT: kein Bild ohne Warten."
  fi
fi

echo
echo "Stelle zurück: Original-Modul und gepatchtes KWin."
bash tools/ink/kernel_lab_build.sh aus
bash tools/ink/kwin_lab_session.sh an >/dev/null
echo
echo "Jetzt noch einmal neu starten, dann ist alles wie vor dem Test."
