#!/usr/bin/env bash
set -euo pipefail

export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="$HOME/.cache/goshell-linux-target"

WORK_DIR="$HOME/work/goshell-linux"
SRC_DIR="/mnt/d/claude/shell/goshell-linux"

mkdir -p "$WORK_DIR"
rsync -a --delete \
  --exclude '.git' \
  --exclude 'node_modules' \
  --exclude 'dist' \
  --exclude 'dist-deb' \
  --exclude 'target' \
  "$SRC_DIR/" "$WORK_DIR/"

cd "$WORK_DIR"

if [ ! -d node_modules ]; then
  npm install --no-audit --no-fund
fi

OAUTH_ENV="/mnt/d/claude/shell/goshell-google-oauth.env"
if [ -z "${GOSHELL_GOOGLE_CLIENT_ID:-}" ] && [ -f "$OAUTH_ENV" ]; then
  while IFS='=' read -r k v || [ -n "${k:-}" ]; do
    k="$(printf '%s' "$k" | tr -d '\r' | sed -e 's/^export[[:space:]]\+//' | xargs)"
    v="$(printf '%s' "${v:-}" | tr -d '\r' | sed -e 's/^[[:space:]]*//' -e 's/[[:space:]]*$//' -e 's/^"//' -e 's/"$//' -e "s/^'//" -e "s/'$//")"
    case "$k" in
      GOSHELL_GOOGLE_CLIENT_ID) export GOSHELL_GOOGLE_CLIENT_ID="$v" ;;
      GOSHELL_GOOGLE_CLIENT_SECRET) export GOSHELL_GOOGLE_CLIENT_SECRET="$v" ;;
    esac
  done < "$OAUTH_ENV"
fi

echo "=== Membangun paket portabel AppImage (.AppImage) pada Ubuntu 22.04 LTS ==="
# AGEN-AI: goshell-bridge ikut dipaket di samping biner aplikasi
bash scripts/siapkan-bridge.sh
# Sumber pembaruan bawaan: alamat manifest latest-linux.json (kunci publiknya ada di src-tauri/release-public-key.pub).
# Diambil dari GOSHELL_UPDATE_URL atau berkas di luar repo /mnt/d/claude/shell/goshell-linux-release.env.
RELEASE_ENV="/mnt/d/claude/shell/goshell-linux-release.env"
if [ -z "${GOSHELL_UPDATE_URL:-}" ] && [ -f "$RELEASE_ENV" ]; then
  v="$(grep -E '^[[:space:]]*(export[[:space:]]+)?GOSHELL_UPDATE_URL=' "$RELEASE_ENV" | tail -n 1 | cut -d= -f2- | tr -d '\r\"'\'' ' || true)"
  [ -n "$v" ] && export GOSHELL_UPDATE_URL="$v"
fi
if [ -n "${GOSHELL_UPDATE_URL:-}" ]; then
  case "$GOSHELL_UPDATE_URL" in https://*) ;; *) echo "ERROR: GOSHELL_UPDATE_URL harus HTTPS" >&2; exit 1 ;; esac
  echo "=== Pembaruan otomatis aktif: $GOSHELL_UPDATE_URL ==="
else
  echo "PERINGATAN: GOSHELL_UPDATE_URL kosong; build ini tanpa sumber pembaruan bawaan"
fi

NO_STRIP=true npx tauri build --bundles appimage --config '{"bundle":{"externalBin":["binaries/goshell-bridge"]}}'

APP_DIR="$CARGO_TARGET_DIR/release/bundle/appimage"
APP_FILE="$(ls -1 "$APP_DIR"/*.AppImage 2>/dev/null | head -n 1 || true)"

if [ -z "$APP_FILE" ] || [ ! -f "$APP_FILE" ]; then
  echo "ERROR: Berkas .AppImage tidak ditemukan di $APP_DIR" >&2
  exit 1
fi

mkdir -p "$SRC_DIR/dist-deb"
APP_BASENAME="$(basename "$APP_FILE")"
cp -f "$APP_FILE" "$SRC_DIR/dist-deb/$APP_BASENAME"
chmod +x "$SRC_DIR/dist-deb/$APP_BASENAME"
(
  cd "$SRC_DIR/dist-deb"
  sha256sum *.deb *.AppImage 2>/dev/null > SHA256SUMS-linux.txt || sha256sum "$APP_BASENAME" > SHA256SUMS-linux.txt
  cat SHA256SUMS-linux.txt
)

echo "=== Paket AppImage siap di: $SRC_DIR/dist-deb/$APP_BASENAME ==="
