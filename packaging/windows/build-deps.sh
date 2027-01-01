#!/bin/bash
# Builds libmpv-2.dll and ffmpeg.exe with only the features the app needs.
#
# Usage: build-deps.sh <folder to install to>
#
# Everything is linked into these two files, so they only need what comes with Windows.
set -euo pipefail
source "$(dirname "$0")/../common/sources.sh"

prefix=$(realpath -m "$1")
work=$prefix/build
host=x86_64-w64-mingw32
export PKG_CONFIG_LIBDIR=$prefix/lib/pkgconfig
# GCC does not align the stack for AVX on Windows, which can crash with aligned moves.
export CFLAGS="-O2 -Wa,-muse-unaligned-vector-move" CXXFLAGS="-O2 -Wa,-muse-unaligned-vector-move"
# The posix compilers have the C++ threads that some libraries need.
export CC=$host-gcc-posix CXX=$host-g++-posix

mkdir -p "$work" "$prefix/include"
cat > "$work/meson.ini" <<INI
[binaries]
c = '$CC'
cpp = '$CXX'
ar = '$host-ar'
strip = '$host-strip'
windres = '$host-windres'
dlltool = '$host-dlltool'
nasm = 'nasm'
pkg-config = 'pkg-config'

[properties]
pkg_config_libdir = '$PKG_CONFIG_LIBDIR'

[host_machine]
system = 'windows'
cpu_family = 'x86_64'
cpu = 'x86_64'
endian = 'little'
INI

meson_install() {
    meson setup out --cross-file="$work/meson.ini" --prefix="$prefix" --libdir=lib \
        --buildtype=release --default-library=static --wrap-mode=nodownload \
        -Dc_args="$CFLAGS -I$prefix/include" -Dcpp_args="$CXXFLAGS -I$prefix/include" "$@"
    meson install -C out --quiet
}

cmake_install() {
    local source=$1
    shift
    cmake -S "$source" -B out -G Ninja -DCMAKE_BUILD_TYPE=Release \
        -DCMAKE_SYSTEM_NAME=Windows -DCMAKE_SYSTEM_PROCESSOR=x86_64 \
        -DCMAKE_C_COMPILER="$CC" -DCMAKE_CXX_COMPILER="$CXX" \
        -DCMAKE_RC_COMPILER="$host-windres" \
        -DCMAKE_FIND_ROOT_PATH="$prefix;/usr/$host" \
        -DCMAKE_FIND_ROOT_PATH_MODE_PROGRAM=NEVER \
        -DCMAKE_FIND_ROOT_PATH_MODE_LIBRARY=ONLY -DCMAKE_FIND_ROOT_PATH_MODE_INCLUDE=ONLY \
        -DCMAKE_INSTALL_PREFIX="$prefix" -DCMAKE_INSTALL_LIBDIR=lib \
        -DBUILD_SHARED_LIBS=OFF "$@"
    cmake --build out > /dev/null
    cmake --install out > /dev/null
}

# Builds ffmpeg from the unpacked source in a folder of its own.
ffmpeg_build() {
    local folder=$work/$1
    shift
    rm -rf "$folder"
    mkdir "$folder"
    cd "$folder"
    ../ffmpeg/configure --prefix="$prefix" --enable-gpl --enable-version3 \
        --enable-cross-compile --cross-prefix="$host-" --cc="$CC" --cxx="$CXX" \
        --arch=x86_64 --target-os=mingw32 \
        --pkg-config=pkg-config --pkg-config-flags=--static --extra-ldflags=-static \
        --disable-autodetect --disable-doc --disable-network --disable-debug \
        --disable-everything --enable-protocol=file \
        --enable-demuxer=hls,mov --enable-decoder=h264,hevc,aac \
        --enable-parser=h264,hevc,aac --enable-ffnvcodec "$@"
}

unpack nv-codec-headers
make -s install PREFIX="$prefix"

