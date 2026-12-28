# Zenith Player or Aeri (ytm-rs)?

Aeri, once called ytm-rs, and Zenith Player are both free YouTube Music apps written in Rust. Aeri has shared themes and an Android app. Zenith plays your own files and takes any phone as a remote.

I make Zenith. What I say about Aeri was checked on 28 December 2026 with version 0.5.1, in its [README](https://github.com/grapedjuice/aeri#readme), [release notes](https://github.com/grapedjuice/aeri/releases/tag/v0.5.1) and [privacy page](https://github.com/grapedjuice/aeri/blob/main/PRIVACY.md).

## Are Aeri and ytm-rs the same app?

Yes. ytm-rs was renamed to Aeri in December 2026. Some of its files and the command still use the old name, and version 0.5.1 has every download under both.

## What does Aeri do better than Zenith?

- [Its theme site](https://themes.aerimusic.app) lets people publish, rate and remix themes. Zenith has {motywy} color themes and 12 window styles, and no such gallery.
- It has an [Android app](https://github.com/grapedjuice/aeri-mobile), still in alpha, that pairs with the computer and takes over the song.
- You can write, answer and like YouTube comments in it. Zenith only shows them.
- Up to 16 people can listen in one room, and the host can let guests add songs.
- The portable version keeps its settings in a folder next to the program. Zenith’s portable file uses your Windows profile.
- It sends no crash reports at all. Zenith sends one after a crash until you turn that off.
- The Windows installer is 17 MB. Zenith’s is {exe} MB.
- It’s the bigger project, with about 6,800 stars on GitHub against about 50 for Zenith.

## What does Zenith do better than Aeri?

- FLAC, MP3 and other files play straight from your disk, and from Plex, Jellyfin, Navidrome or OpenSubsonic servers. Aeri uploads your files to YouTube Music, or plays from sources you add yourself.
- The remote runs in the browser of any phone, also an iPhone, with nothing to install on it.
- The equalizer has 15 bands and takes AutoEq and Equalizer APO profiles for your headphones. Aeri’s has 10 bands and presets.
- Lyrics can float over other programs or fill a second screen. Aeri’s README doesn’t list either.
- There are builds for Linux on ARM64 and for 32-bit Windows, which Aeri’s release doesn’t have.
- On Debian, Ubuntu and Fedora, Zenith updates through apt and dnf. Aeri’s .deb and .rpm tell you to download the new one.

## Which one takes less memory?

I ran both on the same Windows 11 computer, with the same song and lyrics on screen. Zenith 5.0.2 took 15 to 16 MB. Aeri 0.5.1, measured on 28 December 2026, took 36 MB, a lot less than the 80 MB of 0.5.0. Its release notes say about 27 MB on average. Its README still says about 130 MB, a number from version 0.3.0.

## Can I move from Aeri to Zenith?

Yes. Open Settings, Library and filters, Move your music. Zenith finds Aeri on the same computer and copies the playlists you kept offline, your listening history and a few settings. Everything on your Google account is there once you sign in.

## Do both work without a Google account?

Yes, both search and play without one. In Zenith the songs, albums and playlists you save without an account stay on your computer.
