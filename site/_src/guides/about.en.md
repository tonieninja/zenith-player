# What is Zenith Player?

Zenith Player is a free, open source desktop app for YouTube Music on Windows, Linux and macOS. It’s written in Rust, has no ads and works without a Google account.

## Overview

| Fact | Zenith Player {wersja} |
| - | - |
| Plays | YouTube Music, local files, Plex, Jellyfin, Navidrome and other OpenSubsonic servers |
| Price | Free, no paid version |
| License | AGPL-3.0, [source on GitHub](https://github.com/tonieninja/zenith-player) |
| Latest version | {wersja}, released on {wydano} |
| Windows | 10 and 11, x64, ARM64 and 32-bit |
| Linux | deb, rpm, Arch, AppImage and tar.xz for x64 and ARM64. Ubuntu 22.04, Debian 12, Fedora 36 or newer |
| macOS | 11 or newer, one file for Apple silicon and Intel |
| Download | {exe} MB for 64-bit Windows, {deb} MB as a .deb, {dmg} MB for macOS |
| Memory | about {ram} MB with the window open and a song playing, about {zasobnik} MB from the tray |
| Account | Optional. Google sign-in adds your YouTube Music library |
| Interface | {jezyki} languages, 12 window styles, {motywy} color themes |
| Made by | [tonieninja](https://github.com/tonieninja), one person. First commit in February 2026, source public since October |

Memory is the Memory column of Task Manager on Windows 11. [Details and other players](/lightweight-youtube-music-player/).

## Who is it for?

People who play music all day and don’t want a browser taking 500 MB for it. Also if you have FLAC files or a music server next to YouTube Music, want an equalizer for your headphones, or [karaoke](/youtube-music-karaoke/).

Not for you if you need a phone app or the exact website Google makes. See the [list of YouTube Music apps](/youtube-music-desktop-app/) for those.

## Is it official?

No. Zenith is an independent, unofficial client, not affiliated with Google or YouTube. YouTube’s terms don’t allow such clients. You use it at your own risk.

## Is Zenith Player safe to install?

GitHub builds every file on the download page from the public source. You can check it with `gh attestation verify`, the SHA256SUMS file of the release or the file check in the [download section](/#pobierz). After every release GitHub builds the 64-bit Windows .exe again and [compares the two](https://github.com/tonieninja/zenith-player/actions/workflows/rebuild.yml). There’s no paid signing certificate yet, so Windows and macOS show a warning on the first start.

Only download it from this website, GitHub releases or the package sources at the bottom of this page.

## Web view

Not used for the interface or for playing music. The system’s web view opens for Google sign-in. It also loads an empty YouTube page, hidden, for up to 25 seconds shortly after the start and about every 6 hours, to get a token YouTube may ask for.

## Data it sends

A crash report after a crash, without your name or account, and an install count once per version. Both are on by default. One switch on the first screen turns them off. All services it connects to are in the [privacy policy](/privacy/).

## Not there yet

- [Android](/android/). Planned after the desktop app, for now a phone can only be a remote. No iPhone app. The Android app also called Zenith is a different project by other people.
- [Music videos above 720p](/youtube-music-videos-4k/) on macOS and Linux. Windows goes up to 8K if the graphics card can decode it.
- Casting to Chromecast, DLNA and AirPlay was only tested on simulated devices.
- I don’t have a Mac. That version is built and tested on GitHub.
- No Flathub or AUR package.

## Other things called Zenith

Not related: the browser add-on “Zenith – upgrade for YouTube”, the streamer Zenith DirectStream, the watch and TV companies.

## Official pages

- Website: [zenithplayer.me](/)
- Source and downloads: [github.com/tonieninja/zenith-player](https://github.com/tonieninja/zenith-player)
- [Discord](https://discord.gg/b5raDnbFQY) and [GitHub Discussions](https://github.com/tonieninja/zenith-player/discussions)
- Scoop bucket: [tonieninja/scoop-zenith](https://github.com/tonieninja/scoop-zenith)
- Homebrew tap: [tonieninja/homebrew-tap](https://github.com/tonieninja/homebrew-tap)
- Linux packages: [apt and dnf repositories](/youtube-music-linux/)

[![As seen on Open Source Alternatives](/img/opensourcealternatives.svg)](https://www.opensourcealternatives.to)
