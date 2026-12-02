#!/usr/bin/env bash
# Pastikan GoShell tersambung ke socket X11 (Xwayland) dan bukan langsung ke Wayland WSLg.
set -uo pipefail

TEST_DATA_DIR="$(mktemp -d /tmp/goshell-sock-XXXXXX)"
chmod 0700 "$TEST_DATA_DIR"
trap 'rm -rf "$TEST_DATA_DIR"' EXIT

GOSHELL_DATA_DIR="$TEST_DATA_DIR" /usr/bin/goshell >/dev/null 2>&1 &
APP_PID=$!
sleep 5

INODES="$(ls -l /proc/$APP_PID/fd 2>/dev/null | grep -o 'socket:\[[0-9]*\]' | grep -o '[0-9]*' | sort -u)"
X11=0
WAYLAND=0
for ino in $INODES; do
  PEER_LINE="$(ss -xp 2>/dev/null | grep -w "$ino" || true)"
  echo "$PEER_LINE" | grep -q 'X11-unix\|\.X11' && X11=$((X11+1))
  echo "$PEER_LINE" | grep -q 'wayland-0' && WAYLAND=$((WAYLAND+1))
done
# Cara langsung: cek koneksi abstrak/berkas yang terkait
echo "--- Koneksi unix yang memuat X11 / wayland ---"
ss -xp 2>/dev/null | grep "pid=$APP_PID," | grep -E 'X11|wayland' || echo "(tidak ada baris yang cocok pada sisi klien)"
echo "Socket X11 terhubung: $X11 · Socket Wayland terhubung: $WAYLAND"

kill -TERM "$APP_PID" 2>/dev/null || true
wait "$APP_PID" 2>/dev/null || true
