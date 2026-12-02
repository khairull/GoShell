#!/usr/bin/env bash
set -euo pipefail

export PATH="$HOME/.cargo/bin:$PATH"

echo "=== 1. Sistem Operasi & GLIBC ==="
grep -E '^(PRETTY_NAME|VERSION_ID)=' /etc/os-release
ldd --version | head -n 1
uname -r -m

echo ""
echo "=== 2. Compiler & Alat Pemaketan ==="
gcc --version | head -n 1
clang --version | head -n 1
cmake --version | head -n 1
dpkg-deb --version | head -n 1
echo "patchelf: $(patchelf --version)"

echo ""
echo "=== 3. Pustaka Sistem Tauri 2 & Linux Desktop (pkg-config) ==="
for pkg in webkit2gtk-4.1 gtk+-3.0 ayatana-appindicator3-0.1 librsvg-2.0 libsecret-1 libudev; do
    printf "  %-28s : %s\n" "$pkg" "$(pkg-config --modversion "$pkg")"
done

echo ""
echo "=== 4. Toolchain Rust & Node.js ==="
rustc --version
cargo --version
echo "node: $(node -v)"
echo "npm : $(npm -v)"

echo ""
echo "=== 5. Status GUI Linux (WSLg) ==="
echo "WAYLAND_DISPLAY=${WAYLAND_DISPLAY:-<kosong>}"
echo "DISPLAY=${DISPLAY:-<kosong>}"
echo "XDG_RUNTIME_DIR=${XDG_RUNTIME_DIR:-<kosong>}"
ls -ld /mnt/wslg 2>/dev/null || echo "/mnt/wslg tidak ditemukan"

echo ""
echo "=== 6. Pemakaian Ruang Disk ==="
df -h / /mnt/c /mnt/d
