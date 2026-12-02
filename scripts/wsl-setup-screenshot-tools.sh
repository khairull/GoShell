#!/usr/bin/env bash
# Pasang alat tangkapan layar X11 untuk diagnosis jendela WebKitGTK di WSLg.
set -euo pipefail
if ! command -v xwd >/dev/null 2>&1 || ! command -v convert >/dev/null 2>&1 || ! command -v xdotool >/dev/null 2>&1; then
  sudo DEBIAN_FRONTEND=noninteractive apt-get update -qq
  sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -qq x11-apps x11-utils imagemagick xdotool >/dev/null
fi
command -v xwd convert xdotool xwininfo
