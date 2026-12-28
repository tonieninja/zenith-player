#!/usr/bin/env bash
set -euo pipefail
debs="$1" out="$2"
recipe="$(cd "$(dirname "$0")/.." && pwd)/packaging/aur/PKGBUILD"

useradd -m builder
mkdir -p "$out"
for deb in "$debs"/Zenith_*.deb; do
  file="$(basename "$deb" .deb)"
  version="${file#*_}"
  version="${version%_*}" version="${version//-/}"
  case "$file" in
    *_amd64) arch=x86_64 source="zenith-player-bin-$version.deb" ;;
    *_arm64) arch=aarch64 source="zenith-player-bin-$version-aarch64.deb" ;;
  esac
  dir="/home/builder/$arch"
  mkdir "$dir"
  sed "s/^pkgver=.*/pkgver=$version/" "$recipe" > "$dir/PKGBUILD"
  sed "s/^CARCH=.*/CARCH='$arch'/" /etc/makepkg.conf > "$dir/makepkg.conf"
  echo 'COMPRESSZST=(zstd -c -T0 --ultra -22 -)' >> "$dir/makepkg.conf"
  cp "$deb" "$dir/$source"
  chown -R builder "$dir"
  (cd "$dir" && runuser -u builder -- env HOME=/home/builder makepkg --config "$dir/makepkg.conf" --nodeps --skipinteg)
  cp "$dir"/*.pkg.tar.zst "$out/"
done
