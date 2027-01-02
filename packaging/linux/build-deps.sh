#!/bin/bash
# Builds libmpv with only the features needed to play the videos of Steam.
#
# Usage: build-deps.sh <folder to install to>
#
# ffmpeg and the other libraries become part of libmpv. Only libva, libEGL, libpulse and libasound,
# which must match the GPU and the sound server of the PC, come from the system.
set -euo pipefail
source "$(dirname "$0")/../common/sources.sh"

prefix=$(realpath -m "$1")
work=$prefix/build
export PKG_CONFIG_PATH=$prefix/lib/pkgconfig
export CFLAGS=-O2 CXXFLAGS=-O2

meson_install() {
    meson setup out --prefix="$prefix" --libdir=lib --buildtype=release \
        --default-library=static --wrap-mode=nodownload -Db_pie=false "$@"
    meson install -C out --quiet
}

mkdir -p "$work"

unpack nv-codec-headers
make -s install PREFIX="$prefix"

unpack ffmpeg
./configure --prefix="$prefix" --enable-pic --enable-gpl --enable-version3 \
    --disable-autodetect --disable-programs --disable-doc --disable-network \
    --disable-debug --disable-everything \
    --enable-protocol=file \
    --enable-demuxer=hls,mov \
    --enable-decoder=h264,hevc,aac \
    --enable-parser=h264,hevc,aac \
    --enable-libdrm --enable-vaapi --enable-hwaccel=h264_vaapi,hevc_vaapi \
    --enable-ffnvcodec --enable-nvdec --enable-hwaccel=h264_nvdec,hevc_nvdec
make -s -j"$(nproc)" install

unpack freetype
meson_install -Dbrotli=disabled -Dbzip2=disabled -Dharfbuzz=disabled -Dpng=disabled \
    -Dzlib=internal

unpack fribidi
meson_install -Dbin=false -Ddocs=false -Dtests=false

unpack harfbuzz
meson_install -Dauto_features=disabled

unpack libass
meson_install -Dauto_features=disabled -Drequire-system-font-provider=false

unpack libplacebo
meson_install -Dauto_features=disabled -Ddemos=false
# libplacebo has C++ code, but its .pc file does not list the C++ library.
sed -i 's/^Libs: .*/& -lstdc++/' "$prefix/lib/pkgconfig/libplacebo.pc"

# mpv needs this to use VA-API.
unpack libdisplay-info
meson_install

unpack mpv
# Hides the names of the libraries inside, which could get mixed up with another ffmpeg. With
# b_lundef, a missing function fails the build. Otherwise the app would crash during playback.
meson_install --default-library=shared -Dprefer_static=true -Dauto_features=disabled \
    -Db_lundef=true -Dcplayer=false -Dlibmpv=true -Dbuild-date=false \
    -Dgl=enabled -Dplain-gl=enabled -Degl=enabled \
    -Dalsa=enabled -Dpulse=enabled \
    -Ddrm=enabled -Dvaapi=enabled -Dvaapi-drm=enabled \
    -Dcuda-hwaccel=enabled -Dcuda-interop=enabled \
    -Dc_link_args="-Wl,-Bsymbolic -Wl,--exclude-libs,ALL"
strip --strip-unneeded "$(realpath "$prefix/lib/libmpv.so.2")"
