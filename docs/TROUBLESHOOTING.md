# ![Zenith Player: problems and fixes](../assets/docs/troubleshooting.webp)

## Songs don't play

### Every song fails at school or work

The network blocks YouTube. If you have an HTTP, HTTPS or SOCKS5 proxy, enter it in _Settings → System and updates → Proxy_.

### "Sign in to confirm you're not a bot"

Usually a VPN with a shared address. Sign in, switch the VPN server, or use a proxy that isn't shared.

### A song isn't available in your country

Zenith tries the music video, or the album version of a video. If all versions are blocked, it skips the song.

### Age restriction

Zenith plays the same song from YouTube Music, which usually has no age check. A few songs have no such version. For those you need
to sign in with an account that Google has age-verified.

### The music stutters

_Shift+I_ or a right-click on the cover opens stats for nerds: codec, buffer, output latency, underruns. Put a screenshot of it in the
issue.

## Signing in and the library

### The Google sign-in window doesn't open on Windows

It needs the WebView2 Runtime, Zenith offers to install it. Signing in from a browser profile works without it.

### Home stays empty

Open an issue with the logs: _Settings → System and updates → Logs → Copy anonymized logs_. Cookies, tokens and your user name are
already removed. A proxy with its own root certificate isn't the problem, those work.

### The library is empty after signing in

You're probably on the wrong channel. Account menu in the title bar, _Switch channel_, pick the one you use in YouTube Music.

## Installing and starting

### SmartScreen or Gatekeeper blocks Zenith

The builds aren't signed yet. Windows: More info → Run anyway. macOS: open Zenith once, then System Settings →
Privacy & Security → Open Anyway.

If it says Smart App Control and there's no Run anyway button, Windows 11 is set to refuse every app it doesn't know. There are no
per-app exceptions, you can only turn the whole thing off (Windows Security → App & browser control → Smart App Control). On older
Windows 11 builds you can't turn it back on without a reset. I wouldn't do that for a music player. Wait for a signed build or use
another computer.

### The icon next to the clock is missing on Windows

Happens with User Account Control turned off, if Zenith was started by _Run Zenith_ in the 5.0.0 installer. Quit it and open it from
the Start menu.

## Lyrics, karaoke and sound

### Lyrics take a lot of processor time

_Settings → Lyrics → Light lyrics mode_.

### Karaoke doesn't start on Windows

Install the Microsoft Visual C++ Redistributable and restart Zenith.

### Bit-perfect turns itself off

Windows doesn't allow exclusive mode on that device, or another app is using it. Playback continues in shared mode.

## The phone remote can't connect

