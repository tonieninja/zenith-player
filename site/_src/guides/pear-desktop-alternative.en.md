# Alternative to Pear Desktop

Zenith Player is a free YouTube Music player for Windows, Linux and macOS with its own window. Pear Desktop (formerly th-ch/youtube-music) runs the website in Electron. In my test it took about 515 MB of memory, Zenith {ram} MB.

I make Zenith. Info about Pear Desktop 3.12.1 is from its [README](https://github.com/pear-devs/pear-desktop#readme) and source code, checked on 28 December 2026.

## Comparison

| Feature | Zenith Player {wersja} | Pear Desktop 3.12.1 |
| - | - | - |
| Built with | Rust, own window and sound engine | YouTube Music website in Electron |
| Memory with a song playing | about {ram} MB | about 515 MB |
| Synced lyrics | {zrodel} sources, optional word by word | Plugin |
| Equalizer | 15 bands, headphone profiles | Plugin |
| Crossfade | Yes | Plugin |
| Karaoke (vocal removal) | Yes, on your computer | No |
| Local files | Plays FLAC, MP3 and more | Upload only, as on the website |
| Themes | 12 window styles, {motywy} color themes | Your own CSS |
| Interface languages | {jezyki} | Over 60 |
| Signed on Windows | No | No |
| License | AGPL-3.0 | MIT |

Memory: Task Manager on Windows 11, Memory column, all processes added up. [Details](/lightweight-youtube-music-player/).

## What do I lose when I switch from Pear Desktop?

- The website. New Google features show up in Pear Desktop right away, in Zenith only after I add them.
- Pear’s plugins and your CSS.
- Music videos above 720p on macOS and Linux.
- A bigger project. Pear Desktop has been around since 2019 with many contributors, Zenith is newer and it’s just me.

## Can I bring my playlists and settings along?

Playlists, likes and history are on your Google account, sign in and they’re there. Settings, Library and filters, Move your music also finds Pear Desktop on the same computer and turns on what you used: Discord, SponsorBlock, crossfade, skipping silence, tray icon.

## Are there other alternatives without Electron?

[Aeri](https://github.com/grapedjuice/aeri) (formerly ytm-rs) and [limusic](https://github.com/SimoHypers/limusic). Both free, written in Rust, with their own windows. Compared with Zenith: [Aeri](/ytm-rs-alternative/), [limusic](/limusic-alternative/). [YTMDesktop](/ytmdesktop-alternative/) uses Electron too.
