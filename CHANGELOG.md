# ![Changelog](assets/docs/changelog.webp)

## 5.2.1 (2026-12-31)

- fixed dropped frames in the UI. 0 in 12 test runs at 200 Hz, 5.2.0 dropped 68 in three of them. The count is stricter than in 5.1.0 and 5.2.0
- button press animation is 60 ms now, it used to get cut off by the page that opened
- theme and style changes fade the whole window in one go, switching to a light theme dropped almost every frame before
- light themes: background glow draws about 4x faster
- settings sections and Ctrl+K open faster
- Windows: ask the graphics card which video formats it can decode and load the video in one of those, VP9, AV1 or H.264 ([#23](https://github.com/tonieninja/zenith-player/issues/23))
- portable: remove the notification registry key, the taskbar list and the Windows Search entry for it on quit ([#26](https://github.com/tonieninja/zenith-player/issues/26))
- fix a freeze on song change while Windows Explorer is busy, the tray icon waited for it in the window thread
- fix a crash when an automatic download had to wait for a manual one
- crash reports: a computer that wakes from sleep or stalls for a few seconds no longer counts as Zenith freezing
- Windows 11: full screen goes to the last pixel. The window kept its rounded corners and a thin grey border there
- Linux on Wayland: the window froze for up to 20 seconds when the compositor was slow to give a frame buffer back. It skips that frame now
- Linux: update zbus and zvariant (RUSTSEC-2026-0740, RUSTSEC-2026-0741)

## 5.2.0 (2026-12-30)

- Windows: music videos in 1080p, 1440p, 4K and 8K, decoded by the graphics card. _Settings → Language and look → Player → Picture quality_. 1080p and 1440p stay under 60 MB in the _Memory_ column. 4K and 8K can go over that, Zenith tells you by how much before you turn one on ([#23](https://github.com/tonieninja/zenith-player/issues/23))
- 360p is still the default. macOS and Linux go up to 720p
- Windows: if the graphics card can't keep up, the video loads one step lower
- Windows: videos no longer drop to 360p at random near the 60 MB limit
- Windows: seeking to the last second of a video or past it no longer loses the picture
- videos keep loading while many songs download
- artist pages, search results, charts and recap open more smoothly. 16 pages opened twice on a 200 Hz screen: one dropped frame at most, was 7 to 12
- cheaper fade-in for covers and banners
- 4 to 9% less CPU during playback depending on the page, 10% less in the tray
- player bar reacts to media keys and the phone at once, it could take half a second

## 5.1.1 (2026-12-29)

- portable: settings, playlists, sign-in and downloads are now in a `Zenith data` folder next to the .exe. The first start copies what you had in the Windows profile and leaves the old folders alone. Older downloads stay there and still play ([#26](https://github.com/tonieninja/zenith-player/issues/26))
- music videos in 720p, _Settings → Language and look → Player → Picture quality_. 360p is the default because it uses the least memory, and the fallback when 720p doesn't load ([#23](https://github.com/tonieninja/zenith-player/issues/23))
- several of your own servers at once, each with its own part of the Library
- Bandcamp purchases, in MP3. The Bandcamp button fills in the address and opens the page where you make the login
- songs from your server and archive.org download as the original file, FLAC included. The Library shows the format of every download
- long playlists no longer end at a page where every song is unavailable, and the header says how many are missing
- hearts given offline are sent later
- error messages when autostart, a backup or moving your likes fails
- Windows: a router without internet counts as offline, so downloads and saved lists show up right away
- Windows: 32-bit installs move to 64-bit with the next update if the system allows it
- Windows: both installers link to the privacy policy and can turn off crash reports and the install count before the first start
- updates, YouTube fixes and the plugin store fall back to zenithplayer.me when GitHub doesn't answer

## 5.1.0 (2026-12-29)

- crossfade rebuilt. It starts where the old song gets quiet, matches loudness and works with bit-perfect output. In 5.0.2 it often didn't start and left a second or more of silence. Albums played in order are still gapless
- no lost frames in the two-minute run through the app on a 200 Hz screen, 5.0.2 lost 6. One PC only, slower ones can still drop some
- faster _Next_: about 0.01 s if you press it a second or two into a song, on a fast connection. Was 0.2 to 0.5 s
- four new styles, twelve in total: Clear Glass, Hi-Fi, Mochi, Blueprint. Clear Glass uses your wallpaper on Windows and its own background on macOS and Linux
- full screen covers the Windows taskbar, also from a maximized window. Cover, title and lyrics scale with the screen, the next song shows up in the last 20 seconds
- idle memory: about 2 MB in the _Memory_ column of Task Manager after 30 seconds without music or a click. 5.0.2 stayed at about 5
- sharp covers for music videos. Only 306 px of their height was kept before ([#15](https://github.com/tonieninja/zenith-player/issues/15))
- 28 languages. New: Czech, Danish, Finnish, Greek, Hungarian, Norwegian, Romanian, Swedish, in the browser extension too
- _Undo_ for deleted playlists, collections and hearts

### Sound

- crossfade from 1 to 15 seconds, with a blend style and a separate setting for skips
- more settings: pause fade in and out, volume step for the wheel and shortcuts, strength of night mode, crossfeed and glow, what counts as silence, SponsorBlock categories, chorus preview, visualizer, wave, OpenRGB, window title, song notifications
- _Only for this song_ in the effects panel keeps speed, key, reverb and effect for that song
- YouTube livestreams (lofi radio etc.) play, paste the link in the search
- sleep timer: end of the album, 5 or 120 minutes, 30 second fade-out, opens from Ctrl+K
- a silent sound output is reopened until it works, with a message

### Lyrics

- word timing from LRCLIB, also in lyrics you send there from Lyrics Studio
- romanization for Hindi, Bengali, Punjabi, Gujarati, Odia, Tamil, Telugu, Kannada, Malayalam, Greek and Georgian
- right-click: copy a line, the whole text or a link to that moment, or make a share card
- drop an LRC or TTML file on the window to use it for the current song
- mouse wheel moves the lyrics without a delay

### Search and Home

- paste an Apple Music, Deezer, TIDAL or Shazam link to find the song on YouTube Music. Albums and artists open as a search, playlists open the import
- results, albums and artists open sooner, they load when you stop typing or point at them. On metered networks only after a click. When you're signed in, searches wait for Enter
- your own songs no longer show up for a query that only shares a few letters
- if YouTube refuses searches from your network, Zenith says so right away and stops background requests for 5 minutes
- empty home page from YouTube Music: Home shows shelves from Explore or the charts, with a note that it may be your country or VPN
- pin Home shelves, hide podcasts

### Library and playlists

- playlists from Google Takeout, with a count of songs YouTube Music no longer has
- author, year and description on album and playlist pages, other versions on albums
- a heart in every song row. Artist and album in it are clickable, with a choice when there are several artists
- album and playlist menu: add to a playlist, download, copy the name, hide everywhere. Artist menu: block. Collection menu: play next
- move songs up, down, to the top or bottom in collections and your own playlists. Remove the playing song from its playlist
- play or shuffle a folder of playlists, browse local files by folder
- _From song N_ continues a long list where you stopped. Another button jumps to the current song
- songs you queued by hand stay next when you start something else
- artist pages show how many times you played them and since when
- photos for pinned artists in the sidebar, some had a gray icon
- custom download folder, copy artist and title from the song menu
- with library sync on, finishing a song no longer rereads the whole library

### The window

- _Colors of this song_ keeps two colors from the cover for the whole window
- _Open the player when a song starts_ in _Playback_ can be turned off ([#16](https://github.com/tonieninja/zenith-player/issues/16))
- _Always on top_ for the main window, a shortcut to show or hide it, and `zenith --window`
- _Reset all settings_ in _System and updates_, asks twice. Accounts, playlists, likes, history and downloads stay
- tray icon shows when the music is paused
- minimum width 640 px, larger when the interface is zoomed in
- takes larger text and high contrast from Windows, once, if you haven't picked a text size or style
- an auto-hidden taskbar works over a maximized window again

### Speed and size

- compared to 5.0.2: half the CPU when scrolling Home and long lists, 35% less when pointing at covers, 20% less for music videos, 15% less with lyrics on screen
- the next songs are prepared as soon as the current one has downloaded, songs start from a smaller piece, the sound output opens while the song is still loading
- resizing no longer stutters. Covers and lyrics are laid out once when you let go, about 45% less CPU
- 64-bit Windows installer: 24 MB, was 29. Portable: 91 MB, was 131. The Linux archive is .tar.xz now

### Updates

- new versions are announced at the first check, not after a day. Failed checks repeat after 1, 5 and 20 minutes. Zenith also checks when you come back to the window, and has two more addresses for when GitHub limits your network. Automatic install still waits a day
- the update window shows what changed and the download progress. _Later_ installs it when you close Zenith

### Fixes

- crash when scrolling a playlist or album after an empty answer from YouTube Music
- about 32 KB leaked on every visit to Settings
- Google sign-in runs in its own process. On slow computers it froze the player for 10 seconds or more
- a computer that slept for 10 to 15 seconds no longer causes a false freeze report. Real ones say where it stopped and if it came back
- Windows 32-bit: the helper for YouTube's player script no longer exits right away
- small stuff: capitals in Turkish and Greek headings, songwriter lists at the start of lyrics, line breaks in tags of local files, down arrow in a new menu, title in a narrow window, three libraries missing from the Nix recipe

### Linux and macOS

- Linux: opening Settings no longer blocks while the desktop looks up its color or fonts
- Linux: closes at once when a .deb or .rpm update asks for the password, reopens afterwards, and says why an update failed. If it can't ask for the password, it links to the download page
- Linux: unknown D-Bus messages no longer cut off media keys and the tray icon (bug in zbus)
- Linux and macOS: crash when the system stopped accepting log messages
- macOS: only changed parts of the window are redrawn. The small bars next to the playing song used to redraw all of it 30 times a second ([#17](https://github.com/tonieninja/zenith-player/issues/17))
- macOS: system window buttons on the left, rounded corners, shadow. Only the icon in the menu bar, and Zenith can stay out of the Dock ([#16](https://github.com/tonieninja/zenith-player/issues/16))

## 5.0.2 (2026-12-25)

- less memory: about 15 MB instead of 28 in the _Memory_ column of Task Manager, playing with lyrics in a 1920×1080 window on Windows 11. About 8 MB after 30 seconds without a click
- fewer lost frames: 6 instead of 26 in the same two-minute run on a 200 Hz screen. Opening a page: 3, was 14. Opening the player: 1 at most, was 7
- the mini player and the main window no longer lose every second frame when both are open
- long lists open with songs in them, no empty outline first
- fixed stutter at the start of a scroll when the screen was still before
- Explore keeps its state for a minute after you leave it
- _Next_ on the last song starts similar music if _Keep playing similar music_ is on
- the speaker button and M bring the sound back when the slider was at zero
- _Undo_ for _Dislike_, the heart goes back to its old place in Favorites
- on a PC short of memory Zenith keeps its own, giving it back made the window stop
- Linux: crash reports say what went wrong and which program closed Zenith. Song IDs made only of letters are hidden too
- covers and lyrics reload when the internet comes back
- no pause when the player opens while the cover and lyrics load
- albums from a pasted link get their own cover, not a frame of the first video
- the queue fills in missing song lengths
- Ctrl and Shift selection in search results
- _Hide explicit songs_ works in collections, for songs saved from now on
- AAC stations with an MPEG-2 header play. Stations that didn't play no longer land in Recently played
- covers and the right artist for albums opened from Recap
- _Show all_ next to an artist's top songs saves a playlist, not a made-up artist
- clearer messages: no album for a song, no connection, search refused by YouTube, listening room that couldn't be created, missing login for your server
- _Remove vocals_ shows the download size first
- missing characters in Chinese, right glyphs for Japanese titles, ❤ ✔ ➜ no longer blank
- the result of _Save and check_ shows under the setting (proxy, sync, _Play everywhere_, local files)
- a wrong color code goes back to the last good one, text that isn't a theme can't be saved as one
- lyrics overlay: _Position_ works
- Settings keep your place, search and focus after a change. Descriptions work with the keyboard
- queue, radio and _Playing from_ follow a language change
- _Undo_ no longer covers the menu and selection bar in the queue
- small stuff: Tab order in the first tour, Vietnamese letters in Gazette, plurals in Recap, decimal commas in sizes, long theme names, `zenith://` in Arabic, volume in percent in a narrow window, columns without a length, wording in Hindi, Turkish, Arabic and Indonesian

## 5.0.1 (2026-12-24)

- fixed a crash with some Japanese lyrics and furigana
- Windows: the tray icon shows up after _Run Zenith_ in the installer, also with User Account Control off. If there's no place for the icon, closing the window minimizes it
- new tray window with the whole queue, time, shuffle and repeat
- presets Sped up and Vaporwave. Effects 8D, Party next door, Old radio and Bass boosted, at any speed
- animations for Settings, pages, lists, dialogs, folders, covers and the bottom bar. Buttons react to a press, long lists have scroll bars
- _Reduce motion_ also stops placeholders, moving bars and the karaoke pulse
- keyboard and screen readers: arrows and Enter in lyrics, Up next, the playlist manager, mini player and overlay. Escape closes the lyrics search and cancels sign-in
- a failed update starts the old version again. A downloaded one survives a shutdown and waits on metered networks
- the local library stays when its drive is disconnected, files from outside it play after a restart
- listening room: the host decides if guests can add songs
- Spotify album links find the album, live stations can look up the current song, Audio replaces the music video after a restart too
- shared library: removing or renaming a collection no longer drops local files from it on another computer
- the _Featured for you_ card opens artists and plays albums and playlists
- drag a song onto a playlist in the sidebar
- a failed playlist copy or merge no longer leaves half of it on your account
- your shortcuts can't take the keys that open row menus, select and move rows
- Settings, Colors: primary and secondary color at the top, _My own_ shows them. _Restore defaults_ for colors, font and interface size
- save your style and colors as a theme and share it as text
- your own plugins can have settings
- playing on a TV: sleep timer, live stations and listening room guests work. Songs the TV can't load are skipped, _Next_ twice skips two, after disconnecting the same song waits on the computer
- karaoke frees its memory when you turn it off, or 5 seconds after the last song is ready. It used to keep more than 1 GB for half a minute or longer. The light model needs a third of the memory on the processor and no longer slows the window
- volume slider: half is now half as loud. Your loudness stays, only the slider moves
- live stations reconnect by themselves, paused ones stop downloading
- offline, a song waits as long as it takes. One more short break no longer skips it
- messages for a missing sound device and for Last.fm or ListenBrainz refusing plays. Up to 500 missed plays are sent later
- Discord bot rejoins its voice channel after a dropped connection, zenith.local survives a network change
- backups from 4.x restore the queue
- Linux and macOS: music starts when headphones are plugged in later, and a running 4.x is detected
- plugins, Stream Deck and the local API: like, shuffle, sleep timer, play again, jump in the queue
- lossless: the best file wins if you have several. ALAC in .m4a counts, cloud-only and disconnected copies are skipped
- if YouTube refuses the best Opus, AAC at 129 kb/s is next, "stable volume" copies last
- a long playlist started before it has loaded plays all of it. Picking another song while a radio or link loads keeps your pick
- pause works on the playing song in search results and the Library
- offline messages with a retry for playlists, comments and _Choose artists_. _Go to artist_ works for local files
- several quick hearts all survive a restart, removed ones no longer return with a restored backup
- _Remove all_ in Downloads also stops keeping playlists downloaded
- playlists with the same song twice play from the one you clicked, _Remove selected_ in the queue removes the right songs after a move
- Zenith's own CSV files can be read back. Older M3U files find songs with ł, é and similar in the name
- pausing or changing the song during a reconnect works, the A-B loop survives switching karaoke
- phone remote shows the real shuffle, sleep timer, volume and mute, also with a TV
- turning updates off drops a downloaded one. Discord status returns after a private session or a late Discord start
- collections from the other computer show up in the sidebar right away
- Settings show who is in your listening room, the loaded headphone profile and the number of paired phones
- text fields scroll while you type
- a download that fails offline says so
- fragmented `.m4a` from OBS and ffmpeg shows its length and can be seeked
- song lengths in local Favorites
- crash reports are only sent after a real crash
- _Restore defaults_ in Playback and sound stops VST effects and the Discord bot. All sections of Settings are reachable in a low window
- canceled sign-in no longer opens its window late, on Linux the window closes when you're done
- lyrics use less memory of Desktop Window Manager on Windows and less CPU between lines, a minimized window frees all of it
- sharp picture after moving to a screen with another scaling
- slightly more treble for 44.1 kHz music on a 48 kHz sound card

## 5.0.0 (2026-12-24)

- native window instead of a web page. About 30 MB of memory with a song playing, 4.10.2 took 170 MB. About 20 MB from the tray, 0.6 s to start
- eight window styles, dark and light, 43 color themes, colors from the cover or wallpaper. Six player layouts: Classic is the one from 4.x and still the default
- lossless copies: songs you have as FLAC or WAV, locally or on Plex, Jellyfin, Navidrome or another OpenSubsonic server, play from there instead of YouTube. You choose which goes first
- import liked songs and playlists from Spotify, order kept, unsure matches listed. Also from Aeri, limusic, Pear Desktop and YTMDesktop
- smooth lyrics, and Lyrics Studio for writing and timing your own. Word by word is off by default, many sources have loose timing
- karaoke with three models and a vocal slider. Practice mode: vocals, drums, bass and the rest
- one library on several computers, end-to-end encrypted, off by default
- account, library, queue and settings move over on the first start. The old database is kept for a month if you want to go back to 4.10.2

Also new:

- Settings in seven sections with search. Ctrl+K for songs, settings and commands, over any program with a global hotkey
- queue next to the page, tray window, full screen on F11 with lyrics, clock and visualizer
- custom font, interface size and app icon
- charts by country, YouTube comments, play counts, podcasts with resume, live radio, concerts from archive.org
- radio from up to eight artists
- song recognition for other apps (Windows and Linux)
- ALAC, WavPack, APE, DSD, CUE sheets, tag editor
- quality steps down gradually on slow networks, separate limits for metered networks and downloads
- night mode, mono, balance, crossfeed, ReplayGain, per-song start, end and volume
- two pinned outputs with a shortcut, each with its own EQ if you want
- VST3 on Windows (up to four), bit-perfect on Linux (ALSA, experimental)
- duets, backing vocals, furigana, .lrc files next to songs
- Spotify songs straight from a Premium account. Off by default, experimental, against Spotify's terms
- smart playlists, listening calendar, shareable receipt, uploads to YouTube Music, automatic downloads of favorites and a daily mix
- bell for releases, downloads and updates. Private session. Undo when removing from lists
- casting from the YouTube Music app, FCast, AirPlay with a PIN
- Listening Room over the internet
- scrobbling for other apps (Windows and Linux), Libre.fm, other ListenBrainz servers
- Discord voice channel through your own bot, OpenRGB, OBS card, Stream Deck keys
- plugin store, theme store
- proxy, signed YouTube fixes without an update, beta versions
- Arch Linux package, tar.gz for any other Linux
- 13 more languages, 20 in total: Arabic, Chinese (Simplified and Traditional), Dutch, Hindi, Indonesian, Japanese, Korean, Russian, Thai, Turkish, Ukrainian, Vietnamese

Changed and fixed:

- artists, playlists and Explore open with the last known content, then refresh
- radio no longer switches between songs and music videos ([#5](https://github.com/tonieninja/zenith-player/issues/5))
- a song YouTube refuses no longer stops the queue, a failed karaoke model no longer closes Zenith, a damaged favorites file or database no longer replaces the good copy
- 44.1 kHz music keeps its highest treble on a 48 kHz card. Normalization keeps album proportions
- scanning a OneDrive folder no longer downloads cloud-only songs
- music videos up to 360p, more needs more memory
- Linux and macOS: enter the phone remote PIN and the webhook address again

## 4.10.2 (2026-12-06)

- Remember queue and Remember volume are one card now, Remember player state, with a switch for queue and position, shuffle, repeat, volume, mute and time left
- shuffle and repeat are restored. Turning shuffle off still brings back the original order
- fixed start volume = volume switch off, slider below it
- turning off the queue switch deletes the saved queue

## 4.10.1 (2026-12-05)

- Now Playing fits the window again, Up next and the lyrics reach the player bar
- smaller cover in a maximized window, more room for Up next

## 4.10.0 (2026-12-05)

- Karaoke plugin: removes lead vocals on your computer with UVR-MDX-NET Karaoke 2 from Ultimate Vocal Remover. Model and ONNX Runtime are one download, about 58 MB, SHA-256 checked. About a minute per song, the next two are prepared ahead. Windows needs the Microsoft Visual C++ Redistributable
- Play Anywhere: move the current song to Zenith on another computer or take it over. The phone remote works away from home, through an end-to-end encrypted relay (ntfy.sh or your own server)
- casting to DLNA (most smart TVs, Kodi) and to AirPlay TVs that don't need pairing
- Now Playing: soft light in cover colors, centered title, Favorites and Add to playlist side by side. Add to playlist works without an account
- waveform seek bar for the built-in audio engine
- Listening recap: minutes, top artists and songs, streaks, hours. Per year, month or all time
- For you starts with shelves from your own listening, no account needed
- sort the queue by tempo or genre. Automix picks the crossfade length and starts on the beat
- headphone correction from AutoEq or an Equalizer APO file
- bit-perfect on Windows, WASAPI exclusive. Zenith tells you when the device refuses
- import playlists and albums from Spotify, Apple Music, Deezer or TIDAL links, or a pasted list
- My Library: local files get their own category, no account needed
- save downloads as MP3 320 kb/s, FLAC, WAV or the original file, with tags and cover
- several Google accounts, switched from the title bar
- sign in with the session from Firefox, LibreWolf or Chromium. Not Chrome profiles with app-bound encryption
- your own plugins, sandboxed, with declared permissions ([docs/PLUGINS.md](docs/PLUGINS.md))
- local REST API and MCP server on 127.0.0.1, off by default ([docs/LOCAL-API.md](docs/LOCAL-API.md))
- phone remote, a hosted Listening Room, radio and casting work from the tray
- updates download in the background and install when Zenith closes
- interface in German, Spanish, French, Brazilian Portuguese and Italian
- YouTube Music pages, lyrics and the Google session moved to the backend, the window no longer holds cookies. Lyrics results are cached
- settings are stored in the database. prefs.json is converted once and kept as prefs.json.bak
- 256 kb/s Opus or AAC with YouTube Premium
- crossfade works with repeat one, late streams, short songs and silent intros. Pausing right before a transition no longer starts the next song
- Trim quiet endings in the Playback speed plugin
- Settings, Logs: last 1000 events, filter by level, anonymized copy. ZENITH_DEBUG isn't needed any more. Stats for nerds: Shift+I or right-click the cover
- plays can be added to your YouTube Music history after half a song, off by default
- cleaner titles for Last.fm and ListenBrainz: no (Official Video), [4K], - Remastered 2009 or - Topic. Live, Remix, Acoustic and feat. stay. Every loop of repeat one is scrobbled
- Discord: the card stays on pause with a pause icon, album name on the cover
- lyrics search tries the title without mix notes and names around ~ or /. Synced lyrics have to fit the song length, plain lyrics by the right artist beat timed ones from another song. Romanization for Arabic, Persian and Urdu
- lyrics view: about 40% less CPU on high refresh rate monitors, line changes run at 60 fps
- For you has separate sections for mixes, Quick picks, albums, videos, community playlists, songs and artists
- no gray YouTube placeholder in the mini player and overlay
- the cover shrinks with the window, so Up next stays visible at 125% and 150% scaling
- mini player: steady title when hovering the seek bar, focus rings, better contrast
- long playlist names fit in the Spotify import dialog
- local music: system folder picker. Untagged files are recognized in flat folders, Genre/Artist/Album trees, multi-disc albums, compilations and playlist folders
- Linux ARM64: deb, rpm and AppImage, with updates
- release workflow for winget, AUR and Homebrew, plus a Nix package
- source and license links in Settings and on the phone remote, NOTICE in every package

## 4.9.0 (2026-11-30)

- Back button in the sidebar on every page, returns to where you were. Works with the mouse back button
- For you page when signed in: mixes, Quick picks, albums, videos, community playlists
- Playback speed plugin: reverb in three sizes, Skip silence, key change in semitones
- Home and Explore: cover on the big card, aligned shelf titles, more cards on wide screens
- lyrics and Up next end at the same line, the list scrolls inside
- gapless for all songs when crossfade is off
- removed: light theme, accent colours, the big stats page, Last.fm history import. The Listening stats plugin keeps the total time and song count only
- Discord status disappears on pause
- less memory and CPU: closed pages, prefetches and old toasts are freed, no extra Discord threads in the tray, no full queue copy on every save, timers stop on pause
- Linux: no dropouts on a picked ALSA device. Flatpak and AUR builds leave updates to the package manager. Links from deb and rpm no longer pass WebKit settings to your browser
- website moved to zenithplayer.me

## 4.8.0 (2026-11-27)

- search: suggestions and quick results while you type, recent searches, filter chips, endless scroll, offline retry
- chips above Up next tune the radio (Familiar, Popular, Discover, Deep cuts...)
- Cast to Chromecast and Google TV from the player bar. Volume hotkeys and the system media panel control the TV
- light theme or follow the system, eight accent colours
- start with the system, optionally in the tray
- signed in, Home and mood pages show your mixes: Mixed for you, Recaps, Supermixes, Forgotten favorites
- Home opens with the last feed, More buttons on shelves, hide shelves you don't want
- My library: local collections, folders and tags. Songs on disk play from the file
- listening stats with a taste map, rising artists and Last.fm import. Repeat one counts every play, tray plays have the right time
- instant albums, playlists and artists when you come back or hover first
- playlist pages like in YouTube Music, play buttons start right away, missing covers come from the first song. Go to album works for every song
- artist pages: videos, live performances, playlists under More
- covers shimmer while loading
- back up all settings to one file. Restoring merges collections and favorites, no duplicate Last.fm plays
- queue and volume memory, preload, crossfade and close to tray moved from plugins to Settings, lyrics settings to the lyrics window
- Settings leave space under the player for an auto-hiding taskbar
- the Rust engine starts the next song and does the crossfade. Radio after an album crossfades again and no longer plays five remixes of one song
- downloads: open folder button, tags and cover in m4a
- Windows: cover in the taskbar preview, Taskbar buttons work in the background, a covered window stops drawing
- plugins: nothing keeps running after you switch one off. Fixes for the sleep timer, Discord, phone remote, scrobbles without an artist or title and the listening room. Plugin search ignores Polish diacritics
- Discover plugin, a Home row from outside the YouTube Music bubble
- playback fixed for YouTube's newest player, token uses a third of the memory. Broken audio files no longer close the app
- many small UI fixes: song menu with Escape and arrows, 15 EQ bands side by side, mini player size, lyrics in narrow windows, share card titles, placeholders, scrollbars, overlay

## 4.7.0 (2026-11-23)

- much less memory: 30 s after closing to the tray only the Rust engine is left, about 15 MB. On Windows also after 90 s minimized
- about 100 MB less with the window open, no separate GPU process for the WebView
- scrobbling, Discord, webhook, stats, SponsorBlock, sleep timer and blocked artists work without the window
- next song starts about 150 ms after the last one, lyrics already loaded
- new plugins, all off by default: Skip AI music (Soul Over AI and Spotify AI Blocker lists), Block artists, Music video, Taskbar buttons (Windows), zenith:// links
- lyrics: order the 11 sources, star one, switch off the rest. Auto shows the first result, then a better one if it comes
- pick the audio output. Falls back to the default when unplugged, comes back when plugged in
- optional tags and cover in downloads
- playlists, albums and Favorites open as track lists
- click the artist or album in Now Playing to open it
- one failing song no longer floods YouTube with requests. A rate limit stops the queue with a message. Playback log in Settings
- Discord retries a status that didn't go through, bigger cover, pause badge
- phone remote: nobody gets in while it's off, phones disconnect when the PIN changes
- small fixes: seek bar jumping back, stuck playback, sign-out flicker, missing tiles on Home, lost scrobbles, half-loaded playlists, episodes in Explore
- less CPU, compressed API answers, faster first song

## 4.6.1 (2026-11-17)

- play button on artist cards is no longer cut off
- sentence case in plugin names
- wording: Windows installer, missing WebView2 message, error screen, phone remote

## 4.6.0 (2026-11-17)

- artist header with photo and subscribers. Play all, Shuffle, Radio, Show all
- age-restricted songs play without signing in, from YouTube Music or the embedded player. Settings → Bypass age restriction turns it off
- signed in, they also go through the YouTube Studio client
- an age-restricted song no longer breaks the next ones for 10 minutes, the age check was taken for a bot block
- songs with an ad in front play again
- the reason is shown on the first try when a song can't play
- Windows: the firewall question really shows the admin prompt, it used to open behind the window or not at all
- Windows: phone remote on Public networks if you allow it, detects the blocking rule Windows adds when you cancel its popup
- Linux: global hotkeys off by default, media keys work through MPRIS, no more shortcut prompt from KDE and GNOME on start
- Linux: seek, volume, shuffle and repeat from the desktop media widget
- AppImage: own glibc, runs on Ubuntu 22.04, Debian 12 and Mint 21 again
- AppImage: WebKitGTK 2.54 without the Ubuntu patch, NVIDIA cards render on the GPU
- deb on Debian and Ubuntu with NVIDIA: turns off the distro patch that forced CPU rendering

## 4.5.0 (2026-11-16)

- the portable exe updates in place. Portable 4.4.0 and older can't, download this one by hand once
- portable exe asks once about Windows Firewall for the phone remote
- Linux: global hotkeys on Wayland through the shortcut portal (KDE Plasma 6, GNOME 48+, deb and rpm)
- Linux on KDE Wayland: mini player and overlay stay on top and off the taskbar
- Linux on Wayland: own icon in the taskbar and Alt+Tab, second screen lyrics open on that screen
- Linux on NVIDIA: Explore no longer hangs with Fedora's WebKit 2.54. If WebKit crashes, Zenith restarts on a safer renderer and continues the song
- Linux on NVIDIA: WebKit on the 580 driver leaks a file handle per frame and died after a minute, Zenith raises the limit
- Linux laptops with an Intel or AMD screen: the fallback skips a renderer mode that could freeze
- AppImage: Spotify, Last.fm and donate links open in your browser
- rpm on Fedora 45+: rpm refuses unsigned packages, so Zenith links the release instead. Fedora 44 and older still update in one click
- rpm installs on openSUSE
- Linux: udev rule for the DualSense in deb and rpm
- macOS: app menu with Quit and Hide, Dock icon brings the window back, media keys without accessibility access, the pad stays available to other apps
- Windows: reinstall cleans up the old uninstaller, uninstall removes the firewall rules (asks for admin once) and leaves other accounts alone
- fewer GPU layers, loading placeholders don't repaint every frame
- playback position is saved separately from the queue
- Explore: trending list fits after paging, tabs open at the top
- Tauri 2.12, dependency updates

## 4.4.0 (2026-11-16)

- Linux on NVIDIA: the fallback renderer draws on the GPU and copies the frame through RAM. The old one used the CPU and crawled on 4K screens
- Linux: a second launch no longer pins the next start to the slow renderer
- Linux: karaoke fill moves on the GPU
- remember volume works, it used to go back to 80% on every start
- fixed start volume
- remember queue: start playing, start paused or as you left it
- auto lyrics pick the version most sources agree on, line by line
- LyricsPlus asks a second server on a cached miss, songwriter lines are dropped
- lyrics glide with Windows animations off
- downloads are named "artist - title [id].webm" instead of "id.audio"
- bigger window on big screens, fits 1080p at 200%
- sharp covers on high DPI, lighter blur behind dialogs
- Linux: no invisible tray icon on plain GNOME, closing quits if there's no tray, sharp tray icon
- Linux: global hotkeys show as unavailable on Wayland, overlay stays clickable
- Linux: the phone remote address can be copied, no glow strip on the share card, volume wheel moves 2%

## 4.3.0 (2026-11-16)

- mini player: current lyric line with the karaoke fill, pick the buttons (idea from Grex_Vibra on reddit)
- closing to the tray drops the main window after 30 s, the Rust engine keeps playing
- memory: around 260 MB with the main window and mini player, was 500. Around 55 MB with just the mini player, 15 MB with nothing open
- far fewer wakeups during playback
- romanized lyrics (Japanese, Korean, Chinese, Cyrillic), done locally. Translation through Google Translate
- plain lyrics scroll, with romanization and translation
- SponsorBlock for music videos
- gapless albums, fade-out on pause
- right-click a track to download it
- plain lyrics show as soon as they arrive, ♪ in long instrumental breaks, better rejection of the wrong version
- karaoke fill follows playback speed, right-to-left lyrics go without it, duet lines share one line
- auto-generated YouTube captions aren't used as lyrics
- phone remote: no PIN login while the QR link is on, longer lockouts, firewall rule for private networks only
- the Google sign-in window only opens Google pages
- keyboard and screen reader support in the player bar, sidebar, menus and dialogs. Toasts stay longer
- undo for clearing the queue
- better Polish texts, errors in Polish
- Spotify import stops on a rate limit, adding to a playlist skips duplicates
- startup doesn't wait for proxy auto-detection
- Linux: starts natively on NVIDIA under Wayland. JavaScript JIT is back, the 100 MB WebKit cap is gone
- pause icon and font fixes
- small fixes in the library cache, likes, playlist manager, downloads, mini player position

## 4.2.1 (2026-11-15)

- "Open Zenith" at the end of the installer opens Zenith
- dark Windows installer
- no license and Start menu pages, updates install in place
- the installer closes a running Zenith by itself
- the firewall question is an option on the last page
- Uninstall on the "already installed" page closes the installer when done
- Next button in the welcome tour is centered

## 4.2.0 (2026-11-15)

- six more lyrics sources: LyricsPlus, Boidu (Apple Music timing), Unison, NetEase, QQ Music, Kugou. The last four are only asked when the usual ones have no synced lyrics
- songs download in 10 MiB pieces, so YouTube doesn't slow down long tracks
- normalization starts from the level YouTube reports, no loud first seconds
- stream links survive a restart
- ListenBrainz scrobbling
- import a Spotify playlist into YouTube Music
- CI: Rust formatting and clippy

## 4.1.3 (2026-11-14)

- phone remote refuses to pair if Windows can't give it a random code
- letter tiles for playlists without a cover are drawn locally, names no longer go to ui-avatars.com
- only real cover links in the system media panel

## 4.1.2 (2026-11-14)

- lyrics view uses way less CPU and GPU
- new look for the Windows installers and the macOS dmg
- installer texts in English and Polish

## 4.1.1 (2026-11-14)

- EQ no longer turns the whole song down, a limiter stops clipping
- separate bass boost slider, changes without clicks
- lyrics switch on time instead of half a second late
- second screen lyrics can hide title and artist
- mini player bar in cover colours, ambient glow is back
- Discord shows "Listening to <song>", clickable title and artist, playlist, two buttons
- phone remote: bigger buttons and sliders, no zoom on tap, notch, two columns on tablets
- share card button is visible and says if copying worked
- no resize cursor on the cover
- removed the karaoke mode plugin, it did nothing the lyrics don't already do

## 4.1.0 (2026-11-14)

- DualSense over Bluetooth
- lightbar takes the cover colour, dims on pause, flashes on next, previous and play
- the pad reconnects by itself
- Duck on Voice listens in Rust and has a live meter with the threshold
- right click the cover to copy a link, also from the current time
- share card copies to the clipboard again, scrolling on the cover no longer scrolls the page
- support link in Settings, About
- new update signing key, older builds have to grab 4.1.0 by hand once

## 4.0.1 (2026-11-13)

- audio from a Rust engine (symphonia + cpal), with EQ and normalization. HTML audio is the fallback
- stream links resolved in Rust, no more yt-dlp, Python or Deno downloads
- crossfade starts where the song really ends
- Next at the end of the queue continues with radio
- lyrics fill in the overlay without karaoke mode, second screen fill reaches the end of the line, smooth mini player bar
- overlay, second screen and mini player windows only exist while open
- phone remote plugin (LAN only, QR pairing, optional PIN)
- 15-band EQ, offline downloads, rebindable global hotkeys, Last.fm, playlist folders
- Windows x86 builds and a Linux rpm
- fixed: random "YouTube blocked playback", school networks with their own root cert, Linux clipboard shortcuts crashing the app, AppImage stuck at 0:00, Musixmatch picking the wrong song, duration stuck at 0:00 after a track change, new playlists losing their name

## 4.0.0 (2026-10-30)

First public version.

- Home, Explore, Search, Library, playlists, queue, crossfade, A-B loop, sleep timer, speed
- synced lyrics with karaoke fill, overlay, second screen lyrics, mini player
- playlist manager with export to CSV, JSON and Spotify
- optional Google sign-in, cookies stay on the device
- signed auto-update, cover cache, close to tray
