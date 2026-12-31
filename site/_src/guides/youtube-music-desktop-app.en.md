# YouTube Music desktop apps for Windows, Linux and Mac

Google doesn’t make a YouTube Music desktop app. You can install the website from your browser or use an unofficial player. Here are eight. I make one of them, [Zenith Player](/about/).

## Is there an official YouTube Music desktop app?

No, only the website. In Chrome or Edge open music.youtube.com and choose Install in the browser’s menu. It gets a window and an icon but still runs in the browser. [Google’s help page](https://support.google.com/youtubemusic/answer/9231765) describes it.

## Unofficial apps

| App | What it is | Systems | License |
| - | - | - | - |
| [Pear Desktop](https://github.com/pear-devs/pear-desktop) | YouTube Music website in Electron, about 40 plugins | Windows, Linux, macOS | MIT |
| [YouTube Music Desktop App](https://github.com/ytmdesktop/ytmdesktop) | Website in Electron | Windows, Linux, macOS | GPL-3.0 |
| [Aeri](https://github.com/grapedjuice/aeri) (formerly ytm-rs) | Rust, own window | Windows, Linux, macOS | GPL-3.0 |
| [limusic](https://github.com/SimoHypers/limusic) | Rust, own window | Windows, Linux, macOS 15+ on Apple silicon | GPL-3.0 |
| [Metrolist](https://github.com/MetrolistGroup/Metrolist) | One app for Android, iOS and computers | Windows 10+, Linux, macOS 15+ | GPL-3.0 |
| [YTubic](https://github.com/NUber-dev/YTubic) | Own interface in the system’s web view (Tauri) | Windows 10+, Linux and macOS in beta | GPL-3.0 |
| [SimpMusic](https://github.com/maxrave-dev/SimpMusic) | One app for Android, iOS and computers, in beta | Windows, Linux, macOS 15+ | GPL-3.0 |
| [Zenith Player](https://github.com/tonieninja/zenith-player) | Rust, own window and sound engine | Windows 10+, Linux, macOS 11+ | AGPL-3.0 |

All free and open source, checked on 31 December 2026. Zenith, Aeri, limusic and Pear Desktop have a [comparison table](/compare/). There are also pages about [Pear Desktop](/pear-desktop-alternative/), [YTMDesktop](/ytmdesktop-alternative/), [Aeri](/ytm-rs-alternative/) and [limusic](/limusic-alternative/).

## Which YouTube Music app should I pick?

- The website as Google made it: Pear Desktop
- Same app on your phone: Metrolist or SimpMusic, or limusic and Aeri on Android
- Low memory use, or [FLAC files and YouTube Music in one library](/lossless-music-player/): Zenith. About {ram} MB of RAM on Windows 11 with the window open ([how it was measured](/lightweight-youtube-music-player/))

## Can I listen to YouTube Music on a computer without ads?

Zenith has no ads and needs no Premium or account. YouTube’s terms don’t allow unofficial clients, that’s at your own risk. The official way is YouTube Music Premium.

## Do I have to sign in?

No. Without an account, songs, albums and playlists you save stay on your computer. Google sign-in adds your YouTube Music library, likes and playlists.

## Linux and Mac

Linux: deb, rpm, Arch and AppImage, x64 and ARM64, [how to install](/youtube-music-linux/). macOS 11 or newer: [one .dmg for Apple silicon and Intel](/youtube-music-mac/). I don’t own a Mac. GitHub builds and tests that version, I have never run it myself.

## Portable version

On Windows it’s [one .exe](/youtube-music-windows/), for 64-bit, 32-bit or ARM. Settings, playlists and downloads are in a folder next to it, so both fit on a USB stick. You only have to sign in again on another computer. On Linux use the AppImage, its settings stay in your home folder.
