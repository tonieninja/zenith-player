# Zenith Player or limusic?

Both are free YouTube Music players written in Rust. limusic has an Android app and community lyrics. Zenith has a phone remote and builds for more systems.

I make Zenith. Info about limusic is from 28 December 2026, version 2.0.1: [README](https://github.com/SimoHypers/limusic#readme), [release notes](https://github.com/SimoHypers/limusic/releases/tag/v2.0.1), [notes on the new app](https://github.com/SimoHypers/limusic/blob/master/native/README.md).

## Which one runs on my computer?

| Your computer | limusic 2.0.1 | Zenith Player {wersja} |
| - | - | - |
| Windows 10 and 11, 64-bit | Yes, 72 MB installer | Yes, {exe} MB installer |
| Windows on ARM, 32-bit Windows | No download | Yes |
| Ubuntu 24.04, Debian 13, Fedora 40 and newer | Yes | Yes |
| Ubuntu 22.04, Debian 12 | Only version 1.6 | Yes |
| Linux on ARM64 | No download | Yes |
| Macs with Apple silicon | macOS 15 or newer | macOS 11 or newer |
| Macs with Intel | Build it yourself | Yes |
| Android | Separate app | No |

## What does limusic do better than Zenith?

- [Android app](https://github.com/SimoHypers/limusic-android) that links with the computer, music can move between them. Zenith has no phone app.
- [Its own lyrics service](https://limusic.app/lyrics/), people time songs word by word and vote on them.
- Only Google’s sign-in opens a web page. Zenith also loads a hidden YouTube page for a few seconds to get a playback token.
- Community packages for Arch (AUR), Fedora (COPR) and openSUSE. Zenith isn’t in the AUR yet.
- You can host your own server for listening rooms.
- 27 languages, translated on Weblate. Zenith has {jezyki} and takes fixes through GitHub issues.

## What does Zenith do better than limusic?

- Casting to Chromecast, DLNA and AirPlay (only tested on simulated devices). Not in limusic’s README.
- Phone remote in the browser.
- Plex, Jellyfin, Navidrome and OpenSubsonic. Local files work in both.
- Lyrics over other programs or on a second screen.
- Full keyboard control. limusic’s release notes say it’s still coming after the 2.0 rewrite.
- {dodatki} optional features, each with a switch, and your own plugins.

## Which one takes less memory?

Zenith. On 28 December 2026 limusic 2.0.1 took 124 to 126 MB with a song playing and lyrics on screen, Zenith about {ram} MB. Same computer, Memory column of Task Manager. You can run the same [script](https://github.com/tonieninja/zenith-player/blob/main/scripts/bench/README.md) on yours.

## Can I move from limusic to Zenith?

Yes: Settings, Library and filters, Move your music. It copies local limusic playlists, listening history and a few settings. Playlists from your Google account show up after you sign in.
