<p align="center">
  <a href="https://zenithplayer.me">
    <picture>
      <source media="(max-width: 600px)" srcset="assets/zenith-phone.webp">
      <source media="(prefers-reduced-motion: reduce)" srcset="assets/zenith.webp">
      <source type="image/avif" srcset="assets/zenith-loop.avif">
      <img src="assets/zenith.webp" width="838" alt="Zenith Player: YouTube Music in 9 MB of RAM">
    </picture>
  </a>
</p>

<p align="center">
  <b>Zenith Player is a free, open source desktop app for YouTube Music on Windows, Linux and macOS, with no ads.</b><br>
  It's written in Rust, draws its own window and has its own audio engine, so there is no Electron inside.<br>
  On Windows it takes 9 MB of RAM with the window open and about 7 MB when it plays from the tray.
</p>

<p align="center">
  <a href="https://github.com/tonieninja/zenith-player/releases/latest"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/get-windows-dark.svg"><img src="assets/get-windows-light.svg" width="270" alt="Download for Windows: installer or portable"></picture></a>
  <a href="https://github.com/tonieninja/zenith-player/releases/latest"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/get-linux-dark.svg"><img src="assets/get-linux-light.svg" width="270" alt="Download for Linux: deb, rpm or AppImage"></picture></a>
  <a href="https://github.com/tonieninja/zenith-player/releases/latest"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/get-macos-dark.svg"><img src="assets/get-macos-light.svg" width="270" alt="Download for macOS 11 or newer, universal"></picture></a>
</p>

<p align="center">
  <a href="#what-it-weighs">What it weighs</a> &nbsp;·&nbsp;
  <a href="#download">Which file</a> &nbsp;·&nbsp;
  <a href="#questions">Questions</a> &nbsp;·&nbsp;
  <a href="docs/README.md">Documentation</a> &nbsp;·&nbsp;
  <a href="https://zenithplayer.me">Website</a> &nbsp;·&nbsp;
  <a href="https://discord.gg/b5raDnbFQY">Discord</a>
</p>

<p align="center">
  <picture>
    <source media="(min-width: 601px) and (prefers-color-scheme: dark)" srcset="assets/window-dark.webp">
    <source media="(min-width: 601px) and (prefers-color-scheme: light)" srcset="assets/window-light.webp">
    <source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="assets/window-dark-phone.webp">
    <source media="(max-width: 600px) and (prefers-color-scheme: light)" srcset="assets/window-light-phone.webp">
    <img src="assets/window-light.webp" width="838" alt="Zenith halfway through a song: the cover, the lyrics with the current line lit up and the player bar below">
  </picture>
</p>

<p align="center"><sub>Real screenshots. The songs, covers and lyrics on them are made up.</sub></p>

## What it does

<p align="center">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="assets/lyrics-dark-still.webp">
    <source media="(prefers-color-scheme: dark)" srcset="assets/lyrics-dark.webp">
    <img src="assets/lyrics-light.webp" width="838" alt="Lyrics with Word by word turned on: each word lights up as it is sung, and the next line slides into place">
  </picture>
</p>

Synced lyrics from 11 sources, line by line, or word by word like here once you turn it on. Add a translation, a line in
Latin letters or furigana, and when a song has no lyrics, write and time your own.

<p align="center">
  <picture><source media="(prefers-color-scheme: dark)" srcset="assets/card-library-dark.webp"><img src="assets/card-library-light.webp" width="405" alt="One library for all of it: YouTube Music, your FLACs, and your own Navidrome, Jellyfin or Plex. A grid of album covers"></picture>
  <picture><source media="(prefers-color-scheme: dark)" srcset="assets/card-palette-dark.webp"><img src="assets/card-palette-light.webp" width="405" alt="Ctrl+K puts up with typos: songs, settings and commands from one box. Typing nigth finds Night Drive and Night Garden"></picture>
  <picture><source media="(prefers-color-scheme: dark)" srcset="assets/card-remote-dark.webp"><img src="assets/card-remote-light.webp" width="405" alt="Your phone is the remote: scan a code once, then skip, search and read along from the couch. The remote open on two phones"></picture>
  <picture><source media="(prefers-color-scheme: dark)" srcset="assets/card-mini-dark.webp"><img src="assets/card-mini-light.webp" width="405" alt="Small when you're working: a mini player on top, and the lyrics over whatever you have open"></picture>
  <picture><source media="(prefers-color-scheme: dark)" srcset="assets/card-sound-dark.webp"><img src="assets/card-sound-light.webp" width="405" alt="Tuned to your headphones: 15 bands, AutoEq profiles, crossfade on the beat, gapless and VST3 effects. The equalizer sliders"></picture>
  <picture><source media="(prefers-color-scheme: dark)" srcset="assets/card-recap-dark.webp"><img src="assets/card-recap-light.webp" width="405" alt="The whole year, day by day: minutes, streaks and top songs, counted on your own computer. A calendar of listening"></picture>
