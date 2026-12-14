# Problems

- **Window doesn't open on Windows:** it needs the WebView2 Runtime. The installer sets it up, the portable
  exe installs it on first start.
- **Home stays empty:** press _Copy anonymized logs_ in _Settings → Advanced → Logs_ and open an issue with them, cookies,
  tokens and your user name are already removed. Proxies with their own root cert are fine.
- **Playback stutters:** _Shift+I_ (or right-click the cover) opens stats for nerds with the codec, buffer,
  output latency and underruns. A screenshot of it helps in an issue.
- **Every track fails at school or work:** the network blocks YouTube. The error says so after three tracks. If you
  have an HTTP, HTTPS or SOCKS5 proxy, enter it in _Settings → Advanced → Proxy_.
- **A song isn't available in your country:** Zenith plays its music video, or the album version of a video, when that
  one isn't blocked. The song is skipped only if every version is.
- **YouTube asks to sign in on a VPN:** many people share that address, so YouTube wants proof you're not a bot. Sign
  in, switch to another VPN server or use a proxy that isn't shared.
- **Phone remote can't connect at school or in a hotel:** Windows marks that network as Public. Allow it in the
  remote's options (only on a network you trust); some school Wi-Fi also blocks devices from seeing each other.
- **Age-restricted song:** Zenith plays the same song from YouTube Music instead. A few have no version without
  the age check, those need a signed-in account that Google has age-verified.
- **The library is empty after signing in:** it may belong to another channel of your account. Open the account menu in
  the title bar, choose _Switch channel_ and pick the one you use in YouTube Music.
- **High CPU in lyrics:** turn on _Settings → Lyrics → Light lyrics mode_.
- **Karaoke doesn't start on Windows:** it needs the Microsoft Visual C++ Redistributable. Install it and restart
  Zenith.
- **Bit-perfect turns itself off:** Windows doesn't allow exclusive mode for that device, or another app holds it.
  Zenith says so and goes on playing in shared mode.
- **The window takes a moment to come back after a long minimize**, and the taskbar preview is plain meanwhile:
  that's the WebView being let go to save memory. `ZENITH_MIN_DROP_MS=0` keeps it.
- **SmartScreen or Gatekeeper blocks the app:** the builds aren't signed yet. On Windows click More info → Run
  anyway. On macOS open it once, then System Settings → Privacy & Security → Open Anyway.

## Safe mode

Zenith starts without the optional features, your own plugins, your own CSS and the graphics shortcuts when it failed to start
twice in a row. To get there yourself, quit Zenith first, then:

- Windows and macOS: hold _Shift_ while opening it
- Linux: right-click the icon → _Start in Safe Mode_
- anywhere: start it with `--safe-mode`

Your choices in _Settings_ stay as they were. Turn off what breaks Zenith there and press _Leave safe mode_ at the
top of the window.

## Linux

On Linux most of the RAM with the window open is WebKit itself. Closing to the tray drops the UI completely,
so the player alone uses a lot less.

On NVIDIA under Wayland Zenith turns off NVIDIA explicit sync, which WebKitGTK can't start with. If the faster
DMA-BUF renderer still doesn't come up, the next start uses the slower one by itself until the next update.
If WebKit crashes or stops responding later on, Zenith restarts on the slower one right away.
`ZENITH_RENDER=gpu` skips all of that, and anything you set yourself wins.

The deb and rpm packages add a udev rule, `/usr/lib/udev/rules.d/70-zenith-dualsense.rules`, so the DualSense
plugin can read the pad without root. It matches only the DualSense and DualSense Edge (Sony `054C:0CE6` and
`054C:0DF2`) and gives access to whoever is logged in at the screen; without a pad it does nothing. The AppImage
can't install it: copy [the rule](../src-tauri/linux/70-zenith-dualsense.rules) to `/etc/udev/rules.d/` and
plug the pad in again.

On Wayland an app can't keep its own window on top. On KDE Plasma Zenith asks KWin to do it for the mini player
and the lyrics window; elsewhere you set it yourself:

- GNOME: click the window, press Alt+Space, choose _Always on Top_.
- Sway: `for_window [title="^Zenith (Mini|Lyrics)"] floating enable, sticky enable`
- Hyprland 0.53 or newer, `hyprland.conf`: `windowrule = match:title ^Zenith (Mini|Lyrics).*, float on, pin on`
- Hyprland 0.55 or newer, `hyprland.lua`:
  `hl.window_rule({ match = { title = "^Zenith (Mini|Lyrics).*" }, float = true, pin = true })`

