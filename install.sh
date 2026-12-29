#!/bin/sh
# Install Lumen, the live video wallpaper for GNOME, with one command:
#
#   curl -fsSL https://raw.githubusercontent.com/codingWizard-muzammil/lumen/master/install.sh | sh
#
# It downloads the latest release and runs its `lumen install`.
set -eu

repo=codingWizard-muzammil/lumen

say() { printf '%s\n' "$*"; }
fail() {
    printf 'lumen: %s\n' "$*" >&2
    exit 1
}

# fetch <url> <file>, where the file `-` means standard output.
fetch() {
    if command -v curl >/dev/null 2>&1; then
        curl -fsSL -o "$2" "$1"
    elif command -v wget >/dev/null 2>&1; then
        wget -q -O "$2" "$1"
    else
        fail "this needs curl or wget"
    fi
}

# Everything runs from here, so a script cut short while downloading does nothing.
main() {
    [ "$(uname -s)" = Linux ] || fail "Lumen runs only on Linux, with GNOME"
    [ "$(id -u)" -ne 0 ] || fail "run this as yourself, without sudo: Lumen installs for your user"
    arch=$(uname -m)
    [ "$arch" = x86_64 ] ||
        fail "there is no download for $arch yet. You can build it yourself: https://github.com/$repo"
    case "${XDG_CURRENT_DESKTOP:-}" in
    *GNOME*) ;;
    *) say "warning: Lumen is made for GNOME, and this desktop is '${XDG_CURRENT_DESKTOP:-unknown}'" ;;
    esac

    say "finding the latest version..."
    url=$(fetch "https://api.github.com/repos/$repo/releases/latest" - |
        grep -o "\"browser_download_url\": *\"[^\"]*-$arch-linux\.tar\.gz\"" |
        head -n 1 | sed 's/.*"\(http[^"]*\)"$/\1/') || true
    [ -n "$url" ] || fail "cannot find a download on https://github.com/$repo/releases"

    tmp=$(mktemp -d)
    trap 'rm -rf "$tmp"' EXIT
    say "downloading ${url##*/}..."
    fetch "$url" "$tmp/lumen.tar.gz"
    tar -xzf "$tmp/lumen.tar.gz" -C "$tmp"
    dir=$(find "$tmp" -mindepth 1 -maxdepth 1 -type d | head -n 1)
    [ -x "$dir/lumen" ] || fail "the download has no lumen program in it"

    "$dir/lumen" install
    say ""
    say "Done. Log out and back in once, then open Lumen from your desktop or your apps."
}

main "$@"