unpack zlib
make -s -f win32/Makefile.gcc install PREFIX="$host-" CC="$CC" CFLAGS="$CFLAGS" SHARED_MODE=0 \
    BINARY_PATH="$prefix/bin" INCLUDE_PATH="$prefix/include" LIBRARY_PATH="$prefix/lib"

unpack x264
./configure --prefix="$prefix" --host="$host" --cross-prefix="$host-" \
    --enable-static --disable-cli --bit-depth=8 --extra-cflags="$CFLAGS"
make -s -j"$(nproc)" install

unpack x265
# x265 only reads its version from the source archive if git is installed or this is set.
cmake_install source -DGIT_ARCHETYPE=1 -DENABLE_SHARED=OFF -DENABLE_CLI=OFF
# This would make ffmpeg.exe need libgcc_s_seh-1.dll.
sed -i 's/ -lgcc_s\>//g' "$PKG_CONFIG_LIBDIR/x265.pc"

unpack svt-av1
cmake_install . -DBUILD_APPS=OFF

unpack libwebp
cmake_install . -DWEBP_BUILD_{ANIM_UTILS,CWEBP,DWEBP,GIF2WEBP,IMG2WEBP,VWEBP,WEBPINFO,WEBPMUX,EXTRAS}=OFF

unpack ffmpeg

# The program for saving clips.
ffmpeg_build ffmpeg-program \
    --disable-ffplay --disable-ffprobe \
    --enable-zlib --enable-libx264 --enable-libx265 --enable-libsvtav1 --enable-libwebp \
    --enable-nvenc \
    --enable-protocol=pipe --enable-indev=lavfi \
    --enable-demuxer=image2,image_png_pipe --enable-decoder=png,wrapped_avframe \
    --enable-parser=png \
    --enable-muxer=mp4,webp,gif,image2,null \
    --enable-encoder=h264_nvenc,hevc_nvenc,av1_nvenc,libx264,libx265,libsvtav1 \
    --enable-encoder=libwebp,gif,png,wrapped_avframe \
    --enable-filter=color,format,fps,palettegen,paletteuse,scale,setparams,setpts,split,trim
make -s -j"$(nproc)" ffmpeg.exe
install -D -t "$prefix/bin" ffmpeg.exe

# The libraries for playing videos, which become part of libmpv.
ffmpeg_build ffmpeg-libraries --disable-programs \
    --enable-nvdec --enable-hwaccel=h264_nvdec,hevc_nvdec \
    --enable-d3d11va --enable-hwaccel=h264_d3d11va,h264_d3d11va2,hevc_d3d11va,hevc_d3d11va2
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
# Headers that do not depend on the system. The Vulkan ones are needed even with Vulkan off.
ln -sfn -t "$prefix/include" /usr/include/{fast_float,vulkan,vk_video}
meson_install -Dauto_features=disabled -Ddemos=false
# libplacebo has C++ code, but its .pc file does not list the C++ library.
sed -i 's/^Libs: .*/& -lstdc++/' "$PKG_CONFIG_LIBDIR/libplacebo.pc"

# Without Vulkan, which would keep the app from opening on PCs that have no vulkan-1.dll.
unpack mpv
# Hardware decoding uses this file, but mpv only builds it for a Direct3D or Vulkan output.
perl -0pi -e "s|^if .*\n(?=.*video/out/gpu/d3d11_helpers.c)|if win32\n|m or die" meson.build
meson_install --default-library=shared -Dprefer_static=true -Dauto_features=disabled \
    -Dcplayer=false -Dlibmpv=true -Dbuild-date=false \
    -Dgl=enabled -Dplain-gl=enabled -Dwasapi=enabled -Dwin32-threads=enabled \
    -Dd3d-hwaccel=enabled -Dcuda-hwaccel=enabled -Dcuda-interop=enabled \
    -Dc_link_args="-static"
"$host-strip" "$prefix/bin/libmpv-2.dll" "$prefix/bin/ffmpeg.exe"
