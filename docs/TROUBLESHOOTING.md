# ![Zenith Player: problems and fixes](../assets/docs/troubleshooting.webp)

## Songs don't play

### Every song fails at school or work

The network blocks YouTube, and Zenith says so after three songs. If you have an HTTP, HTTPS or SOCKS5 proxy, enter it in
_Settings → System and updates → Proxy_.

### YouTube says "Sign in to confirm you're not a bot"

It happens on a VPN, because many people share its address. Sign in, switch to another VPN server or use a proxy
that isn't shared.

### A song isn't available in your country

Zenith plays its music video, or the album version of a video, when that one isn't blocked. The song is skipped only
if every version is.

### A song has an age restriction

Zenith plays the same song from YouTube Music instead. A few have no version without the age check, and those need a
signed-in account that Google has age-verified.

### The music stutters

Press _Shift+I_, or right-click the cover, to open stats for nerds with the codec, buffer, output latency and underruns.
A screenshot of it helps in an issue.

## Signing in and the library

### The Google sign-in window doesn't open on Windows

That window needs the WebView2 Runtime, and Zenith offers to install it. Signing in from a browser profile works without it.

### Home stays empty

Press _Copy anonymized logs_ in _Settings → System and updates → Logs_ and open an issue with them. Cookies, tokens and
your user name are already removed. Proxies with their own root certificate are fine.

### The library is empty after signing in

It may belong to another channel of your account. Open the account menu in the title bar, choose _Switch channel_ and
pick the one you use in YouTube Music.

## Installing and starting

### SmartScreen or Gatekeeper blocks Zenith

The builds aren't signed yet. On Windows click More info → Run anyway. On macOS open Zenith once, then go to
System Settings → Privacy & Security → Open Anyway.

If the message says Smart App Control and there's no Run anyway button, Windows 11 is set to refuse every app it doesn't
know, and it has no exception for a single one. You can only turn it off as a whole, in Windows Security → App & browser
control → Smart App Control. On older builds of Windows 11 it can't be turned on again without a reset, so I wouldn't do
that for a music player. Wait for a signed Zenith, or use it on another computer.

### The icon next to the clock is missing on Windows

With User Account Control turned off, _Run Zenith_ at the end of the 5.0.0 installer starts it with fewer rights than the
taskbar has. Quit Zenith and open it from the Start menu.

## Lyrics, karaoke and sound

### Lyrics take a lot of processor time

Turn on _Settings → Lyrics → Light lyrics mode_.

### Karaoke doesn't start on Windows

It needs the Microsoft Visual C++ Redistributable. Install it and restart Zenith.

### Bit-perfect turns itself off

Windows doesn't allow exclusive mode for that device, or another app holds it. Zenith says so and goes on playing in
shared mode.

## The phone remote can't connect

At school or in a hotel Windows marks the network as Public. Allow it in the remote's options, only on a network you
trust. Some school Wi-Fi also blocks devices from seeing each other.

## Going back to 4.10.2

5.0 keeps a copy of the old database for 30 days, `zenith.db.4x` in the data folder: `%APPDATA%\com.zenithplayer.desktop` on
Windows, `~/Library/Application Support/com.zenithplayer.desktop` on macOS, `~/.local/share/com.zenithplayer.desktop` on Linux.

