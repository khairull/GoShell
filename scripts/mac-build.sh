#!/usr/bin/env bash
# Build GoShell macOS di Mac (docs/RENCANA-MACOS.md Fase 3–4). Hasil di dist-mac/:
#   GoShell_<versi>_universal.dmg          installer (Apple Silicon + Intel)
#   GoShell_<versi>_universal.app.tar.gz   paket pembaruan otomatis
# Kebutuhan: Xcode Command Line Tools (`xcode-select --install`), Rust (rustup), Node.js 22.
# Tanpa akun Apple Developer: bundle ditandatangani ad-hoc (`signingIdentity: "-"`), tanpa notarisasi.
# Tanda tangan rilis (latest-macos.json) dibuat terpisah dengan scripts/rilis-macos.mjs di mesin yang memegang kunci.
#
#   scripts/mac-build.sh          # tes Rust + build
#   scripts/mac-build.sh --no-test
set -euo pipefail
cd "$(dirname "$0")/.."

run_tests=1
[ "${1:-}" = "--no-test" ] && run_tests=0

command -v cargo >/dev/null || { echo "Rust belum terpasang: https://rustup.rs" >&2; exit 1; }
command -v npm >/dev/null || { echo "Node.js belum terpasang" >&2; exit 1; }
xcode-select -p >/dev/null 2>&1 || { echo "Jalankan dulu: xcode-select --install" >&2; exit 1; }

rustup target add aarch64-apple-darwin x86_64-apple-darwin
npm ci --no-audit --no-fund

# AGEN-AI: goshell-bridge universal dipaket sebagai externalBin → GoShell.app/Contents/MacOS/goshell-bridge
# (ikut ditandatangani ad-hoc bersama bundle). Hasilnya (src-tauri/binaries/) tidak di-commit.
echo "=== Build goshell-bridge (universal) ==="
target_dir="${CARGO_TARGET_DIR:-target}"
for t in aarch64-apple-darwin x86_64-apple-darwin; do
  cargo build --release --locked -p goshell-bridge --target "$t"
done
mkdir -p src-tauri/binaries
lipo -create -output src-tauri/binaries/goshell-bridge-universal-apple-darwin \
  "$target_dir/aarch64-apple-darwin/release/goshell-bridge" \
  "$target_dir/x86_64-apple-darwin/release/goshell-bridge"
# build.rs Tauri memeriksa externalBin per target saat membangun tiap arsitektur (aarch64 & x86_64), lalu bundle
# universal memakai berkas -universal-apple-darwin; ketiganya harus ada.
for t in aarch64-apple-darwin x86_64-apple-darwin; do
  cp -f "$target_dir/$t/release/goshell-bridge" "src-tauri/binaries/goshell-bridge-$t"
done
chmod 0755 src-tauri/binaries/goshell-bridge-*-apple-darwin

if [ "$run_tests" = 1 ]; then
  echo "=== Tes Rust (macOS) ==="
  mkdir -p dist
  [ -f dist/index.html ] || echo "<!doctype html><html><body></body></html>" > dist/index.html
  cargo test -p goshell-core --lib
  # Uji ujung ke ujung bridge memakai biner sungguhan
  GOSHELL_BRIDGE_BIN="$PWD/src-tauri/binaries/goshell-bridge-universal-apple-darwin" cargo test -p goshell
  echo "=== Tes UI & skrip rilis ==="
  npm test
fi

# Sumber pembaruan bawaan
export GOSHELL_UPDATE_URL="${GOSHELL_UPDATE_URL:-https://goshell.elkhair.my.id/mac/latest-macos.json}"

# OAuth Desktop Google bawaan (Google Drive), sama dengan build Linux/Windows. Berkas .env di LUAR repo — tidak pernah
# di-commit: GOSHELL_OAUTH_ENV, atau goshell-google-oauth.env di folder induk repo. Tanpa berkas itu Google Drive tetap
# bisa dipakai dengan Client ID/Secret milik pengguna (diisi di Akun → Google Drive).
OAUTH_ENV="${GOSHELL_OAUTH_ENV:-$(cd .. && pwd)/goshell-google-oauth.env}"
if [ -z "${GOSHELL_GOOGLE_CLIENT_ID:-}" ] && [ -f "$OAUTH_ENV" ]; then
  while IFS='=' read -r k v || [ -n "${k:-}" ]; do
    k="$(printf '%s' "$k" | tr -d '\r' | sed -e 's/^export[[:space:]]*//' | xargs)"
    v="$(printf '%s' "${v:-}" | tr -d '\r' | sed -e 's/^[[:space:]]*//' -e 's/[[:space:]]*$//' -e 's/^"//' -e 's/"$//' -e "s/^'//" -e "s/'$//")"
    case "$k" in
      GOSHELL_GOOGLE_CLIENT_ID) export GOSHELL_GOOGLE_CLIENT_ID="$v" ;;
      GOSHELL_GOOGLE_CLIENT_SECRET) export GOSHELL_GOOGLE_CLIENT_SECRET="$v" ;;
    esac
  done < "$OAUTH_ENV"
fi
if [ -n "${GOSHELL_GOOGLE_CLIENT_ID:-}" ] && [ -n "${GOSHELL_GOOGLE_CLIENT_SECRET:-}" ]; then
  echo "=== OAuth Desktop Google bawaan (ID + Secret) aktif pada build ini ==="
else
  echo "PERINGATAN: OAuth Google bawaan tidak ada ($OAUTH_ENV); Google Drive memakai Client ID milik pengguna"
fi

echo "=== Build universal (.app + .dmg) ==="
npx tauri build --target universal-apple-darwin --bundles app,dmg \
  --config '{"bundle":{"externalBin":["binaries/goshell-bridge"]}}'

version="$(node -p "require('./src-tauri/tauri.conf.json').version")"
bundle="$target_dir/universal-apple-darwin/release/bundle"
app="$bundle/macos/GoShell.app"
[ -x "$app/Contents/MacOS/goshell-bridge" ] || { echo "ERROR: goshell-bridge tidak ada di GoShell.app" >&2; exit 1; }
codesign --verify --deep --strict "$app"
lipo -archs "$app/Contents/MacOS/goshell"
lipo -archs "$app/Contents/MacOS/goshell-bridge"

mkdir -p dist-mac
cp -f "$bundle/dmg/GoShell_${version}_universal.dmg" dist-mac/
# COPYFILE_DISABLE: tanpa berkas AppleDouble (._*), karena updater menuntut arsip berisi tepat satu GoShell.app
COPYFILE_DISABLE=1 tar -czf "dist-mac/GoShell_${version}_universal.app.tar.gz" -C "$bundle/macos" GoShell.app
(cd dist-mac && shasum -a 256 "GoShell_${version}_universal.dmg" "GoShell_${version}_universal.app.tar.gz")
echo "=== Selesai: dist-mac/ ==="
