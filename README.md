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
| PivOS Apps   | Install, update, remove PivOS's own apps ([pivos] repository) and optional components |
| Packages     | Update this app; remove applications, unused dependencies, package cache |
| Storage      | Free space per disk; caches, each with its own Clean; the biggest folders in home and, with pkexec, of the system |
| Diagnostics  | Display report with likely problems at the top                           |
| Passwords    | Only with the optional oo7: stored passwords, lock / unlock, keyring password |

Pages of optional components (Passwords) are listed only while the component is installed:
PivOS Apps > Optional components installs or removes it, and the page comes or goes when the
window gets the focus back.

### Passwords

The Secret Service (`org.freedesktop.secrets`) that browsers, VS Code, git and other apps keep
passwords and tokens in. PivOS leaves it out by default; Install… on PivOS Apps runs, in a
terminal: `pacman -S oo7`, `systemctl --global enable oo7-daemon.service` and adds `pam_oo7.so`
to `/etc/pam.d/greetd` (unlock at login) and `/etc/pam.d/passwd` (the keyring password follows
the login password). The PAM lines start with `-`, so the login keeps working if the module
is gone. Log out and back in afterwards: the login creates the keyring.

- The keyring is encrypted with the login password; the page warns when its files are
  readable by other users or another password service (kwallet, gnome-keyring) is installed.
- Stored passwords are not shown in the list. Show displays one for 30 seconds (and hides it
  when the page is left); Copy clears the clipboard after 30 seconds if it still holds it.
- Lock now, Unlock… (the keyring password, typed in Settings), change the keyring password,
  delete an item.
- Remove… takes back the package, the PAM lines and the systemd link; the encrypted keyring
  stays in `~/.local/share/keyrings`.

Typing anywhere searches the settings, in English and Czech, with or without diacritics.

## PivOS Display Layout (pivos-displayd)

A small background service in its own package, `pivos-displayd`, built from this repository.
It solves one problem: a monitor that is switched off often disconnects (DisplayPort does),
and when it comes back, labwc gives it its default position and refresh rate instead of the
layout saved on the Displays page.

- It watches the monitors the compositor reports (Wayland, wlr-output-management) and, 1.5 s
  after one is connected or disconnected, applies the saved layout from
  `~/.config/pivos/displays.json`, the same as `pivos-settings displays apply`, including the
  X11 primary display for games.
- It does nothing at login (labwc autostart runs `pivos-settings displays apply`), nothing
  when you change the layout yourself, and nothing until a layout is saved.
- About 3 MB RSS, 1 MB of its own (PSS); no GTK, it sleeps until the compositor reports a
  change. It needs only `wlr-randr`.
- PivOS installs it together with `pivos-settings`, but it is not a dependency: with one
  monitor you can turn it off (Startup Apps, entry "PivOS Display Layout") or remove it
  (PivOS Apps, or `sudo pacman -R pivos-displayd`). Settings keep working without it.
- It starts from `/etc/xdg/autostart/org.pivos.Displayd.desktop` and ends with the session.
  Messages go to stderr; to see them, run `pivos-displayd` in a terminal (stop the one
  started at login first: `pkill -x pivos-displayd`).

## Install

PivOS installs it automatically as the packages `pivos-settings` and `pivos-displayd`.
Elsewhere, from a checkout:

```
tools/build-repo.sh
sudo pacman -U out/repo/pivos-settings-*.pkg.tar.zst out/repo/pivos-displayd-*.pkg.tar.zst
```

The `[pivos]` pacman repository is for updates with `pacman -Syu`. Its packages are not
signed yet:

```
[pivos]
SigLevel = Optional TrustAll
Server = https://github.com/pivanek/pivos-settings/releases/download/repo
```

