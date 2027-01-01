#!/usr/bin/env bash
# Ends the app in every way while a write runs and a question is open, and then looks for the
# written page in the database.
#
# Usage: exit-test.sh APP PROBE VAULT
#
#   APP    A `ganbaru-gpui` that was built with the `driver` feature.
#   PROBE  The `latency-probe` tool.
#   VAULT  A seeded vault. The test works on copies of it.
set -euo pipefail

if [ $# -ne 3 ]; then
  echo "usage: $0 APP PROBE VAULT" >&2
  exit 64
fi
scripts=$(dirname "$(realpath "$0")")
if [ -z "${GANBARU_SEAT_DISPLAY:-}" ]; then
  exec "$scripts/in-display.sh" xvfb "$0" "$(realpath "$1")" "$(realpath "$2")" "$(realpath "$3")"
fi
app=$1
probe=$2
seed=$3
work=$(mktemp -d "${TMPDIR:-/tmp}/ganbaru-exit.XXXXXX")
trap 'rm -rf "$work"' EXIT
page=0f6e1c1a-5b0e-4a53-9f0c-2d1f6a7b8c01
failures=0
# The app may wait five seconds for writes, and the services need a moment to end.
limit_seconds=30

# Runs the app, ends it with the given command, and checks the page. The variables `display` and
# `wayland` name another display for the app.
check() {
  local way=$1
  shift
  rm -rf "$work/vault" "$work/home"
  cp -r "$seed" "$work/vault"
  mkdir "$work/home"
  DISPLAY=${display-$DISPLAY} WAYLAND_DISPLAY=${wayland:-} \
    HOME=$work/home XDG_CONFIG_HOME=$work/home/config XDG_CACHE_HOME=$work/home/cache \
    XDG_DATA_HOME=$work/home/data GANBARU_GPUI_EXIT_PROBE_PAGE=$page \
    "$app" --vault "$work/vault" >"$work/log" 2>&1 &
  app_pid=$!
  for _ in $(seq 150); do
    if grep -q "the write runs" "$work/log"; then break; fi
    sleep 0.1
  done
  sleep 0.5
  local started=$SECONDS
  "$@"
  local code=0
  (sleep "$limit_seconds" && kill -KILL "$app_pid") 2>/dev/null &
  local limit=$!
  wait "$app_pid" || code=$?
  kill "$limit" 2>/dev/null || true
  local found
  found=$(python3 -I "$scripts/count-pages.py" "$work/vault/ganbaru.sqlite" "$page")
  local question=refused
  if ! grep -q "the question ended with None" "$work/log"; then question="without an answer"; fi
  # Nobody reads the answer any more when the display is gone.
  if [ "$code" = 0 ] && [ "$found" = 1 ] && { [ "$question" = refused ] || [ -n "${display+set}" ]; }; then
    echo "$way: the page is saved, the question is $question, and the app ended after $((SECONDS - started)) s"
  else
    echo "$way: failed with exit code $code and $found saved pages" >&2
    cat "$work/log" >&2
    failures=$((failures + 1))
  fi
}

wait_for_file() {
  for _ in $(seq 100); do
    if [ -s "$1" ] || [ -S "$1" ]; then return 0; fi
    sleep 0.1
  done
  echo "$1 did not appear" >&2
  exit 70
}

close_window() { "$probe" close; }
press_shortcut() { "$probe" press --at 200,200 --shortcut ctrl+shift+q; }
terminate() { kill -TERM "$app_pid"; }
end_session() { kill -KILL "$session_pid"; }

check "Close button" close_window
check "Shortcut" press_shortcut
check "SIGTERM" terminate

# The display server goes away under the app, like at the end of a session.
Xvfb -displayfd 3 -screen 0 1280x900x24 -nolisten tcp 3>"$work/display" >/dev/null 2>&1 &
session_pid=$!
wait_for_file "$work/display"
display=:$(cat "$work/display") check "End of the X11 session" end_session

weston --backend=x11-backend.so --shell=kiosk --renderer=pixman --socket=ganbaru-exit --idle-time=0 >/dev/null 2>&1 &
session_pid=$!
wait_for_file "$XDG_RUNTIME_DIR/ganbaru-exit"
display='' wayland=$XDG_RUNTIME_DIR/ganbaru-exit check "End of the Wayland session" end_session
exit "$((failures > 0))"
