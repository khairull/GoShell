#!/usr/bin/env bash
set -euo pipefail

export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="$HOME/.cache/goshell-linux-target"

cd /mnt/d/claude/shell/goshell-linux
mkdir -p dist
[ -f dist/index.html ] || echo "<!doctype html><html><body></body></html>" > dist/index.html

echo "=== Menjalankan cargo test -p goshell (Tauri Linux Backend) ==="
cargo test -p goshell