1. Quit Zenith, also from the icon next to the clock, and copy the whole folder somewhere safe.
2. Delete `zenith.db`, `zenith.db-wal` and `zenith.db-shm`, then rename `zenith.db.4x` to `zenith.db`.
3. Install [4.10.2](https://github.com/tonieninja/zenith-player/releases/tag/v4.10.2) and sign in again.

What you played and liked in 5.0 stays only in the copy you made.

## Safe mode

Zenith starts with all plugins off, yours and VST3 included, when it failed to start twice in a row. To get there
yourself, quit Zenith first, then:

- Windows and macOS: hold _Shift_ while opening it
- Linux: right-click the icon → _Start in Safe Mode_
- anywhere: start it with `--safe-mode`

Your choices in _Settings_ stay as they were. Turn off what breaks Zenith there and press _Leave safe mode_ at the
top of the window.

## Linux

### The DualSense isn't found

The deb and rpm packages add a udev rule, `/usr/lib/udev/rules.d/70-zenith-dualsense.rules`, so the DualSense
plugin can read the pad without root. It matches only the DualSense and DualSense Edge (Sony `054C:0CE6` and
`054C:0DF2`) and gives access to whoever is logged in at the screen; without a pad it does nothing. The AppImage
can't install it: copy [the rule](../src-tauri/linux/70-zenith-dualsense.rules) to `/etc/udev/rules.d/` and
plug the pad in again.

### The mini player goes under other windows

On Wayland an app can't keep its own window on top. On KDE Plasma Zenith asks KWin to do it for the mini player
and the lyrics window; elsewhere you set it yourself:

- GNOME: click the window, press Alt+Space, choose _Always on Top_.
- Sway: `for_window [title="^Zenith (Mini|Lyrics)"] floating enable, sticky enable`
- Hyprland 0.53 or newer, `hyprland.conf`: `windowrule = match:title ^Zenith (Mini|Lyrics).*, float on, pin on`
- Hyprland 0.55 or newer, `hyprland.lua`:
  `hl.window_rule({ match = { title = "^Zenith (Mini|Lyrics).*" }, float = true, pin = true })`

### Global hotkeys do nothing on Wayland

Global hotkeys on Wayland need a desktop with the GlobalShortcuts portal (KDE Plasma 6, GNOME 48, Hyprland). Without
it, bind keys in the compositor to `playerctl -p zenith play-pause`, `next` or `previous`.

### Picking an audio output

_Settings → Playback and sound → Audio output_ lists the outputs of PipeWire or PulseAudio, Bluetooth included, through `pactl`
(`pulseaudio-utils`, or `libpulse` on Arch). Without `pactl` it falls back to raw ALSA names; picking an `hw:` one
there takes the card away from other apps.

### Zenith starts signed out

The sign-in is encrypted with a key from the system keyring: GNOME Keyring, KWallet (KDE Frameworks 5.97 or newer)
or KeePassXC. If the keyring is locked and you close its question, Zenith starts signed out and leaves the file
alone: unlock the keyring and restart. Without any keyring the sign-in stays in a file only your user can read.

### Letters or emoji are missing

Missing Chinese, Japanese or Korean letters, or empty boxes instead of emoji, mean the system has no font for them:
install `fonts-noto-cjk` and `fonts-noto-color-emoji` (Debian, Ubuntu) or `noto-fonts-cjk` and `noto-fonts-emoji`
(Arch).

### Flatpak and AUR

The Flatpak and AUR packages aren't published yet. Once they are, they update through `flatpak update` and your
AUR helper, and Zenith shows a link to the new release instead of installing it over the package.

## Offline downloads

Downloaded tracks are plain files on your disk, so you can copy them to a USB stick or a phone. Unless
you picked another _Downloads folder_ in Settings, they're here:

- Windows: `%LOCALAPPDATA%\com.zenithplayer.desktop\downloads`
- Windows, portable: `Zenith data\downloads` next to the .exe
- Linux: `~/.local/share/com.zenithplayer.desktop/downloads`
- macOS: `~/Library/Application Support/com.zenithplayer.desktop/downloads`

Files are named `Artist - Title [video id].webm` (sometimes `.m4a`), the same audio YouTube Music streams, and
most players and phones open them as they are. For an MP3 player, _Library → Downloads_ saves copies
into a folder you pick: MP3 320 kb/s, FLAC, WAV or the original file, with title, artist and cover.

## The portable version

It keeps settings, playlists, sign-in and downloads in `Zenith data`, a folder next to the .exe. To take Zenith to
another place or computer, quit it, also from the icon next to the clock, and move the .exe and the folder together.

Windows encrypts sign-ins for your account on one PC. On a new computer you sign in once: to Google, and to Last.fm,
Spotify and your own servers if you use them. The paired phone and the proxy are kept per computer too. Sign-ins of the
other PCs wait in the folder until you're back there.

Portable 5.1.0 and older used the Windows profile. The first start of a newer one copies your data from there and leaves
the old folders alone. Songs you downloaded earlier play from the old place, so don't delete it if you want to keep them.

When Zenith can't write next to the .exe, for example in Program Files or on a write-protected stick, it uses the Windows
profile like the installed version. The same goes for an .exe in a OneDrive folder, and on many PCs the Desktop is one:
your library and the songs you play would keep uploading. To have the data there anyway, make an empty `Zenith data`
folder next to the .exe before you start it.

Autostart, `zenith://` links and the firewall rule for the phone remote are kept by Windows itself in both versions, and
you turn each of them on yourself. While the portable version runs, it also has an entry for notifications and the list
under a right click on the taskbar icon. Both go away when you quit it. If Zenith didn't close normally, they stay until
the next time you quit.

## Reporting a problem

_Settings → System and updates → Report a problem_ opens a GitHub issue with your version and system filled in and copies the
log to your clipboard. The log has no cookies, tokens, user names or stream addresses.

When Zenith doesn't start at all, attach `zenith.log` (and `zenith.old.log`, if it's there) from:

- Windows: `%LOCALAPPDATA%\com.zenithplayer.desktop\logs`
- Windows, portable: `Zenith data\logs` next to the .exe
- Linux: `~/.local/share/com.zenithplayer.desktop/logs`
- macOS: `~/Library/Logs/com.zenithplayer.desktop`

The two files together stay under 2 MB. Nothing is written there during a private session.

## Environment variables

Set before starting Zenith, mostly for finding problems:

- `ZENITH_TRACE=1` prints timing marks for startup and stream loading to the console; `ZENITH_DEBUG` (any value)
  also prints the debug lines that otherwise only go to Settings → System and updates → Logs.
- `ZENITH_SAFE_MODE=1` starts in safe mode, `0` skips it even after failed starts.
- `ZENITH_AUDIO_SINK=fake` plays into a silent sink instead of the sound card.
- `ZENITH_REMOTE_MDNS=0` stops announcing the phone remote as `zenith.local`.

## Starting over

Try safe mode first, it keeps everything. _Settings → Library and filters → Backup_ can save your settings to one file.
Then close Zenith and delete these folders:

- Windows: `%LOCALAPPDATA%\com.zenithplayer.desktop` and `%APPDATA%\com.zenithplayer.desktop`
- Windows, portable: `Zenith data` next to the .exe. If you used a portable version older than 5.1.1, delete the two
  folders above as well, or the next start copies them again
- Linux: `~/.local/share/com.zenithplayer.desktop`, `~/.config/com.zenithplayer.desktop` and
  `~/.cache/com.zenithplayer.desktop`
- macOS: `~/Library/Application Support/com.zenithplayer.desktop`, `~/Library/Caches/com.zenithplayer.desktop` and
  `~/Library/WebKit/com.zenithplayer.desktop`

Still stuck? [Open an issue](https://github.com/tonieninja/zenith-player/issues/new/choose).
