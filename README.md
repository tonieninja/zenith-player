<p align="center">
  <img src="src-tauri/icons/128x128@2x.png" width="96" alt="">
</p>

<h1 align="center">Zenith</h1>

<p align="center">
  <b>A YouTube Music player for Windows, Linux and macOS, with no ads.</b><br>
  It has its own interface, its own audio engine in Rust and lyrics that follow every word. No Electron:<br>
  a 13 MB installer on Windows and about 18 MB of RAM when it plays from the tray.
</p>

<p align="center">
  <a href="#download"><b>Download</b></a>
  &nbsp;·&nbsp;
  <a href="https://zenithplayer.me">Website</a>
  &nbsp;·&nbsp;
  <a href="#what-it-weighs">What it weighs</a>
  &nbsp;·&nbsp;
  <a href="#what-it-does">What it does</a>
  &nbsp;·&nbsp;
  <a href="#questions">Questions</a>
  &nbsp;·&nbsp;
  <a href="#privacy">Privacy</a>
  &nbsp;·&nbsp;
  <a href="https://discord.gg/b5raDnbFQY">Discord</a>
</p>

<p align="center">
  <a href="https://github.com/tonieninja/zenith-player/releases/latest"><img src="https://img.shields.io/github/v/release/tonieninja/zenith-player?label=release&color=3f72e8" alt="Latest release"></a>
  <a href="https://github.com/tonieninja/zenith-player/actions/workflows/youtube.yml"><img src="https://github.com/tonieninja/zenith-player/actions/workflows/youtube.yml/badge.svg" alt="Daily check against YouTube"></a>
  <a href="https://scorecard.dev/viewer/?uri=github.com/tonieninja/zenith-player"><img src="https://api.scorecard.dev/projects/github.com/tonieninja/zenith-player/badge" alt="OpenSSF Scorecard"></a>
</p>

<a href="https://github.com/tonieninja/zenith-player/releases/latest">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/hero-dark.webp">
    <img src="assets/hero-light.webp" width="100%" alt="Zenith playing a song: the cover on the left, synced lyrics on the right with the current line filling word by word, and the mini player in front">
  </picture>
</a>

<p align="center"><sub>Real screenshots. The songs, covers and lyrics on them are made up.</sub></p>

## What it weighs

|                                    | Zenith      | YouTube Music in a browser | Pear Desktop            |
| ---------------------------------- | ----------- | -------------------------- | ----------------------- |
| RAM, window open, lyrics on screen | **170 MB**  | 410 MB                     | not measured            |
| RAM, playing from the tray         | **18 MB**   | the tab has to stay open   | not measured            |
| Windows download                   | **13 MB**   | a browser                  | about 127 MB            |
| What it is                         | its own app | a website                  | the website in Electron |

<details>
<summary>How I measured, and how it gets that low</summary>
<br>

Windows 11, the same song playing for a minute: the Memory column in Task Manager for every process of the app added
up, WebView2 and the browser's own processes included. The browser is Chromium 159 with one tab, a new profile and no
extensions. The tray number is from after the window was dropped. With the mini player open Zenith takes about 220 MB, and about 50 MB when only the mini player is left on
screen. I didn't run Pear Desktop; its download size is from its 3.12.1 release.
Leave Zenith open behind another app and it goes down to about 70 MB after half a minute.
[The scripts](scripts/bench/README.md) measure any player, so you can check this on your computer.

