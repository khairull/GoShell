#!/usr/bin/env bash
set -euo pipefail

export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="$HOME/.cache/goshell-linux-target"

cd /mnt/d/claude/shell/goshell-linux
echo "=== Menjalankan tes integrasi goshell-core (SSH/SFTP/Proxy/Nextcloud/Team) ==="
cargo test -p goshell-core --tests
