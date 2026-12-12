#!/usr/bin/env bash
# AppImage z własną glibc i loaderem (quick-sharun/sharun), więc startuje też na Ubuntu 22.04 i Debianie 12
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

# narzędzie zakłada układ Archa: /usr/lib/webkit2gtk-4.1 z procesami WebKit, bez lib64 i libexec
if [ ! -f /etc/arch-release ]; then
  echo "build-appimage.sh needs Arch Linux (use Dockerfile.linux)" >&2
  exit 1
fi

QS_COMMIT=a159da2858637fc3e8c480581b2999640ebbfe30
QS_SHA256=6fc4f4561288297a7f8237f92b872656be1b7a4ba534f2b6cb9cfecabcddfd9d

VERSION="$(node -p "require('./src-tauri/tauri.conf.json').version")"
OUT="$ROOT/src-tauri/target/release/bundle/appimage"
WORK="$ROOT/src-tauri/target/release/anylinux"
# nazwy jak z bundlera Tauri, bo po nich make-latest-json.mjs i strona rozpoznają architekturę
case "$(uname -m)" in
  x86_64) PKG_ARCH=amd64 ;;
  aarch64) PKG_ARCH=aarch64 ;;
  *)
    echo "unsupported architecture: $(uname -m)" >&2
    exit 1
    ;;
esac
APP="$OUT/Zenith_${VERSION}_${PKG_ARCH}.AppImage"

# bez bitu wykonywania AppImage nie otworzy żadnego linku; repo nie zawsze go przechowuje
chmod +x src-tauri/linux/xdg-open

pnpm tauri build --no-bundle

rm -rf "$WORK" "$OUT"
mkdir -p "$WORK/bin" "$OUT"
# updater szuka klucza linux-x86_64-appimage tylko przy typie paczki AppImage, a ten wpisuje sam bundler Tauri
node scripts/bundle-type-variant.mjs src-tauri/target/release/zenith-player "$WORK/bin/zenith-player" APP
chmod +x "$WORK/bin/zenith-player"
# nazwa pliku równa app id okna i wpisowi MPRIS, bo po niej pulpit szuka ikony
sed -e 's/{{name}}/Zenith/' -e 's/{{exec}}/zenith-player/' -e 's/{{icon}}/zenith-player/' \
  src-tauri/linux/zenith.desktop > "$WORK/Zenith.desktop"
cp src-tauri/icons/128x128@2x.png "$WORK/zenith-player.png"

cd "$WORK"
curl -fsSL -o quick-sharun \
  "https://raw.githubusercontent.com/pkgforge-dev/Anylinux-AppImages/$QS_COMMIT/useful-tools/quick-sharun.sh"
echo "$QS_SHA256  quick-sharun" | sha256sum -c -
chmod +x quick-sharun

# wtyczki i ffmpeg są okrojone w Dockerfile.linux, a brak dekodera to cisza w silniku przeglądarki bez żadnego błędu
for f in tone.webm tone.m4a surround51.flac surround51.ogg; do
  timeout 60 gst-launch-1.0 -q playbin3 uri="file://$ROOT/src-tauri/tests/fixtures/$f" audio-sink=fakesink
done
for e in avdec_h264 h264parse vp9dec mpg123audiodec wavparse scaletempo glupload; do
  gst-inspect-1.0 --exists "$e" || { echo "GStreamer element missing: $e" >&2; exit 1; }
done

export APPDIR="$WORK/AppDir" OUTPATH="$OUT" OUTNAME="${APP##*/}" VERSION
export DESKTOP="$WORK/Zenith.desktop" ICON="$WORK/zenith-player.png"
# cpal gra przez ALSA; bez wtyczek PipeWire/Pulse w paczce trafiałby wprost na kartę zajętą przez serwer dźwięku
export DEPLOY_PIPEWIRE=1
# zasobnik systemowy Tauri ładuje appindicator przez dlopen, więc ldd go nie widzi
./quick-sharun ./bin/zenith-player /usr/lib/libayatana-appindicator3.so.1

# restart po aktualizacji z 4.5.0 dziedziczy zmienne starego AppRun (linuxdeploy), a tych sharun sam nie nadpisuje
echo 'unset GST_PLUGIN_PATH_1_0 GST_PLUGIN_SCANNER_1_0 GST_PTP_HELPER_1_0' >> "$APPDIR/.env"
cp "$ROOT/src-tauri/linux/xdg-open" "$APPDIR/bin/xdg-open"
# resource_dir Tauri to <katalog exe>/../lib/<productName>, a sharun uruchamia program z $APPDIR/bin
mkdir -p "$APPDIR/lib/Zenith"
cp "$ROOT/LICENSE" "$ROOT/NOTICE" "$ROOT/THIRD_PARTY_NOTICES.md" "$APPDIR/lib/Zenith/"

./quick-sharun --make-appimage
if [ ! -f "$APP" ]; then
  echo "expected $APP, got:" >&2
  ls -la "$OUT" >&2
  exit 1
fi

if [ -n "${TAURI_SIGNING_PRIVATE_KEY:-}" ]; then
  cd "$ROOT"
  pnpm tauri signer sign "$APP"
fi
ls -la "$OUT"
