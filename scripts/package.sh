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
# libmpv and FFmpeg are small builds of our own (scripts/libmpv.Dockerfile),
# because the system's need 200 MB of libraries Lumen never uses.
#
# Needs docker and patchelf. The download needs at least the glibc of the system
# it was built on, so build it on the oldest system you want to support.
set -euo pipefail

cd "$(dirname "$0")/.."
for tool in docker patchelf; do
    command -v "$tool" >/dev/null || {
        echo "$tool is missing (sudo apt install docker.io docker-buildx patchelf)" >&2
        exit 1
    }
done

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
name="lumen-$version-$(uname -m)-linux"
out="dist/$name"

cargo build --release --locked
rm -rf target/libmpv
docker build -f scripts/libmpv.Dockerfile --output target/libmpv scripts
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

# Where each library is: our own builds first, then this machine's.
declare -A where
while read -r so _ path _; do
    [[ $path == /* ]] && where[$so]=$path
done < <(LD_LIBRARY_PATH=$PWD/target/libmpv ldd target/release/lumen)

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
# say where they came from, so their source can be found.
if command -v dpkg-query >/dev/null; then
    {
        echo "libmpv, libplacebo, libav*, libsw* are built from these sources, with the"
        echo "options in https://github.com/codingWizard-muzammil/lumen/blob/master/scripts/libmpv.Dockerfile"
        echo
        sed -n 's/^ADD \(.*\) .*/\1/p' scripts/libmpv.Dockerfile
        echo
        echo "The other libraries come from these $(. /etc/os-release && echo "$PRETTY_NAME") packages."
        echo "Their source code is in the same packages' sources (apt source <package>)."
        echo
        for so in $(ls "$out/lib" | grep '\.so'); do
            [[ ${where[$so]} == "$PWD"/* ]] && continue
            dpkg-query -S "${where[$so]}" 2>/dev/null ||
                dpkg-query -S "$(readlink -f "${where[$so]}")" 2>/dev/null || true
        done | cut -d: -f1 | sort -u |
            xargs dpkg-query -W -f '${Package} ${Version}\n'
    } >"$out/lib/PACKAGES.txt"
fi

tar -C dist -czf "dist/$name.tar.gz" "$name"
echo "dist/$name.tar.gz: $(ls "$out/lib" | grep -c '\.so') libraries," \
    "$(du -h "dist/$name.tar.gz" | cut -f1)"
