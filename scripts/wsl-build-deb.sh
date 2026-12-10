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

# Suntikkan kredensial OAuth Desktop Google saat build jika tersedia di mesin pengembang
# (sama seperti build-windows-installer.ps1; berkas .env tidak pernah disalin ke repositori).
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
  if [ -n "${GOSHELL_GOOGLE_CLIENT_ID:-}" ] && [ -n "${GOSHELL_GOOGLE_CLIENT_SECRET:-}" ]; then
    echo "=== OAuth Desktop Google bawaan (ID + Secret) aktif pada build ini ==="
  else
    echo "PERINGATAN: OAuth Desktop Google tidak lengkap pada $OAUTH_ENV"
  fi
fi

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

echo "=== Membangun paket produksi Tauri (.deb) pada Ubuntu 22.04 LTS (glibc 2.35) ==="
# Versi paket: GOSHELL_VERSION (opsional, mis. build uji tanpa mengubah berkas versi) atau "version" di tauri.conf.json.
VERSION="${GOSHELL_VERSION:-$(node -p "require('./src-tauri/tauri.conf.json').version")}"
# AGEN-AI: goshell-bridge ikut dipaket di samping biner aplikasi (/usr/bin/goshell-bridge)
bash scripts/siapkan-bridge.sh
BRIDGE_CFG='"bundle":{"externalBin":["binaries/goshell-bridge"]}'
if [ -n "${GOSHELL_VERSION:-}" ]; then
  npx tauri build --bundles deb --config "{\"version\":\"$VERSION\",$BRIDGE_CFG}"
else
  npx tauri build --bundles deb --config "{$BRIDGE_CFG}"
fi

DEB_DIR="$CARGO_TARGET_DIR/release/bundle/deb"
# Ambil .deb versi yang baru dibangun. Folder bundle menyimpan .deb dari build sebelumnya,
# jadi jangan memilih berkas pertama menurut abjad (bisa versi lama).
DEB_FILE="$(ls -1 "$DEB_DIR"/*_"$VERSION"_*.deb 2>/dev/null | head -n 1 || true)"

if [ -z "$DEB_FILE" ] || [ ! -f "$DEB_FILE" ]; then
  echo "ERROR: Berkas .deb versi $VERSION tidak ditemukan di $DEB_DIR" >&2
  exit 1
fi

echo "=== Metadata Paket .deb (dpkg-deb -I) ==="
dpkg-deb -I "$DEB_FILE"

echo "=== Isi Paket .deb (dpkg-deb -c) ==="
dpkg-deb -c "$DEB_FILE"
if ! dpkg-deb -c "$DEB_FILE" | grep -Eq "[ /]usr/bin/goshell-bridge$"; then
  echo "ERROR: /usr/bin/goshell-bridge tidak ada di paket" >&2
  exit 1
fi

mkdir -p "$SRC_DIR/dist-deb"
DEB_BASENAME="$(basename "$DEB_FILE")"
cp -f "$DEB_FILE" "$SRC_DIR/dist-deb/$DEB_BASENAME"
(
  cd "$SRC_DIR/dist-deb"
  sha256sum "$DEB_BASENAME" > SHA256SUMS-linux.txt
  # Tanda tangan lama tidak berlaku lagi untuk checksum baru: hapus agar tidak ada pasangan yang tidak cocok
  rm -f SHA256SUMS-linux.txt.sig latest-linux.json
  cat SHA256SUMS-linux.txt
)

echo "=== Paket installer siap di: $SRC_DIR/dist-deb/$DEB_BASENAME ==="
echo "=== Belum ditandatangani. Untuk rilis: node scripts/rilis-linux.mjs --key <kunci-rilis> --base-url <https://.../> ==="
