# ![Everything Zenith does](../assets/docs/features.webp)

The short version is in the [README](../README.md#what-it-does). Features you turn on and off are described one by one in
[PLUGINS.md](PLUGINS.md).

[Finding something](#finding-something-to-play) · [What plays next](#what-plays-next) · [Sound](#sound) · [Karaoke](#karaoke-and-practice) · [Lyrics](#lyrics) · [Looks](#looks) · [Library](#your-library) · [Files and servers](#your-files-and-your-server) · [Downloads](#downloads-backups-and-other-computers) · [Moving in](#moving-in-from-another-app) · [Listening stats](#your-listening-counted) · [Small windows](#small-windows-and-other-screens) · [Connections](#connections) · [Account](#account-settings-and-updates)

## Finding something to play

<picture><source media="(prefers-color-scheme: dark)" srcset="../assets/card-palette-dark.webp"><img src="../assets/card-palette-light.webp" width="415" align="right" alt="Ctrl+K puts up with typos: songs, settings and commands from one box"></picture>

- Home, Explore with charts, moods and genres, Search, and a Library with podcasts and history
- Pin the shelves you use to the top of Home and hide the ones you don't
- Search that puts up with typos, missing accents and words written as you hear them. Describe a song ("the one from
  the start of that film") and Zenith checks which music YouTube lists under matching videos. Songs you already know
  come first while you type
- Recognize a song playing in another app, from the search bar or a global hotkey (Windows and Linux)
- A quick search window over any program, opened with a global hotkey
- Ctrl+K finds songs, pages and commands from one box
- Turn on Chorus preview, then point at a song with the left Alt key held to hear up to 15 seconds of its best part.
  The song you were playing goes quiet and picks up where it was
- New releases with a shelf for the artists you follow and an optional notification on release day, and charts for
  68 countries or the whole world
- A link to a song on Spotify, Apple Music, Shazam, Deezer or TIDAL, pasted into the search bar, plays that song from
  YouTube Music. Links to albums and artists look them up, and a playlist link starts moving the playlist over
- Live radio stations from all over the world, with the name of the song on air when the station sends it, YouTube
  streams that never end, like lofi radio, and concert recordings from [archive.org](https://archive.org)
- Block artists you don't want to hear, or skip AI-generated music with a community list
  ([Soul Over AI](https://souloverai.com) and [Spotify AI Blocker](https://github.com/CennoxX/spotify-ai-blocker))

## What plays next

- A queue with drag and drop, shuffle and loop, and a radio that keeps going after the last track. It skips
  remixes and sped-up copies of the song you just heard, songs you skipped or disliked, and anything played in
  the last two days. You can also start one from up to eight artists and say how far it may go from them
- The queue can stay open next to the page, and it shows what you added and what the radio did
- Shuffle has a third state that slips a starred suggestion in after every few songs of the list
- Chapters of a mix or a concert on the progress bar, with their names and a shortcut to jump between them, and the
  most played parts of a song when you point at the bar
- Podcasts that remember where you stopped, with their own speed, skips of a set length and shorter silences, or no
  podcasts anywhere with one switch
- Shared playlists: send an invitation link from the playlist manager, or paste one you got into the search bar to
  join
- YouTube comments next to the queue, with replies; a time in a comment takes you there in the song

## Sound

<picture><source media="(prefers-color-scheme: dark)" srcset="../assets/card-sound-dark.webp"><img src="../assets/card-sound-light.webp" width="415" align="right" alt="The equalizer: 15 bands, AutoEq profiles, crossfade on the beat, gapless and VST3 effects"></picture>

- Sound quality of your choice, a lower one on a metered network and another for downloads
- Crossfade from 1 to 15 s, even with bit-perfect output on. It listens to the end of one song and the start of the next,
  so the volume stays steady, and you can pick the blend yourself, also for skipped songs
- Gapless playback, loudness normalization to the level you pick (songs of one album keep their
  proportions, and your files can use their ReplayGain tags) and a choice of the output device. Automix picks the
  crossfade length from the songs' energy and starts it on the beat, and the next songs can be sorted by tempo
  or genre
- Headphone correction from the AutoEq index or an Equalizer APO file, drawn on the equalizer sliders, and headphone
  crossfeed
- Two pinned outputs that you switch between with a shortcut, each with its own equalizer if you want
- Up to four VST3 effects after the equalizer (Windows)
- Bit-perfect output on Windows (WASAPI exclusive) and Linux (straight to the ALSA card, experimental),
  at the song's own sample rate and bit depth. When something gets in its way, Zenith says what
- A night mode that evens out loud and quiet parts, mono, a left and right balance, and a start, an end,
  a volume, a speed, a key and effects of its own for any song
- Speed with the pitch kept, or the key moved up or down by semitones, plus an A-B loop, a sleep timer and a
  bass boost, with a limiter so loud presets don't clip
- One click for Slowed + reverb, Nightcore, Sped up or Vaporwave, and four sounds that go with any speed: 8D, Party
  next door, Old radio and Bass boosted
- A waveform in the seek bar, drawn from the loudness of the whole song
- Your own HTTP, HTTPS or SOCKS5 proxy, and another version of a song when the one you picked is blocked in your country

## Karaoke and practice

<p align="center">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="../assets/karaoke-still.webp">
    <source type="image/avif" srcset="../assets/karaoke-loop.avif">
    <img src="../assets/karaoke-still.webp" width="838" alt="Karaoke: the slider goes left, the orange wave of the singer goes flat and the band plays on. Then the slider goes back and so does the voice">
  </picture>
</p>

- Karaoke: the vocals come out on your own computer, on the graphics card or the processor, with one of three models
  from [Ultimate Vocal Remover](https://github.com/Anjok07/ultimatevocalremovergui) and Kimberley Jensen. A slider
  brings back as much of the voice as you want. Nothing is uploaded, and the next songs in the queue are ready before
  they play
- Practice mode: the song split into vocals, drums, bass and the rest, each with its own slider

## Lyrics

<p align="center">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="../assets/lyrics-dark-still.webp">
    <source media="(prefers-color-scheme: dark)" srcset="../assets/lyrics-dark.webp">
    <img src="../assets/lyrics-light.webp" width="838" alt="Lyrics that light up word by word">
  </picture>
</p>

- Eleven sources, asked in the order you set. A source that times every word goes first, and one switched off is never
  asked
- Word by word lyrics (off until you turn them on, because many sources have loose timing), duets on two sides and
  backing vocals
- A translation or a line in Latin letters under the original, for Japanese, Korean, Chinese, Cyrillic, Arabic, Greek,
  Georgian and nine Indian scripts, and furigana over kanji. Tell Zenith which languages you know and it leaves them
  alone
- A see-through overlay over other programs, a window for the second screen and the size, font and shift you like
- Drop an LRC or TTML file on the window and the playing song gets those lyrics
- Right-click a line to copy it, the whole lyrics or a link that starts the song there, or to put the line on a share
  card
- Lyrics Studio: write the words or load a file, tap Space along with the song to time them, line by line or word by word,
  and save them as LRC. Sending them to LRCLIB, with the time of every word, is up to you

## Looks

<p align="center">
  <picture>
    <source media="(min-width: 601px)" srcset="../assets/styles.webp">
    <img src="../assets/styles-phone.webp" width="838" alt="The same window in twelve styles">
  </picture>
</p>

- Twelve styles for the whole window (Zenith, Coral, Fjord, Pixel, Black and white, Mono, Gazette, Brut, Clear Glass, Hi-Fi,
  Mochi and Blueprint) and 43 color themes that go with any of them, from Hatsune Miku and Kasane Teto to Espresso and
  Terminal. What you set up yourself can be saved as a theme and shared as a line of text
- Six layouts of the player: Classic, Tabs, Poster, Just lyrics, Shelf and Cinema, which fills the window with the colors of the cover
- A dark or light theme, or the same one as your system, in your own colors or in those of the playing cover or of
  your wallpaper. One button keeps the colors of the playing song for good
- Your own font, interface size (Ctrl and +/-) and app icon, and a see-through window (Mica or Acrylic) on Windows 11
- The music video in place of the cover, or just a short silent loop from it, and a full screen view (F11) with the
  lyrics, a clock, the next song near the end and bars that move with the music. It starts in 360p, you can go up to
  720p, and on Windows to 1080p, 1440p, 4K and 8K. Zenith asks the graphics card which formats it decodes and picks the
  video to match
- A window that fits half of a small laptop screen. On Windows it takes your text size and high contrast on the
  first start

## Your library

<picture><source media="(prefers-color-scheme: dark)" srcset="../assets/card-library-dark.webp"><img src="../assets/card-library-light.webp" width="415" align="right" alt="One library for YouTube Music, your FLACs and your own Navidrome, Jellyfin or Plex"></picture>

- Playlists you can edit, merge and reorder, with a cover of your own, synced back to YouTube Music, plus local
  folders for the sidebar
- A heart in every song row shows what you like and likes a song with one click. Artists and albums in a row open their
  pages, and a song by several artists asks which one
- Album and playlist pages with their author, year and description, and other versions of an album under its songs. One
  button takes you to the song that's playing, however long the list is
- Undo for a deleted playlist, a deleted collection and a removed heart
- Select songs with Ctrl and Shift in search, the Library, playlists and the queue, then queue them, add them to
  a playlist or remove them together. One song can be dragged onto a playlist in the sidebar
- A library on your computer: collections in folders and tags for any song, sorted by title, artist, plays or
  last played. In a collection or your own playlist, a song's menu moves it up, down, to the top or to the bottom
- Smart playlists that fill themselves by a rule: the songs you spent the most time on this month, the ones you
  haven't heard in a while or the newest in your library, also by tempo, genre, year or a word in the title
- Pin up to six playlists, albums or artists to the top of the sidebar, move your playlists up and down in the
  list and hide the ones you never open
- Suggestions under your own playlists, each with an Add button
- A long playlist or album remembers the song you stopped at and has a button to go on from there

## Your files and your server

- Your own files (FLAC, ALAC, WavPack, APE, DSD, WAV, MP3, Opus, Ogg and M4A, also a whole album in one file with a CUE
  sheet): any YouTube Music song that matches a file by artist, title and length plays
  from the disk, with the same playlists and covers. The files also get their own category in the Library, by song,
  album, artist or folder, with covers from their tags or from the album folder. Lyrics from an `.lrc` file next to
  the song or from its tags come before any lyrics from the internet
- Lossless instead of YouTube: when a song you play is on your server or among your files as FLAC, ALAC or WAV, it
  plays from there. You choose which goes first
- Your own servers, several at once: Plex, Jellyfin, Navidrome or another one that speaks OpenSubsonic, played in the
  original files. Music you bought on Bandcamp plays too, through its own Subsonic address, in MP3
- Tags of those files edited from the song's menu: title, artist, album, genre, year and track number
- Open a song or an M3U list straight from Explorer, Finder or your file manager. On Windows, tick the box at the
  end of the installer: Zenith shows up in Open with and Default apps, and your default player stays as it is
- Your own files on your YouTube Music account: upload them from the Library, play them and delete them

## Downloads, backups and other computers

- Songs from your server and concerts from archive.org download as the original file, FLAC included. The Library shows
  the format of every download, so you can tell a lossless file from a YouTube one
- Downloads for offline play, on any drive you pick, and copies of them as MP3 320 kb/s, FLAC, WAV or the original
  file, with title, artist and cover. Your favorites and a daily mix of songs like the ones you play can download by
  themselves, off metered networks
- One library on several computers: favorites, collections, tags, ratings, history and podcast positions, encrypted and
  off until you turn it on
- A daily copy of your settings and library on the computer, and one file to take it all somewhere else
- Play Anywhere: move the song you're playing, at the same second, to Zenith on your other computer, and use the
  phone remote away from home. Both go encrypted through an ntfy relay

## Moving in from another app

- Liked songs and playlists move over from Spotify in the same order, from its data file, a link or your account;
  you decide about unsure matches. Playlists also go to Spotify, or out to CSV and JSON. A public link from
  Spotify, Apple Music, Deezer or TIDAL, or a pasted list of songs, becomes a playlist
- Playlists, history and settings from Aeri and limusic on the same computer, and the settings of Pear Desktop and
  YTMDesktop, whose playlists are on your Google account
- Playlists and your earlier plays from a Google Takeout file, so the Recap starts with years of listening. Single
  songs can be removed from the history on your account
- Connect Spotify and its catalog shows up in search, with your playlists and liked songs in the library. Each
  song plays from its YouTube Music version, or, if you turn it on, straight from your own Premium account at up to
  320 kb/s. That breaks Spotify's terms, it doesn't work for every account, and the YouTube Music version steps in

## Your listening, counted

<picture><source media="(prefers-color-scheme: dark)" srcset="../assets/card-recap-dark.webp"><img src="../assets/card-recap-light.webp" width="415" align="right" alt="The yearly recap: minutes, streaks and top songs on a calendar of listening"></picture>

- For you starts with shelves worked out from what you play, and a listening recap shows your minutes, top
  artists and songs, streaks, a calendar and the hours you listen, for a year, a month or any dates, with a receipt you
  can share. Both work without an account
- Play counts in lists: YouTube's total and how many times you played the song yourself. An artist's page says how many
  times you played them and how long ago it started
- A private session: until you end it, nothing goes into the history, to Last.fm or to Discord

## Small windows and other screens

<picture><source media="(prefers-color-scheme: dark)" srcset="../assets/card-mini-dark.webp"><img src="../assets/card-mini-light.webp" width="415" align="right" alt="The mini player on top of other windows, with the lyrics over them"></picture>

- A small window with the player, the next songs and search next to the clock, and a mini player that stays on top.
  The main window can stay on top too
- A bell on Home for releases from artists you follow, finished downloads and updates
- A notification when the song changes, and a card of the song with your own text, as a PNG or a moving GIF
- Cast to a Chromecast, Google TV, DLNA receiver (most smart TVs, Kodi), FCast receiver or AirPlay TV, also one that
  asks for a PIN
- Zenith on the Cast list of the YouTube Music app: pick songs on your phone and they play on the computer

## Connections

<picture><source media="(prefers-color-scheme: dark)" srcset="../assets/card-remote-dark.webp"><img src="../assets/card-remote-light.webp" width="415" align="right" alt="The phone remote open on two phones"></picture>

- Last.fm, Libre.fm and ListenBrainz scrobbling (also to Maloja, Koito or another ListenBrainz-compatible server), Discord
  presence, DualSense, global hotkeys you can rebind, also one that shows and hides the window
- Scrobbles with the album and the right artist also for uploads titled “Artist - Title”, a correction for any song, and
  your likes as loved tracks on Last.fm if you want
- Scrobbles for the other apps you pick too, like Spotify or a browser (Windows and Linux)
- Your music in a Discord voice channel, through your own bot
- Lights that pulse to the music in the color of the cover, through OpenRGB
- A now playing card for OBS, ready keys for Stream Deck and a webhook for Home Assistant
- A local REST API and an MCP server for scripts and automation, off until you turn it on
- Starting Zenith again with `--toggle`, `--next`, `--prev` or `--like` controls the running app, and `--window` shows
  or hides its window. Handy for scripts and window manager key bindings
- A browser extension for Chromium and Firefox puts Open in Zenith on YouTube and YouTube Music and on YouTube
  links ([extension](../extension/README.md))
- Your own plugins: a folder with a manifest and a script, run in a sandbox with only the permissions it asks for. The
  plugin store in _Settings → System and updates_ has two to start with, and ready themes are in _Language and look_

## Account, settings and updates

- Optional Google sign-in for your library, the session stays on your machine; you can also take it from Firefox
  or a Chromium browser, and switch between several accounts and their channels from the title bar
- Settings (Ctrl+,) start with the things people change most and have a search that shows the switch right away
- Updates download in the background and install when you close Zenith; with the .msi, .deb and .rpm Zenith
  offers the update and you install it yourself
- Beta versions, if you turn them on in Settings, come a few days before everyone else gets the update
- 28 languages: Arabic, Brazilian Portuguese, Chinese (Simplified and Traditional), Czech, Danish, Dutch, English,
  Finnish, French, German, Greek, Hindi, Hungarian, Indonesian, Italian, Japanese, Korean, Norwegian, Polish, Romanian,
  Russian, Spanish, Swedish, Thai, Turkish, Ukrainian and Vietnamese

[All documents](README.md)