Global hotkeys on Wayland need a desktop with the GlobalShortcuts portal (KDE Plasma 6, GNOME 48, Hyprland). Without
it, bind keys in the compositor to `playerctl -p zenith play-pause`, `next` or `previous`.

_Settings → Sound → Audio output_ lists the outputs of PipeWire or PulseAudio, Bluetooth included, through `pactl`
(`pulseaudio-utils`, or `libpulse` on Arch). Without `pactl` it falls back to raw ALSA names; picking an `hw:` one
there takes the card away from other apps.

The sign-in is encrypted with a key from the system keyring: GNOME Keyring, KWallet (KDE Frameworks 5.97 or newer)
or KeePassXC. If the keyring is locked and you close its question, Zenith starts signed out and leaves the file
alone: unlock the keyring and restart. Without any keyring the sign-in stays in a file only your user can read.

Missing Chinese, Japanese or Korean letters, or empty boxes instead of emoji, mean the system has no font for them:
install `fonts-noto-cjk` and `fonts-noto-color-emoji` (Debian, Ubuntu) or `noto-fonts-cjk` and `noto-fonts-emoji`
(Arch).

The Flatpak and AUR packages aren't published yet. Once they are, they update through `flatpak update` and your
AUR helper, and Zenith shows a link to the new release instead of installing it over the package.

## Offline downloads

Downloaded tracks are plain files on your disk, so you can copy them to a USB stick or a phone:

- Windows: `%LOCALAPPDATA%\com.zenithplayer.desktop\downloads`
- Linux: `~/.local/share/com.zenithplayer.desktop/downloads`
- macOS: `~/Library/Application Support/com.zenithplayer.desktop/downloads`

Files are named `Artist - Title [video id].webm` (sometimes `.m4a`), the same audio YouTube Music streams, and
most players and phones open them as they are. For an MP3 player, _Settings → Library and files → Downloads_ saves copies
into a folder you pick: MP3 320 kb/s, FLAC, WAV or the original file, with title, artist and cover.

## Reporting a problem

_Settings → About and help → Report a problem_ opens a GitHub issue with your version and system filled in and copies the
log to your clipboard. The log has no cookies, tokens, user names or stream addresses.

When Zenith doesn't start at all, attach `zenith.log` (and `zenith.old.log`, if it's there) from:

- Windows: `%LOCALAPPDATA%\com.zenithplayer.desktop\logs`
- Linux: `~/.local/share/com.zenithplayer.desktop/logs`
- macOS: `~/Library/Logs/com.zenithplayer.desktop`

The two files together stay under 2 MB. Nothing is written there during a private session.

## Environment variables

Set before starting Zenith, mostly for finding problems:

- `ZENITH_TRACE=1` prints timing marks for startup and stream loading to the console; `ZENITH_DEBUG` (any value)
  also prints the debug lines that otherwise only go to Settings → Advanced → Logs.
- `ZENITH_UI_DROP=0` keeps the WebView when Zenith sits in the tray. `ZENITH_UI_DROP_MS` sets the wait after
  closing to the tray (30000 on Windows, 3000 on Linux), `ZENITH_UI_PARK_MS` how long the window then sleeps on
  Windows before it's dropped (600000), `ZENITH_MIN_DROP_MS` the wait while minimized on Windows (90000; `0` keeps
  the WebView).
- `ZENITH_SAFE_MODE=1` starts in safe mode, `0` skips it even after failed starts.
- `ZENITH_AUDIO_SINK=fake` plays into a silent sink instead of the sound card.
- `ZENITH_REMOTE_MDNS=0` stops announcing the phone remote as `zenith.local`.
- Linux only: `ZENITH_RENDER=gpu` skips the rendering fallbacks, `ZENITH_JIT=0` turns off the JavaScript JIT, and
  `ZENITH_WEBKIT_CACHE=document` or `browser` gives WebKit a bigger cache than the default.

## Starting over

Try safe mode first, it keeps everything. Otherwise delete
`%LOCALAPPDATA%\com.zenithplayer.desktop` and `%APPDATA%\com.zenithplayer.desktop` on Windows;
`~/.local/share/com.zenithplayer.desktop`, `~/.config/com.zenithplayer.desktop` and
`~/.cache/com.zenithplayer.desktop` on Linux; or `~/Library/Application Support/com.zenithplayer.desktop`,
`~/Library/Caches/com.zenithplayer.desktop` and `~/Library/WebKit/com.zenithplayer.desktop` on macOS. Settings → Library and files → Backup can save your settings to one file first.

Still stuck? [Open an issue](https://github.com/tonieninja/zenith-player/issues/new/choose).
