#!/usr/bin/env bash
# Builds the i915 graphics module of the running kernel with the patch from docs/stift-latenz/upstream/ (asynchronous
# flips despite unchanged, disabled planes). Changes nothing on the system.
#
#   bash tools/ink/kernel_lab_build.sh            # build to target/kernel-lab/i915.ko
#   bash tools/ink/kernel_lab_build.sh an         # (root) install the module, takes effect after reboot
#   bash tools/ink/kernel_lab_build.sh aus        # (root) remove the module, takes effect after reboot
#
# Emergency exit if the screen stays black after the reboot: Ctrl+Alt+F3 (or the boot menu entry without
# graphics), log in, `sudo rm /usr/lib/modules/$(uname -r)/updates/i915.ko && sudo depmod -a`, reboot.
#
# Needs the kernel headers of the running kernel (/usr/lib/modules/<version>/build) and downloads the source of the
# same version from kernel.org once. The module is not signed: the kernel loads it anyway and notes it in the log.
set -euo pipefail
cd "$(dirname "$0")/../.."
REPO="$PWD"
KVER="$(uname -r)"
BASE="${KVER%%-*}"
LAB="$REPO/target/kernel-lab"
SRC="$LAB/linux-$BASE"
PATCH="$(ls "$REPO"/docs/stift-latenz/upstream/kernel-0001-*.patch | head -1)"
UPDATES="/usr/lib/modules/$KVER/updates"

case "${1:-bauen}" in
  bauen)
    [ -d "/usr/lib/modules/$KVER/build" ] || { echo "Fehlen: Kernel-Header für $KVER"; exit 1; }
    mkdir -p "$LAB"
    if [ ! -d "$SRC" ]; then
      tarball="$LAB/linux-$BASE.tar.xz"
      [ -f "$tarball" ] || curl -fL --progress-bar -o "$tarball" "https://cdn.kernel.org/pub/linux/kernel/v${BASE%%.*}.x/linux-$BASE.tar.xz"
      # The driver includes headers from other parts of the tree (drivers/platform, drivers/misc), hence everything.
      tar -C "$LAB" -xf "$tarball"
    fi
    cd "$SRC"
    if ! grep -q "takes no part" drivers/gpu/drm/i915/display/intel_display.c; then
      patch -p1 --no-backup-if-mismatch < "$PATCH"
    fi
    # The CachyOS kernel is built with clang and ThinLTO; the module must be built with the same toolchain.
    llvm=""
    grep -q "^CONFIG_CC_IS_CLANG=y" "/usr/lib/modules/$KVER/build/.config" && llvm="LLVM=1"
    # The driver's trace headers are looked up relative to include/trace, which the header package only has without drivers.
    mkdir -p "$SRC/include/trace"
    make -C "/usr/lib/modules/$KVER/build" M="$SRC/drivers/gpu/drm/i915" $llvm KCFLAGS="-I$SRC/include/trace" \
      CONFIG_DRM_I915_GVT_KVMGT=n modules -j"$(nproc)"
    cp drivers/gpu/drm/i915/i915.ko "$LAB/i915.ko"
    echo "Gebaut: $LAB/i915.ko"
    modinfo "$LAB/i915.ko" | grep -E "^(vermagic|srcversion)"
    ;;
  an)
    [ -f "$LAB/i915.ko" ] || { echo "Fehlt: $LAB/i915.ko (erst bauen)"; exit 1; }
    # Without debug info: 11 instead of 240 MB.
    llvm-strip --strip-debug -o "$LAB/i915.stripped.ko" "$LAB/i915.ko" 2>/dev/null || strip --strip-debug -o "$LAB/i915.stripped.ko" "$LAB/i915.ko"
    sudo install -D -m 644 "$LAB/i915.stripped.ko" "$UPDATES/i915.ko"
    sudo depmod -a "$KVER"
    echo "Eingesetzt: $(modinfo -n i915). Wirkt nach dem Neustart."
    ;;
  aus)
    sudo rm -f "$UPDATES/i915.ko"
    sudo depmod -a "$KVER"
    echo "Entfernt: $(modinfo -n i915). Wirkt nach dem Neustart."
    ;;
  *)
    echo "Aufruf: $0 [bauen|an|aus]" >&2
    exit 2
    ;;
esac
