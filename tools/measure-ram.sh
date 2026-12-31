#!/usr/bin/env bash
# Memory of PivOS Settings, measured in a headless labwc of its own, so the desktop and
# the user's settings are not touched (empty XDG_CONFIG_HOME).
# Usage: tools/measure-ram.sh [BINARY] [PAGE...]
#   BINARY  default target/release/pivos-settings (build it first)
#   PAGE    pages opened at start, default: about packages apps storage
# Env: WAIT (seconds before measuring, default 5), MAX_RSS (MB, default 65): exits with 1
# when a page uses more, so a change that costs memory is noticed.
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/.." && pwd)
BIN=${1:-$ROOT/target/release/pivos-settings}
[[ $# -gt 0 ]] && shift
PAGES=(about packages apps storage)
[[ $# -gt 0 ]] && PAGES=("$@")
WAIT=${WAIT:-5}
MAX_RSS=${MAX_RSS:-65}
[[ -x $BIN ]] || { echo "ERROR: $BIN missing (cargo build --release)" >&2; exit 2; }
command -v labwc >/dev/null || { echo "ERROR: labwc is missing" >&2; exit 2; }

TMP=$(mktemp -d /tmp/pivos-ram.XXXX)
chmod 700 "$TMP"
pids=()
cleanup() {
  kill "${pids[@]}" 2>/dev/null || true
  wait 2>/dev/null || true
  rm -rf "$TMP"
}
trap cleanup EXIT

# mb FIELD PID: a field of smaps_rollup in MB
mb() { awk -v f="$1:" '$1 == f { printf "%.1f", $2 / 1024 }' "/proc/$2/smaps_rollup"; }

fail=0
printf '%-12s %8s %8s %8s\n' page RSS PSS private
for page in "${PAGES[@]}"; do
  run=$TMP/$page
  mkdir -p "$run/rt" "$run/cfg" "$run/labwc"
  chmod 700 "$run/rt"
  (
    export XDG_RUNTIME_DIR=$run/rt XDG_CONFIG_HOME=$run/cfg
    unset WAYLAND_DISPLAY DISPLAY DBUS_SESSION_BUS_ADDRESS LABWC_PID
    exec env WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 \
      labwc -C "$run/labwc" >"$run/labwc.log" 2>&1
  ) &
  pids+=($!)
  sock=
  for _ in $(seq 50); do
    sock=$(ls "$run/rt" 2>/dev/null | grep -m1 -E '^wayland-[0-9]+$' || true)
    [[ -n $sock ]] && break
    sleep 0.1
  done
  [[ -n $sock ]] || { echo "ERROR: labwc did not start, see $run/labwc.log" >&2; exit 2; }
  (
    export XDG_RUNTIME_DIR=$run/rt XDG_CONFIG_HOME=$run/cfg WAYLAND_DISPLAY=$sock GDK_BACKEND=wayland
    # no portals or gvfs: they would start helpers (FUSE mounts) in this private session
    export GDK_DEBUG=no-portals GIO_USE_VFS=local
    unset DISPLAY DBUS_SESSION_BUS_ADDRESS
    exec dbus-run-session -- sh -c 'echo $$ >"$0/pid"; exec "$@"' "$run" "$BIN" --page "$page"
  ) >"$run/app.log" 2>&1 &
  pids+=($!)
  sleep "$WAIT"
  pid=$(cat "$run/pid" 2>/dev/null || true)
  if [[ -z $pid || ! -e /proc/$pid ]]; then
    echo "ERROR: $page: the app is not running, see $run/app.log" >&2
    cat "$run/app.log" >&2
    exit 2
  fi
  rss=$(mb Rss "$pid")
  pss=$(mb Pss "$pid")
  priv=$(awk '$1 ~ /^Private_(Clean|Dirty):$/ { s += $2 } END { printf "%.1f", s / 1024 }' "/proc/$pid/smaps_rollup")
  printf '%-12s %8s %8s %8s MB\n' "$page" "$rss" "$pss" "$priv"
  awk -v r="$rss" -v m="$MAX_RSS" 'BEGIN { exit !(r > m) }' && { echo "  over $MAX_RSS MB RSS"; fail=1; }
  kill "$pid" 2>/dev/null || true
  kill "${pids[@]}" 2>/dev/null || true
  wait 2>/dev/null || true
  pids=()
done
exit $fail
