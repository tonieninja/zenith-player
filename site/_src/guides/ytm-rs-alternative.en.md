# Zenith Player or Aeri (ytm-rs)?

Both are free YouTube Music apps written in Rust. Aeri (formerly ytm-rs) has shared themes and an Android app. Zenith plays local files and has a remote for any phone.

I make Zenith. Info about Aeri is from 31 December 2026, version 0.5.2: [README](https://github.com/grapedjuice/aeri#readme), [release notes](https://github.com/grapedjuice/aeri/releases/tag/v0.5.2), [privacy page](https://github.com/grapedjuice/aeri/blob/main/PRIVACY.md).

## Are Aeri and ytm-rs the same app?

Yes, renamed in December 2026. Some files and the command still use the old name, and every download is there under both.

## What Aeri does better

- [Theme site](https://themes.aerimusic.app) where people publish, rate and remix themes. Zenith has {motywy} color themes and 12 window styles, no gallery like that.
- [Android app](https://github.com/grapedjuice/aeri-mobile), in alpha, pairs with the computer and takes over the song.
- Writing, answering and liking YouTube comments. Zenith only shows them.
- Rooms for up to 16 people, guests can add songs if the host allows it.
- No crash reports. Zenith sends one after a crash until you turn that off.
- 17 MB Windows installer. Zenith’s is {exe} MB.
- Bigger project: about 7,200 stars on GitHub, Zenith has about 65.

## What Zenith does better

- Plays FLAC, MP3 and other files from your disk, Plex, Jellyfin, Navidrome and OpenSubsonic servers. Aeri uploads your files to YouTube Music or plays from sources you add yourself.
- Phone remote in the browser, iPhone too.
- 15-band equalizer with AutoEq and Equalizer APO profiles. Aeri has 10 bands and presets.
- Lyrics over other programs or on a second screen, neither is in Aeri’s README.
- Builds for 32-bit Windows, and .deb and .rpm for Linux on ARM64. Aeri has an AppImage there.
- Updates through apt and dnf on Debian, Ubuntu and Fedora. Aeri’s .deb and .rpm tell you to download the new one.

## Which one takes less memory?

Zenith 5.2.1: 9 to 10 MB. Aeri 0.5.2: 36 MB, down from 80 MB in 0.5.0. Same Windows 11 computer, same song, lyrics on screen, 31 December 2026. Aeri’s README says 27 to 40 MB.

## Can I move from Aeri to Zenith?

Yes: Settings, Library and filters, Move your music. Zenith finds Aeri on the same computer and copies offline playlists, listening history and a few settings. The rest is on your Google account.

## Do both work without a Google account?

Yes. In Zenith, what you save without an account stays on your computer.
