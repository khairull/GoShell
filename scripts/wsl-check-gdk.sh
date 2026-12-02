#!/usr/bin/env bash
# Jalankan GoShell beberapa detik di WSLg dan tangkap stderr untuk memeriksa peringatan GTK/GDK.
set -uo pipefail

DURATION="${1:-10}"
TEST_DATA_DIR="$(mktemp -d /tmp/goshell-gdk-XXXXXX)"
LOG="/tmp/goshell-gdk.log"
chmod 0700 "$TEST_DATA_DIR"
trap 'rm -rf "$TEST_DATA_DIR"' EXIT

GOSHELL_DATA_DIR="$TEST_DATA_DIR" /usr/bin/goshell >"$LOG" 2>&1 &
APP_PID=$!
sleep "$DURATION"

if kill -0 "$APP_PID" 2>/dev/null; then
  echo "Proses berjalan sehat setelah ${DURATION} detik."
  echo "--- Variabel lingkungan proses ---"
  tr '\0' '\n' < "/proc/$APP_PID/environ" | grep -E '^(GDK_BACKEND|WEBKIT_DISABLE_DMABUF_RENDERER|NO_AT_BRIDGE|DISPLAY|WAYLAND_DISPLAY)=' || true
  kill -TERM "$APP_PID" 2>/dev/null || true
  wait "$APP_PID" 2>/dev/null || true
else
  echo "ERROR: proses berhenti lebih awal" >&2
fi

echo "--- stderr/stdout aplikasi ---"
cat "$LOG"
COUNT="$(grep -c 'Gdk-CRITICAL' "$LOG" || true)"
echo "--- Jumlah Gdk-CRITICAL: ${COUNT} ---"