For development, `tools/install-user.sh` installs the checkout for your user only
(`~/.local`, and pivos-displayd's entry in `~/.config/autostart`); `--uninstall` removes it.

## Command line

```
pivos-settings [--page NAME]                  open the window (on a page)
pivos-settings pages                          page ids for --page ("hidden": optional component missing)
pivos-settings displays list | apply          outputs; apply the saved layout (at login)
pivos-settings diag | about                   text reports
pivos-settings storage                        mounted disks: used, free, total
pivos-settings storage caches                 the caches Storage offers to clean (only reads)
pivos-settings storage scan PATH | serve      sizes in a folder as lines, read-only (Storage runs serve with pkexec)
pivos-settings theme list | apply NAME        palettes
pivos-settings theme export NAME FILE | import FILE
pivos-settings theme ensure                   write the theme files once (at login)
pivos-settings defaults list | set KIND APP   default apps, e.g. set terminal foot.desktop
pivos-settings packages                       packages, unused dependencies, cache size
pivos-settings pivos-apps                     apps of the [pivos] repository (downloads its list)
pivos-settings mouse                          mouse and touchpad settings
pivos-settings time                           time zone, automatic time, hardware clock
pivos-settings autostart list|run             apps started after login; run starts them (labwc autostart)
pivos-settings passwords                      password service, keyring state and stored items (no secrets)
pivos-settings passwords lock | unlock | change   unlock and change read the passwords from stdin
pivos-settings passwords delete ITEM          delete an item (its D-Bus object path)
pivos-settings passwords script install|remove   what the PivOS Apps buttons run in the terminal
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

### The palette for other PivOS apps

Every theme change (and the first login) also writes `~/.config/pivos/theme/gtk.css`: a comment
and one `@define-color` line per token. Other PivOS apps (pivos-shot, ...) load it as a GTK CSS
provider, use the names in their style, and reload it when it changes. The names:

`pv_ground` `pv_panel` `pv_elevated` `pv_seam` `pv_seam_hi` `pv_muted` `pv_text` `pv_keyword`
`pv_primary` `pv_primary_edge` `pv_primary_hover` `pv_on_primary` `pv_knob` `pv_hover`
`pv_pressed` `pv_edge_hover` `pv_string` `pv_number` `pv_warning` `pv_danger`

The names are stable: new ones may be added, but renaming or removing one breaks those apps and
needs a change in each of them first. The colours change with the palette.

Steps that need root (installing a language, removing packages) open a terminal with sudo;
pacman lists what it will do and asks first.

## Build and release

Needs Rust, GTK 4 and, for the package, base-devel.

- `cargo build --release`, `cargo test --release`,
  `cargo clippy --release --locked --all-targets -- -D warnings` (the release workflow fails on warnings)
- `tools/build-repo.sh`: both packages (`packaging/PKGBUILD`, a split package) and a pacman
  repository in `out/repo/`. PivOS's `build.sh` copies it into the ISO when this repository is cloned
  next to PivOS.
- Memory: `tools/measure-ram.sh` starts pages in a headless labwc of its own and fails
  above `MAX_RSS` (65 MB by default). Run it after every change.
- Pages: `tools/test-headless.sh [BINARY] [PAGE...]` opens every page (list from
  `pivos-settings pages`) in a headless labwc of its own, saves a screenshot of each to
  `out/test-headless/`, and prints PASS, FAIL (the app exited, panicked or printed a GTK/GLib
  CRITICAL or ERROR) or SKIP (optional component not installed) per page. Needs `grim`.
  Builds nothing, so it can test an installed binary too (`tools/test-headless.sh /usr/bin/pivos-settings`).
- Release: bump `version` in `Cargo.toml`, commit and push the tag `vX.Y.Z`. GitHub Actions
  builds the package and updates the `repo` release, which is the `[pivos]` repository.

## Layout

```
src/pages/      one module per page, registered in pages/mod.rs
src/ui/         the window, sidebar and activity column, and what all pages are built from
src/*.rs        command line (main.rs) and the backends; command.rs runs programs,
                files.rs finds and writes the user's files
src/bin/pivos-displayd.rs   the pivos-displayd service (uses displays.rs, files.rs and xprimary.rs, no GTK)
src/style.css   GTK CSS; the applied palette replaces its @define-color pv_* block
data/           launcher entry and icon (org.pivos.Settings), pivos-displayd's autostart entry
packaging/      PKGBUILD
tools/          package build, user install
```

Plans are in [PLAN.md](PLAN.md).

## Licence

GNU General Public License, version 3 only: see [LICENSE](LICENSE).
