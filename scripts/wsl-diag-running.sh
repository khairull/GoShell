#!/usr/bin/env bash
# Diagnosis instance GoShell yang sedang dijalankan pengguna.
set -uo pipefail

echo "--- Binari terpasang ---"
ls -l --time-style=full-iso /usr/bin/goshell
dpkg -s go-shell 2>/dev/null | grep -E '^(Status|Version):'

echo "--- Proses goshell aktif ---"
PIDS="$(pgrep -x goshell || true)"
if [ -z "$PIDS" ]; then
  echo "(tidak ada proses goshell yang berjalan)"
fi
for p in $PIDS; do
  echo "PID=$p mulai: $(ps -o lstart= -p "$p")"
  echo "  exe: $(readlink -f /proc/$p/exe)"
  echo "  env awal:"
  tr '\0' '\n' < "/proc/$p/environ" | grep -E '^(GDK_BACKEND|DISPLAY|WAYLAND_DISPLAY|WSL_DISTRO_NAME|XDG_RUNTIME_DIR)=' | sed 's/^/    /'
  X11="$(ss -xp 2>/dev/null | grep "pid=$p," | grep -c 'X11-unix' || true)"
  echo "  koneksi unix total: $(ss -xp 2>/dev/null | grep -c "pid=$p,")"
done

echo "--- Seat input Xwayland ---"
if command -v xinput >/dev/null 2>&1; then
  DISPLAY="${DISPLAY:-:0}" xinput list 2>&1 | head -n 20
else
  echo "(xinput belum terpasang)"
fi
