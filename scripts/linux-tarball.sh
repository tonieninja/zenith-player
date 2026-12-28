#!/usr/bin/env bash
set -euo pipefail
deb="$1" out="$2"
root="$(cd "$(dirname "$0")/.." && pwd)"

file="$(basename "$deb" .deb)"
arch="${file##*_}" version="${file#*_}"
version="${version%_*}"
case "$arch" in amd64) arch=x86_64 ;; arm64) arch=aarch64 ;; esac
name="zenith-$version-linux-$arch"

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
mkdir "$work/$name"
dpkg-deb -x "$deb" "$work/$name"
: > "$work/$name/usr/lib/Zenith/installed-by-script"

apt="$(dpkg-deb -f "$deb" Depends | tr ',' '\n' | sed 's/(.*)//; s/.*|//; s/ //g' | sort -u | xargs)"
pacman="$(. "$root/packaging/aur/PKGBUILD" && echo "${depends[*]}")"
sed "s/@APT@/$apt/; s/@PACMAN@/$pacman/" "$root/packaging/tarball/install.sh" > "$work/$name/install.sh"
chmod 755 "$work/$name/install.sh"

mkdir -p "$out"
XZ_OPT=-9 tar -C "$work" --owner=0 --group=0 --numeric-owner -cJf "$out/$name.tar.xz" "$name"
