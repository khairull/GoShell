#!/usr/bin/env bash
set -uo pipefail
export DISPLAY="${DISPLAY:-:0}"

echo "=== Monitor Xwayland (xwininfo -root) ==="
xwininfo -root | grep -E 'Width|Height|geometry' || true

TEST_DATA_DIR="$(mktemp -d /tmp/goshell-pos-XXXXXX)"
chmod 0700 "$TEST_DATA_DIR"
GOSHELL_DATA_DIR="$TEST_DATA_DIR" /usr/bin/goshell >/tmp/goshell-pos.log 2>&1 &
APP_PID=$!
sleep 6

WIN="$(xdotool search --pid "$APP_PID" --name 'GoShell' 2>/dev/null | tail -n 1)"
if [ -n "$WIN" ]; then
  echo "=== xwininfo GoShell (ID: $WIN) ==="
  xwininfo -id "$WIN"
  echo "=== xprop _NET_WM_STATE ==="
  xprop -id "$WIN" _NET_WM_STATE _NET_FRAME_EXTENTS WM_NORMAL_HINTS 2>/dev/null || true
else
  echo "Jendela tidak ditemukan"
fi

kill -TERM "$APP_PID" 2>/dev/null || true
wait "$APP_PID" 2>/dev/null || true
rm -rf "$TEST_DATA_DIR"
