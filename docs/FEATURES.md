# Everything Zenith does

The short version is in the [README](../README.md#what-it-does). Features you turn on and off are described one by one in
[PLUGINS.md](PLUGINS.md).

## Listening

- Home, Explore with charts, moods and genres, Search, and a Library with podcasts and history
- Search that puts up with typos, missing accents and words written as you hear them. Describe a song ("the one from
  the start of that film") and Zenith checks which music YouTube lists under matching videos. Songs you already know
  come first while you type
- Recognize a song playing in another app, from the search bar or a global hotkey (Windows and Linux)
- Your own files on your YouTube Music account: upload them from the Library, play them and delete them
- New releases with a shelf for the artists you follow and an optional notification on release day, and charts for
  68 countries or the whole world
- A queue with drag and drop, shuffle and loop, and a radio that keeps going after the last track. It skips
  remixes and sped-up copies of the song you just heard, songs you skipped or disliked, and anything played in
  the last two days
- Shuffle has a third state that slips a starred suggestion in after every few songs of the list
- Shared playlists: send an invitation link from the playlist manager, or paste one you got into the search bar to
  join
- Chapters of a mix or a concert on the progress bar, with their names and a shortcut to jump between them, and the
  most played parts of a song when you point at the bar.
- Sound quality of your choice, a lower one on a metered network and another for downloads.
- Your own HTTP, HTTPS or SOCKS5 proxy, and another version of a song when the one you picked is blocked in your country
- Crossfade, gapless playback, loudness normalization to the level you pick and a choice of the output device. Automix picks the
  crossfade length from the songs' energy and starts it on the beat, and the next songs can be sorted by tempo
  or genre
- Headphone correction from the AutoEq index or an Equalizer APO file, and bit-perfect output on Windows
  (WASAPI exclusive, at the song's own sample rate and bit depth)
- A waveform in the seek bar, drawn from the loudness of the whole song
- Five styles for the whole window (Zenith, Coral, Fjord, Pixel, and black and white) and 22 color themes that go
  with any of them, from Hatsune Miku and Kasane Teto to Espresso and Terminal
- A dark or light theme, or the same one as your system, in your own colors or in those of the playing cover or of
  your wallpaper
- Your own font, interface size (Ctrl and +/-) and app icon, and a see-through window (Mica or Acrylic) on Windows 11
- The music video in place of the cover, up to 1440p, or just a short silent loop from it, and a full screen view (F11) with the lyrics, a clock and
  bars that move with the music
- A night mode that evens out loud and quiet parts, mono, a left and right balance, and a start, an end and
  a volume of its own for any song
- Speed with the pitch kept, or the key moved up or down by semitones, plus an A-B loop, a sleep timer and a
  bass boost, with a limiter so loud presets don't clip
- Cast to a Chromecast, Google TV, DLNA receiver (most smart TVs, Kodi) or AirPlay TV
- Karaoke: the vocals come out on your own computer, on the graphics card or the processor, with one of three models
  from [Ultimate Vocal Remover](https://github.com/Anjok07/ultimatevocalremovergui) and Kimberley Jensen. A slider
  brings back as much of the voice as you want. Nothing is uploaded, and the next songs in the queue are ready before
  they play
- Play Anywhere: move the song you're playing, at the same second, to Zenith on your other computer, and use the
  phone remote away from home. Both go encrypted through an ntfy relay
- Block artists you don't want to hear, or skip AI-generated music with a community list
  ([Soul Over AI](https://souloverai.com) and [Spotify AI Blocker](https://github.com/CennoxX/spotify-ai-blocker))
- YouTube comments next to the queue, with replies; a time in a comment takes you there in the song

## Your music

- Playlists you can edit, merge and reorder, with a cover of your own, synced back to YouTube Music, plus local
  folders for the sidebar
- Select songs with Ctrl and Shift in search, the Library, playlists and the queue, then queue them, add them to
  a playlist or remove them together
- A library on your computer: collections in folders and tags for any song, sorted by title, artist, plays or
  last played
- Pin up to six playlists, albums or artists to the top of the sidebar, drag your playlists into your own order and
  hide the ones you never open
- Suggestions under your own playlists, each with an Add button
- Play counts in lists: YouTube's total and how many times you played the song yourself
- Your earlier YouTube Music plays from Google Takeout, so the Recap starts with years of listening; single songs
  can be removed from the history on your account
- Smart playlists that fill themselves by a rule: the songs you spent the most time on this month, the ones you
  haven't heard in a while or the newest in your library, also by tempo and genre
- Your own FLAC, MP3 and Opus files: any YouTube Music song that matches a file by artist, title and length plays
  from the disk, with the same playlists and covers. The files also get their own category in the Library,
  with covers from their tags or from the album folder, and lyrics from an `.lrc` file next to the song or from
  its tags come before any lyrics from the internet
- Tags of those files edited from the song's menu: title, artist, album, genre, year and track number
- Open a song or an M3U list straight from Explorer, Finder or your file manager. On Windows, tick the box at the
  end of the installer: Zenith shows up in Open with and Default apps, and your default player stays as it is
- Downloads for offline play, and copies of them in any folder as MP3 320 kb/s, FLAC, WAV or the original file,
  with title, artist and cover. Your favorites and a daily mix of songs like the ones you play can download by
  themselves, off metered networks
- For you starts with shelves worked out from what you play, and a listening recap shows your minutes, top
  artists and songs, streaks and the hours you listen, per year, month or all time. Both work without an account
- Liked songs and playlists move over from Spotify in the same order, from its data file, a link or your account;
  you decide about unsure matches. Playlists also go to Spotify, or out to CSV and JSON. A public link from
  Spotify, Apple Music, Deezer or TIDAL, or a pasted list of songs, becomes a playlist

## Around the player

- Last.fm, Libre.fm and ListenBrainz scrobbling (also to Maloja, Koito or another ListenBrainz-compatible server), Discord presence, DualSense, global hotkeys you can rebind
- Scrobbles with the album and the right artist also for uploads titled “Artist - Title”, a correction for any song, and
  your likes as loved tracks on Last.fm if you want
- Scrobbles for the other apps you pick too, like Spotify or a browser (Windows and Linux)
- A now playing card for OBS, ready keys for Stream Deck and a webhook for Home Assistant
- A notification when the song changes, and a card of the song with your own text, as a PNG or a moving GIF
- Optional Google sign-in for your library, the session stays on your machine; you can also take it from Firefox
  or a Chromium browser, and switch between several accounts and their channels from the title bar
- A local REST API and an MCP server for scripts and automation, off until you turn it on
- Starting Zenith again with `--toggle`, `--next`, `--prev` or `--like` controls the running app, handy for scripts
  and window manager key bindings
- A browser extension for Chromium and Firefox puts Open in Zenith on YouTube and YouTube Music and on YouTube
  links ([extension](../extension/README.md))
- Every option sits on one settings page (Ctrl+,) with a search that shows the switch right away
- Your own plugins: a folder with a manifest and a script, run in a sandbox with only the permissions it asks for
- Updates download in the background and install when you close Zenith; with the .msi, .deb and .rpm Zenith
  offers the update and you install it yourself
- Beta versions, if you turn them on in Settings, come a few days before everyone else gets the update
- English, Polish, German, Spanish, French, Brazilian Portuguese and Italian