</p>

### Take the singer out

<p align="center">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="assets/karaoke-still.webp">
    <source type="image/avif" srcset="assets/karaoke-loop.avif">
    <img src="assets/karaoke-still.webp" width="838" alt="Karaoke: the slider goes left, the orange wave of the singer goes flat and the band plays on. Then the slider goes back and so does the voice">
  </picture>
</p>

Karaoke removes the vocals on your own computer, on the graphics card or the processor. The slider brings back as much of
the voice as you want. Practice mode splits a song into vocals, drums, bass and the rest, each with its own slider.
Nothing is uploaded.

<details>
<summary>Everything else it does</summary>
<br>

<table>
  <tr><td><b>Finding&nbsp;music</b></td><td>Home, Explore, charts by country, new releases, podcasts, song recognition, a radio that skips what you just heard</td></tr>
  <tr><td><b>Your&nbsp;library</b></td><td>Yours from YouTube Music when you sign in, one on your computer when you don't. Collections, tags, smart playlists, play counts and a yearly recap</td></tr>
  <tr><td><b>Offline</b></td><td>Downloads, automatic ones for your favorites, and copies as MP3 320 kb/s, FLAC or WAV</td></tr>
  <tr><td><b>Moving&nbsp;in</b></td><td>Liked songs and playlists from Spotify, playlists from Apple Music, Deezer and TIDAL, playlists and plays from Google Takeout, and what Aeri or limusic kept on this computer</td></tr>
  <tr><td><b>Other&nbsp;screens</b></td><td>Chromecast, DLNA and AirPlay, casting from the YouTube Music app on your phone to Zenith, and handing a song over to your other computer</td></tr>
  <tr><td><b>Singing&nbsp;along</b></td><td>Three vocal removal models to pick from, and the next songs in the queue are ready before they play</td></tr>
  <tr><td><b>Connections</b></td><td>Last.fm, Libre.fm, ListenBrainz, Discord, OBS, Stream Deck, Home Assistant, a DualSense pad, a REST API and an MCP server</td></tr>
  <tr><td><b>Peace&nbsp;and&nbsp;quiet</b></td><td>Blocked artists, no AI-generated music, SponsorBlock, a private session, a sleep timer</td></tr>
  <tr><td><b>Your&nbsp;own&nbsp;way</b></td><td>40 optional features with a switch each, your own plugins in a sandbox, shortcuts you can change, 28 languages</td></tr>
</table>

Lyrics also run in a see-through overlay or on your second screen. Every feature in detail: [docs/FEATURES.md](docs/FEATURES.md).

</details>

### Twelve looks

<p align="center">
  <picture>
    <source media="(max-width: 600px)" srcset="assets/styles-phone.webp">
    <source media="(prefers-reduced-motion: reduce)" srcset="assets/styles.webp">
    <img src="assets/styles-loop.webp" width="838" alt="The same window in twelve styles, one after another: Zenith, Coral, Brut, Pixel, Clear Glass, Gazette, Hi-Fi, Mochi, black and white, Blueprint, Fjord and Mono">
  </picture>
</p>

Each one is dark or light, there are 43 color themes on top, Hatsune Miku and Kasane Teto among them, or the colors
come from the cover. The player itself has six layouts.

## What it weighs

<p align="center">
  <img src="assets/memory.svg" width="684" alt="Memory with a song playing, drawn to scale: YouTube Music in a browser 410 MB, Zenith 9 MB, Zenith from the tray 7 MB">
</p>

|                                      | Zenith    | YouTube Music in a browser |
| ------------------------------------ | --------- | -------------------------- |
| RAM, window open, lyrics on screen   | **9 MB**  | 410 MB                     |
| RAM, playing from the tray           | **7 MB**  | the tab has to stay open   |
| From a click to a window you can use | **0.6 s** | not measured               |
| Windows download                     | **24 MB** | a browser                  |

Up to 4.10 the window was a web page. In 5.0 it's native, drawn with [Slint](https://slint.dev).

<details>
<summary>How I measured</summary>
<br>

Windows 11, the same song playing for a minute, the Memory column in Task Manager for every process of the app added up.
A window you just opened takes about 15 MB. After 30 seconds without a click Zenith gives the memory it isn't using back to
Windows, and the column stays between 7 and 10 MB.
The browser has one tab, a new profile and no extensions. The start is the median of 20.

With the mini player open Zenith takes about 10 MB, and about 7 MB when only the mini player is left on
screen. Karaoke, practice mode and VST3 effects take more while they work.

