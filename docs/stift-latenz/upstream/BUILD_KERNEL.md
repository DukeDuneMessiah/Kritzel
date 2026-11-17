# Building and testing your own Linux kernel (experience from 2026-11-16)

Occasion: testing Ville Syrjälä's series "drm/atomic: Try to make atomic+async usable" (script `tools/ink/ville_series_test.sh`).
Device: Acer laptop, Raptor Lake-U, CachyOS, Limine, LUKS2 on NVMe behind Intel VMD (RST), mkinitcpio with systemd.

## Summary

1. **Just a module or a whole kernel?** On CachyOS, `CONFIG_DRM=y` and `CONFIG_DRM_KMS_HELPER=y`. Patches to the DRM core
   (`drivers/gpu/drm/drm_*.c`) therefore need a whole kernel; only drivers such as i915 can be swapped as a single module
   (`tools/ink/kernel_lab_build.sh`).
2. **Source:** use the source of the running kernel, not drm-tip or a vanilla tarball. CachyOS ships it already patched:
   `https://github.com/CachyOS/linux/releases/download/cachyos-<version>-<rel>/cachyos-<version>-<rel>.tar.gz`
   (version and rel from `uname -r`, source in the PKGBUILD of `CachyOS/linux-cachyos`). Port upstream patches onto it;
   conflicts usually only occur in unrelated drivers (amdgpu, msm).
3. **`bc` must be installed** (`sudo pacman -S bc`). See below, that was the actual bug.
4. **Configuration:** the `.config` of the running kernel (`/usr/lib/modules/$(uname -r)/build/.config`), then
   - LTO off, debug info off: `scripts/config -d LTO_CLANG_THIN -e LTO_NONE -d DEBUG_INFO_DWARF5 -d DEBUG_INFO_BTF -e DEBUG_INFO_NONE`
     (without BTF, sched_ext is missing, which does not matter for tests),
   - `--set-str LOCALVERSION "-<name>" -d LOCALVERSION_AUTO`, build with `make LLVM=1 LOCALVERSION= O=<build>`
     (otherwise setlocalversion appends a "+"),
   - fast: `make localmodconfig` with `LSMOD=<lsmod output>`, plus `-m DM_INTEGRITY -m OVERLAY_FS -m VFAT_FS`
     (required by the boot image, were not loaded at the time of `lsmod`). Trimmed about 15 min, full (6,400 modules) about
     75 min, 12 threads, clang.
5. **Installing without a package:** `make modules_install` (with `INSTALL_MOD_STRIP=1`), `bzImage` to
   `/usr/lib/modules/<ver>/vmlinuz`, `mkinitcpio --kernel <ver> --no-cmdline --generate <tmp>`, then
   `limine-entry-tool --add-kernel <name> <vmlinuz> <initramfs>`. `limine-mkinitcpio` skips kernels without a package.
   Removing: `limine-entry-tool --remove-kernel <name>` and delete the module folder (not while running that kernel).
6. **Check before rebooting**, without root: `make modules_install INSTALL_MOD_PATH=<tmp>`, then
   `mkinitcpio -k <ver> -r <tmp> -g <tmp>/test.img` and compare with the normal image using `lsinitcpio`.
   Additionally: `grep -A1 "// signed_data" <build>/lib/oid_registry_data.c` must show `42, 134, 72, 134, 247, 13, 1, 7, 2`.

## The bug: three test kernels got stuck in emergency mode

Symptom: `Timed out waiting for device /dev/disk/by-uuid/…`, LUKS never asks for the password, emergency mode with a locked
root account. Shortly before, on screen, only visible without `quiet splash`:

```text
PKCS7: Unknown OID: [6] 1.2.840.113549.1.7.2
PKCS7: Only support pkcs7_signedData type
```

Cause: `bc` was missing. The kernel build calls `bc` in two places: `Kbuild` (timeconst.h) and
`lib/build_OID_registry` (table of ASN.1 identifiers). A substitute script covered only the first; the second produced
empty output, the build still completed and generated an OID table full of zeros. The kernel then does not recognize the
PKCS#7 signature of its modules. An **unreadable** signature is always fatal in `kernel/module/signing.c`, even without
`MODULE_SIG_FORCE`. So no modules load, not even `vmd` and `nvme`, and the SSD behind VMD never appears.

Misleading along the way:
- drm-tip 7.4-rc2 seemed to be at fault (first suspicion: VMD regression), but the same error occurred with CachyOS 7.3.4.
- `localmodconfig` seemed to be at fault, but the same error occurred with the full configuration.
- The boot image contained all required modules; the files were signed and complete.

Substitute for `bc` if it cannot be installed: `target/kernel-lab/ville/shim/bc` (handles exactly those two calls and
fails loudly otherwise). Installing `bc` is better.

## Getting at the error message when the test kernel hangs in the initramfs

- The journal of the failed boot is not saved (the disk is still encrypted).
- `rd.systemd.debug_shell` has no effect on CachyOS: `debug-shell.service` is not in the boot image.
- What works: press `e` in the Limine menu, delete `quiet splash`, append `SYSTEMD_SULOGIN_FORCE=1`. The boot then shows
  the messages, and emergency mode opens a console despite the locked root (`systemctl --failed`, `journalctl -b`).
