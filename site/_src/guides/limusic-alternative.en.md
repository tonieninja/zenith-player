# Zenith Player or limusic?

limusic and Zenith Player are free YouTube Music players written in Rust. limusic has an Android app and a lyrics community. Zenith runs on more kinds of computers and has a phone remote.

I make Zenith. The facts about limusic are from 28 December 2026, version 2.0.1, from its [README](https://github.com/SimoHypers/limusic#readme), [release notes](https://github.com/SimoHypers/limusic/releases/tag/v2.0.1) and [notes on the new app](https://github.com/SimoHypers/limusic/blob/master/native/README.md).

## Which one runs on my computer?

| Your computer | limusic 2.0.1 | Zenith Player {wersja} |
| - | - | - |
| Windows 10 and 11, 64-bit | Yes, a 72 MB installer | Yes, a {exe} MB installer |
| Windows on ARM, 32-bit Windows | No download | Yes |
| Ubuntu 24.04, Debian 13, Fedora 40 and newer | Yes | Yes |
| Ubuntu 22.04, Debian 12 | Only the old version 1.6 | Yes |
| Linux on ARM64 | No download | Yes |
| Macs with Apple silicon | macOS 15 or newer | macOS 11 or newer |
| Macs with Intel | Build it yourself | Yes |
| Android | A separate app | No |

## What does limusic do better than Zenith?

- [limusic for Android](https://github.com/SimoHypers/limusic-android) links with the computer, so the music can move between them. Zenith has no phone app.
- It has [a lyrics service of its own](https://limusic.app/lyrics/). People time songs word by word, and others vote on the result.
- The only web page in it is Google’s sign-in. Zenith also opens a hidden YouTube page for a few seconds to get a playback token.
- People package it for Arch (AUR), Fedora (COPR) and openSUSE. Zenith isn’t in the AUR yet.
- You can run your own server for listening rooms.
- Volunteers translate it on Weblate, 27 languages so far. Zenith has {jezyki}, and fixes to them go through GitHub.

## What does Zenith do better than limusic?

- It casts to Chromecast, DLNA and AirPlay, though I could only test that on simulated devices. limusic’s README has no casting.
- A phone can control it from its browser, without an app.
- It plays from Plex, Jellyfin, Navidrome and OpenSubsonic servers. limusic plays files from your disk, and so does Zenith.
- Lyrics float over other programs or go to a second screen.
- You can use it with the keyboard alone. limusic’s release notes say that part is still on the way after the rewrite in 2.0.
- {dodatki} optional features have a switch each, and you can write your own plugins.

## Which one takes less memory?

Zenith. On 28 December 2026 limusic 2.0.1 took 124 to 126 MB with a song playing and lyrics on screen, and Zenith takes about {ram} MB. Both numbers are the Memory column of Task Manager on the same computer. The [script I measure with](https://github.com/tonieninja/zenith-player/blob/main/scripts/bench/README.md) works for any player, so you can compare them on your own computer.

## Can I move from limusic to Zenith?

Yes. Settings, Library and filters, Move your music copies the playlists limusic keeps on the computer, your listening history and a few settings. Playlists from your Google account show up when you sign in.