On Windows and Linux, closing to the tray puts the main window away and the Rust engine keeps playing. On Linux the
window is dropped after 3 s. On Windows it falls asleep after 30 s, which takes a few MB more but brings it back in
about 0.2 s, and is dropped ten minutes later. The same happens after 90 s minimized; the taskbar button stays and a
click brings the window back where you left it. On macOS the window stays loaded in the tray.
With the window dropped and the mini player closed there's no WebView2 running at all, one process and next to no CPU.
Scrobbling, Discord, the webhook, stats, SponsorBlock and the sleep timer keep going without it
([which features](docs/PLUGINS.md#when-the-window-is-gone)).

</details>

## Download

<a href="https://github.com/tonieninja/zenith-player/releases/latest"><img src="assets/dl-windows-wide.svg" width="100%" alt="Download for Windows 10 and 11: installer or portable, 64 or 32 bit"></a><a href="https://github.com/tonieninja/zenith-player/releases/latest"><img src="assets/dl-linux.svg" width="50%" alt="Download for Linux: deb, rpm or AppImage"></a><a href="https://github.com/tonieninja/zenith-player/releases/latest"><img src="assets/dl-macos.svg" width="50%" alt="Download for macOS 11 or newer, universal"></a>

With [Scoop](https://scoop.sh): `scoop bucket add zenith https://github.com/tonieninja/scoop-zenith`, then `scoop install zenith/zenith`.
Scoop updates it with `scoop update zenith`; Zenith then only links to the new release.

The portable file needs no installation, but your settings and sign-in stay in your Windows profile, so on another
computer you start clean and sign in again.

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

<img src="assets/card-karaoke-wide.svg" width="100%" alt="Karaoke from any song: a slider takes the lead vocals out while the music and the words go on. It runs on your computer, nothing is uploaded"><img src="assets/card-lyrics-wide.svg" width="100%" alt="Lyrics from 11 sources: LRCLib, Musixmatch, YouTube Music, LyricsPlus, Boidu, Unison, NetEase, QQ Music, Kugou, Genius and lyrics.ovh. Synced, with karaoke fill, an overlay and a window for your second screen"><img src="assets/card-eq.svg" width="50%" alt="A 15-band EQ in a small Rust audio engine, with loudness normalization next to it"><img src="assets/card-crossfade.svg" width="50%" alt="Crossfade and gapless: 2 to 12 second crossfades, or songs that run into each other without a gap"><img src="assets/card-remote-wide.svg" width="100%" alt="Your phone is the remote: scan the code on the same Wi-Fi, then skip, like and change the volume from the phone. Queue, live lyrics and search are there too"><img src="assets/card-plugins.svg" width="50%" alt="52 optional features: hotkeys, crossfade, Discord, ListenBrainz, a mini player. Turn on what you want"><img src="assets/card-offline.svg" width="50%" alt="Offline, no ads, no telemetry: save tracks and play them without internet, settings stay on your computer">

| Part              | What's in it                                                                                                                                                         |
| ----------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Music**         | Home, Explore, moods, new releases, charts for 68 countries, podcasts, chapters, comments, a radio that skips what you just heard                                    |
| **Library**       | Yours from YouTube Music when you sign in, one on your computer when you don't. Collections, tags, smart playlists, shared playlists, play counts and a yearly recap |
| **Your files**    | FLAC, MP3 and Opus from your disk, and uploads to your YouTube Music account                                                                                         |
| **Sound**         | 15-band EQ, AutoEq and Equalizer APO profiles, crossfade on the beat, gapless, loudness normalization, night mode, speed and key, bit-perfect output on Windows      |
| **Lyrics**        | 11 sources, word by word, translation, romanization and furigana, an overlay on the desktop, a second screen, `.lrc` files                                           |
| **Karaoke**       | Vocals removed on your computer, three models to pick from, with a slider to bring them back                                                                         |
| **Offline**       | Downloads, automatic ones for your favorites, and copies as MP3 320 kb/s, FLAC or WAV                                                                                |
| **Picture**       | Music videos up to 1440p, a full screen view with a visualizer, short video loops on the cover, a mini player                                                        |
| **Other screens** | Chromecast, DLNA and AirPlay TVs, the phone remote (also away from home), Play Anywhere between your computers                                                       |
| **Moving in**     | Liked songs and playlists from Spotify, playlists from Apple Music, Deezer and TIDAL, plays from Google Takeout                                                      |
| **Connections**   | Last.fm, Libre.fm and ListenBrainz, also for what other apps play; Discord, OBS, Stream Deck, Home Assistant, a REST API and an MCP server                           |
| **Control**       | Ctrl+K for everything, shortcuts you can change, global hotkeys, media keys, DualSense, song recognition                                                             |
| **Quiet**         | Blocked artists, no AI-generated music, SponsorBlock, a private session, a sleep timer                                                                               |
| **Yours**         | 52 optional features, your own plugins in a sandbox, 7 languages                                                                                                     |

Every feature with its details: [docs/FEATURES.md](docs/FEATURES.md). The optional ones, with a switch each:
[docs/PLUGINS.md](docs/PLUGINS.md).

## What it looks like

<img src="assets/styles.webp" width="100%" alt="One window cut into five strips, each in another style: Coral, Fjord, Pixel, Zenith's own and black and white">

Five styles for the whole window, each dark and light, and 22 color themes that go with any of them, Hatsune Miku and
Kasane Teto among them. Colors can also come from the cover or from your wallpaper.

|  ![The list of favorites with a cover in every row](assets/shot-favorites.webp)   |    ![The queue next to the cover](assets/shot-queue.webp)     |
| :-------------------------------------------------------------------------------: | :-----------------------------------------------------------: |
|              Favorites, albums, collections and files in one library              |    The queue, related songs and comments next to the cover    |
| ![The Ctrl+K palette with songs, settings and commands](assets/shot-palette.webp) | ![The settings page with a search](assets/shot-settings.webp) |
|                     Ctrl+K finds settings, commands and songs                     |            Every option on one page, with a search            |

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
- Questions and ideas: [Discussions](https://github.com/tonieninja/zenith-player/discussions) or
  [Discord](https://discord.gg/b5raDnbFQY).
- Phone remote setup: [docs/REMOTE.md](docs/REMOTE.md).
- Local API and MCP: [docs/LOCAL-API.md](docs/LOCAL-API.md). OBS, Stream Deck, Home Assistant and Rainmeter: [docs/INTEGRATIONS.md](docs/INTEGRATIONS.md).
- Building it yourself: [docs/BUILDING.md](docs/BUILDING.md). What helps and why I don't merge pull requests:
  [CONTRIBUTING](.github/CONTRIBUTING.md).

## Privacy

No ads, no analytics and no account of mine to sign up for. Settings, history and your Google cookies stay on
your computer. What leaves it:

- Music, search and your library come from YouTube Music, and the Google cookies only go to Google.
- Lyrics: the title, artist and length of the song go to the lyrics sources you leave on (Settings → Lyrics).
- On start and every 6 hours Zenith asks GitHub if there's a newer release.
- After a crash or a freeze, the next start sends a report to crash.zenithplayer.me: version, system, graphics card,
  plugins and the last log lines with paths, links and song ids taken out. Kept for 30 days, without your IP address.
  Once per version it also counts the install (version, system, processor type, no id). You can turn both off on the
  first screen or in Settings.
- Only after you turn them on: Discord, Last.fm, Libre.fm, ListenBrainz, Spotify, the webhook, the phone remote and Cast
  on your network, the internet remote and Play Anywhere (encrypted, through ntfy.sh or your own server), lyrics
  translation (the lines go to Google Translate), Deezer for Similar artists, sorting by genre and playlist links,
  karaoke (one download of the model from GitHub or Hugging Face and ONNX Runtime from NuGet) and headphone correction (the
  AutoEq index on GitHub).
- SponsorBlock only gets the first 4 characters of a hash of the video id, while Thumbs down count sends
  Return YouTube Dislike the id of each song you open in Now playing. Skip AI music downloads its signed
  list from ailist.flow-tube.org at most once a day. Japanese romanization and furigana download a dictionary
  from jsDelivr once.
- Song recognition listens to what your computer plays for a few seconds after you click it and sends a fingerprint of
  it, not the sound, to Shazam.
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
