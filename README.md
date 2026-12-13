<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/hero-dark.svg">
  <img src="assets/hero-light.svg" width="100%" alt="Zenith, a desktop player for YouTube Music. Windows, Linux, macOS, free and open source">
</picture>

<p align="center">
  A desktop player for YouTube Music with synced lyrics and its own audio engine in Rust.<br>
  12 MB installer on Windows, about 15 MB of RAM when it plays from the tray.
</p>

<p align="center">
  <a href="#download"><b>download</b></a>
  &nbsp;·&nbsp;
  <a href="https://zenithplayer.me">website</a>
  &nbsp;·&nbsp;
  <a href="#what-it-does">what it does</a>
  &nbsp;·&nbsp;
  <a href="#questions">questions</a>
  &nbsp;·&nbsp;
  <a href="docs/PLUGINS.md">features</a>
  &nbsp;·&nbsp;
  <a href="#privacy">privacy</a>
  &nbsp;·&nbsp;
  <a href="docs/BUILDING.md">build it yourself</a>
</p>

<p align="center">
  <a href="https://github.com/tonieninja/zenith-player/actions/workflows/youtube.yml"><img src="https://github.com/tonieninja/zenith-player/actions/workflows/youtube.yml/badge.svg" alt="Daily check against YouTube"></a>
  <a href="https://scorecard.dev/viewer/?uri=github.com/tonieninja/zenith-player"><img src="https://api.scorecard.dev/projects/github.com/tonieninja/zenith-player/badge" alt="OpenSSF Scorecard"></a>
</p>

<a href="https://github.com/tonieninja/zenith-player/releases/latest"><img src="assets/showcase.svg" width="100%" alt="Zenith screens: home, lyrics, explore, queue and plugins"></a>

## Download

<a href="https://github.com/tonieninja/zenith-player/releases/latest"><img src="assets/dl-windows-wide.svg" width="100%" alt="Download for Windows 10 and 11: installer or portable, 64 or 32 bit"></a><a href="https://github.com/tonieninja/zenith-player/releases/latest"><img src="assets/dl-linux.svg" width="50%" alt="Download for Linux: deb, rpm or AppImage"></a><a href="https://github.com/tonieninja/zenith-player/releases/latest"><img src="assets/dl-macos.svg" width="50%" alt="Download for macOS 11 or newer, universal"></a>

