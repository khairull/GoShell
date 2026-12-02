#!/usr/bin/env bash
set -euo pipefail

export DEBIAN_FRONTEND=noninteractive

echo "[1/5] Menyiapkan akun pengguna default 'goshell'..."
if ! id -u goshell >/dev/null 2>&1; then
    useradd -m -s /bin/bash -G sudo,adm,dialout goshell
fi
echo "goshell ALL=(ALL) NOPASSWD:ALL" > /etc/sudoers.d/goshell
chmod 0440 /etc/sudoers.d/goshell

cat > /etc/wsl.conf <<'EOF'
[user]
default = goshell

[interop]
enabled = true
appendWindowsPath = false
EOF

echo "[2/5] Memperbarui indeks paket APT Ubuntu 22.04..."
apt-get update -y

echo "[3/5] Memasang dependensi sistem, WebKitGTK 4.1, Secret Service, dan pemaketan .deb..."
apt-get install -y --no-install-recommends \
    ca-certificates \
    curl \
    gnupg \
    git \
    xz-utils \
    unzip \
    file \
    build-essential \
    clang \
    cmake \
    pkg-config \
    patchelf \
    dpkg-dev \
    fakeroot \
    libwebkit2gtk-4.1-dev \
    libgtk-3-dev \
    libayatana-appindicator3-dev \
    librsvg2-dev \
    libsecret-1-dev \
    libudev-dev \
    libssl-dev \
    dbus-x11 \
    gnome-keyring \
    libsecret-tools \
    xdg-utils \
    xauth \
    wl-clipboard \
    xclip \
    libgl1-mesa-dri \
    fonts-dejavu-core \
    fonts-noto-color-emoji

echo "[4/5] Memasang Node.js 22 LTS resmi..."
mkdir -p /etc/apt/keyrings
if [ ! -f /etc/apt/keyrings/nodesource.gpg ]; then
    curl -fsSL https://deb.nodesource.com/gpgkey/nodesource-repo.gpg.key \
        | gpg --dearmor -o /etc/apt/keyrings/nodesource.gpg
fi
echo "deb [signed-by=/etc/apt/keyrings/nodesource.gpg] https://deb.nodesource.com/node_22.x nodistro main" \
    > /etc/apt/sources.list.d/nodesource.list
apt-get update -y
apt-get install -y --no-install-recommends nodejs

echo "[5/5] Membersihkan cache APT untuk menghemat ruang disk..."
apt-get clean
rm -rf /var/lib/apt/lists/*

echo "Selesai memasang paket sistem dan Node.js $(node -v) / npm $(npm -v)."
