#!/usr/bin/env bash
set -euo pipefail
bundle="$(cd "$1" && pwd)" version="$2"
out="$bundle/repo"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
export GNUPGHOME="$work/gnupg"
mkdir -m 700 "$GNUPGHOME"
mkdir -p "$out" "$work/rpm"
gpg --batch --import <<< "$LINUX_REPO_KEY"
gpg --armor --export > "$out/zenith-repo.asc"

(cd "$bundle/deb" && apt-ftparchive packages .) | sed 's|^Filename: \./|Filename: |' > "$out/Packages"
apt-ftparchive \
  -o APT::FTPArchive::Release::Origin=Zenith \
  -o APT::FTPArchive::Release::Label=Zenith \
  -o APT::FTPArchive::Release::Architectures='amd64 arm64' \
  release "$out" > "$work/Release"
gpg --batch --clearsign -o "$out/InRelease" "$work/Release"

createrepo_c --quiet --no-database --simple-md-filenames \
  --baseurl "https://github.com/tonieninja/zenith-player/releases/download/v$version/" \
  --outputdir "$work/rpm" "$bundle/rpm"
gpg --batch --armor --detach-sign "$work/rpm/repodata/repomd.xml"
cp "$out/zenith-repo.asc" "$work/rpm/"
cat > "$work/rpm/zenith.repo" << 'END'
[zenith]
name=Zenith
baseurl=https://zenithplayer.me/rpm/
enabled=1
gpgcheck=0
repo_gpgcheck=1
gpgkey=https://zenithplayer.me/rpm/zenith-repo.asc
END
tar -C "$work/rpm" -czf "$out/rpm-repo.tar.gz" .
