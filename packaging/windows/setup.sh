#!/bin/bash
# Installs the build tools in a Debian 13 container. Run this inside the container as root.
set -euo pipefail

RUST=1.96.0

export DEBIAN_FRONTEND=noninteractive
apt-get update -q
apt-get install -qy --no-install-recommends \
    ca-certificates cmake curl gcc libc6-dev make meson nasm ninja-build pkg-config \
    python3-jinja2 xz-utils zip libfast-float-dev libvulkan-dev \
    g++-mingw-w64-x86-64-posix gcc-mingw-w64-x86-64-posix mingw-w64-tools

curl -fsSL https://sh.rustup.rs | sh -s -- -y --profile minimal \
    --default-toolchain "$RUST" --target x86_64-pc-windows-gnu