Closing to the tray drops the window with its covers, and the engine plays on. Scrobbling, Discord, the phone remote,
casting, SponsorBlock and the sleep timer don't need the window ([the list](docs/PLUGINS.md#when-the-window-is-closed)).

[One script](scripts/bench/README.md) measures any player, so you can check this on your own computer. How Zenith compares
with Aeri (ytm-rs), limusic and Pear Desktop, feature by feature, is [on the website](https://zenithplayer.me/compare/).

</details>

## Download

The buttons at the top open the [latest release](https://github.com/tonieninja/zenith-player/releases/latest). With
[Scoop](https://scoop.sh):

```sh
scoop bucket add zenith https://github.com/tonieninja/scoop-zenith
scoop install zenith/zenith
```

On macOS with [Homebrew](https://brew.sh):

```sh
brew install --cask tonieninja/tap/zenith-player
```

Linux has [apt and dnf repositories](https://zenithplayer.me/youtube-music-linux/), so Zenith updates with the rest of the system.

The website has the steps for [Windows](https://zenithplayer.me/youtube-music-windows/),
[Linux](https://zenithplayer.me/youtube-music-linux/) and [macOS](https://zenithplayer.me/youtube-music-mac/).

> [!NOTE]
> The builds aren't signed yet, so the system will warn you. On Windows click More info → Run anyway. On macOS open Zenith
> once, then System Settings → Privacy & Security → Open Anyway.

<details>
<summary>Ubuntu 22.04, Debian 12 or newer, and Mint, with apt</summary>
<br>

```sh
sudo curl -fsSLo /etc/apt/keyrings/zenith.asc https://github.com/tonieninja/zenith-player/releases/latest/download/zenith-repo.asc
echo 'deb [signed-by=/etc/apt/keyrings/zenith.asc] https://github.com/tonieninja/zenith-player/releases/latest/download/ /' | sudo tee /etc/apt/sources.list.d/zenith.list
sudo apt update && sudo apt install zenith
```

</details>

<details>
<summary>Fedora 36 or newer, with dnf</summary>
<br>

```sh
sudo curl -fsSLo /etc/yum.repos.d/zenith.repo https://zenithplayer.me/rpm/zenith.repo
sudo dnf install zenith
```

</details>

<details>
<summary>Which file do I need?</summary>
<br>

| System               | File                                                                                   |
| -------------------- | -------------------------------------------------------------------------------------- |
| Windows 10/11        | `Zenith_<version>_x64-setup.exe`, or `_x64_portable.exe` if you can't install programs |
| Windows on ARM       | `Zenith_<version>_arm64-setup.exe` or `_arm64_portable.exe`                            |
| 32-bit Windows       | `Zenith_<version>_x86-setup.exe` or `_x86_portable.exe`                                |
| Debian, Ubuntu, Mint | `Zenith_<version>_amd64.deb`                                                           |
| Fedora, openSUSE     | `Zenith-<version>-1.x86_64.rpm`                                                        |
| Arch Linux           | `zenith-player-bin-<version>-1-x86_64.pkg.tar.zst`                                     |
| Any Linux            | `Zenith_<version>_amd64.AppImage`, or the `.tar.xz` with `install.sh`                  |
| Linux on ARM64       | `Zenith_<version>_arm64.deb`, `Zenith-<version>-1.aarch64.rpm` or `_aarch64.AppImage`  |
| macOS 11 or newer    | `Zenith_<version>_universal.dmg`                                                       |

The portable file needs no installation and keeps everything in a `Zenith data` folder next to itself: settings,
playlists, sign-in and downloads. Move the two together. Windows ties a sign-in to one computer, so on a new one you
sign in once, and the first one stays signed in.

`SHA256SUMS` is attached to every release, and so is a build attestation:
`gh attestation verify <file> --repo tonieninja/zenith-player` checks that GitHub Actions built the file from this
repository. `zenith-sbom.json` lists every library inside. The [code signing policy](CODE_SIGNING.md) says what will be signed and how.

</details>

## Questions

<details>
<summary>Do I need YouTube Premium or a Google account?</summary>
<br>

No. Without signing in, the songs, albums, artists and playlists you save stay on your computer. Signing in adds your YouTube
Music library. Zenith plays the best stream YouTube gives you: Opus at about 130 kb/s for free, 256 kb/s with Premium.

</details>

<details>
<summary>Is it allowed? Can my account get banned?</summary>
<br>

YouTube's terms don't allow unofficial clients, so using Zenith is your own risk. It talks to YouTube Music the way the website
does, with your session if you sign in, and the cookies only ever go to Google. If you'd rather not risk your main account,
don't sign in.

</details>

<details>
<summary>How is it different from other YouTube Music apps?</summary>
<br>

Most of them put the YouTube Music website in a browser window. In Zenith the window, the audio engine and the code that
talks to YouTube are its own. That's why it can drop the window and play on from the tray, and why it has an
equalizer, crossfade and karaoke of its own. The website has [a list of these apps](https://zenithplayer.me/youtube-music-desktop-app/),
the ones I don't make included, and pages about what [Aeri (ytm-rs)](https://zenithplayer.me/ytm-rs-alternative/),
[limusic](https://zenithplayer.me/limusic-alternative/), [YTMDesktop](https://zenithplayer.me/ytmdesktop-alternative/) and
[Pear Desktop](https://zenithplayer.me/pear-desktop-alternative/) do better than Zenith, and the other way around.

Two web pages are left: Google's sign-in, which opens when you sign in, and a hidden YouTube page that makes a playback
token and closes after a few seconds ([privacy](PRIVACY.md)).

</details>

<details>
<summary>Is there a version for phones?</summary>
<br>

Not yet. I want to make one, but it comes after the desktop app and has no date. Until then your phone works as
[a remote](docs/REMOTE.md) for Zenith on the computer, at home and away. The Android app that's also called Zenith is
a different project by other people.

</details>

<details>
<summary>What doesn't work yet?</summary>
<br>

- I don't have a Mac. The macOS build comes out of GitHub Actions and I've never run it myself, so expect rough edges and
  [tell me](https://github.com/tonieninja/zenith-player/issues/new/choose) about them.
- Windows 8.1 and older don't work, and the deb and rpm need a system from 2022 or newer (Ubuntu 22.04, Debian 12, Fedora 36).
- VST3 effects work only on Windows. Bit-perfect output on Linux is new and nobody has tried it on a real sound card yet.
- I have neither YouTube Premium nor Spotify Premium, so 256 kb/s and playing straight from Spotify still wait for someone
  who can confirm them.
- Casting to a TV or a speaker, AirPlay with a PIN and casting from the YouTube Music app on your phone have only been tested
  against simulated devices, never on real ones. If you try them, [tell me](https://github.com/tonieninja/zenith-player/issues/new/choose)
  how it went.
- Flatpak and AUR packages are prepared in [packaging](packaging/README.md) but not published. If you want to
  maintain one, open an issue and it gets a link here.
- When YouTube changes something, songs can stop playing until I catch up. A daily check tries search, the home page and the player script, and a few songs when YouTube lets GitHub's servers play them:
  <a href="https://github.com/tonieninja/zenith-player/actions/workflows/youtube.yml"><img src="https://github.com/tonieninja/zenith-player/actions/workflows/youtube.yml/badge.svg" alt="result of the last daily check"></a>

</details>

## Privacy

No ads, no analytics and no account of mine to sign up for. Settings, history and your Google cookies stay on your
computer. Zenith sends me a report after a crash and counts the install once per version; one switch on the first screen
turns both off. Every service it talks to, what it gets and why: [PRIVACY.md](PRIVACY.md).

## Help

Something broken: look in [Problems and fixes](docs/TROUBLESHOOTING.md), then
[open an issue](https://github.com/tonieninja/zenith-player/issues/new/choose). Questions and ideas go to
[Discussions](https://github.com/tonieninja/zenith-player/discussions) or [Discord](https://discord.gg/b5raDnbFQY).

Everything else, from the phone remote and OBS to building it yourself, is in the [documentation](docs/README.md). The
website has [Zenith Player in facts](https://zenithplayer.me/about/), and the short films about it are in
[zenith-media](https://github.com/tonieninja/zenith-media), each with the name of its song.

## Thanks

To melo, tali, bdj, kulson, Krzyś and Olvi.

<details>
<summary>What for</summary>
<br>

Big thanks to melo for all his help with testing, bug reports and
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

</details>

Zenith is free and stays free. If you like it and want to say thanks,
[buy me a coffee](https://buymeacoffee.com/tonieninja). There's the same link in Settings, System and updates.

<br>

<p align="center">
  <sub>
    AGPL-3.0-only, see <a href="LICENSE">LICENSE</a> and <a href="NOTICE">NOTICE</a>. Bundled third-party code is listed in <a href="THIRD_PARTY_NOTICES.md">THIRD_PARTY_NOTICES.md</a>. <a href="CODE_SIGNING.md">Code signing policy</a>.<br>
    Zenith is an independent project, not affiliated with, endorsed by or sponsored by Google or YouTube.<br>
    YouTube, YouTube Music and Google are trademarks of Google LLC. The music and lyrics belong to whoever owns them.
  </sub>
</p>

<br>

<p align="center">
  <a href="https://fmhy.net/audio#streaming-apps"><img src="assets/fmhy.svg" width="230" alt="Featured on FMHY"></a>
</p>
