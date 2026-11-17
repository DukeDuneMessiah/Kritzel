#!/usr/bin/env bash
# Test Ville Syrjälä's series "drm/atomic: Try to make atomic+async usable" (2026-11-16, 12 patches) on the device.
#
# Unlike our own i915 patch, a single module is not enough: on CachyOS the DRM core is built into the kernel
# (CONFIG_DRM=y), and patch 11 changes exactly that. So a whole kernel is tested: the source of the running
# CachyOS kernel (cachyos-7.3.4-1 from github.com/CachyOS/linux) with the series ported to 7.3.4, built in
# target/kernel-lab/cachy-build. drm-tip 7.4-rc2 with the series did not boot on this device (the SSD behind Intel VMD
# was not found). The test kernel gets its own Limine entry; the CachyOS kernel stays unchanged.
#
#   bash tools/ink/ville_series_test.sh            # pass 1 or 2, depending on the running kernel
#   bash tools/ink/ville_series_test.sh entfernen  # remove the test kernel again (call from the normal kernel)
#
# 1st call (normal kernel): installs the test kernel, selects the unmodified KWin. Reboot and choose
#    "linux-ville-async" in the Limine menu.
# 2nd call (test kernel): checks in fullscreen whether it tears, shows the result, selects the patched KWin again.
#    Then reboot (normal entry) and call `entfernen`.
#
# Emergency exit: if the test kernel does not boot, choose the normal entry in the Limine menu. Nothing in the CachyOS
# kernel is changed.
set -uo pipefail
cd "$(dirname "$0")/../.."
LAB="target/kernel-lab"
BUILD="$LAB/cachy-build"
SRC="$LAB/cachy/cachyos-7.3.4-1"
# Earlier version (drm-tip 7.4-rc2), did not boot; cleaned up as well on install and removal.
OLD_MODDIR="/usr/lib/modules/7.4.0-rc2-ville-async"
NAME="linux-ville-async"
KVER="$(cat "$BUILD/include/config/kernel.release" 2>/dev/null || true)"
[ -n "$KVER" ] && [ -f "$BUILD/arch/x86/boot/bzImage" ] || { echo "Fehlt: gebauter Testkernel in $BUILD"; exit 1; }
MODDIR="/usr/lib/modules/$KVER"

if [ "${1:-}" = "entfernen" ]; then
  [ "$(uname -r)" = "$KVER" ] && { echo "Läuft gerade selbst. Erst in den normalen Kernel neu starten."; exit 1; }
  sudo limine-entry-tool --remove-kernel "$NAME"
  sudo rm -rf "$MODDIR" "$OLD_MODDIR"
  echo "Testkernel entfernt."
  exit 0
fi

if [ "$(uname -r)" != "$KVER" ]; then
  echo "Durchgang 1: Testkernel $KVER installieren (eigener Limine-Eintrag „$NAME“)."
  sudo -v || exit 1
  sudo rm -rf "$OLD_MODDIR"
  # Without LOCALVERSION=, setlocalversion appends a "+", and then the module folder did not match the kernel.
  sudo make -C "$SRC" O="$PWD/$BUILD" LLVM=1 LOCALVERSION= INSTALL_MOD_STRIP=1 modules_install >/dev/null || exit 1
  sudo install -m 644 "$BUILD/arch/x86/boot/bzImage" "$MODDIR/vmlinuz"
  tmp="$(mktemp -d)"
  sudo mkinitcpio --kernel "$KVER" --no-cmdline --generate "$tmp/initramfs" || { rm -rf "$tmp"; exit 1; }
  sudo limine-entry-tool --add-kernel "$NAME" "$MODDIR/vmlinuz" "$tmp/initramfs" \
    --comment "Test: CachyOS 7.3.4 + Ville atomic+async ($KVER)" || { sudo rm -rf "$tmp"; exit 1; }
  sudo rm -rf "$tmp"
  bash tools/ink/kwin_lab_session.sh aus >/dev/null
  echo
  echo "Jetzt neu starten und im Limine-Menü „$NAME“ wählen. Danach denselben Befehl noch einmal:"
  echo "  bash tools/ink/ville_series_test.sh"
  exit 0
fi

echo "Durchgang 2: Testkernel $KVER läuft. Prüfe Tearing im Vollbild mit dem unveränderten KWin."
echo "Es öffnet sich viermal kurz ein Kritzel-Vollbild, bitte nichts anfassen."
bash tools/ink/diag_tearing.sh > /dev/null 2>&1
summary="$(ls -t target/diag-tearing/*/summary.txt 2>/dev/null | head -1)"
if [ -z "$summary" ]; then
  echo "Die Diagnose hat kein Ergebnis geschrieben."
else
  dir="$(dirname "$summary")"
  echo
  echo "Ergebnis ($summary):"
  grep -E "^== Lauf|^Bilder " "$summary"
  frames="$(grep -E "^Bilder " "$summary" | awk '{ sub(",", "", $2); sum += $2 } END { print sum + 0 }')"
  torn="$(grep -E "^Bilder " "$summary" | awk '{ sub(",", "", $6); sum += $6 } END { print sum + 0 }')"
  # Old message from i915 and the new ones from the DRM core (patch 06/11).
  rejected="$(cat "$dir"/*.dmesg | grep -cE "async flip not supported|does not support async flips|Unsupported property change during async flip")"
  failed="$(cat "$dir"/*.dmesg | grep -c "atomic driver check for")"
  trouble="$(cat "$dir"/*.dmesg | grep -E "WARNING|Call Trace|BUG|timed out|flip_done|GPU HANG" | sort | uniq -c | head -20)"
  {
    echo
    echo "== Zusammenfassung Testkernel =="
    echo "Bilder $frames, ohne Warten $torn"
    echo "Ablehnungen wegen Ebenen/Eigenschaften: $rejected"
    echo "Fehlgeschlagene Prüfungen im Treiber: $failed"
    echo "Warnungen/Zeitüberschreitungen:"
    echo "${trouble:-keine}"
  } | tee -a "$summary"
  echo
  if [ "$torn" -gt 0 ] && [ "$rejected" -eq 0 ] && [ -z "$trouble" ]; then
    echo "DIE SERIE WIRKT: $torn von $frames Bildern ohne Warten, keine Ablehnung, keine Warnung."
  elif [ "$torn" -gt 0 ]; then
    echo "Teilweise: $torn von $frames Bildern ohne Warten, aber Ablehnungen oder Warnungen, siehe oben."
  else
    echo "DIE SERIE WIRKT NICHT: kein Bild ohne Warten."
  fi
fi

echo
echo "Stelle das gepatchte KWin wieder ein."
bash tools/ink/kwin_lab_session.sh an >/dev/null
echo
echo "Jetzt neu starten (normaler Eintrag) und danach den Testkernel entfernen:"
echo "  bash tools/ink/ville_series_test.sh entfernen"
