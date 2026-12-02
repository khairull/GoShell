#!/usr/bin/env bash
set -euo pipefail

export PATH="$HOME/.cargo/bin:$PATH"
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
  echo "=== Memasang dependensi Node.js (npm install) ==="
  rm -f package-lock.json
  npm install --no-audit --no-fund
  cp -f package-lock.json "$SRC_DIR/package-lock.json"
fi

echo "=== Memeriksa tipe & komponen Svelte 5 (svelte-check) + Vite Build ==="
npm run build

echo "=== Menjalankan pengujian unit frontend & skrip rilis (npm test) ==="
npm test

echo "=== Menyalin hasil dist/ ke repositori utama ==="
mkdir -p "$SRC_DIR/dist"
rsync -a --delete "$WORK_DIR/dist/" "$SRC_DIR/dist/"
echo "=== Build & pengujian UI selesai dengan sukses ==="
