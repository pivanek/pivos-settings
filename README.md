# PivOS Settings

The settings application of [PivOS](https://github.com/pivanek/PivOS). One app for the
whole desktop, written in Rust with GTK 4 for labwc (Wayland). It uses GTK's software
renderer and builds a page only when it is opened: about 30 MB of its own memory (PSS) after
start, about 57 MB in tools that also count shared libraries (RSS).

## Pages

| Page         | What it does                                                             |
| ------------ | ------------------------------------------------------------------------ |
| About        | This computer: hardware, system, storage (the card at the top)           |
| Network      | WiFi, wired, VPN                                                         |
| Displays     | Layout, refresh rate, rotation, X11 primary display for games            |
| Appearance   | Dark, light and your own palettes for the whole desktop, import / export |
| Sound        | Output, input, per-application volume                                    |
| Keyboard     | Layouts, repeat, NumLock                                                 |
| Mouse & Touchpad | Speed, acceleration (off for games), scrolling, tap to click, left-handed |
| Language     | Display language, formats, installing more languages                     |
| Date & Time  | Time zone, automatic time (NTP), hardware clock for Windows dual boot   |
| Default Apps | Browser, terminal, code editor, file manager, mail, media, PDF           |
| Startup Apps | What starts after login (~/.config/autostart), on/off, add, remove        |
| PivOS Apps   | Install, update, remove PivOS's own apps ([pivos] repository)            |
| Packages     | Update this app; remove applications, unused dependencies, package cache |
| Diagnostics  | Display report with likely problems at the top                           |

Typing anywhere searches the settings, in English and Czech, with or without diacritics.

## Install

PivOS installs it automatically as the package `pivos-settings`. Elsewhere, from a checkout:

```
tools/build-repo.sh
sudo pacman -U out/repo/pivos-settings-*.pkg.tar.zst
```

The `[pivos]` pacman repository is for updates with `pacman -Syu`. Its packages are not
signed yet:

```
[pivos]
SigLevel = Optional TrustAll
Server = https://github.com/pivanek/pivos-settings/releases/download/repo
```

For development, `tools/install-user.sh` installs the checkout for your user only
(`~/.local`); `--uninstall` removes it.

## Command line

```
pivos-settings [--page NAME]                  open the window (on a page)
pivos-settings displays list | apply          outputs; apply the saved layout (at login)
pivos-settings diag | about                   text reports
pivos-settings theme list | apply NAME        palettes
pivos-settings theme export NAME FILE | import FILE
pivos-settings theme ensure                   write the theme files once (at login)
pivos-settings defaults list | set KIND APP   default apps, e.g. set terminal foot.desktop
pivos-settings packages                       packages, unused dependencies, cache size
pivos-settings pivos-apps                     apps of the [pivos] repository (downloads its list)
pivos-settings mouse                          mouse and touchpad settings
pivos-settings time                           time zone, automatic time, hardware clock
pivos-settings autostart list|run             apps started after login; run starts them (labwc autostart)
```

Updates: Packages > Check for updates asks GitHub for the newest release (only when you click
it). The button next to it then installs it in a terminal:

- package with the `[pivos]` repository: `sudo pacman -Syu`, because Arch does not support
  updating single packages
- package without `[pivos]`: `sudo pacman -Syu`, then the package downloaded from GitHub
- `tools/install-user.sh`: `git pull --ff-only` in its checkout and `tools/install-user.sh` again

## Where settings are stored

- `~/.config/pivos/`: display layout, palettes and generated theme files
- `~/.config/labwc/environment.d/`, the keyboard and theme sections of labwc's `rc.xml`
- `~/.config/locale.conf`: language
- `~/.config/mimeapps.list`, `~/.config/xdg-terminals.list`: default apps
- Themes also reach the foot, fuzzel and waybar configuration, GTK's `settings.ini` and gsettings,
  and the labwc theme in `~/.local/share/themes/PivOS/`
- Network connections belong to NetworkManager

Steps that need root (installing a language, removing packages) open a terminal with sudo;
pacman lists what it will do and asks first.

## Build and release

Needs Rust, GTK 4 and, for the package, base-devel.

- `cargo build --release`, `cargo test --release`
- `tools/build-repo.sh`: the package (`packaging/PKGBUILD`) and a pacman repository in
  `out/repo/`. PivOS's `build.sh` copies it into the ISO when this repository is cloned
  next to PivOS.
- Memory: `tools/measure-ram.sh` starts pages in a headless labwc of its own and fails
  above `MAX_RSS` (65 MB by default). Run it after every change.
- Release: bump `version` in `Cargo.toml`, commit and push the tag `vX.Y.Z`. GitHub Actions
  builds the package and updates the `repo` release, which is the `[pivos]` repository.

## Layout

```
src/pages/      one module per page, registered in pages/mod.rs
src/*.rs        window (ui.rs), command line (main.rs) and the backends
src/style.css   GTK CSS; the applied palette replaces its @define-color pv_* block
data/           launcher entry and icon (org.pivos.Settings)
packaging/      PKGBUILD
tools/          package build, user install
```

Plans are in [PLAN.md](PLAN.md).

## Licence

GNU General Public License, version 3 only: see [LICENSE](LICENSE).
