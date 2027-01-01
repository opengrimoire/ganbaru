#!/usr/bin/env bash
# Starts a command with accessibility on, waits, and prints what a screen reader sees. Run it inside in-display.sh.
#
# Usage: accessibility-tree.sh SECONDS COMMAND [ARGUMENT...]
#
# It fails when the command ends before the tree, and when no application offers one.
set -euo pipefail

if [ $# -lt 2 ]; then
  echo "usage: $0 SECONDS COMMAND [ARGUMENT...]" >&2
  exit 64
fi
seconds=$1
shift

# Applications build their tree only when the bus says that a reader listens.
for property in IsEnabled ScreenReaderEnabled; do
  busctl --user call org.a11y.Bus /org/a11y/bus org.freedesktop.DBus.Properties Set ssv org.a11y.Status "$property" b true >/dev/null
done

"$@" &
app=$!
trap 'kill "$app" 2>/dev/null || true' EXIT
sleep "$seconds"
if ! kill -0 "$app" 2>/dev/null; then
  status=0
  wait "$app" || status=$?
  echo "the command ended before the tree, with code $status" >&2
  exit $((status == 0 ? 1 : status))
fi
python3 -I "$(dirname "${BASH_SOURCE[0]}")/accessibility-tree.py"
