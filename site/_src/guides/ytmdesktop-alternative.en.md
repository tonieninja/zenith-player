# An alternative to YouTube Music Desktop App (YTMDesktop)

YTMDesktop shows the YouTube Music website in a window of its own, built with Electron. Zenith Player is a YouTube Music player with a window and sound engine of its own, an equalizer and downloads.

I make Zenith. I checked YTMDesktop 2.1.0 on 28 December 2026, in its [release notes](https://github.com/ytmdesktop/ytmdesktop/releases/tag/v2.1.0), [list of settings](https://github.com/ytmdesktop/ytmdesktop/blob/development/src/shared/store/schema.ts) and [website](https://ytmdesktop.github.io/).

## When is YTMDesktop the better choice?

When you like the YouTube Music website and want it next to your other programs. Everything Google adds is there the same day, your own CSS can change how it looks, and the project has been around since 2018. Its Companion Server is a [documented API](https://ytmdesktop.github.io/developer/) for tools that show or control what’s playing. It’s also in winget, which Zenith isn’t yet.

## What changes when I switch to Zenith?

| What | YTMDesktop 2.1.0 | Zenith Player {wersja} |
| - | - | - |
| What you see | The YouTube Music website | A window drawn by the program |
| Windows installer | 153 MB | {exe} MB |
| Equalizer | Not in its settings | 15 bands and headphone profiles |
| Crossfade | Not in its settings | 1 to 15 seconds |
| Synced lyrics | From YouTube Music, since 2.1 | From {zrodel} sources, word by word if you turn it on |
| Songs offline | Not in its settings | Downloads, also as MP3 or FLAC |
| Your own files | Uploads, as on the website | Plays them from your disk |
| Last.fm and Discord | Yes | Yes, and ListenBrainz |
| Mini player | Yes, since 2.1 | Yes, with lyrics if you like |
| Control from other programs | Companion Server | REST API, MCP server and a phone remote |
| Your own CSS | Yes | No, but {motywy} themes and your own colors |
| License | GPL-3.0 | AGPL-3.0 |

## Does YTMDesktop take more memory?

Yes. It brings a whole browser along, Electron 45. In [my test](/lightweight-youtube-music-player/) with one song playing YTMDesktop 2.1.0 took 475 to 486 MB in nine processes, and Zenith took 15 to 16 MB.

## Will I lose my playlists?

No. YTMDesktop keeps them on your Google account, like the website does. Sign in to Zenith and your playlists, likes and albums are there. Move your music in Settings also finds YTMDesktop on the same computer and can turn on Discord and the tray icon if you had them there.

## What stops working?

Your CSS file, and tools made for the Companion Server. Zenith has its own [plugin for Stream Deck, a card for OBS and a webhook for Home Assistant](https://github.com/tonieninja/zenith-player/blob/main/docs/INTEGRATIONS.md). New things on the YouTube Music website reach Zenith only after I add them.

## Is Pear Desktop a third option?

Yes, if you want to stay with the website but add plugins to it. It’s [compared with Zenith on its own page](/pear-desktop-alternative/).
