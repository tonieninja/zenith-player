# Features

Short list: [README](../README.md#features). Switches and options one by one: [PLUGINS.md](PLUGINS.md).

[Search](#search-and-browsing) · [Queue](#queue-and-radio) · [Audio](#audio) · [Karaoke](#karaoke) · [Lyrics](#lyrics) · [Themes](#themes-and-layouts) · [Video](#music-videos) · [Library](#library) · [Local files](#local-files-and-servers) · [Downloads](#downloads-backup-sync) · [Import](#import) · [Stats](#stats) · [Mini player](#mini-player-and-notifications) · [Casting](#casting) · [Integrations](#integrations) · [Account](#account-and-updates)

## Search and browsing

- Home, Explore (charts, moods, genres), Search, Library with podcasts and history
- Home shelves can be pinned or hidden
- Search handles typos, missing accents and phonetic spelling. Songs you already know come first. A description also works ("the
  one from the start of that film"), Zenith then checks which music YouTube lists under matching videos
- Song recognition for whatever plays in another app, from the search bar or a hotkey. Windows and Linux
- Quick search over any program with a global hotkey
- Ctrl+K: songs, pages, settings, commands
- Chorus preview: hold left Alt and point at a song to hear up to 15 seconds of it. Off by default
- New releases from artists you follow, with an optional notification
- Charts for 68 countries or the whole world
- Paste a Spotify, Apple Music, Shazam, Deezer or TIDAL link into search. Songs play from YouTube Music, albums and artists open as
  a search, playlists open the import
- Live radio stations, with the current song if the station sends it. YouTube livestreams (lofi radio etc.)
- Concert recordings from [archive.org](https://archive.org)
- Artist blocking, and a filter for AI-generated music based on [Soul Over AI](https://souloverai.com) and
  [Spotify AI Blocker](https://github.com/CennoxX/spotify-ai-blocker)

## Queue and radio

- Drag and drop, shuffle, loop. Can stay open next to the page
- Radio continues after the last song. No remixes or sped-up copies of what you just heard, nothing you skipped or disliked, nothing
  from the last two days
- Radio from up to eight artists, with a setting for how far it may drift
- Third shuffle mode mixes in suggestions, marked with a star
- Chapters on the progress bar for mixes and concerts, plus the most played parts of a song
- Podcasts: resume, separate speed, fixed skips, shorter silences. One switch hides them all
- Shared playlists: create an invite link in the playlist manager, or paste one into search
- YouTube comments with replies. Click a timestamp to jump there

## Audio

- Quality setting, with separate limits for metered networks and downloads
- Crossfade 1 to 15 s, also with bit-perfect. Loudness-matched, with a blend style and its own setting for skips
- Automix: crossfade length from the energy of the songs, start on the beat. The queue can be sorted by tempo or genre
- Gapless, loudness normalization (albums keep their proportions, local files can use ReplayGain)
- 15-band EQ, bass boost, limiter
- Headphone correction from AutoEq or an Equalizer APO file, crossfeed
- Output device picker. Pin two outputs and switch with a shortcut, each can have its own EQ
- Up to four VST3 effects after the EQ (Windows)
- Bit-perfect: WASAPI exclusive on Windows, direct ALSA on Linux (experimental). Zenith tells you when something blocks it
- Night mode, mono, left/right balance
- Speed, key (semitones), A-B loop, reverb. Presets: Slowed, Nightcore, Sped up, Vaporwave. Effects on top of any speed: 8D,
  Party next door, Old radio, Bass boosted
- Per-song start, end, volume, speed, key and effects
- Sleep timer
- Waveform seek bar
- HTTP, HTTPS or SOCKS5 proxy. If a song is blocked in your country Zenith looks for another version

## Karaoke

- Vocal removal on your own GPU or CPU, nothing is uploaded. A slider brings the voice back
- Three models from [Ultimate Vocal Remover](https://github.com/Anjok07/ultimatevocalremovergui) and Kimberley Jensen
  ([speed and size](PLUGINS.md#karaoke-models)). The next songs in the queue are prepared ahead
- Practice mode: vocals, drums, bass and the rest on separate sliders

## Lyrics

<p align="center">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="../assets/lyrics-dark-still.webp">
    <source media="(prefers-color-scheme: dark)" srcset="../assets/lyrics-dark.webp">
    <img src="../assets/lyrics-light.webp" width="838" alt="Word by word lyrics">
  </picture>
</p>

- 11 sources in your own order. Ones with word timing go first, ones you switch off are never asked
- Word by word is off by default, since many sources have loose timing
- Duets on two sides, backing vocals
- Translation and romanization (Japanese, Korean, Chinese, Cyrillic, Arabic, Greek, Georgian, nine Indian scripts), furigana. Languages
  you know can be skipped
- Overlay over other windows, second screen window, size, font, timing offset
- Drop an LRC or TTML file on the window to use it for the current song
- Right-click a line: copy it, copy everything, link to that moment, share card
- Lyrics Studio: type or load the text, tap Space to time it by line or by word, save as LRC or send it to LRCLIB

## Themes and layouts

<p align="center">
  <picture>
    <source media="(min-width: 601px)" srcset="../assets/styles.webp">
    <img src="../assets/styles-phone.webp" width="838" alt="Window styles">
  </picture>
</p>

- 12 window styles: Zenith, Coral, Fjord, Pixel, Black and white, Mono, Gazette, Brut, Clear Glass, Hi-Fi, Mochi, Blueprint
- 43 color themes that work with any style (Hatsune Miku, Kasane Teto, Espresso, Terminal...). Save your own and share it as a line of
  text
- 6 player layouts: Classic, Tabs, Poster, Just lyrics, Shelf, Cinema
- Dark, light or same as system. Colors can come from the cover or the wallpaper, and one button keeps the colors of the current song
- Custom font, interface size (Ctrl and +/-), app icon. Mica or Acrylic on Windows 11
- Full screen (F11) with lyrics, clock, next song and a visualizer
- Fits half of a small laptop screen. On first start it takes text size and high contrast from Windows

## Music videos

- In place of the cover, or a short silent loop
- 360p by default. Up to 720p on Linux and macOS, up to 1080p, 1440p, 4K and 8K on Windows
- Decoded by the graphics card, Zenith picks a format it supports

## Library

<img src="../site/img/rooms/library.webp" width="415" align="right" alt="Library with album covers">

- Edit, merge and reorder playlists, set a cover. Changes sync to YouTube Music
- Suggestions under your playlists, with an Add button
- Collections, folders and tags, stored locally
- Smart playlists by plays, date, tempo, genre, year or a word in the title
- Pin up to six playlists, albums or artists in the sidebar, reorder or hide the rest
- Heart in every row, clickable artists and albums
- Album and playlist pages with author, year, description and other versions of the album
- Multi-select with Ctrl and Shift, drag a song onto a playlist
- Long lists remember where you stopped and can jump to the current song
- Undo for deleted playlists, collections and hearts

## Local files and servers

- FLAC, ALAC, WavPack, APE, DSD, WAV, MP3, Opus, Ogg, M4A, CUE sheets
- If a YouTube Music song matches one of your files (artist, title, length), the file plays instead
- Same for lossless copies on your server. You pick which goes first
- Plex, Jellyfin, Navidrome and other OpenSubsonic servers, several at once, original files
- Bandcamp purchases through its Subsonic address, in MP3
- Browse by song, album, artist or folder. Covers from tags or the album folder
- `.lrc` files next to a song and lyrics in its tags are used before online ones
- Tag editor: title, artist, album, genre, year, track number
- Open songs and M3U lists from Explorer, Finder or your file manager. On Windows tick the box at the end of the installer to get Zenith
  into Open with, it doesn't change your default player
- Upload files to your YouTube Music account, play and delete them

## Downloads, backup, sync

- Offline playback, any folder or drive
- Copies as MP3 320 kb/s, FLAC, WAV or the original file, with tags and cover
- Songs from your server and archive.org keep the original format, the Library shows which one
- Favorites and a daily mix can download automatically, not on metered networks
- Daily local backup of settings and library, or one file to move everything to another computer
- Shared library between your computers, encrypted, off by default. Favorites, collections, tags, ratings, history, podcast positions
- Play Anywhere moves the current song to Zenith on another computer, through an encrypted ntfy relay ([details](REMOTE.md#play-anywhere))

## Import

- Spotify: liked songs and playlists from the data file, a link or your account. Order is kept, you check unsure matches
- Apple Music, Deezer, TIDAL: public links. Or a pasted list of songs
- Google Takeout: playlists and history, so old plays show up in the Recap
- Aeri and limusic: playlists, history and settings from the same computer
- Pear Desktop and YTMDesktop: settings. Their playlists are on your Google account anyway
- Export to Spotify, CSV and JSON
- Spotify catalog in search, with your playlists and liked songs in the library. Songs play from YouTube Music. Playing them straight from
  a Premium account (up to 320 kb/s) is possible, but it breaks Spotify's terms and doesn't work for every account

## Stats

<img src="../site/img/rooms/recap.webp" width="415" align="right" alt="Recap with top artists, songs and albums">

- Recap for a year, month or any dates: minutes, top artists and songs, streaks, calendar, hours. Shareable receipt
- For you shelves based on what you play. Neither needs an account
- Play counts, YouTube's and yours. Artist pages show how often you played them and since when
- Private session: no history, no Last.fm, no Discord
- Remove single songs from the history on your account

## Mini player and notifications

- Mini player, always on top. The main window can stay on top too
- Tray window with the player, queue and search
- Notifications for songs, releases from artists you follow, finished downloads and updates
- Share card with your own text, PNG or GIF

## Casting

- To Chromecast, Google TV, DLNA (most smart TVs, Kodi), FCast and AirPlay, also with a PIN
- From the YouTube Music app: Zenith shows up on its Cast list

## Integrations

- Last.fm, Libre.fm, ListenBrainz, Maloja, Koito or any ListenBrainz-compatible server. Corrections per song, likes as loved tracks
- Scrobbling for other apps you pick, like Spotify or a browser. Windows and Linux
- Discord status, or music in a voice channel through your own bot
- DualSense, OpenRGB lights, global hotkeys
- OBS card, Stream Deck keys, Home Assistant webhook ([setup](INTEGRATIONS.md))
- [Phone remote](REMOTE.md) in the phone's browser
- REST API and MCP server, off by default ([docs](LOCAL-API.md))
- Command line: `--toggle`, `--next`, `--prev`, `--like` and `--window` control the running app
- Browser extension for [Firefox](https://addons.mozilla.org/firefox/addon/open-in-zenith/) and [Chromium](../extension/README.md)
- [Your own plugins](PLUGINS.md#your-own-plugins), sandboxed. The plugin store has two so far. Theme store in _Language and look_

## Account and updates

- Google sign-in is optional, the session stays on your computer. You can also take it from Firefox or a Chromium browser
- Several accounts and channels, switched from the title bar
- Updates download in the background and install when you close Zenith. With .msi, .deb and .rpm you confirm them yourself
- Beta versions, a few days early, if you turn them on
- 28 languages: Arabic, Brazilian Portuguese, Chinese (Simplified and Traditional), Czech, Danish, Dutch, English, Finnish, French,
  German, Greek, Hindi, Hungarian, Indonesian, Italian, Japanese, Korean, Norwegian, Polish, Romanian, Russian, Spanish, Swedish,
  Thai, Turkish, Ukrainian, Vietnamese

[All docs](README.md)
