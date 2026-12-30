# An alternative to Pear Desktop

Zenith Player is a free YouTube Music player with its own window and sound engine. Pear Desktop, once th-ch/youtube-music, opens the website in Electron. In my test it took about 515 MB of memory, and Zenith {ram} MB.

I make Zenith, so what you lose by switching is here too. I checked Pear Desktop 3.12.1 on 28 December 2026, in its [README](https://github.com/pear-devs/pear-desktop#readme) and source code.

## Side by side

| What | Zenith Player {wersja} | Pear Desktop 3.12.1 |
| - | - | - |
| Built with | Its own window and sound engine, in Rust | The YouTube Music website in Electron |
| Memory with a song playing | about {ram} MB | about 515 MB |
| Synced lyrics | From {zrodel} sources, word by word if you turn it on | A plugin |
| Equalizer | 15 bands and headphone profiles | A plugin |
| Crossfade | Yes | A plugin |
| Taking the vocals out | Yes, on your computer | No |
| Your own files | Plays FLAC, MP3 and more from your disk | Only uploads, as on the website |
| Looks | 12 window styles, {motywy} color themes | Your own CSS |
| Interface languages | {jezyki} | Over 60 |
| Signed on Windows | No | No |
| License | AGPL-3.0 | MIT |

Memory is the Memory column in Task Manager on Windows 11, all processes added up, measured the same way for both. More about it [here](/lightweight-youtube-music-player/).

## What do I lose when I switch from Pear Desktop?

The website itself. Google’s newest buttons show up in Pear Desktop right away, and in Zenith only after I write them. Pear’s plugins and your CSS don’t work in Zenith either. On macOS and Linux music videos stop at 720p. Pear Desktop has been around since 2019 and many people work on it, while Zenith is younger and made by one person.

## Can I bring my playlists and settings along?

Playlists, likes and history are on your Google account, so they show up when you sign in. Zenith also finds Pear Desktop on the same computer and turns on what you had on there: Discord, SponsorBlock, crossfade, skipping silence and the tray icon. It’s in Settings, Library and filters, Move your music.

## Are there other alternatives without Electron?

Two that I know well: [Aeri](https://github.com/grapedjuice/aeri), once called ytm-rs, and [limusic](https://github.com/SimoHypers/limusic). Both are free, written in Rust and draw their own windows. I wrote down where each of them is ahead of Zenith: [Aeri](/ytm-rs-alternative/), [limusic](/limusic-alternative/). [YTMDesktop](/ytmdesktop-alternative/) is another player with the website in Electron.
