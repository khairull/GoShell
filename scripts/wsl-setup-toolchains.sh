#!/usr/bin/env bash
set -euo pipefail

echo "[1/2] Memasang Rust toolchain (stable, profile minimal agar hemat disk)..."
export RUSTUP_IO_THREADS=1
if [ ! -x "$HOME/.cargo/bin/rustup" ]; then
    TMP_RUSTUP="/tmp/rustup-init"
    curl --proto '=https' --tlsv1.2 --retry 5 --retry-delay 2 --retry-all-errors -fSL \
        https://static.rust-lang.org/rustup/dist/x86_64-unknown-linux-gnu/rustup-init \
        -o "$TMP_RUSTUP"
    chmod +x "$TMP_RUSTUP"
    "$TMP_RUSTUP" -y --default-toolchain stable --profile minimal --no-modify-path
    rm -f "$TMP_RUSTUP"
fi

export PATH="$HOME/.cargo/bin:$PATH"
rustup component add clippy rustfmt

echo "[2/2] Menyiapkan direktori cache kompilasi native Linux..."
mkdir -p "$HOME/.cache/goshell-linux-target"

ENV_MARKER="# goshell-linux-env"
if ! grep -qF "$ENV_MARKER" "$HOME/.bashrc" 2>/dev/null; then
    cat >> "$HOME/.bashrc" <<'EOF'

# goshell-linux-env
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="$HOME/.cache/goshell-linux-target"
EOF
fi

if ! grep -qF "$ENV_MARKER" "$HOME/.profile" 2>/dev/null; then
    cat >> "$HOME/.profile" <<'EOF'

# goshell-linux-env
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="$HOME/.cache/goshell-linux-target"
EOF
fi

echo "Selesai memasang $(rustc --version) & $(cargo --version)."
