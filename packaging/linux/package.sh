#!/bin/bash
# Builds the app and puts it in a .tar.gz together with libmpv. Run this inside the container
# prepared by setup.sh.
#
# Result: target/packaging/linux/better-steam-clipping-plz-<version>-linux-x86_64.tar.gz
set -euo pipefail
source "$(dirname "$0")/../common/sources.sh"
cd "$(dirname "$0")/../.."
[ -f "$HOME/.cargo/env" ] && source "$HOME/.cargo/env"

# The newest glibc that the files may need. This is the version in Debian 12.
GLIBC=2.36

name=better-steam-clipping-plz
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
repository=$(sed -n 's/^repository = "\(.*\)"/\1/p' Cargo.toml)
out=$PWD/target/packaging/linux
deps=$out/deps
package=$out/$name

[ -f "$deps/lib/libmpv.so.2" ] || packaging/linux/build-deps.sh "$deps"

# The app uses the libmpv in the lib folder next to it.
CARGO_TARGET_DIR=$out/cargo \
RUSTFLAGS="-L native=$deps/lib -C link-arg=-Wl,-rpath,\$ORIGIN/lib" \
    cargo build --release --locked

rm -rf "$package"
mkdir -p "$package/lib" "$package/licenses"
install -m 755 -s "$out/cargo/release/$name" "$package/"
install -m 755 "$deps/lib/libmpv.so.2" "$package/lib/"
cp LICENSE "$package/"

for file in "$package/$name" "$package/lib/libmpv.so.2"; do
    needed=$(objdump -T "$file" | grep -o 'GLIBC_[0-9.]*' | sort -Vu | tail -1)
    if [ "$(printf '%s\n' "${needed#GLIBC_}" "$GLIBC" | sort -V | tail -1)" != "$GLIBC" ]; then
        echo "$file needs $needed, newer than $GLIBC" >&2
        exit 1
    fi
done

# The licenses of the libraries inside libmpv.so.2, and where to get their sources.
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
libdisplay-info LICENSE
libplacebo LICENSE
mpv Copyright LICENSE.GPL LICENSE.LGPL
nv-codec-headers
LIST
{
    echo "libmpv.so.2 was built from these sources:"
    printf '%s\n' "${sources[@]}"
    echo
    echo "The source of the app, with the scripts that build these libraries in packaging/:"
    echo "$repository/tree/v$version"
} > "$package/licenses/SOURCES.txt"
python3 packaging/common/crate-licenses.py x86_64-unknown-linux-gnu > "$package/licenses/rust-crates.txt"

archive=$out/$name-$version-linux-x86_64.tar.gz
tar -C "$out" --owner=0 --group=0 --sort=name -czf "$archive" "$name"
echo "$archive"
