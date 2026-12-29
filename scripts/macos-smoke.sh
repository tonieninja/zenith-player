#!/usr/bin/env bash
# CI: prawdziwy start programu z obrazu dmg, na procesorze Apple i przez Rosettę
set -euo pipefail
[ -n "${CI:-}" ] || { echo 'starts the real app, so only on CI' >&2; exit 1; }

mnt=$(mktemp -d)
hdiutil attach "$1" -nobrowse -readonly -mountpoint "$mnt"
trap 'hdiutil detach "$mnt"' EXIT
cp -R "$mnt/Zenith.app" "$RUNNER_TEMP/"
softwareupdate --install-rosetta --agree-to-license || true
data="$HOME/Library/Application Support/com.zenithplayer.desktop"

for cpu in arm64 x86_64; do
  rm -rf "$data"
  arch "-$cpu" "$RUNNER_TEMP/Zenith.app/Contents/MacOS/zenith-player" &
  pid=$!
  for _ in $(seq 60); do
    [ -f "$data/zenith.db" ] && break
    sleep 1
  done
  sleep 10
  if ! kill -0 "$pid" 2>/dev/null || [ ! -f "$data/zenith.db" ]; then
    find "$HOME/Library/Logs" "$data" -name zenith.log -exec tail -60 {} \; || true
    echo "$cpu: the app did not stay open" >&2
    exit 1
  fi
  kill "$pid"
  wait "$pid" || true
  echo "ok: starts on $cpu"
done
