#!/usr/bin/env bash
# Jalankan GoShell dengan variabel lingkungan tambahan, tangkap jendelanya, simpan PNG ke folder output.
# Pemakaian: wsl-shot.sh <nama-output> [VAR=nilai ...]
set -uo pipefail

NAME="${1:?nama output}"
shift
OUT_DIR="/mnt/c/Users/csirt-lenovo/.gemini/antigravity/brain/f5a8c723-aeb8-4120-9909-db1459fc7158/scratch"
mkdir -p "$OUT_DIR"

pkill -x goshell 2>/dev/null || true
sleep 1

TEST_DATA_DIR="$(mktemp -d /tmp/goshell-shot-XXXXXX)"
chmod 0700 "$TEST_DATA_DIR"
LOG="/tmp/goshell-shot-$NAME.log"

env "$@" GOSHELL_DATA_DIR="$TEST_DATA_DIR" /usr/bin/goshell >"$LOG" 2>&1 &
APP_PID=$!
sleep 9

export DISPLAY="${DISPLAY:-:0}"
WIN="$(xdotool search --pid "$APP_PID" --name 'GoShell' 2>/dev/null | tail -n 1)"
if [ -n "$WIN" ]; then
  xwininfo -id "$WIN" | grep -E 'Width|Height|Map State' || true
  xwd -silent -id "$WIN" -out "/tmp/goshell-$NAME.xwd" && convert "/tmp/goshell-$NAME.xwd" -resize '1100x>' "$OUT_DIR/goshell-$NAME.png" && echo "PNG: $OUT_DIR/goshell-$NAME.png"
  convert "/tmp/goshell-$NAME.xwd" -format 'Warna rata-rata: %[fx:int(255*mean.r)],%[fx:int(255*mean.g)],%[fx:int(255*mean.b)] · deviasi: %[fx:standard_deviation]\n' info: 2>/dev/null || true
else
  echo "Jendela X11 GoShell tidak ditemukan (mungkin Wayland)."
fi

echo "--- log aplikasi ($NAME) ---"
head -n 40 "$LOG"
kill -TERM "$APP_PID" 2>/dev/null || true
wait "$APP_PID" 2>/dev/null || true
rm -rf "$TEST_DATA_DIR"
