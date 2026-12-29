# YouTube Music desktop apps for Windows, Linux and Mac

Google doesn’t make a desktop app for YouTube Music. You can install the website from your browser or use an unofficial player. Here are six of them, and I make one, Zenith Player.

## Is there an official YouTube Music desktop app?

No. Google’s answer for computers is the website. In Chrome or Edge, open music.youtube.com and choose Install in the browser’s menu. It gets its own window and icon, but it’s still a web page running in the browser. Google describes it in [its help](https://support.google.com/youtubemusic/answer/9231765).

## The unofficial ones

| App | What it is | Systems | License |
| - | - | - | - |
| [Pear Desktop](https://github.com/pear-devs/pear-desktop) | The YouTube Music website in Electron, with about 40 plugins | Windows, Linux, macOS | MIT |
| [YouTube Music Desktop App](https://github.com/ytmdesktop/ytmdesktop) | The website in Electron | Windows, Linux, macOS | GPL-3.0 |
| [Aeri](https://github.com/grapedjuice/aeri), once called ytm-rs | A window of its own, written in Rust | Windows, Linux, macOS | GPL-3.0 |
| [limusic](https://github.com/SimoHypers/limusic) | A window of its own, written in Rust | Windows, Linux, macOS 15+ on Apple silicon | GPL-3.0 |
| [Metrolist](https://github.com/MetrolistGroup/Metrolist) | One app for Android, iOS and computers | Windows 10+, Linux, macOS 15+ | GPL-3.0 |
| [Zenith Player](https://github.com/tonieninja/zenith-player) | A window and a sound engine of its own, written in Rust | Windows 10+, Linux, macOS 11+ | AGPL-3.0 |

All six are free and open source. I checked the list on 28 December 2026. Zenith, Aeri, limusic and Pear Desktop are compared [feature by feature](/compare/), and what [YTMDesktop](/ytmdesktop-alternative/), [Aeri](/ytm-rs-alternative/) and [limusic](/limusic-alternative/) do better than Zenith has pages of its own.

## Which YouTube Music app should I pick?

If you want the website exactly as Google made it, take Pear Desktop. If you want the same app on your phone, look at Metrolist, or at limusic and Aeri for Android. Zenith fits when the player runs all day and should take little memory, or when your own FLAC files and YouTube Music should sit in one library. With the window open it takes about {ram} MB of RAM on Windows 11 ([how that was measured](/lightweight-youtube-music-player/)).

## Can I listen to YouTube Music on a computer without ads?

Zenith plays without ads, without Premium and without an account. YouTube’s terms don’t allow unofficial clients, so that’s at your own risk. The way Google allows is YouTube Music Premium.

## Do I have to sign in?

No. Without signing in, the songs, albums and playlists you save stay on your computer. When you sign in to Google, Zenith shows your YouTube Music library, likes and playlists.

## Does it work on Linux and on a Mac?

Yes. There are deb, rpm, Arch and AppImage packages for Linux, on x64 and ARM64, and [a page about installing them](/youtube-music-linux/). For macOS 11 or newer there is [one .dmg for Apple silicon and Intel](/youtube-music-mac/). I don’t own a Mac, so GitHub builds and checks that version and I have never run it myself.

## Is there a version I don’t have to install?

On Windows, yes: [one portable .exe](/youtube-music-windows/) for 64-bit, 32-bit or ARM computers. It keeps your settings, playlists and downloads in a folder next to itself, so you can carry both on a USB stick and only sign in again on another computer. On Linux take the AppImage. That one keeps its settings in your home folder.