Windows marks school and hotel networks as Public. You can allow those in the remote's options, but only do it on a network you trust.
Some Wi-Fi networks also stop devices from seeing each other. Use the remote [over the internet](REMOTE.md#over-the-internet) there.

## Going back to 4.10.2

5.0 keeps the old database for 30 days as `zenith.db.4x` in the data folder: `%APPDATA%\com.zenithplayer.desktop` on Windows,
`~/Library/Application Support/com.zenithplayer.desktop` on macOS, `~/.local/share/com.zenithplayer.desktop` on Linux.

1. Quit Zenith (also from the icon next to the clock) and copy the whole folder somewhere safe.
2. Delete `zenith.db`, `zenith.db-wal` and `zenith.db-shm`, then rename `zenith.db.4x` to `zenith.db`.
3. Install [4.10.2](https://github.com/tonieninja/zenith-player/releases/tag/v4.10.2) and sign in again.

Plays and likes from 5.0 stay only in your copy.

## Safe mode

Starts with all plugins off, yours and VST3 too. Zenith does it by itself after two failed starts in a row. To start it by hand, quit
Zenith, then:

- Windows and macOS: hold _Shift_ while opening it
- Linux: right-click the icon → _Start in Safe Mode_
- anywhere: `--safe-mode`

Your settings aren't changed. Turn off whatever breaks Zenith and press _Leave safe mode_ at the top of the window.

## Linux

### The DualSense isn't found

The deb and rpm install a udev rule, `/usr/lib/udev/rules.d/70-zenith-dualsense.rules`, so the plugin can read the pad without root. It
only covers the DualSense and DualSense Edge (Sony `054C:0CE6` and `054C:0DF2`), for whoever is logged in at the screen. The AppImage
can't install it. Copy [the rule](../src-tauri/linux/70-zenith-dualsense.rules) to `/etc/udev/rules.d/` and replug the pad.

### The mini player goes under other windows

On Wayland an app can't keep its own window on top. KDE Plasma does it for the mini player and the lyrics window when Zenith asks.
Elsewhere:

- GNOME: click the window, Alt+Space, _Always on Top_
- Sway: `for_window [title="^Zenith (Mini|Lyrics)"] floating enable, sticky enable`
- Hyprland 0.53 or newer, `hyprland.conf`: `windowrule = match:title ^Zenith (Mini|Lyrics).*, float on, pin on`
- Hyprland 0.55 or newer, `hyprland.lua`:
  `hl.window_rule({ match = { title = "^Zenith (Mini|Lyrics).*" }, float = true, pin = true })`

### Global hotkeys do nothing on Wayland

They need the GlobalShortcuts portal: KDE Plasma 6, GNOME 48 or Hyprland. Without it, bind keys in the compositor to
`playerctl -p zenith play-pause`, `next` or `previous`.

### Picking an audio output

_Settings → Playback and sound → Audio output_ lists PipeWire or PulseAudio outputs, Bluetooth included. That needs `pactl`
(`pulseaudio-utils`, or `libpulse` on Arch). Without it you get raw ALSA names, and picking an `hw:` one takes the card away from other
apps.

### Zenith starts signed out

The sign-in is encrypted with a key from the system keyring: GNOME Keyring, KWallet (KDE Frameworks 5.97 or newer) or KeePassXC. If the
keyring was locked and you closed its prompt, unlock it and restart Zenith, the sign-in is still there. With no keyring at all it's kept
in a file only your user can read.

### Letters or emoji are missing

The system has no font for them. Debian, Ubuntu: `fonts-noto-cjk` and `fonts-noto-color-emoji`. Arch: `noto-fonts-cjk` and
`noto-fonts-emoji`.

### Flatpak and AUR

Not published yet. When they are, updates will come through `flatpak update` or your AUR helper, and Zenith will only link to the new
release.

## Offline downloads

Plain files, you can copy them anywhere. Unless you picked another _Downloads folder_:

- Windows: `%LOCALAPPDATA%\com.zenithplayer.desktop\downloads`
- Windows, portable: `Zenith data\downloads` next to the .exe
- Linux: `~/.local/share/com.zenithplayer.desktop/downloads`
- macOS: `~/Library/Application Support/com.zenithplayer.desktop/downloads`

They're named `Artist - Title [video id].webm` (sometimes `.m4a`), the same audio YouTube Music streams. Most players open them as they
are. For an MP3 player use _Library → Downloads_, it saves copies as MP3 320 kb/s, FLAC, WAV or the original file, with title,
artist and cover.

## Portable version

Settings, playlists, sign-in and downloads are in `Zenith data` next to the .exe. To move it, quit Zenith (also from the icon next to the
clock) and take both.

Windows ties sign-ins to your account on one PC. On a new one you sign in again: Google, and Last.fm, Spotify and your own servers if you
use them. The paired phone and the proxy are per computer too. Sign-ins from other PCs stay in the folder.

Portable 5.1.0 and older used the Windows profile. The first start of a newer version copies your data from there and leaves the old
folders. Older downloads still play from the old place, so don't delete it if you want to keep them.

Zenith uses the Windows profile, like the installed version, when it can't write next to the .exe (Program Files, a write-protected
stick) or when the .exe is in OneDrive. On many PCs the Desktop is in OneDrive, and everything you play would keep uploading. To use
the folder anyway, create an empty `Zenith data` next to the .exe before the first start.

Autostart, `zenith://` links and the firewall rule for the phone remote are stored by Windows, not in the folder. All are off until you
turn them on. While the portable version runs there's also an entry for notifications and for the taskbar right-click list. Both are
removed when you quit. If Zenith didn't close normally, they stay until the next time you quit.

## Reporting a problem

_Settings → System and updates → Report a problem_ opens a GitHub issue with your version and system filled in, and copies the log to
your clipboard. No cookies, tokens, user names or stream addresses in it.

If Zenith doesn't start at all, attach `zenith.log` (and `zenith.old.log` if it exists) from:

- Windows: `%LOCALAPPDATA%\com.zenithplayer.desktop\logs`
- Windows, portable: `Zenith data\logs` next to the .exe
- Linux: `~/.local/share/com.zenithplayer.desktop/logs`
- macOS: `~/Library/Logs/com.zenithplayer.desktop`

Together they're under 2 MB. A private session writes nothing there.

## Environment variables

For debugging, set before starting Zenith:

- `ZENITH_TRACE=1`: timing of startup and stream loading in the console
- `ZENITH_DEBUG` (any value): debug lines in the console, otherwise they only go to Settings → System and updates → Logs
- `ZENITH_SAFE_MODE=1`: safe mode. `0` skips it even after failed starts
- `ZENITH_AUDIO_SINK=fake`: silent output instead of the sound card
- `ZENITH_REMOTE_MDNS=0`: don't announce the phone remote as `zenith.local`

## Starting over

Try safe mode first, it doesn't delete anything. You can save your settings to a file in _Settings → Library and filters → Backup_.
Then close Zenith and delete:

- Windows: `%LOCALAPPDATA%\com.zenithplayer.desktop` and `%APPDATA%\com.zenithplayer.desktop`
- Windows, portable: `Zenith data` next to the .exe. If you ever used a portable version older than 5.1.1, delete the two folders
  above as well, or the next start copies them again
- Linux: `~/.local/share/com.zenithplayer.desktop`, `~/.config/com.zenithplayer.desktop` and
  `~/.cache/com.zenithplayer.desktop`
- macOS: `~/Library/Application Support/com.zenithplayer.desktop`, `~/Library/Caches/com.zenithplayer.desktop` and
  `~/Library/WebKit/com.zenithplayer.desktop`

Nothing here helped? [Open an issue](https://github.com/tonieninja/zenith-player/issues/new/choose).
