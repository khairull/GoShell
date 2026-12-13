#!/usr/bin/env bash
# Pemeriksaan branch `macos` dari WSL (tanpa Mac): UI (svelte-check + vite build + npm test), ikon .icns, dan tes
# Rust Linux agar perubahan untuk macOS tidak merusak build Linux. Kompilasi silang ke macOS: lihat
# docs/RENCANA-MACOS.md §5.
#   scripts/wsl-check-macos.sh            # UI + ikon + cargo test (Linux)
#   scripts/wsl-check-macos.sh ui         # UI saja
#   scripts/wsl-check-macos.sh rust       # cargo test saja
#   scripts/wsl-check-macos.sh mac        # cargo check untuk aarch64/x86_64-apple-darwin (+ tes) lewat Zig
#                                         # (butuh ~/.local/zig dan `cargo install cargo-zigbuild`)
set -euo pipefail

export PATH="$HOME/.cargo/bin:$HOME/.local/zig:$PATH"
export CARGO_TARGET_DIR="$HOME/.cache/goshell-macos-target"
SRC_DIR="/mnt/d/claude/shell/goshell-macos"
WORK_DIR="$HOME/work/goshell-macos"
what="${1:-all}"

if [ "$what" = all ] || [ "$what" = ui ]; then
  mkdir -p "$WORK_DIR"
  rsync -a --delete \
    --exclude '.git' --exclude 'node_modules' --exclude 'dist' --exclude 'dist-deb' --exclude 'target' \
    "$SRC_DIR/" "$WORK_DIR/"
  cd "$WORK_DIR"
  if [ ! -d node_modules ]; then
    echo "=== Memasang dependensi Node.js sesuai package-lock.json (npm ci) ==="
    npm ci --no-audit --no-fund
  fi
  if [ ! -f "$SRC_DIR/src-tauri/icons/icon.icns" ]; then
    echo "=== Membuat icons/icon.icns dari icon.png ==="
    tmp="$(mktemp -d)"
    npx tauri icon src-tauri/icons/icon.png -o "$tmp" >/dev/null
    cp "$tmp/icon.icns" "$SRC_DIR/src-tauri/icons/icon.icns"
    rm -rf "$tmp"
  fi
  echo "=== svelte-check + vite build ==="
  npm run build
  echo "=== npm test ==="
  npm test
  mkdir -p "$SRC_DIR/dist"
  rsync -a --delete "$WORK_DIR/dist/" "$SRC_DIR/dist/"
fi

if [ "$what" = all ] || [ "$what" = rust ]; then
  cd "$SRC_DIR"
  mkdir -p dist
  [ -f dist/index.html ] || echo "<!doctype html><html><body></body></html>" > dist/index.html
  echo "=== cargo test -p goshell (Linux, termasuk uji ujung ke ujung goshell-bridge) ==="
  cargo build -p goshell-bridge
  GOSHELL_BRIDGE_BIN="$CARGO_TARGET_DIR/debug/goshell-bridge" cargo test -p goshell
fi
if [ "$what" = mac ]; then
  cd "$SRC_DIR"
  mkdir -p dist
  [ -f dist/index.html ] || echo "<!doctype html><html><body></body></html>" > dist/index.html
  # Hanya pemeriksaan tipe/borrow (tanpa link): SDK Apple tidak tersedia di Linux
  for t in aarch64-apple-darwin x86_64-apple-darwin; do
    echo "=== cargo-zigbuild check --target $t ==="
    MACOSX_DEPLOYMENT_TARGET=12.0 cargo-zigbuild check --target "$t" -p goshell -p goshell-bridge --all-targets
  done
fi
echo "=== Selesai ==="
