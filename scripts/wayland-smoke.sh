#!/usr/bin/env bash
set -euo pipefail

app="$(readlink -f "$1")"
here="$(cd "$(dirname "$0")" && pwd)"
chmod +x "$app"

export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y -qq --no-install-recommends weston dbus python3 fonts-dejavu-core ca-certificates >/dev/null

XDG_RUNTIME_DIR="$(mktemp -d)"
HOME="$(mktemp -d)"
export HOME XDG_RUNTIME_DIR WAYLAND_DISPLAY=real APPIMAGE_EXTRACT_AND_RUN=1
log="$XDG_RUNTIME_DIR/zenith.log"
weston --backend=headless --renderer=pixman --socket=real --width=1280 --height=800 --idle-time=0 >"$XDG_RUNTIME_DIR/weston.log" 2>&1 &
for _ in $(seq 1 40); do [ -S "$XDG_RUNTIME_DIR/real" ] && break; sleep 0.25; done
python3 "$here/wayland-hold.py" slow 30 >"$XDG_RUNTIME_DIR/hold.log" 2>&1 &
for _ in $(seq 1 40); do [ -S "$XDG_RUNTIME_DIR/slow" ] && break; sleep 0.25; done

env -u DISPLAY WAYLAND_DISPLAY=slow dbus-run-session -- "$app" >"$log" 2>&1 &
pid=$!
for _ in $(seq 1 75); do
  sleep 1
  kill -0 "$pid" 2>/dev/null || break
  grep -q 'gave back' "$XDG_RUNTIME_DIR/hold.log" && break
done
sleep 5
# program przenosi swoje wyjście błędów do pliku w danych aplikacji
find "$HOME" -path '*/crash/stderr.txt' -exec cat {} + >>"$log"

bad=0
kill -0 "$pid" 2>/dev/null || { echo 'FAIL: Zenith exited'; bad=1; }
grep -q 'gave back' "$XDG_RUNTIME_DIR/hold.log" || { echo 'FAIL: no buffer was held, the test did not run'; bad=1; }
grep -qF '[zenith] started' "$log" || { echo 'FAIL: no log, a freeze would go unnoticed'; bad=1; }
grep -F '[hang] main thread' "$log" && { echo 'FAIL: the window froze while the compositor kept its buffers'; bad=1; }
echo '--- proxy'; cat "$XDG_RUNTIME_DIR/hold.log"
echo '--- log'; tail -n 40 "$log"
echo '--- weston'; tail -n 8 "$XDG_RUNTIME_DIR/weston.log"
kill $(jobs -p) 2>/dev/null || true
[ "$bad" -eq 0 ] && echo 'OK: the window kept running while its buffers were held'
exit "$bad"
