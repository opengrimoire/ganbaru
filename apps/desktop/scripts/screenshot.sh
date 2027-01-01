#!/usr/bin/env bash
# Starts a command, waits, and saves a picture of the display. Run it inside in-display.sh.
#
# Usage: screenshot.sh FILE SECONDS COMMAND [ARGUMENT...]
#
# It fails when the command ends before the picture.
set -euo pipefail

if [ $# -lt 3 ]; then
  echo "usage: $0 FILE SECONDS COMMAND [ARGUMENT...]" >&2
  exit 64
fi
file=$1
seconds=$2
shift 2
: "${GANBARU_SEAT_DISPLAY:?run this script inside in-display.sh}"

"$@" &
app=$!
trap 'kill "$app" 2>/dev/null || true' EXIT
sleep "$seconds"
if ! kill -0 "$app" 2>/dev/null; then
  status=0
  wait "$app" || status=$?
  echo "the command ended before the picture, with code $status" >&2
  exit $((status == 0 ? 1 : status))
fi
size=$(DISPLAY=$GANBARU_SEAT_DISPLAY xdotool getdisplaygeometry | tr ' ' x)
ffmpeg -loglevel error -y -f x11grab -draw_mouse 0 -video_size "$size" -i "$GANBARU_SEAT_DISPLAY" -frames:v 1 "$file"
kill "$app"
wait "$app" 2>/dev/null || true
