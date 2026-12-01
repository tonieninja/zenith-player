#!/usr/bin/env bash
set -euo pipefail

ROOT="${1:-/src}"
OUT="${2:-/out/linux}"
cd "$ROOT"

if ! command -v pnpm >/dev/null; then
  corepack enable
  corepack prepare pnpm@10.18.3 --activate
fi
pnpm install --frozen-lockfile
pnpm typecheck
bash "$ROOT/scripts/build-appimage.sh"

VERSION="$(node -p "require('./src-tauri/tauri.conf.json').version")"
apps=(src-tauri/target/release/bundle/appimage/Zenith_"${VERSION}"_*.AppImage)
APP="${apps[0]}"
if [[ ! -f "$APP" ]]; then
  echo "AppImage missing: $APP" >&2
  ls -la src-tauri/target/release/bundle || true
  exit 1
fi

mkdir -p "$OUT"
cp -f "$APP"* "$OUT/"
chmod +x "$OUT/${APP##*/}"
ls -la "$OUT"
