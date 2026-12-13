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
chmod 0755 src-tauri/binaries/goshell-bridge-universal-apple-darwin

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

# Sumber pembaruan bawaan; Google Drive sengaja tidak dibangun (macOS memakai GoCloud/Nextcloud saja)
export GOSHELL_UPDATE_URL="${GOSHELL_UPDATE_URL:-https://goshell.elkhair.my.id/mac/latest-macos.json}"
unset GOSHELL_GOOGLE_CLIENT_ID GOSHELL_GOOGLE_CLIENT_SECRET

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
