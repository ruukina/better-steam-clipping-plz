# The libraries built for the packages. Sourced by the build scripts.

declare -A URLS HASHES
add() {
    URLS[$1]=$2
    HASHES[$1]=$3
}
add nv-codec-headers \
    https://github.com/FFmpeg/nv-codec-headers/releases/download/n13.0.19.1/nv-codec-headers-13.0.19.1.tar.gz \
    eab9d02d461035a4baded23d4f2e2834e5b17934820b79cea45baaf0c85383eb
add ffmpeg \
    https://ffmpeg.org/releases/ffmpeg-9.1.tar.xz \
    1a4d394ae63d190a526cd052eb4415c156b5c5e2df37efab41a7de0b8fde2433
add freetype \
    https://download.savannah.gnu.org/releases/freetype/freetype-2.14.3.tar.xz \
    36bc4f1cc413335368ee656c42afca65c5a3987e8768cc28cf11ba775e785a5f
add fribidi \
    https://github.com/fribidi/fribidi/releases/download/v1.0.16/fribidi-1.0.16.tar.xz \
    1b1cde5b235d40479e91be2f0e88a309e3214c8ab470ec8a2744d82a5a9ea05c
add harfbuzz \
    https://github.com/harfbuzz/harfbuzz/releases/download/15.2.0/harfbuzz-15.2.0.tar.xz \
    e2ec49090744383cdbe7df808c1cedaafba06a97be8dc4211fe546ba585f12cb
add libass \
    https://github.com/libass/libass/releases/download/0.17.5/libass-0.17.5.tar.xz \
    2dca25c0e0c837ddf00b52011b3f82cac1e4ddd3ad018227806b0c2288864acc
add libplacebo \
    https://github.com/haasn/libplacebo/archive/refs/tags/v7.387.0.tar.gz \
    f9e62d3774a9c4cfd198ec3abaa88294aaade2e31c04d5ab02bcf4abc98b1df5
add libdisplay-info \
    https://gitlab.freedesktop.org/emersion/libdisplay-info/-/releases/0.4.0/downloads/libdisplay-info-0.4.0.tar.xz \
    43b180baa143e2035654759d84e2b2f5ee77d5fe817c423838c7fe59c0d68459
add mpv \
    https://github.com/mpv-player/mpv/archive/refs/tags/v0.42.0.tar.gz \
    bcfebbfa2b65a6d88dc97ea18117831072373e38b5785a2afb874ed4df5070dd
add zlib \
    https://github.com/madler/zlib/releases/download/v1.4/zlib-1.4.tar.gz \
    02dd159783677a749c04adbdd02b55b8a2bcc7e054f51b76b549199a916ad584
add x264 \
    https://code.videolan.org/videolan/x264/-/archive/b35605ace3ddf7c1a5d67a2eb553f034aef41d55/x264-b35605ace3ddf7c1a5d67a2eb553f034aef41d55.tar.gz \
    cd71a7515b0e9a012e1ac9b1f8415bebcaf6fc97d4db32286642ac4c0fbe24f9
add x265 \
    https://ftp.osuosl.org/pub/videolan/x265/x265_4.2.tar.gz \
    40b1ea0453e0309f0eba934e0ddf533f8f6295966679e8894e8f1c1c8d5e1210
add svt-av1 \
    https://gitlab.com/AOMediaCodec/SVT-AV1/-/archive/v4.3.0/SVT-AV1-v4.3.0.tar.gz \
    95ce8fc2381ba707e65ac8b9b2e165915bfbe9cd4d2f7b0f58d64ce31bd98f6d
add libwebp \
    https://storage.googleapis.com/downloads.webmproject.org/releases/webp/libwebp-1.6.0.tar.gz \
    e4ab7009bf0629fd11982d4c2aa83964cf244cffba7347ecd39019a9e38c4564

# Downloads a library, checks that it is the tested one and unpacks it to $work/<name>.
unpack() {
    local name=$1
    local file=$work/$name-$(basename "${URLS[$name]}")
    [ -f "$file" ] || curl -fsSL --connect-timeout 20 --retry 10 --retry-delay 5 \
        --retry-all-errors -o "$file" "${URLS[$name]}"
    echo "${HASHES[$name]}  $file" | sha256sum --check --quiet
    rm -rf "${work:?}/$name"
    mkdir "$work/$name"
    tar -xf "$file" -C "$work/$name" --strip-components=1 --no-same-owner
    cd "$work/$name"
}
