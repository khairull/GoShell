#!/usr/bin/env bash
set -euo pipefail

SRC_DIR="/mnt/d/claude/shell/goshell-linux"
# Berkas .deb bisa diberikan sebagai argumen; tanpa argumen, ambil versi TERTINGGI di dist-deb/
# (bukan berkas pertama menurut abjad — dist-deb/ bisa berisi beberapa versi).
DEB_FILE="${1:-$(ls -1 "$SRC_DIR/dist-deb"/*.deb 2>/dev/null | sort -V | tail -n 1 || true)}"

if [ -z "$DEB_FILE" ] || [ ! -f "$DEB_FILE" ]; then
  echo "ERROR: Berkas .deb belum tersedia di $SRC_DIR/dist-deb" >&2
  exit 1
fi

echo "=== 1. Memasang paket .deb melalui apt-get ==="
TMP_DEB="/tmp/$(basename "$DEB_FILE")"
cp -f "$DEB_FILE" "$TMP_DEB"
chmod 0644 "$TMP_DEB"
sudo DEBIAN_FRONTEND=noninteractive apt-get install -y --reinstall "$TMP_DEB"
rm -f "$TMP_DEB"

echo "=== 2. Memeriksa status dpkg & binari /usr/bin/goshell ==="
dpkg -s go-shell | grep -E '^(Package|Status|Version|Architecture|Depends|Recommends|Description):'
command -v goshell
ls -lh /usr/bin/goshell
cat /usr/share/applications/GoShell.desktop

echo "=== 3. Memeriksa tautan pustaka dinamis (ldd) ==="
MISSING="$(ldd /usr/bin/goshell | grep 'not found' || true)"
if [ -n "$MISSING" ]; then
  echo "ERROR: Pustaka dinamis tidak ditemukan:" >&2
  echo "$MISSING" >&2
  exit 1
fi
echo "Seluruh pustaka dinamis terpenuhi. Ketergantungan libssl sistem:"
ldd /usr/bin/goshell | grep -i ssl || echo "(Nol ketergantungan libssl/OpenSSL sistem — murni rustls!)"

echo "=== 4. Uji jalan GUI /usr/bin/goshell di WSLg dengan direktori data terisolasi ==="
TEST_DATA_DIR="$(mktemp -d /tmp/goshell-smoke-XXXXXX)"
chmod 0700 "$TEST_DATA_DIR"
trap 'rm -rf "$TEST_DATA_DIR"' EXIT

GOSHELL_DATA_DIR="$TEST_DATA_DIR" /usr/bin/goshell >/tmp/goshell-smoke.log 2>&1 &
APP_PID=$!
sleep 4

if ! kill -0 "$APP_PID" 2>/dev/null; then
  echo "ERROR: Proses /usr/bin/goshell berhenti lebih awal!" >&2
  cat /tmp/goshell-smoke.log >&2 || true
  exit 1
fi

echo "Proses GoShell GUI berjalan sehat:"
ps -p "$APP_PID" -o pid,comm,rss,etime

kill -TERM "$APP_PID" 2>/dev/null || true
wait "$APP_PID" 2>/dev/null || true
echo "=== Pengujian instalasi .deb dan eksekusi GUI berhasil ==="
