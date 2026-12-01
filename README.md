# PivOS Settings

The settings application of [PivOS](https://github.com/pivanek/PivOS): displays (layout,
refresh rate, rotation, X11 primary display for games), appearance (dark, light and own
palettes for the whole desktop), keyboard, language, network (WiFi, wired, VPN), sound,
default apps (browser, terminal, code editor, file manager, ...), system information and
display diagnostics. Rust + GTK 4, about 25 MB of RAM while open.

## Install

On PivOS it comes preinstalled from the `[pivos]` pacman repository and updates with
`pacman -Syu`. On another Arch system with labwc:

```
[pivos]
SigLevel = Optional TrustAll
Server = https://github.com/pivanek/pivos-settings/releases/download/repo
```

in `/etc/pacman.conf`, then `sudo pacman -Sy pivos-settings`. Packages are not signed yet.

For development, `tools/install-user.sh` builds the checkout and installs it for your
user (`~/.local/bin`, a launcher entry and the icon); `--uninstall` removes it.

Default apps are saved where every toolkit looks: `~/.config/mimeapps.list` through GIO,
the terminal as the first line of `~/.config/xdg-terminals.list` (read by
`xdg-terminal-exec`, which PivOS binds to Super+Enter). From a terminal:
`pivos-settings defaults list`, `pivos-settings defaults set terminal foot.desktop`.

## Build

- `cargo build --release`, `cargo test`
- `tools/build-repo.sh`: the package (`packaging/PKGBUILD`, built from this checkout) and
  a pacman repository database in `out/repo/`
- Release: bump `version` in `Cargo.toml`, tag `vX.Y.Z` and push the tag. GitHub Actions
  builds the package and updates the `repo` release, which is the `[pivos]` repository.

## Layout

```
src/pages/   one module per settings page, registered in pages/mod.rs
src/*.rs     backends (displays, theme, audio, net, locale, labwc, diag, sysinfo)
src/style.css   GTK CSS; the applied palette replaces its @define-color pv_* block
data/        desktop entry and icon (org.pivos.Settings)
packaging/   PKGBUILD
```
