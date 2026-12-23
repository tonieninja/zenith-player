#!/bin/sh
# Installs Zenith from this folder: for everyone when run as root, otherwise only for you.
#   ./install.sh [--prefix=DIR] [--uninstall]
set -eu
cd "$(dirname "$0")"

if [ "$(id -u)" = 0 ]; then prefix=/usr/local; else prefix=$HOME/.local; fi
uninstall=
for arg; do
  case $arg in
    --prefix=/*) prefix=${arg#*=} ;;
    --uninstall) uninstall=1 ;;
    *)
      echo "Usage: ./install.sh [--prefix=/absolute/folder] [--uninstall]" >&2
      exit 1
      ;;
  esac
done

refresh() {
  update-desktop-database "$prefix/share/applications" >/dev/null 2>&1 || :
  gtk-update-icon-cache -qtf "$prefix/share/icons/hicolor" >/dev/null 2>&1 || :
}

if [ -n "$uninstall" ]; then
  find usr -type f | while read -r file; do rm -f "$prefix/${file#usr/}"; done
  rmdir "$prefix/lib/Zenith" 2>/dev/null || :
  refresh
  echo "Zenith removed from $prefix. Your settings stay in ~/.local/share/com.zenithplayer.desktop."
  exit
fi

find usr -type f | while read -r file; do
  to=$prefix/${file#usr/}
  mkdir -p "${to%/*}"
  # działającej binarki nie da się nadpisać, a usunąć i położyć nową już tak
  rm -f "$to"
  cp "$file" "$to"
  chmod 644 "$to"
done
chmod 755 "$prefix/bin/zenith-player"
# menu nie zna ~/.local/bin, jeśli powłoka dopisuje go do PATH dopiero w terminalu
sed -i "s|^Exec=zenith-player|Exec=\"$prefix/bin/zenith-player\"|" "$prefix/share/applications/Zenith.desktop"
refresh

echo "Zenith is in $prefix. Start it from the menu or with $prefix/bin/zenith-player"
echo
echo "It needs these packages:"
if command -v apt-get >/dev/null; then
  deps=
  for name in @APT@; do
    # od Ubuntu 24.04 i Debiana 13 libasound2 to pakiet wirtualny z dwoma dostawcami i apt odmawia
    if apt-cache show "${name}t64" >/dev/null 2>&1; then name=${name}t64; fi
    deps="$deps $name"
  done
  echo "  sudo apt install$deps"
elif command -v dnf >/dev/null; then
  echo "  sudo dnf install webkit2gtk4.1 gtk3 libxkbcommon-x11 alsa-lib"
elif command -v pacman >/dev/null; then
  echo "  sudo pacman -S --needed @PACMAN@"
else
  echo "  WebKitGTK 4.1 (for the Google sign-in), GTK 3, libxkbcommon-x11 and ALSA"
fi
missing=$(ldd "$prefix/bin/zenith-player" 2>/dev/null | sed -n 's/^[[:space:]]*\(.*\) => not found$/  \1/p') || :
[ -z "$missing" ] || printf '\nMissing right now:\n%s\n' "$missing"
