#!/usr/bin/env bash
# Opens every page of PivOS Settings in a headless labwc of its own, so the desktop and
# the user's settings are not touched (empty XDG_CONFIG_HOME, own XDG_RUNTIME_DIR and
# D-Bus session, no portals or gvfs), and saves a screenshot of each page.
# A page FAILs when the app exits before the screenshot, panics, or prints a CRITICAL or
# ERROR message of GTK/GLib; a page of an optional component that is not installed
# (Passwords without oo7) is a SKIP. One PASS/FAIL/SKIP line per page, exit code 1 when
# one failed, 2 when the test itself could not run.
# The page list comes from the binary (`pivos-settings pages`), so it cannot drift from
# src/pages/mod.rs.
# Needs labwc, grim, dbus-run-session. Builds nothing: build the release binary first.
# Usage: tools/test-headless.sh [BINARY] [PAGE...]
#   BINARY  default target/release/pivos-settings
#   PAGE    default: all pages
# Env: WAIT (seconds a page gets before the screenshot, default 4),
#      OUT (screenshots, default out/test-headless in this repository)
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/.." && pwd)
BIN=${1:-$ROOT/target/release/pivos-settings}
[[ $# -gt 0 ]] && shift
WAIT=${WAIT:-4}
OUT=${OUT:-$ROOT/out/test-headless}
[[ -x $BIN ]] || { echo "ERROR: $BIN missing (cargo build --release)" >&2; exit 2; }
for tool in labwc grim dbus-run-session; do
  command -v $tool >/dev/null || { echo "ERROR: $tool is missing" >&2; exit 2; }
done

# Messages that are not a failure, as extended regular expressions on one stderr line.
# Keep each with the reason it is harmless.
KNOWN=(
  # none known yet
)

# id<TAB>listed|hidden for every page
list=$("$BIN" pages) || { echo "ERROR: $BIN pages failed" >&2; exit 2; }
declare -A state
ids=()
while IFS=$'\t' read -r id st; do
  state[$id]=$st
  ids+=("$id")
done <<<"$list"
if [[ $# -gt 0 ]]; then
  for id in "$@"; do
    [[ -n ${state[$id]:-} ]] || { echo "ERROR: no page called $id (see: $BIN pages)" >&2; exit 2; }
  done
  ids=("$@")
fi

# short path: Wayland socket paths are limited to 108 bytes
T=$(mktemp -d /tmp/pivos-test.XXXX)
chmod 700 "$T"
pids=()
cleanup() {
  kill "${pids[@]}" 2>/dev/null || true
  wait 2>/dev/null || true
  rm -rf "$T"
}
trap cleanup EXIT
mkdir -p "$T/rt" "$T/cfg" "$T/labwc" "$OUT"
chmod 700 "$T/rt"
(
  export XDG_RUNTIME_DIR=$T/rt XDG_CONFIG_HOME=$T/cfg
  unset WAYLAND_DISPLAY DISPLAY DBUS_SESSION_BUS_ADDRESS LABWC_PID
  exec env WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 \
    labwc -C "$T/labwc" >"$T/labwc.log" 2>&1
) &
labwc_pid=$!
pids+=($labwc_pid)
sock=
for _ in $(seq 50); do
  sock=$(ls "$T/rt" 2>/dev/null | grep -m1 -E '^wayland-[0-9]+$' || true)
  [[ -n $sock ]] && break
  sleep 0.1
done
[[ -n $sock ]] || { echo "ERROR: labwc did not start" >&2; cat "$T/labwc.log" >&2; exit 2; }
export XDG_RUNTIME_DIR=$T/rt XDG_CONFIG_HOME=$T/cfg WAYLAND_DISPLAY=$sock GDK_BACKEND=wayland
# no portals or gvfs: they would start helpers (FUSE mounts) in this private session
export GDK_DEBUG=no-portals GIO_USE_VFS=local
# no accessibility bridge: the private D-Bus session cannot start the at-spi registry
# (its activation goes through systemd), and GTK reports that as CRITICAL on every page
export GTK_A11Y=none
unset DISPLAY DBUS_SESSION_BUS_ADDRESS

# problems LOG: the stderr lines that make a page fail
problems() {
  local lines
  lines=$(grep -E -e '-(CRITICAL|ERROR) \*\*' -e 'panicked at' -e 'unknown page' "$1" || true)
  for k in "${KNOWN[@]}"; do
    lines=$(grep -v -E -e "$k" <<<"$lines" || true)
  done
  printf '%s' "$lines"
}

fail=0
for id in "${ids[@]}"; do
  if [[ ${state[$id]} == hidden ]]; then
    echo "SKIP  $id: its optional component is not installed"
    continue
  fi
  log=$T/$id.log
  rm -f "$T/pid"
  # own D-Bus session per page: the app is a unique GApplication
  dbus-run-session -- sh -c 'echo $$ >"$0/pid"; exec "$@"' "$T" "$BIN" --page "$id" >"$log" 2>&1 &
  runner=$!
  sleep "$WAIT"
  pid=$(cat "$T/pid" 2>/dev/null || true)
  why=
  if [[ -z $pid || ! -e /proc/$pid ]]; then
    why="the app exited before the screenshot"
  elif ! grim "$OUT/$id.png" 2>>"$log"; then
    why="grim failed"
  fi
  [[ -n $pid ]] && kill "$pid" 2>/dev/null || true
  wait "$runner" 2>/dev/null || true
  p=$(problems "$log")
  if [[ -z $why && -n $p ]]; then
    why="error messages on stderr"
  fi
  if [[ -n $why ]]; then
    echo "FAIL  $id: $why"
    sed 's/^/      /' <<<"${p:-$(tail -n 20 "$log")}"
    fail=1
  else
    echo "PASS  $id ($OUT/$id.png)"
  fi
  if ! kill -0 "$labwc_pid" 2>/dev/null; then
    echo "ERROR: labwc exited during the test" >&2
    cat "$T/labwc.log" >&2
    exit 2
  fi
done
exit $fail
