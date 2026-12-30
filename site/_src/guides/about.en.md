# What is Zenith Player?

Zenith Player is a free, open source desktop app for YouTube Music on Windows, Linux and macOS. It’s written in Rust, plays without ads and works without a Google account.

## Zenith Player in facts

| Fact           | Zenith Player {wersja}                                                                                                              |
| -------------- | ----------------------------------------------------------------------------------------------------------------------------------- |
| What it plays  | YouTube Music, your own files, and music from Plex, Jellyfin, Navidrome and other OpenSubsonic servers                              |
| Price          | Free, with no paid version                                                                                                          |
| License        | AGPL-3.0, with the whole source [on GitHub](https://github.com/tonieninja/zenith-player)                                            |
| Latest version | {wersja}, released on {wydano}                                                                                                      |
| Windows        | 10 and 11, on x64, ARM64 and 32-bit                                                                                                 |
| Linux          | deb, rpm, Arch, AppImage and tar.xz for x64 and ARM64, from Ubuntu 22.04, Debian 12 or Fedora 36 up                                 |
| macOS          | 11 or newer, one file for Apple silicon and Intel                                                                                   |
| Download       | {exe} MB for 64-bit Windows, {deb} MB as a .deb, {dmg} MB for macOS                                                                 |
| Memory         | about {ram} MB with the window open and a song playing, about {zasobnik} MB from the tray                                           |
| Account        | Not needed. Signing in to Google adds your YouTube Music library                                                                    |
| Interface      | {jezyki} languages, 12 window styles, {motywy} color themes                                                                         |
| Made by        | [tonieninja](https://github.com/tonieninja), one person. The first commit is from February 2026, the source is public since October |

Memory is the Memory column of Task Manager on Windows 11. [Here is how I measured it](/lightweight-youtube-music-player/), next to a browser and four other players.

## Who is Zenith Player for?

For people who have music on all day and don’t want to give a browser 500 MB for it. It also fits if you keep FLAC files or a music server next to YouTube Music, want an equalizer for your headphones, or sing along with the vocals taken out.

It’s the wrong choice if you want an app for your phone, or the exact website Google makes. The [list of YouTube Music apps](/youtube-music-desktop-app/) has players for both.

## Is Zenith Player official?

No. It’s an independent, unofficial YouTube Music client, and it’s not affiliated with Google or YouTube. YouTube’s terms don’t allow such clients, so you use it at your own risk.

## Is Zenith Player safe to install?

The source is public, and GitHub builds every file on the download page from it. You can check that yourself with `gh attestation verify` or the SHA256SUMS file of the release. The files aren’t signed with a paid certificate yet, so Windows and macOS show a warning on the first start.

Take it only from this website, from the GitHub releases, or from the package sources listed at the bottom of this page.

## Is there a web browser inside?

The window and the sound are Zenith’s own code. Two web pages are left, and they open in the web view of your system. One is Google’s sign-in. The other is an empty YouTube page that runs hidden for up to 25 seconds, shortly after the start and about every 6 hours, to get a token YouTube may ask for.

## What does Zenith Player send about me?

After a crash it sends a report without your name or account, and once per version it counts the install. One switch on the first screen turns both off. The [privacy policy](/privacy/) lists every service it talks to.

## What can’t it do yet?

- There’s no version for Android or iOS yet. One will come after the desktop app. Until then a phone can only be the remote. The Android app that is also called Zenith is a different project by other people.
- Music videos stop at 720p on macOS and Linux. On Windows they go up to 8K, if your graphics card can decode it.
- Casting to Chromecast, DLNA and AirPlay was tested only on simulated devices.
- The macOS version is built and tested by GitHub. I don’t have a Mac to try it on.
- It isn’t on Flathub or in the AUR.

## Is it related to other programs called Zenith?

No. There is a YouTube browser add-on called “Zenith – upgrade for YouTube”, a streamer called Zenith DirectStream, and companies that make Zenith watches and TVs. None of them has anything to do with Zenith Player.

## Where are the official pages?

- Website: [zenithplayer.me](/)
- Source code and downloads: [github.com/tonieninja/zenith-player](https://github.com/tonieninja/zenith-player)
- Questions and ideas: [Discord](https://discord.gg/b5raDnbFQY) and [GitHub Discussions](https://github.com/tonieninja/zenith-player/discussions)
- Scoop bucket for Windows: [tonieninja/scoop-zenith](https://github.com/tonieninja/scoop-zenith)
- Homebrew tap for macOS: [tonieninja/homebrew-tap](https://github.com/tonieninja/homebrew-tap)
- Packages for Linux: [apt and dnf repositories](/youtube-music-linux/)
