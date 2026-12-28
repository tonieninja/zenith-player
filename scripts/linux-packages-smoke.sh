#!/usr/bin/env bash
# usage: linux-packages-smoke.sh <bundle>  (Docker; instaluje deb, rpm, paczkę Archa i tar.xz na czystych systemach)
set -euo pipefail

bundle="$(cd "$1" && pwd)"
scripts="$(cd "$(dirname "$0")" && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work" "${logs:-}"' EXIT

# spisy i paczki leżą w wydaniu obok siebie, więc apt dostaje taki sam płaski katalog
cp "$bundle"/deb/*.deb "$bundle"/repo/* "$work"
mkdir "$work/rpm"
tar -xzf "$bundle/repo/rpm-repo.tar.gz" -C "$work/rpm"
# mktemp daje 700, a apt czyta repozytorium jako użytkownik _apt
chmod -R a+rX "$work"

# wszystkie systemy naraz, bo każdy głównie pobiera; dziennik osobny, żeby się nie mieszały
logs="$(mktemp -d)"
names=() pids=()
box() {
  docker run --rm -v "$work:/repo:ro" -v "$bundle:/bundle:ro" -v "$scripts:/scripts:ro" "$1" bash -euc '
    whole() { if ldd "$1" | grep "not found"; then exit 1; fi; }
    '"$2" > "$logs/${#pids[@]}" 2>&1 &
  names+=("$1") pids+=("$!")
}

apt='
  export DEBIAN_FRONTEND=noninteractive
  mkdir -p /etc/apt/keyrings
  cp /repo/zenith-repo.asc /etc/apt/keyrings/zenith.asc
  echo "deb [signed-by=/etc/apt/keyrings/zenith.asc] file:/repo /" > /etc/apt/sources.list.d/zenith.list
  # bez tego zły podpis to tylko ostrzeżenie
  apt-get update -qq -o APT::Update::Error-Mode=any
  apt-get install -y -qq --no-install-recommends zenith > /dev/null
  whole /usr/bin/zenith-player
  bash /scripts/appimage-smoke.sh /usr/bin/zenith-player
'
box ubuntu:22.04 "$apt"
box debian:13 "$apt"

box fedora:latest '
  sed "s|https://zenithplayer.me/rpm/|file:///repo/rpm/|" /repo/rpm/zenith.repo > /etc/yum.repos.d/zenith.repo
  dnf -y -q --repo=zenith makecache
  dnf -y -q --repo=zenith repoquery zenith | grep .
  # spis prowadzi do wydania, którego jeszcze nie ma, więc sama paczka idzie z pliku
  dnf -y -q --setopt=install_weak_deps=False install /bundle/rpm/Zenith-*.x86_64.rpm
  whole /usr/bin/zenith-player
'

box archlinux:base-devel '
  pacman -Syu --noconfirm --noprogressbar > /dev/null
  pacman -U --noconfirm --noprogressbar /bundle/pacman/*-x86_64.pkg.tar.zst > /dev/null
  test -f /usr/lib/Zenith/managed-by-pacman
  whole /usr/bin/zenith-player
'

archive='
  export DEBIAN_FRONTEND=noninteractive
  apt-get update -qq
  # obrazy kontenerów nie mają xz, a zwykłe systemy tak
  apt-get install -y -qq --no-install-recommends xz-utils > /dev/null
  tar -xJf /bundle/tarball/zenith-*-linux-x86_64.tar.xz -C /tmp
  cd /tmp/zenith-*
  ./install.sh > /tmp/said
  # skrypt wypisuje gotowe polecenie dla tego systemu, więc sprawdza się ono samo
  grep "sudo apt install" /tmp/said
  apt-get install -y -qq --no-install-recommends $(sed -n "s/.*sudo apt install//p" /tmp/said) > /dev/null
  whole /usr/local/bin/zenith-player
  ./install.sh --uninstall
  if test -e /usr/local/bin/zenith-player; then exit 1; fi
'
box ubuntu:22.04 "$archive"
box debian:13 "$archive"

bad=0
for i in "${!pids[@]}"; do
  if wait "${pids[$i]}"; then said=ok; else said=FAILED bad=1; fi
  echo "== ${names[$i]}: $said"
  cat "$logs/$i"
done
exit "$bad"
