#!/bin/bash
# Installs the build tools in a Debian 12 container. Run this inside the container as root.
set -euo pipefail

RUST=1.96.0
MESON=1.13.1

export DEBIAN_FRONTEND=noninteractive
apt-get update -q
apt-get install -qy --no-install-recommends \
    binutils ca-certificates curl g++ gcc hwdata make nasm ninja-build pkg-config \
    python3-jinja2 python3-pip python3-venv xz-utils \
    libasound2-dev libdrm-dev libegl-dev libfast-float-dev libpulse-dev libva-dev libvulkan-dev

# mpv needs a newer meson than the one in Debian 12.
python3 -m venv --system-site-packages /opt/meson
/opt/meson/bin/pip install -q "meson==$MESON"
ln -sf /opt/meson/bin/meson /usr/local/bin/meson

curl -fsSL https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain "$RUST"
