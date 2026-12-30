# Alternative to YouTube Music Desktop App (YTMDesktop)

YTMDesktop is the YouTube Music website in an Electron window. Zenith Player is a YouTube Music player with its own window and sound engine, an equalizer and downloads.

I make Zenith. YTMDesktop 2.1.0 was checked on 28 December 2026: [release notes](https://github.com/ytmdesktop/ytmdesktop/releases/tag/v2.1.0), [list of settings](https://github.com/ytmdesktop/ytmdesktop/blob/development/src/shared/store/schema.ts), [website](https://ytmdesktop.github.io/).

## When is YTMDesktop the better choice?

If you like the YouTube Music website and just want it in its own window. New Google features are there the same day and you can restyle it with CSS. It has been around since 2018. The Companion Server is a [documented API](https://ytmdesktop.github.io/developer/) for other tools. It’s also in winget, Zenith isn’t yet.

## What changes when I switch to Zenith?

| Feature | YTMDesktop 2.1.0 | Zenith Player {wersja} |
| - | - | - |
| Interface | YouTube Music website | Own window |
| Windows installer | 153 MB | {exe} MB |
| Equalizer | Not in its settings | 15 bands, headphone profiles |
| Crossfade | Not in its settings | 1 to 15 seconds |
| Synced lyrics | From YouTube Music, since 2.1 | {zrodel} sources, optional word by word |
| Offline songs | Not in its settings | Downloads, also as MP3 or FLAC |
| Local files | Upload, as on the website | Plays them from your disk |
| Last.fm and Discord | Yes | Yes, plus ListenBrainz |
| Mini player | Yes, since 2.1 | Yes, optional lyrics |
| Control from other programs | Companion Server | REST API, MCP server, phone remote |
| Your own CSS | Yes | No. {motywy} themes and custom colors |
| License | GPL-3.0 | AGPL-3.0 |

## Does YTMDesktop take more memory?

Yes, it ships a whole browser (Electron 45). In [my test](/lightweight-youtube-music-player/) with one song playing it took 475 to 486 MB in nine processes, Zenith 7 to 10 MB.

## Will I lose my playlists?

No, they’re on your Google account. Sign in to Zenith and playlists, likes and albums are there. Move your music in Settings also finds YTMDesktop on the same computer and can turn on Discord and the tray icon if you used them.

## What stops working?

Your CSS file and tools made for the Companion Server. Zenith has its own [Stream Deck plugin, OBS card and Home Assistant webhook](https://github.com/tonieninja/zenith-player/blob/main/docs/INTEGRATIONS.md). New things on the YouTube Music website reach Zenith only after I add them.

## Is Pear Desktop a third option?

Yes, if you want the website plus plugins. [Pear Desktop and Zenith compared](/pear-desktop-alternative/).
