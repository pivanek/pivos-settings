#!/usr/bin/env bash
# Installs PivOS Settings and PivOS Display Layout (pivos-displayd, with an entry in
# ~/.config/autostart) for the current user from this checkout (e.g. on a development
# host), so the launcher (fuzzel) finds it. No root needed. PivOS installs the package
# from its [pivos] repository; this is for development and other systems.
# Usage: tools/install-user.sh [--uninstall]
set -euo pipefail

die() { echo "ERROR: $*" >&2; exit 1; }

SRC=$(cd "$(dirname "$0")/.." && pwd)   # this repository
BIN=$HOME/.local/bin/pivos-settings
DESKTOP=$HOME/.local/share/applications/org.pivos.Settings.desktop
ICON=$HOME/.local/share/icons/hicolor/scalable/apps/org.pivos.Settings.svg
DISPLAYD=$HOME/.local/bin/pivos-displayd
AUTOSTART=${XDG_CONFIG_HOME:-$HOME/.config}/autostart/org.pivos.Displayd.desktop

if [[ ${1:-} == --uninstall ]]; then
  rm -f "$BIN" "$DESKTOP" "$ICON" "$HOME/.local/share/applications/pivos-settings.desktop" \
    "$DISPLAYD" "$AUTOSTART"
  echo "Removed $BIN, $DISPLAYD, their entries and the icon (your settings in ~/.config/pivos stay)."
  echo "A running pivos-displayd stops at the next logout."
  exit 0
fi
[[ $# -eq 0 ]] || die "usage: $0 [--uninstall]"
(( EUID != 0 )) || die "run it as your user, not with sudo"
command -v cargo >/dev/null || die "cargo is missing (Rust: sudo pacman -S rustup && rustup default stable)"

echo ">> Building pivos-settings and pivos-displayd (release)"
# remembered in the binary: Packages > Install the update pulls and builds here
PIVOS_SETTINGS_CHECKOUT=$SRC cargo build --release --locked --manifest-path "$SRC/Cargo.toml"

install -Dm755 "$SRC/target/release/pivos-settings" "$BIN"
# the entry was called pivos-settings.desktop before it was named after the app id
rm -f "$HOME/.local/share/applications/pivos-settings.desktop"
install -Dm644 "$SRC/data/org.pivos.Settings.svg" "$ICON"
# refresh the icon cache when the user's hicolor directory has one
if [[ -f $HOME/.local/share/icons/hicolor/index.theme ]] && command -v gtk-update-icon-cache >/dev/null; then
  gtk-update-icon-cache -q "$HOME/.local/share/icons/hicolor" || true
fi
# the launcher's environment may not have ~/.local/bin in PATH: use the full path
mkdir -p "$(dirname "$DESKTOP")"
sed "s|^Exec=pivos-settings|Exec=$BIN|" \
  "$SRC/data/org.pivos.Settings.desktop" > "$DESKTOP"

install -Dm755 "$SRC/target/release/pivos-displayd" "$DISPLAYD"
# the package puts this in /etc/xdg/autostart; Startup Apps turns it off either way.
# Only the first time: an entry turned off there (Hidden=true) stays off.
if [[ ! -e $AUTOSTART ]]; then
  mkdir -p "$(dirname "$AUTOSTART")"
  sed -e "s|^Exec=pivos-displayd|Exec=$DISPLAYD|" -e "s|^TryExec=pivos-displayd|TryExec=$DISPLAYD|" \
    "$SRC/data/org.pivos.Displayd.desktop" > "$AUTOSTART"
fi

echo "Installed $BIN and $DISPLAYD (starts at the next login: $AUTOSTART)"
echo "Launcher entry: $DESKTOP (search \"PivOS Settings\" or \"settings\" in fuzzel)"
echo "Remove with: $0 --uninstall"
