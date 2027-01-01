#!/bin/bash
# Builds the app and puts it in a .zip together with libmpv and ffmpeg. Run this inside the
# container prepared by setup.sh.
#
# Result: target/packaging/windows/better-steam-clipping-plz-<version>-windows-x86_64.zip
set -euo pipefail
source "$(dirname "$0")/../common/sources.sh"
cd "$(dirname "$0")/../.."
[ -f "$HOME/.cargo/env" ] && source "$HOME/.cargo/env"

name=better-steam-clipping-plz
target=x86_64-pc-windows-gnu
host=x86_64-w64-mingw32
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
repository=$(sed -n 's/^repository = "\(.*\)"/\1/p' Cargo.toml)
out=$PWD/target/packaging/windows
deps=$out/deps
package=$out/$name

[ -f "$deps/bin/libmpv-2.dll" ] || packaging/windows/build-deps.sh "$deps"

CARGO_TARGET_DIR=$out/cargo \
CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=$host-gcc-posix \
RUSTFLAGS="-L native=$deps/lib" \
    cargo build --release --locked --target "$target"

rm -rf "$package"
mkdir -p "$package/licenses"
cp "$out/cargo/$target/release/$name.exe" "$deps/bin/libmpv-2.dll" \
    "$deps/bin/ffmpeg.exe" LICENSE "$package/"
"$host-strip" "$package/$name.exe"

# Every DLL needed must be in the package or come with Windows 10.
system="advapi32 avrt bcrypt bcryptprimitives combase dwmapi dwrite gdi32 imm32 kernel32 msvcrt ntdll
    ole32 oleaut32 opengl32 rpcrt4 shcore shell32 shlwapi user32 userenv uxtheme ws2_32"
for file in "$package"/*.{exe,dll}; do
    for dll in $("$host-objdump" -p "$file" | sed -n 's/.*DLL Name: //p' | tr A-Z a-z); do
        case " $(echo $system) " in *" ${dll%.dll} "*) continue ;; esac
        [[ $dll == api-ms-win-* || -f $package/$dll ]] && continue
        echo "$file needs $dll" >&2
        exit 1
    done
done

# The licenses of the libraries inside libmpv-2.dll and ffmpeg.exe, and where to get their sources.
sources=()
while read -r library files; do
    sources+=("${URLS[$library]}")
    for file in $files; do
        cp "$deps/build/$library/$file" "$package/licenses/$library-$(basename "$file")"
    done
done <<'LIST'
ffmpeg LICENSE.md COPYING.GPLv3 COPYING.LGPLv2.1
freetype LICENSE.TXT docs/FTL.TXT
fribidi COPYING
harfbuzz COPYING
libass COPYING
libplacebo LICENSE
libwebp COPYING PATENTS
mpv Copyright LICENSE.GPL LICENSE.LGPL
nv-codec-headers
svt-av1 LICENSE.md PATENTS.md
x264 COPYING
x265 COPYING
zlib LICENSE
LIST
cp /usr/share/doc/mingw-w64-common/copyright "$package/licenses/mingw-w64-copyright.txt"
{
    echo "libmpv-2.dll and ffmpeg.exe were built from these sources:"
    printf '%s\n' "${sources[@]}"
    echo
    echo "The source of the app, with the scripts that build these libraries in packaging/:"
    echo "$repository/tree/v$version"
    echo "The scripts also change one line of mpv's meson.build."
} > "$package/licenses/SOURCES.txt"
python3 packaging/common/crate-licenses.py "$target" > "$package/licenses/rust-crates.txt"

archive=$out/$name-$version-windows-x86_64.zip
rm -f "$archive"
(cd "$out" && zip -qrX "$archive" "$name")
echo "$archive"
