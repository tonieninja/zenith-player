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

Zenith Player is an unofficial desktop app for YouTube Music on Windows, Linux and macOS. Free and open source, no ads, no account needed.

Written in Rust, with a native window ([Slint](https://slint.dev)) and its own audio engine. No Electron. On Windows it uses about
9 MB of RAM with the window open, about 8 MB when it plays from the tray.

<p align="center">
  <a href="https://github.com/tonieninja/zenith-player/releases/latest"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/get-windows-dark.svg"><img src="assets/get-windows-light.svg" width="270" alt="Download for Windows: installer or portable"></picture></a>
  <a href="https://github.com/tonieninja/zenith-player/releases/latest"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/get-linux-dark.svg"><img src="assets/get-linux-light.svg" width="270" alt="Download for Linux: deb, rpm or AppImage"></picture></a>
  <a href="https://github.com/tonieninja/zenith-player/releases/latest"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/get-macos-dark.svg"><img src="assets/get-macos-light.svg" width="270" alt="Download for macOS 11 or newer, universal"></picture></a>
</p>

<p align="center">
  <a href="#features">Features</a> &nbsp;·&nbsp;
  <a href="#download">Download</a> &nbsp;·&nbsp;
  <a href="#memory-usage">Memory usage</a> &nbsp;·&nbsp;
  <a href="#faq">FAQ</a> &nbsp;·&nbsp;
  <a href="docs/README.md">Docs</a> &nbsp;·&nbsp;
  <a href="https://zenithplayer.me">Website</a> &nbsp;·&nbsp;
  <a href="https://discord.gg/b5raDnbFQY">Discord</a>
</p>

<p align="center">
  <picture>
    <source media="(min-width: 601px) and (prefers-color-scheme: dark)" srcset="assets/window-dark.webp">
    <source media="(min-width: 601px) and (prefers-color-scheme: light)" srcset="assets/window-light.webp">
    <source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="assets/window-dark-phone.webp">
    <source media="(max-width: 600px) and (prefers-color-scheme: light)" srcset="assets/window-light-phone.webp">
    <img src="assets/window-light.webp" width="838" alt="Zenith playing a song: cover, queue and synced lyrics">
  </picture>
</p>

<p align="center"><sub>Songs, covers and lyrics in the screenshots are placeholders.</sub></p>

## Features

- Synced lyrics from 11 sources, by line or by word, with translation, romanization, furigana and an editor
- Karaoke: removes the vocals locally, with a slider for how much stays. Practice mode splits vocals, drums, bass and the rest
- 15-band EQ, AutoEq headphone profiles, crossfade, gapless, normalization, VST3 plugins (Windows)
- Bit-perfect output on Windows, experimental on Linux
- Plays your own FLAC/ALAC/MP3/Opus files, and Plex, Jellyfin, Navidrome or anything OpenSubsonic
- Downloads, with export to MP3, FLAC or WAV
- Music videos, up to 8K on Windows and 720p on Linux and macOS
- Import from Spotify, Apple Music, Deezer, TIDAL, Google Takeout, Aeri and limusic
- Phone remote that runs in the phone's browser
- Listening room: friends hear the same song at the same second, they join with a code and can add songs
- Casting to Chromecast, DLNA and AirPlay
- Last.fm, Libre.fm, ListenBrainz, Discord status, OBS, Stream Deck, Home Assistant, REST API and MCP server
- SponsorBlock, artist blocking, AI music filter, private session, sleep timer
- Mini player, lyrics overlay, global hotkeys, Ctrl+K search
- Yearly recap and play counts, kept on your computer
- 12 window styles, 43 color themes, 6 player layouts
- 40 optional features you can switch on or off, sandboxed plugins, 28 languages

Everything in detail: [docs/FEATURES.md](docs/FEATURES.md)

<p align="center">
  <img src="site/img/rooms/library.webp" width="415" alt="Library with album covers">
  <img src="site/img/rooms/search.webp" width="415" alt="Search with results from your music">
</p>

<p align="center">
  <img src="assets/styles.webp" width="838" alt="Window styles: Zenith, Coral, Brut, Pixel, Clear Glass, Gazette, Hi-Fi, Mochi, Black and white, Blueprint, Fjord and Mono">
</p>

## Download

[Latest release](https://github.com/tonieninja/zenith-player/releases/latest), or a package manager.

Windows, [Scoop](https://scoop.sh):

```sh
scoop bucket add zenith https://github.com/tonieninja/scoop-zenith
scoop install zenith/zenith
```

macOS, [Homebrew](https://brew.sh):

```sh
brew install --cask tonieninja/tap/zenith-player
```

Ubuntu 22.04+, Debian 12+, Mint:

```sh
sudo curl -fsSLo /etc/apt/keyrings/zenith.asc https://github.com/tonieninja/zenith-player/releases/latest/download/zenith-repo.asc
echo 'deb [signed-by=/etc/apt/keyrings/zenith.asc] https://github.com/tonieninja/zenith-player/releases/latest/download/ /' | sudo tee /etc/apt/sources.list.d/zenith.list
sudo apt update && sudo apt install zenith
```

Fedora 36+:

```sh
sudo curl -fsSLo /etc/yum.repos.d/zenith.repo https://zenithplayer.me/rpm/zenith.repo
sudo dnf install zenith
```

> [!NOTE]
> Builds aren't signed yet, so you'll get a warning. Windows: More info → Run anyway. macOS: open Zenith once, then
> System Settings → Privacy & Security → Open Anyway. No Run anyway button? That's
> [Smart App Control](docs/TROUBLESHOOTING.md#smartscreen-or-gatekeeper-blocks-zenith).

<details>
<summary>All files</summary>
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

Portable keeps everything in a `Zenith data` folder next to the .exe, so move both together. On another computer you'll have
to sign in again, Windows ties that to one PC.

Every release has `SHA256SUMS`, a `zenith-sbom.json` with all the libraries, and a build attestation. To check that a file was
built by GitHub Actions from this repo: `gh attestation verify <file> --repo tonieninja/zenith-player`.

After every release GitHub builds the 64-bit Windows .exe a second time and compares it with the portable file you download.
Apart from the build time and a debug ID they have to be the same, byte for byte:
[results](https://github.com/tonieninja/zenith-player/actions/workflows/rebuild.yml).

</details>

Guides: [Windows](https://zenithplayer.me/youtube-music-windows/),
[Linux](https://zenithplayer.me/youtube-music-linux/), [macOS](https://zenithplayer.me/youtube-music-mac/).

## Memory usage

|                                    | Zenith    | YouTube Music in a browser |
| ---------------------------------- | --------- | -------------------------- |
| RAM, window open, lyrics on screen | **9 MB**  | 410 MB                     |
| RAM, playing from the tray         | **8 MB**  | -                          |
| Startup                            | **0.6 s** | not measured               |
| Windows download                   | **24 MB** | -                          |

Windows 11, same song playing for a minute, Memory column in Task Manager, all processes added up. The browser had one tab, a
new profile and no extensions. Startup is the median of 20 runs.

Right after you open the window it's about 15 MB. After 30 seconds without a click the unused part goes back to Windows and it
stays between 7 and 10 MB. With the mini player open Zenith takes about 10 MB, and about 7 MB when only the mini player is left.
Karaoke, practice mode and VST3 need more while they run.

[Benchmark script](scripts/bench/README.md), works with any player. Comparison with Aeri (ytm-rs), limusic and Pear Desktop:
[zenithplayer.me/compare](https://zenithplayer.me/compare/).

## FAQ

**Do I need Premium or a Google account?** No. Signing in adds your YouTube Music library, without it everything is saved
locally. Streams are Opus at about 130 kb/s, 256 kb/s with Premium.

**Can I get banned?** Unofficial clients are against YouTube's terms, so it's at your own risk. Zenith talks to YouTube Music the
way the website does and your cookies only go to Google. If you're worried about your main account, don't sign in.

**Is there a browser in it?** Your system's web view opens for the Google sign-in and, hidden for a few seconds, to get a playback
token ([privacy](PRIVACY.md)). The rest is native.

**What are the alternatives?** [List of YouTube Music apps](https://zenithplayer.me/youtube-music-desktop-app/), plus pages on
[Aeri](https://zenithplayer.me/ytm-rs-alternative/), [limusic](https://zenithplayer.me/limusic-alternative/),
[YTMDesktop](https://zenithplayer.me/ytmdesktop-alternative/) and [Pear Desktop](https://zenithplayer.me/pear-desktop-alternative/)
with what they do better.

**Phone version?** Planned, no date. For now the phone works as [a remote](docs/REMOTE.md). The Android app called Zenith is someone
else's project.

## Known issues

- macOS: I don't have a Mac. GitHub Actions builds it and I've never run it, so [report](https://github.com/tonieninja/zenith-player/issues/new/choose)
  what's broken
- Casting, AirPlay with a PIN and casting from the YouTube Music app were only tested on simulated devices
- 256 kb/s and playing straight from Spotify aren't confirmed, I don't have Premium on either
- Bit-perfect on Linux hasn't been tried on a real sound card
- No Windows 8.1 or older. The deb and rpm need Ubuntu 22.04, Debian 12, Fedora 36 or newer
- Flatpak and AUR packages are ready but not published, see [packaging](packaging/README.md) if you want to maintain one
- YouTube changes can break playback until I fix it. Daily check:
  <a href="https://github.com/tonieninja/zenith-player/actions/workflows/youtube.yml"><img src="https://github.com/tonieninja/zenith-player/actions/workflows/youtube.yml/badge.svg" alt="result of the last daily check"></a>

## Privacy

No ads. Settings and history stay on your computer, cookies only go to Google. Crash reports and an
install count (once per version) are on by default, one switch on the first screen turns both off. Full list of services:
[PRIVACY.md](PRIVACY.md).

## Help

- [Troubleshooting](docs/TROUBLESHOOTING.md)
- Bugs: [issues](https://github.com/tonieninja/zenith-player/issues/new/choose)
- Questions and ideas: [Discussions](https://github.com/tonieninja/zenith-player/discussions) or [Discord](https://discord.gg/b5raDnbFQY)
- [Building from source](docs/BUILDING.md), [all docs](docs/README.md)
- Videos: [zenith-media](https://github.com/tonieninja/zenith-media)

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

Zenith is free. If you want to support it, [buy me a coffee](https://buymeacoffee.com/tonieninja).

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
  <br><br>
  <a href="https://www.opensourcealternatives.to"><img src="https://www.opensourcealternatives.to/badge-osa.svg" alt="As seen on Open Source Alternatives"></a>
</p>
