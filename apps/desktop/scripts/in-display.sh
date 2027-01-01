#!/usr/bin/env bash
# Runs a command in a display that nobody sees, with its own session bus and runtime folder.
#
# Usage: in-display.sh xvfb|weston|xwayland COMMAND [ARGUMENT...]
#
#   xvfb      The command sees an X11 display.
#   weston    The command sees a Wayland display. Weston runs inside Xvfb, so that it has a real seat.
#   xwayland  The command sees the X11 display of that Weston.
#
# GANBARU_SEAT_DISPLAY names the Xvfb display, for input and screenshots in every mode.
# GANBARU_DISPLAY_SIZE changes the size, for example 1280x900.
# GANBARU_XWAYLAND names the Xwayland program, when it is not installed in the system.
# The exit code is the one of the command.
set -euo pipefail

if [ $# -lt 2 ]; then
  echo "usage: $0 xvfb|weston|xwayland COMMAND [ARGUMENT...]" >&2
  exit 64
fi
mode=$1
shift
size=${GANBARU_DISPLAY_SIZE:-1280x900}
work=$(mktemp -d "${TMPDIR:-/tmp}/ganbaru-display.XXXXXX")
pids=()

cleanup() {
  for pid in "${pids[@]}"; do kill "$pid" 2>/dev/null || true; done
  for pid in "${pids[@]}"; do wait "$pid" 2>/dev/null || true; done
  rm -rf "$work"
}
trap cleanup EXIT

# Waits up to ten seconds for a condition.
wait_for() {
  local what=$1
  shift
  for _ in $(seq 100); do
    if "$@"; then return 0; fi
    sleep 0.1
  done
  echo "$what did not start" >&2
  cat "$work"/*.log >&2 || true
  exit 70
}

export XDG_RUNTIME_DIR=$work/runtime
mkdir -m 700 "$XDG_RUNTIME_DIR"
unset DISPLAY WAYLAND_DISPLAY

Xvfb -displayfd 3 -screen 0 "${size}x24" -nolisten tcp 3>"$work/display" >"$work/xvfb.log" 2>&1 &
pids+=($!)
wait_for Xvfb test -s "$work/display"
GANBARU_SEAT_DISPLAY=:$(cat "$work/display")
export GANBARU_SEAT_DISPLAY

case $mode in
  xvfb)
    export DISPLAY=$GANBARU_SEAT_DISPLAY
    ;;
  weston | xwayland)
    options=()
    if [ "$mode" = xwayland ]; then
      printf "[xwayland]\npath=%s\n" "${GANBARU_XWAYLAND:-$(command -v Xwayland || true)}" >"$work/weston.ini"
      options+=(--xwayland --config="$work/weston.ini")
    fi
    DISPLAY=$GANBARU_SEAT_DISPLAY weston --backend=x11-backend.so --shell=kiosk --renderer=pixman \
      --width="${size%x*}" --height="${size#*x}" --socket=ganbaru --idle-time=0 "${options[@]}" >"$work/weston.log" 2>&1 &
    pids+=($!)
    wait_for Weston test -S "$XDG_RUNTIME_DIR/ganbaru"
    if [ "$mode" = weston ]; then
      # An absolute path stays valid when the command gets another runtime folder.
      export WAYLAND_DISPLAY=$XDG_RUNTIME_DIR/ganbaru
    else
      wait_for XWayland grep -q "xserver listening on display" "$work/weston.log"
      DISPLAY=$(sed -n 's/.*xserver listening on display \(:[0-9]*\).*/\1/p' "$work/weston.log" | head -1)
      export DISPLAY
    fi
    ;;
  *)
    echo "unknown display: $mode" >&2
    exit 64
    ;;
esac

status=0
dbus-run-session -- "$@" || status=$?
exit "$status"
