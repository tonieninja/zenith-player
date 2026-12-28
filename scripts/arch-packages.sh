#!/usr/bin/env bash
# w kontenerze archlinux: paczki pacmana z gotowych .deb; PKGBUILD tylko je przepakowuje, więc arm64 też stąd
set -euo pipefail
debs="$1" out="$2"
recipe="$(cd "$(dirname "$0")/.." && pwd)/packaging/aur/PKGBUILD"

# makepkg nie działa jako root
useradd -m builder
mkdir -p "$out"
for deb in "$debs"/Zenith_*.deb; do
  file="$(basename "$deb" .deb)"
  version="${file#*_}"
  # myślnik z 5.0.0-rc.1 jest w pkgver zabroniony, a 5.0.0rc.1 pacman uznaje za starsze od 5.0.0
  version="${version%_*}" version="${version//-/}"
  case "$file" in
    *_amd64) arch=x86_64 source="zenith-player-bin-$version.deb" ;;
    *_arm64) arch=aarch64 source="zenith-player-bin-$version-aarch64.deb" ;;
  esac
  dir="/home/builder/$arch"
  mkdir "$dir"
  sed "s/^pkgver=.*/pkgver=$version/" "$recipe" > "$dir/PKGBUILD"
  sed "s/^CARCH=.*/CARCH='$arch'/" /etc/makepkg.conf > "$dir/makepkg.conf"
  # domyślny poziom jest szybki, a paczka powstaje raz i pobiera się wiele razy
  echo 'COMPRESSZST=(zstd -c -T0 --ultra -22 -)' >> "$dir/makepkg.conf"
  # plik o tej nazwie obok PKGBUILD zastępuje pobieranie z wydania, którego jeszcze nie ma
  cp "$deb" "$dir/$source"
  chown -R builder "$dir"
  (cd "$dir" && runuser -u builder -- env HOME=/home/builder makepkg --config "$dir/makepkg.conf" --nodeps --skipinteg)
  cp "$dir"/*.pkg.tar.zst "$out/"
done
