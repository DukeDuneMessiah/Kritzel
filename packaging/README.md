# Packaging

Two ways to install Kritzel on Linux besides the download:

| | Pen path | Where |
|---|---|---|
| **AUR** (`kritzel`, `kritzel-git`) | Native, with the udev rule: the shortest pen path | `packaging/arch/` |
| **Flathub** (`io.github.DukeDuneMessiah.Kritzel`) | Sandboxed: the pen comes through the compositor, a bit slower | `packaging/flatpak/` |

The settings show a hint in Flatpak (Settings › Schreiben und Radieren › Anzeige) that the AUR build writes faster.
The detection is `run_in_flatpak()` in `kritzel-desktop/src/settings_ui.rs` (looked up once, no cost per frame).

Both share `kritzel-desktop/linux/io.github.DukeDuneMessiah.Kritzel.desktop` (`@BIN@` is replaced) and
`kritzel-desktop/linux/io.github.DukeDuneMessiah.Kritzel.metainfo.xml`. **With every release** add a `<release>` there next to the
`CHANGELOG.md` section, bump `pkgver` in `packaging/arch/kritzel/PKGBUILD` and `tag`/`commit`/`KRITZEL_VERSION` in the
Flatpak manifest.

## AUR

```bash
cd packaging/arch/kritzel && makepkg -si        # release (needs the tag vX.Y.Z on GitHub)
cd packaging/arch/kritzel-git && makepkg -si    # builds `dev`
```

Publish: create the packages on aur.archlinux.org (account and SSH key are yours), push the PKGBUILD and
`makepkg --printsrcinfo > .SRCINFO` to `ssh://aur@aur.archlinux.org/kritzel.git`. Fill in the `Maintainer:` line first.
The package installs `70-kritzel-stift.rules` to `/usr/lib/udev/rules.d/`; the pacman hook of systemd reloads udev.
The rule matches only the Wacom WCOM4A00 (056A:4A00), like the direct reader. Without it, Kritzel uses the compositor path.

## Flatpak / Flathub

Needs `flatpak-builder` and the SDK extension:

```bash
flatpak install flathub org.freedesktop.Platform//25.08 org.freedesktop.Sdk//25.08 org.freedesktop.Sdk.Extension.rust-stable//25.08
```

1. `cargo-sources.json` (offline crates, already generated for the current `Cargo.lock`; regenerate after every dependency change, Flathub builds without network) from the tool in
   <https://github.com/flatpak/flatpak-builder-tools> (`cargo/flatpak-cargo-generator.py`):
   `python3 flatpak-cargo-generator.py Cargo.lock -o packaging/flatpak/cargo-sources.json`
2. Fill in `commit:` in the manifest (`git rev-parse v0.6.0^{commit}`).
3. `cd packaging/flatpak && flatpak-builder --user --install --force-clean build-dir io.github.DukeDuneMessiah.Kritzel.yml`
   (before the tag exists, test with a copy of the manifest whose source is `type: git`, `path: ../..`, `branch: dev`;
   built offline and started in the sandbox on 2026-12-13)
4. `flatpak run io.github.DukeDuneMessiah.Kritzel`, then check: file dialog, saving, pen input, the hint in the settings.
5. Lint: `flatpak run --command=flatpak-builder-lint org.flatpak.Builder manifest io.github.DukeDuneMessiah.Kritzel.yml` and
   `appstreamcli validate --pedantic --no-net kritzel-desktop/linux/io.github.DukeDuneMessiah.Kritzel.metainfo.xml`.
6. Submit: pull request to <https://github.com/flathub/flathub> (branch `new-pr`) with the manifest and
   `cargo-sources.json`, see <https://docs.flathub.org/docs/for-app-authors/submission>.

Open points for Flathub:
- **App ID.** `io.github.DukeDuneMessiah.Kritzel` follows the GitHub account that owns the repository; Flathub verifies it by
  logging in with that account, nothing has to be registered beforehand. The same ID is used everywhere on Linux (window
  app ID, `.desktop` file, icon, AppStream). If the repository moves to another account or organisation, rename it everywhere.
- **Git storage** needs the `git` program, which the Flatpak runtime does not contain. Add a git module to the manifest,
  or say in the description that the Git storage is only available in the native build.
- **Screenshots** in the metainfo point to `docs/media/` on `main`; they must stay reachable.
- **Permissions.** `--share=network` and `--filesystem=xdg-documents` need a short reason in the pull request.
