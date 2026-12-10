#!/usr/bin/env bash
# AGEN-AI: bangun goshell-bridge (rilis) dan taruh sebagai externalBin Tauri, supaya paket .deb/.AppImage memasangnya
# di samping biner aplikasi (/usr/bin/goshell-bridge). Dipanggil dari wsl-build-deb.sh / wsl-build-appimage.sh di
# folder kerja repo. Hasilnya (src-tauri/binaries/) tidak di-commit.
set -euo pipefail
TRIPLE="$(rustc -vV | sed -n 's/^host: //p')"
cargo build --release --locked -p goshell-bridge
mkdir -p src-tauri/binaries
install -m 0755 "${CARGO_TARGET_DIR:-target}/release/goshell-bridge" "src-tauri/binaries/goshell-bridge-$TRIPLE"
echo "=== goshell-bridge siap: src-tauri/binaries/goshell-bridge-$TRIPLE ==="
