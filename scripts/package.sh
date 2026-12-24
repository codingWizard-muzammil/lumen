#!/usr/bin/env bash
# Build a release download that runs without libmpv installed:
#
#   dist/lumen-<version>-<arch>-linux.tar.gz
#     lumen        the binary
#     lib/         libmpv and the libraries it needs
#
# It leaves out the libraries every GNOME desktop already has, and the ones
# that must match the system (glibc, graphics drivers, X11, sound servers,
# GLib). Each file finds its libraries next to it, and the binary also looks
# in ../lib/lumen, where `lumen install` copies them.
#
# Needs patchelf. The download needs at least the glibc of the system it was
# built on, so build it on the oldest system you want to support.
set -euo pipefail

cd "$(dirname "$0")/.."
command -v patchelf >/dev/null || {
    echo "patchelf is missing (sudo apt install patchelf)" >&2
    exit 1
}

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
name="lumen-$version-$(uname -m)-linux"
out="dist/$name"

cargo build --release --locked
rm -rf "$out" "dist/$name.tar.gz"
mkdir -p "$out/lib"
cp target/release/lumen "$out/"

# Libraries the download leaves to the system, without their `.so*` endings.
system_libs=(
    # glibc and the compiler's runtime
    'ld-linux.*' libc libm libmvec libdl libpthread librt libresolv libutil
    libanl 'libnss_.*' libgcc_s 'libstdc\+\+'
    # graphics: these must match the system's drivers
    libGL libGLX libGLdispatch libEGL libOpenGL libgbm libdrm 'libva(-.*)?'
    libvdpau libvulkan
    # X11 and Wayland
    'libX11(-xcb)?' 'libxcb(-.*)?' libXau libXdmcp libXext libXfixes libXi
    libXrandr libXrender libXcursor libxkbcommon 'libwayland-.*'
    # sound servers
    libasound libpulse 'libpulsecommon-.*' 'libpipewire-.*'
    # system services, and libraries that read the system's settings
    'libdbus-1' libsystemd libudev libselinux libapparmor libcap libmount
    libblkid libgcrypt 'libgpg-error' 'libglib-2\.0' 'libgio-2\.0'
    'libgobject-2\.0' 'libgmodule-2\.0' libffi 'libpcre2-8' libfontconfig
    libfreetype libharfbuzz libfribidi libexpat libz libzstd liblzma libbz2
    liblz4 libpng16 libcairo 'libcairo-gobject' 'libpango.*' 'libpixman-1'
    'libgdk_pixbuf-2\.0' 'librsvg-2' libthai libdatrie libgraphite2 libgnutls
    libnettle libhogweed libgmp 'libp11-kit' libtasn1 libidn2 libunistring
    libssl libcrypto
)
system_re="^($(IFS='|'; echo "${system_libs[*]}"))$"

# Where this machine finds each library.
declare -A where
while read -r so _ path _; do
    [[ $path == /* ]] && where[$so]=$path
done < <(ldd target/release/lumen)

# Walk the libraries each file needs, but not into the system's own.
declare -A seen
queue=("$out/lumen")
while ((${#queue[@]})); do
    file=${queue[0]}
    queue=("${queue[@]:1}")
    for so in $(readelf -d "$file" | sed -n 's/.*(NEEDED).*\[\(.*\)\]/\1/p'); do
        [[ -n ${seen[$so]:-} ]] && continue
        seen[$so]=1
        [[ ${so%%.so*} =~ $system_re ]] && continue
        cp -L "${where[$so]:?cannot find $so}" "$out/lib/$so"
        chmod 644 "$out/lib/$so"
        queue+=("$out/lib/$so")
    done
done

for lib in "$out"/lib/*.so*; do
    patchelf --set-rpath '$ORIGIN' "$lib"
done
patchelf --set-rpath '$ORIGIN/lib:$ORIGIN/../lib/lumen' "$out/lumen"

# The bundled libraries are other people's work, much of it under the GPL:
# say which packages they came from, so their source can be found.
if command -v dpkg-query >/dev/null; then
    {
        echo "The libraries in this folder come from these $(. /etc/os-release && echo "$PRETTY_NAME") packages."
        echo "Their source code is in the same packages' sources (apt source <package>)."
        echo
        for so in $(ls "$out/lib" | grep '\.so'); do
            dpkg-query -S "${where[$so]}" 2>/dev/null ||
                dpkg-query -S "$(readlink -f "${where[$so]}")" 2>/dev/null || true
        done | cut -d: -f1 | sort -u |
            xargs dpkg-query -W -f '${Package} ${Version}\n'
    } >"$out/lib/PACKAGES.txt"
fi

tar -C dist -czf "dist/$name.tar.gz" "$name"
echo "dist/$name.tar.gz: $(ls "$out/lib" | grep -c '\.so') libraries," \
    "$(du -h "dist/$name.tar.gz" | cut -f1)"