With [Scoop](https://scoop.sh): `scoop bucket add zenith https://github.com/tonieninja/scoop-zenith`, then `scoop install zenith/zenith`.
Scoop updates it with `scoop update zenith`; Zenith then only links to the new release.

The builds aren't signed yet, so Windows SmartScreen will complain: More info → Run anyway. Free code signing
from [SignPath.io](https://about.signpath.io), with a certificate by [SignPath Foundation](https://signpath.org),
is being set up ([code signing policy](CODE_SIGNING.md)).

<details>
<summary>Which file do I need?</summary>
<br>

| System               | File                                                                                |
| -------------------- | ----------------------------------------------------------------------------------- |
| Windows 10/11        | `Zenith_<version>_x64-setup.exe`, or `_x64_portable.exe` if you can't install stuff |
| Windows on ARM       | `Zenith_<version>_arm64-setup.exe` / `_arm64_portable.exe`                          |
| Old 32-bit Windows   | `Zenith_<version>_x86-setup.exe` / `_x86_portable.exe`                              |
| Debian, Ubuntu, Mint | `Zenith_<version>_amd64.deb`                                                        |
| Fedora, openSUSE     | `Zenith-<version>-1.x86_64.rpm`                                                     |
| Arch Linux           | `zenith-player-bin-<version>-1-x86_64.pkg.tar.zst`                                  |
| Any Linux            | `Zenith_<version>_amd64.AppImage`, or the `.tar.gz` with `install.sh`               |
| Linux on ARM64       | `Zenith_<version>_arm64.deb`, `Zenith-<version>-1.aarch64.rpm`, `_aarch64.AppImage` |
| macOS 11+            | `Zenith_<version>_universal.dmg` (built by CI, I don't have a Mac to test it)       |

On macOS open it once, then System Settings → Privacy & Security → Open Anyway. `SHA256SUMS` is attached to
every release. Releases after 4.10.2 also carry a build attestation:
`gh attestation verify <file> --repo tonieninja/zenith-player` checks that GitHub Actions built the file from this
repository and nobody changed it since. `zenith-sbom.json` lists every library inside (CycloneDX).

</details>

## What it does

<img src="assets/card-lyrics-wide.svg" width="100%" alt="Lyrics from 11 sources: LRCLib, Musixmatch, YouTube Music, LyricsPlus, Boidu, Unison, NetEase, QQ Music, Kugou, Genius and lyrics.ovh. Synced, with karaoke fill, an overlay and a window for your second screen"><img src="assets/card-eq.svg" width="50%" alt="A 15-band EQ in a small Rust audio engine, with loudness normalization next to it"><img src="assets/card-crossfade.svg" width="50%" alt="Crossfade and gapless: 2 to 12 second crossfades, or songs that run into each other without a gap"><img src="assets/card-remote-wide.svg" width="100%" alt="Your phone is the remote: scan the code on the same Wi-Fi, then skip, like and change the volume from the phone. Queue, live lyrics and search are there too"><img src="assets/card-plugins.svg" width="50%" alt="52 optional features: hotkeys, crossfade, Discord, ListenBrainz, a mini player. Turn on what you want"><img src="assets/card-offline.svg" width="50%" alt="Offline, no ads, no telemetry: save tracks and play them without internet, settings stay on your computer">

### Listening

- Home, Explore with charts, moods and genres, Search, and a Library with podcasts and history
- Recognize a song playing in another app, from the search bar or a global hotkey (Windows and Linux)
- Your own files on your YouTube Music account: upload them from the Library, play them and delete them
- New releases with a shelf for the artists you follow and an optional notification on release day, and charts for
  68 countries or the whole world
- A queue with drag and drop, shuffle and loop, and a radio that keeps going after the last track. It skips
  remixes and sped-up copies of the song you just heard, songs you skipped or disliked, and anything played in
  the last two days
- Shuffle has a third state that slips a starred suggestion in after every few songs of the list
- Shared playlists: send an invitation link from the playlist manager, or paste one you got into the search bar to
  join
- Chapters of a mix or a concert on the progress bar, with their names and a shortcut to jump between them, and the
  most played parts of a song when you point at the bar.
- Sound quality of your choice, a lower one on a metered network and another for downloads.
- Your own HTTP, HTTPS or SOCKS5 proxy, and another version of a song when the one you picked is blocked in your country
- Crossfade, gapless playback, loudness normalization to the level you pick and a choice of the output device. Automix picks the
  crossfade length from the songs' energy and starts it on the beat, and the next songs can be sorted by tempo
  or genre
- Headphone correction from the AutoEq index or an Equalizer APO file, and bit-perfect output on Windows
  (WASAPI exclusive, at the song's own sample rate and bit depth)
- A waveform in the seek bar, drawn from the loudness of the whole song
- Five styles for the whole window: Zenith, ones modeled on Apple Music, Windows 11 and Windows 98, and black and white
- A dark or light theme, or the same one as your system, in your own colors or in those of the playing cover or of
  your wallpaper
- Your own font, interface size (Ctrl and +/-) and app icon, and a see-through window (Mica or Acrylic) on Windows 11
- The music video in place of the cover, up to 1440p, or just a short silent loop from it, and a full screen view (F11) with the lyrics, a clock and
  bars that move with the music
- A night mode that evens out loud and quiet parts, mono, a left and right balance, and a start, an end and
  a volume of its own for any song
- Speed with the pitch kept, or the key moved up or down by semitones, plus an A-B loop, a sleep timer and a
  bass boost, with a limiter so loud presets don't clip
- Cast to a Chromecast, Google TV, DLNA receiver (most smart TVs, Kodi) or AirPlay TV
- Karaoke: the lead vocals come out on your own computer, with a model from
  [Ultimate Vocal Remover](https://github.com/Anjok07/ultimatevocalremovergui), and a slider brings back as much
  of the voice as you want. Nothing is uploaded, and the next songs in the queue are ready before they play
- Play Anywhere: move the song you're playing, at the same second, to Zenith on your other computer, and use the
  phone remote away from home. Both go encrypted through an ntfy relay
- Block artists you don't want to hear, or skip AI-generated music with a community list
  ([Soul Over AI](https://souloverai.com) and [Spotify AI Blocker](https://github.com/CennoxX/spotify-ai-blocker))
- YouTube comments next to the queue, with replies; a time in a comment takes you there in the song

### Your music

- Playlists you can edit, merge and reorder, with a cover of your own, synced back to YouTube Music, plus local
  folders for the sidebar
- Select songs with Ctrl and Shift in search, the Library, playlists and the queue, then queue them, add them to
  a playlist or remove them together
- A library on your computer: collections in folders and tags for any song, sorted by title, artist, plays or
  last played
- Pin up to six playlists, albums or artists to the top of the sidebar, drag your playlists into your own order and
  hide the ones you never open
- Suggestions under your own playlists, each with an Add button
- Play counts in lists: YouTube's total and how many times you played the song yourself
- Your earlier YouTube Music plays from Google Takeout, so the Recap starts with years of listening; single songs
  can be removed from the history on your account
- Smart playlists that fill themselves by a rule: the songs you spent the most time on this month, the ones you
  haven't heard in a while or the newest in your library, also by tempo and genre
- Your own FLAC, MP3 and Opus files: any YouTube Music song that matches a file by artist, title and length plays
  from the disk, with the same playlists and covers. The files also get their own category in the Library,
  with covers from their tags or from the album folder, and lyrics from an `.lrc` file next to the song or from
  its tags come before any lyrics from the internet
- Open a song or an M3U list straight from Explorer, Finder or your file manager. On Windows, tick the box at the
  end of the installer: Zenith shows up in Open with and Default apps, and your default player stays as it is
- Downloads for offline play, and copies of them in any folder as MP3 320 kb/s, FLAC, WAV or the original file,
  with title, artist and cover. Your favorites and a daily mix of songs like the ones you play can download by
  themselves, off metered networks
- For you starts with shelves worked out from what you play, and a listening recap shows your minutes, top
  artists and songs, streaks and the hours you listen, per year, month or all time. Both work without an account
- Liked songs and playlists move over from Spotify in the same order, from its data file, a link or your account;
  you decide about unsure matches. Playlists also go to Spotify, or out to CSV and JSON. A public link from
  Spotify, Apple Music, Deezer or TIDAL, or a pasted list of songs, becomes a playlist

### Around the player

- Last.fm, Libre.fm and ListenBrainz scrobbling (also to Maloja, Koito or another ListenBrainz-compatible server), Discord presence, DualSense, global hotkeys you can rebind
- Scrobbles with the album and the right artist also for uploads titled “Artist - Title”, a correction for any song, and
  your likes as loved tracks on Last.fm if you want
- Scrobbles for the other apps you pick too, like Spotify or a browser (Windows and Linux)
- A now playing card for OBS, ready keys for Stream Deck and a webhook for Home Assistant
- A notification when the song changes, and a card of the song with your own text, as a PNG or a moving GIF
- Optional Google sign-in for your library, the session stays on your machine; you can also take it from Firefox
  or a Chromium browser, and switch between several accounts and their channels from the title bar
- A local REST API and an MCP server for scripts and automation, off until you turn it on
- Starting Zenith again with `--toggle`, `--next`, `--prev` or `--like` controls the running app, handy for scripts
  and window manager key bindings
- A browser extension for Chromium and Firefox puts Open in Zenith on YouTube and YouTube Music and on YouTube
  links ([extension](extension/README.md))
- Every option sits on one settings page (Ctrl+,) with a search that shows the switch right away
- Your own plugins: a folder with a manifest and a script, run in a sandbox with only the permissions it asks for
- Updates download in the background and install when you close Zenith; with the .msi, .deb and .rpm Zenith
  offers the update and you install it yourself
- Beta versions, if you turn them on in Settings, come a few days before everyone else gets the update
- English, Polish, German, Spanish, French, Brazilian Portuguese and Italian

Every optional feature is described in [docs/PLUGINS.md](docs/PLUGINS.md).

## Light on memory

<img src="assets/card-ram.svg" width="100%" alt="RAM use while a song plays: main window and mini player about 160 MB, main window alone about 135 MB, in the tray with the mini player about 40 MB, in the tray alone 15 MB, measured on Windows 11">

On Windows and Linux, closing to the tray puts the main window away and the Rust engine keeps playing. On Linux the
window is dropped after 3 s. On Windows it falls asleep after 30 s, which takes a few MB more but brings it back in
about 0.2 s, and is dropped ten minutes later. The same happens after 90 s minimized; the taskbar button stays and a
click brings the window back where you left it. On macOS the window stays loaded in the tray.
With the window dropped and the mini player closed there's no WebView2 running at all, one process and next to no CPU.
Scrobbling, Discord, the webhook, stats, SponsorBlock and the sleep timer keep going without it
([which features](docs/PLUGINS.md#when-the-window-is-gone)).

Measured on Windows 11 with a song playing and synced lyrics on screen: the Memory column in Task Manager for
every Zenith and WebView2 process, added up. The tray numbers are from after the window was dropped.

## Questions

<details>
<summary>Do I need YouTube Premium or a Google account?</summary>
<br>

No. Without signing in, albums, playlists, artists and songs you save stay on your computer; signing in adds
your YouTube Music library, likes and playlists. Zenith plays the best free stream YouTube Music serves, Opus at
about 160 kbps. Signed in with Premium, it picks the 256 kbps stream when YouTube offers it, though nobody has
confirmed that on a Premium account yet.

</details>

<details>
<summary>Is it allowed? Can my account get banned?</summary>
<br>

YouTube's terms don't allow unofficial clients, so using Zenith is your own risk. Zenith talks to YouTube Music
the same way the website does, with your session if you sign in, and the cookies only ever go to Google.
If you'd rather not risk your main account, don't sign in.

</details>

<details>
<summary>How is it different from other YouTube Music desktop apps?</summary>
<br>

Most of them put the YouTube Music website in a browser window. Zenith draws its own interface, plays the audio
in a small engine written in Rust and doesn't need yt-dlp, Node, mpv or ffmpeg. That's why it can let the whole
interface go when it sits in the tray, and why it has its own EQ, crossfade and gapless playback.

</details>

<details>
<summary>What doesn't work yet?</summary>
<br>

- AirPlay only reaches receivers that take a link without pairing; newer Apple TVs ask for pairing, which Zenith
  doesn't do. The Listening Room doesn't connect to other computers yet.
- Downloads are kept as the `.webm` or `.m4a` files YouTube streams; MP3, FLAC and WAV are copies you save to a
  folder.
- I can't test the macOS build myself. It also uses Tauri's private macOS API, which the transparent lyrics
  overlay and mini player need, so it can't go to the Mac App Store.
- Flatpak, AUR and Homebrew packages are prepared in [packaging](packaging/README.md) but not published.

</details>

## What's next

Planned for the next releases, roughly in this order:

- VST3 effects in the audio chain
- Lyrics Studio: fix lyrics and their timing, and share the fixes with other Zenith users
- a plugin store, where every plugin is checked before it's listed
- one process in Task Manager instead of several
- Android and iOS, and later a native interface instead of the web view

Ideas and votes: [Discussions](https://github.com/tonieninja/zenith-player/discussions).

### Packagers welcome

Zenith isn't in any distro repo, Flathub, the AUR or Homebrew yet. [packaging](packaging/README.md) has a
Flatpak manifest, a PKGBUILD, a Homebrew cask and a Nix package to start from. If you package it somewhere
else (COPR, OBS, Snap, a distro), open an issue and it gets a link here.

## Help

- Something broken: [Problems](docs/TROUBLESHOOTING.md), then
  [open an issue](https://github.com/tonieninja/zenith-player/issues/new/choose).
- Questions and ideas: [Discussions](https://github.com/tonieninja/zenith-player/discussions).
- Phone remote setup: [docs/REMOTE.md](docs/REMOTE.md).
- Local API and MCP: [docs/LOCAL-API.md](docs/LOCAL-API.md). OBS, Stream Deck, Home Assistant and Rainmeter: [docs/INTEGRATIONS.md](docs/INTEGRATIONS.md).
- Building it and sending a PR: [docs/BUILDING.md](docs/BUILDING.md) and
  [CONTRIBUTING](.github/CONTRIBUTING.md).

## Privacy

No telemetry and no account of mine to sign up for. Settings, history and your Google cookies stay on your
computer. What leaves it:

- Music, search and your library come from YouTube Music, and the Google cookies only go to Google.
- Lyrics: the title, artist and length of the song go to the lyrics sources you leave on (Settings → Lyrics).
- On start and every 6 hours Zenith asks GitHub if there's a newer release.
- Only after you turn them on: Discord, Last.fm, Libre.fm, ListenBrainz, Spotify, the webhook, the phone remote and Cast
  on your network, the internet remote and Play Anywhere (encrypted, through ntfy.sh or your own server), lyrics
  translation (the lines go to Google Translate), Deezer for Similar artists, sorting by genre and playlist links,
  karaoke (one download of the model from GitHub and ONNX Runtime from NuGet) and headphone correction (the
  AutoEq index on GitHub).
- SponsorBlock only gets the first 4 characters of a hash of the video id, while Thumbs down count sends
  Return YouTube Dislike the id of each song you open in Now playing. Skip AI music downloads its signed
  list from ailist.flow-tube.org at most once a day. Japanese romanization and furigana download a dictionary
  from jsDelivr once.
- The microphone is used only by Voice ducking while it's on, and nothing is recorded.

The full version, with where the data is stored and how to delete it: [PRIVACY.md](PRIVACY.md).

## Thanks

Big thanks to [melo](https://github.com/melo-foundation/) for all his help with testing, bug reports and
debugging Zenith on Linux on his own machine: Fedora KDE on Wayland, a laptop RTX 3080 Ti and a 4K screen at
200% scale.

Thanks to tali _(talixces)_ for telling me what's broken and what works, for testing, and for his honest
opinion on everything I added or changed.

Thanks to bdj _(bedziejadl)_ for refusing to believe Zenith was safe and not a virus. Every app needs at
least one user that suspicious.

Thanks to kulson _(culiouscezarus)_ for giving me a bass EQ preset when I asked. It didn't end up in Zenith, but thanks for
the time spent on it.

Thanks to Krzyś _(kśek)_ for just being around. Even when he isn't around, he's there, somewhere...

And thanks to Olvi, my mooshroom girlfriend, for sticking with me even though I spend way too much time at
my PC, and for holding me even when my math grades went down.

Zenith is free and stays free. If you like it and want to say thanks,
[buy me a coffee](https://buymeacoffee.com/tonieninja). There's the same link in Settings, About.

<br>

<p align="center">
  <img src="src-tauri/icons/128x128.png" width="56" alt="">
</p>

<p align="center">
  <sub>
    AGPL-3.0-only, see <a href="LICENSE">LICENSE</a> and <a href="NOTICE">NOTICE</a>. Bundled third-party code is listed in <a href="THIRD_PARTY_NOTICES.md">THIRD_PARTY_NOTICES.md</a>. <a href="CODE_SIGNING.md">Code signing policy</a>.<br>
    Zenith is an independent project, not affiliated with, endorsed by or sponsored by Google or YouTube.<br>
    YouTube, YouTube Music and Google are trademarks of Google LLC. The music and lyrics belong to whoever owns them.
  </sub>
</p>
