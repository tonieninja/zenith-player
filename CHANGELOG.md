# ![Changelog](assets/docs/changelog.webp)

## 5.2.0 (2026-12-30)

- Windows: music videos in 1080p, 1440p, 4K and 8K, in _Settings → Language and look → Player → Picture quality_. The graphics card decodes them, so the processor has little to do. In 1080p and 1440p Zenith stays under 60 MB in the _Memory_ column. 4K and 8K can go over that while the video plays, so it tells you how much more before you turn one on ([#23](https://github.com/tonieninja/zenith-player/issues/23))
- Windows: when the graphics card can't keep up with a video, Zenith loads it one step lower and says so
- Windows: a music video no longer drops to 360p at random when Zenith is close to its own 60 MB limit
- Windows: jumping to the last second of a music video, or past its end, no longer takes the picture away
- a music video keeps loading when many songs download at the same time
- 360p stays the default. macOS and Linux go up to 720p
- artist pages, search results, the charts and your recap open more smoothly: on a 200 Hz screen, 16 pages opened twice drop one frame at most, it was 7 to 12
- covers and banners fade in with less work for the processor
- playing music takes 4 to 9% less processor time, depending on the page, and 10% less in the tray
- the player bar reacts to media keys and to your phone at once, it could take half a second

## 5.1.1 (2026-12-29)

- the portable version keeps everything in a `Zenith data` folder next to the .exe: settings, playlists, sign-in and downloads. The first start copies what you had in the Windows profile and leaves the old folders alone. Songs you downloaded earlier stay there and still play ([#26](https://github.com/tonieninja/zenith-player/issues/26))
- music videos can load in 720p, in _Settings → Language and look → Player → Picture quality_. 360p stays the default, because it needs the least memory. When 720p doesn't load, the video plays in 360p ([#23](https://github.com/tonieninja/zenith-player/issues/23))
- several servers of your own at once, each with its own part of the Library. Music you bought on Bandcamp plays too, in MP3: the Bandcamp button fills in the address and opens the page where you make the login
- songs from your server and concerts from archive.org download as the original file, FLAC included, and the Library shows the format of every download
- a long playlist no longer ends early at a page where every song is unavailable, and its header says how many are missing
- a heart given without internet is sent when the connection comes back
- when autostart, a backup or moving your likes fails, Zenith says so
- Windows: a router without internet counts as being offline, so downloaded songs and saved lists show up right away
- Windows: the 32-bit version moves to the 64-bit one with the next update, where the system allows it
- Windows: both installers link to the privacy policy and let you turn off crash reports and the install count before the first start
- when GitHub doesn't answer, updates, YouTube fixes and the plugin store come from zenithplayer.me

## 5.1.0 (2026-12-29)

- crossfade is rebuilt. It starts where the old song gets quiet, matches how loud both songs are and works with bit-perfect output. In 5.0.2 it often didn't start and left a second or more of silence. An album played in order still has no gap
- no lost frames. The two-minute walk through the app on a 200 Hz screen lost 6 frames in 5.0.2, and now it loses none, in the new styles too. That was measured on one PC, so a slower one can still lose some
- songs start sooner. On a fast connection, _Next_ pressed a second or two into a song plays the next one after about 0.01 s, and 5.0.2 took 0.2 to 0.5 s
- four new styles: Clear Glass, Hi-Fi, Mochi and Blueprint. That makes twelve. Clear Glass is cut out of your own wallpaper on Windows, and has its own background on macOS and Linux
- full screen covers the Windows taskbar, also from a maximized window. The cover, title and lyrics grow with the screen, and the next song shows up in the last 20 seconds
- less memory when Zenith has nothing to do. After 30 seconds without music or a click, the _Memory_ column in Task Manager shows about 2 MB, and 5.0.2 stayed at about 5
- covers of music videos are sharp. Zenith kept only 306 px of their height and stretched a square cover from that ([#15](https://github.com/tonieninja/zenith-player/issues/15))
- 28 languages. Czech, Danish, Finnish, Greek, Hungarian, Norwegian, Romanian and Swedish are new, in the browser extension too
- _Undo_ brings back a deleted playlist, a deleted collection or a removed heart

### Sound

- crossfade lasts from 1 to 15 seconds, and you choose how the songs blend and what happens when you skip one
- more effects have settings: how long pause fades out and in, the volume step of the wheel and shortcuts, the strength of night mode, headphone crossfeed and the glow, what counts as silence, the parts SponsorBlock skips, the chorus preview, the visualizer, the wave, OpenRGB lights, the window title and song notifications
- _Only for this song_ in the effects panel: a song keeps its own speed, key, reverb and sound effect
- YouTube streams that never end, like lofi radio, play. Paste the link in the search
- the sleep timer can stop at the end of the album or after 5 or 120 minutes, fades out over the last 30 seconds, and opens from Ctrl+K
- if a sound output stays silent, Zenith keeps opening it again and says so

### Lyrics

- lyrics from LRCLIB can follow every word, and lyrics you send there from Lyrics Studio keep the time of each word
- the line in Latin letters under lyrics also covers Hindi, Bengali, Punjabi, Gujarati, Odia, Tamil, Telugu, Kannada, Malayalam, Greek and Georgian
- right-click the lyrics to copy a line, the whole text or a link that starts the song there, or to put the line on a share card
- drop an LRC or TTML file on the window to give the playing song those lyrics
- turning the mouse wheel over the lyrics moves them right away

### Search and Home

- a song link from Apple Music, Deezer, TIDAL or Shazam pasted in the search finds the song on YouTube Music. Albums and artists open as a search, playlists open the import
- search results, albums and artists open sooner. Zenith asks for them when you stop typing or point at them. On a metered network it waits for the click, and searches wait for Enter when you're signed in
- the search no longer offers a song of yours that only shares a few letters with what you typed
- when YouTube refuses searches from your network, Zenith says so at once, instead of trying a second search first, and asks for nothing in the background for 5 minutes
- when YouTube Music sends an empty home page, Home shows shelves from Explore or the charts, and the message says it may be your country or VPN
- pin the shelves you use to the top of Home, and hide podcasts

### Library and playlists

- playlists come over from a Google Takeout file, and Zenith says how many of their songs YouTube Music no longer has
- album and playlist pages show the author, year and description, and an album also shows its other versions
- every song row has a heart, and the artist and album in it open their pages. When a song has several artists, you pick one
- the menu of an album or a playlist can add its songs to a playlist, download them, copy its name or hide it everywhere, and the menu of an artist can block them. The menu of an open collection can play it next
- move a song up, down, to the top or to the bottom of a collection or your own playlist, or remove the playing song from its playlist
- play or shuffle a whole folder of playlists, and browse the files on your computer by folder
- _From song N_ takes you back to where you stopped in a long list, and a button jumps to the song that's playing
- songs you added to the queue by hand stay next when you start something else
- an artist's page shows how many times you played them and since when
- pinned artists show their photo in the sidebar. An artist you opened from a song used to get a gray icon there
- pick your own folder for downloads, and copy artist and title from the song menu
- with library sync on, a finished song no longer makes Zenith read a large library from start to end

### The window

- _Colors of this song_ takes two colors from the cover and keeps them for the whole window
- _Open the player when a song starts_ in _Playback_ can be turned off, so you stay on the list you picked the song from ([#16](https://github.com/tonieninja/zenith-player/issues/16))
- _Always on top_ for the main window, a shortcut that shows or hides it, and `zenith --window` for the same
- _Reset all settings_ in _System and updates_. It needs a second click, and your accounts, playlists, liked songs, history and downloads stay
- the icon next to the clock shows when the music is paused
- the window can be as narrow as 640 px, and it can't be made too small when the interface is zoomed in
- if you haven't picked a text size or a style, Zenith takes larger text and high contrast from Windows once
- an auto-hidden taskbar slides out over a maximized window again

### Speed and size

- scrolling Home and long lists takes about half the processor time it did in 5.0.2, pointing at covers about 35% less, music videos about 20% less, and playing with lyrics on screen about 15% less
- Zenith gets the next songs ready as soon as the playing one has downloaded, starts with a smaller piece of a song, and opens the sound output while the song is still loading
- resizing the window no longer stutters. Zenith fits the covers and wraps the lyrics once, when you let go of the edge, instead of at every step, and that takes about 45% less processor time
- the installer for 64-bit Windows is 24 MB instead of 29, and the portable version 91 MB instead of 131. The archive for other Linux systems is a .tar.xz now

### Updates

- Zenith tells you about a new version at the first check after it comes out. Before, it kept quiet for a day. A check that failed is repeated after 1, 5 and 20 minutes, Zenith also looks when you come back to the window, and it has two other addresses to ask when GitHub limits your network. A new version still installs by itself only after a day
- the window about a new version shows the number rolling over to the new one, what changed, and the progress of the download. _Later_ leaves the music playing, and the new version installs when you close Zenith

### Fixes

- scrolling a playlist or an album no longer closes Zenith after YouTube Music answers with an empty list. The songs from last time stay on the page
- every visit to Settings left about 32 KB of memory behind
- the Google sign-in window opens in its own process. On a slow computer it stopped the whole player for 10 seconds or more
- a computer that slept for 10 to 15 seconds no longer looks like a frozen window, so Zenith doesn't send a crash report about it. A report about a window that did freeze says where it stopped and if it came back
- Windows 32-bit: the helper that runs YouTube's player script no longer closes as soon as it starts
- smaller things: correct capital letters in Turkish and Greek headings, no long list of songwriters at the start of some lyrics, local files with line breaks in their tags, the down arrow in a freshly opened menu, more room for the title in a narrow window, three libraries missing from the Nix recipe

### Linux and macOS

- Linux: opening Settings no longer stops the window while the desktop looks for its color or the list of fonts
- Linux: Zenith closes right away while a .deb or .rpm update asks for your password, opens again afterwards, and says why an update couldn't be installed. Without a way to ask for the password it links to the download page
- Linux: a message that Zenith doesn't know no longer cuts it off from media keys and the tray icon. The flaw was in the zbus library
- Linux and macOS: a crash when the system stopped accepting Zenith's log messages is fixed
- macOS: Zenith draws and sends to the screen only the parts of the window that changed. Before, the small bars next to the playing song redrew the whole window 30 times a second ([#17](https://github.com/tonieninja/zenith-player/issues/17))
- macOS: the system window buttons on the left, rounded corners and a shadow. The menu bar shows only the icon, and Zenith can stay out of the Dock ([#16](https://github.com/tonieninja/zenith-player/issues/16))

## 5.0.2 (2026-12-25)

- less memory. Playing a song with lyrics in a 1920×1080 window on Windows 11, the _Memory_ column in Task Manager shows about 15 MB instead of 28. After 30 seconds without a click Zenith gives the memory it isn't using back to Windows and drops to about 8 MB
- fewer lost frames. The same two-minute walk through the app on a 200 Hz screen loses 6 frames instead of 26. Opening a page loses 3 instead of 14, and opening the player at most 1 instead of 7
- with the mini player open next to the main window, both lost every second frame. Now each window follows the screen on its own
- a long list opens with its songs already there, without an empty outline first
- frames follow the real refresh of the screen. After the screen was still, Windows gives a wrong time for a moment, and the start of a scroll could stutter
- going back to Explore within a minute shows it as you left it, with covers, instead of empty tiles and another card
- _Next_ on the last song starts similar music when _Keep playing similar music_ is on
- the speaker button and M bring the sound back after the slider was at zero
- _Dislike_ has _Undo_, and it brings the heart back to its old place in Favorites
- on a PC that's short of memory Zenith no longer gives its own back. Windows can move it to the disk then, and the window stops until it's read again
- Linux: a crash report says what went wrong, and which program closed Zenith if it was one. Song IDs made only of letters are hidden in reports too
- covers and lyrics come back by themselves after the internet does
- opening the player no longer stops the window for a moment while the cover and the lyrics load
- an album opened from a pasted link has its own cover, not a frame from the first video
- the queue asks YouTube for the song lengths it doesn't have, so it shows the full time
- select songs in search results with Ctrl and Shift, like on other lists
- _Hide explicit songs_ works in your collections, for songs saved from now on
- AAC stations with an MPEG-2 header play, and a station that didn't play no longer lands in Recently played
- albums and artists opened from Recap are saved with their cover, and an album shows its own artist
- _Show all_ next to an artist's top songs saves a playlist, not a made-up artist
- _Go to album_ says if the song has no album or if there's no connection
- when YouTube refuses a search, Zenith says so, and going back to a filter doesn't ask for it again
- a listening room that couldn't be created says so instead of looking open
- _Remove vocals_ says how much it's about to download
- Chinese shows all its characters, Japanese titles keep Japanese shapes, and ❤ ✔ ➜ are no longer blank
- the result of _Save and check_ for a proxy, sync, _Play everywhere_ and local files shows under the setting
- a wrong color code goes back to the last good one, and text that isn't a theme can't be saved as one
- connecting your own server without a login says that the login is missing
- the _Position_ of the lyrics overlay moves it
- Settings keep your place, the search and the focus after a change, and descriptions show with the keyboard too
- after a change of language the queue, the radio and _Playing from_ follow it
- _Undo_ no longer covers the menu and the selection bar in the queue
- smaller things: Tab in the first tour goes to _Next_ before the close button, Vietnamese letters in the Gazette look, plural forms in Recap, sizes with a comma where the language has one, long theme names, `zenith://` in Arabic, volume in percent in a narrow window, columns without a length, wording in Hindi, Turkish, Arabic and Indonesian

## 5.0.1 (2026-12-24)

- the crash on some songs with Japanese lyrics and furigana is fixed
- Windows: the icon next to the clock shows up after _Run Zenith_ in the installer, also with User Account Control turned off, and when there is no place for the icon, closing the window minimizes it instead of hiding it for good
- the small window next to the clock is new: the whole queue in a list you can scroll, the time, shuffle and repeat
- new presets, Sped up and Vaporwave, and four sounds that go with any speed: 8D, Party next door, Old radio and Bass boosted
- sections in Settings change smoothly, and opening Playback and sound no longer stops the window for a moment
- pages, lists, dialogs, folders, covers and the song in the bottom bar fade or slide instead of jumping, buttons react when you press them, and every long list has a scroll bar
- with _Reduce motion_ on, placeholders, the moving bars and the karaoke pulse stand still too
- keyboard and screen readers: synced lyrics, Up next, the playlist manager, the mini player and the lyrics overlay work with the arrows and Enter, and Escape closes the lyrics search and cancels signing in
- a failed update starts the old version again and says so, a downloaded one survives turning the computer off, and it waits while the network is metered
- your local library stays when its drive is disconnected, and files from outside it still play after a restart
- the host of a listening room decides if guests can add songs
- a link to a Spotify album finds the album, a live station can look up the song that's on, and Audio goes back from the music video after a restart too
- one library on several computers: removing or renaming a collection on one of them no longer takes away the files from your disk that were in it on another
- when the big _Featured for you_ card on Home is an artist, an album or a playlist, its button opens the artist or plays the list instead of trying to play it as a song
- drag a song onto one of your playlists in the sidebar
- a playlist that couldn't be copied or merged to the end no longer leaves a half of itself on your account
- the keys that open a row's menu, select rows and move them can't be taken by your own shortcut any more
- Settings, Colors: your primary and secondary color stand at the top, _My own_ shows them on its tile, changing one starts from the theme you have on, and colors, font and interface size each have a _Restore defaults_ button
- save the style and colors you have now as your own theme, and share it as a line of text
- your own plugins can have settings, shown under them in the list
- playing on a TV: the sleep timer pauses it, a song the TV can't load is skipped and Zenith says so, guests of a listening room keep hearing the music, live stations play, _Next_ pressed twice skips two songs, and after you disconnect the same song waits on the computer
- karaoke gives its memory back right after you turn it off, and 5 seconds after the last song is ready. It used to keep more than 1 GB for half a minute, or for as long as the queue kept changing. On the processor the light model needs a third of the memory it did, and it no longer slows the window down
- the volume slider: half of it now sounds half as loud, so the part below 20% is no longer almost silent. The loudness you had stays, the slider only moves to a new place
- a live station that drops the connection comes back by itself, and a paused one stops downloading
- without a network the song waits for as long as it takes, and one more short break in the same song no longer skips it
- Zenith says when there is no sound device, and when Last.fm or ListenBrainz stops accepting plays. The missed ones, up to 500, go out after you connect again
- the bot in a Discord voice channel comes back after a dropped connection, and zenith.local keeps working after you change the network
- restoring a backup from 4.x brings the queue back
- Linux and macOS: the music starts when headphones are plugged in later, and Zenith notices a running 4.x instead of working on the same files next to it
- plugins, the Stream Deck and the local API can like, shuffle, set the sleep timer, play a song again and jump to a place in the queue
- lossless: when you have a song in several files, the one with the best quality plays, ALAC in .m4a counts too, and a copy that is only in the cloud or on a disconnected drive is skipped
- when YouTube refuses the best Opus, the next pick is AAC at 129 kb/s, and "stable volume" copies come last
- starting a long playlist before it has loaded plays all of it, and picking another song while a radio or a link is still loading keeps your pick
- the pause on a song that's playing pauses it in search results and in every section of the Library, instead of starting it over
- without a network, playlists, comments and _Choose artists_ say so and offer to try again instead of looking empty, and _Go to artist_ works for files from your disk
- hearts clicked quickly one after another all stay after a restart, and a heart you took off no longer comes back with a restored backup
- _Remove all_ in Downloads also stops keeping playlists downloaded, so nothing downloads itself again
- a playlist with the same song in it twice plays from the one you clicked, and _Remove selected_ in the queue takes out the right songs after you move them
- a playlist saved to CSV by Zenith can be read back, and older M3U files find songs with letters like ł and é in the name
- pausing or picking another song while a broken stream reconnects is respected, and an A-B loop stays when you turn karaoke on or off
- the phone remote shows shuffle, the sleep timer, volume and mute as they are, also while a TV plays
- turning updates off also drops the one that was already downloaded, and your Discord status comes back by itself after a private session or when Discord starts later than Zenith
- with a shared library, collections from the other computer now show in the sidebar right away
- Settings show who is in your listening room, which headphone profile is loaded and how many phones are paired, without hovering
- text longer than its field now scrolls while you type, in search, Settings and every other field
- a download that fails without internet says so instead of "no stream for this track"
- recordings from OBS and ffmpeg (fragmented `.m4a`) show their length, and you can move around in them
- Favorites show the length of songs saved on this computer
- a crash report goes out only after a real crash. Zenith could also send one after it had closed normally
- _Restore defaults_ in Playback and sound stops VST effects and the Discord bot too, and in a low window you can reach every section of Settings
- canceling sign-in no longer lets its window pop up a moment later, and on Linux the window closes when you're done
- lyrics take less memory of Desktop Window Manager on Windows and let the processor rest between lines, and a minimized window gives all of it back
- the player, lyrics and music video stay sharp after you move the window to a screen with another scaling
- a little more of the highest treble when 44.1 kHz music plays on a 48 kHz sound card

## 5.0.0 (2026-12-24)

- the window is native now, with no web page inside: about 30 MB of memory with a song playing instead of 170 MB in 4.10.2, about 20 MB from the tray, and 0.6 s from a click to a window you can use
- eight styles for the whole window, each dark and light, 43 color themes, colors from the cover or your wallpaper, and six layouts of the player, from Classic (the one from 4.x, still the default) to Cinema
- lossless instead of YouTube: a song that's in your files or on your Plex, Jellyfin, Navidrome or other OpenSubsonic server as FLAC or WAV plays from there, and you choose which goes first
- liked songs and playlists move over from Spotify in the same order, with a list of unsure matches to decide on; also from Aeri, limusic, Pear Desktop and YTMDesktop
- lyrics glide from line to line, and Lyrics Studio lets you write and time your own; word by word is off until you turn it on, because many sources have loose timing
- karaoke with three models and a slider for how much of the voice stays, and a practice mode that splits a song into vocals, drums, bass and the rest
- one library on several computers, end-to-end encrypted, off until you turn it on
- account, library, queue and settings move over on the first start, and a copy of the old database stays for a month in case you want to go back to 4.10.2

Also new:

- Settings in seven sections with a search, and Ctrl+K for songs, settings and commands, over any program with a global hotkey
- a queue that stays open next to the page, a small window next to the clock, and full screen on F11 with the lyrics, a clock and a visualizer
- your own font, interface size and app icon
- charts by country, YouTube comments, play counts, podcasts that remember where you stopped, live radio stations and concerts from archive.org
- a radio from up to eight artists, and song recognition for what plays in another app (Windows and Linux)
- ALAC, WavPack, APE and DSD files, albums in one file with a CUE sheet, and a tag editor
- quality that steps down a little at a time on a slow network, with a limit for metered networks and another for downloads
- night mode, mono, balance, headphone crossfeed, ReplayGain, and a start, an end and a volume of its own for any song
- two pinned outputs that a shortcut switches between, each with its own equalizer if you want
- up to four VST3 effects on Windows, and bit-perfect output on Linux (ALSA, experimental)
- duets on two sides, backing vocals, furigana, and lyrics from an .lrc file next to the song
- Spotify songs straight from your Premium account: off by default, experimental, and against Spotify's terms of use
- smart playlists, a listening calendar and a receipt to share, uploads to your YouTube Music account, automatic downloads of favorites and a daily mix
- a bell for new releases, finished downloads and updates, a private session, and Undo when you remove something from a list
- Zenith on the Cast list of the YouTube Music app, FCast receivers, and AirPlay TVs that ask for a PIN
- a Listening Room that works over the internet, with a room code
- scrobbles for other apps you pick (Windows and Linux), Libre.fm and other ListenBrainz servers
- your music in a Discord voice channel through your own bot, lights through OpenRGB, a card for OBS and keys for Stream Deck
- a plugin store and a theme store
- a proxy, signed YouTube fixes that arrive without an update, and beta versions for those who want them
- packages for Arch Linux and a tar.gz for any other Linux
- 13 more languages, 20 in all: Arabic, Chinese (Simplified and Traditional), Dutch, Hindi, Indonesian, Japanese, Korean, Russian, Thai, Turkish, Ukrainian and Vietnamese

Changed and fixed:

- artists, playlists and Explore open right away with what you saw last time, then refresh by themselves
- the radio no longer switches between songs and music videos ([#5](https://github.com/tonieninja/zenith-player/issues/5))
- a song that YouTube refuses no longer stops the queue, a failed karaoke model no longer closes Zenith, and a damaged favorites file or database no longer replaces the good copy
- 44.1 kHz music keeps its highest treble on a 48 kHz sound card, and songs of one album keep their proportions when Zenith evens out the loudness
- scanning a OneDrive folder no longer downloads songs that are only in the cloud
- music videos play in up to 360p, because more needs more memory
- Linux and macOS: the phone remote PIN and the webhook address have to be entered again

## 4.10.2 (2026-12-06)

- Remember queue and Remember volume are now one card in Settings, Remember player state, with a switch for each part: queue and position, shuffle, repeat, volume, mute and time left
- shuffle and repeat come back after a restart. A queue restored with shuffle on still goes back to its original order when you turn shuffle off
- the fixed start volume is now just the volume switch turned off, with the start level slider right under it
- turning off the queue switch deletes the saved queue, so an old one can't come back when you turn it on again

## 4.10.1 (2026-12-05)

- Now Playing fits the window again: Up next and the lyrics reach down to the player bar, and the view no longer scrolls into an empty strip below them
- the cover is a little smaller in a maximized window, which leaves room for more songs in Up next

## 4.10.0 (2026-12-05)

- Karaoke plugin: the lead vocals come out on your own computer with the UVR-MDX-NET Karaoke 2 model from Ultimate Vocal Remover. The model and ONNX Runtime download once (about 58 MB, checked against fixed SHA-256 sums), a song takes about a minute, and the current song and the next two in the queue are prepared while you listen. On Windows it needs the Microsoft Visual C++ Redistributable
- Play Anywhere: move the song you're playing, at the same second, to Zenith on your other computer, or take it over from there. The phone remote also works away from home, through an end-to-end encrypted relay (ntfy.sh by default, or your own server)
- Cast also reaches DLNA receivers (most smart TVs, Kodi) and AirPlay TVs that take a link without pairing
- the Now Playing cover casts a soft light in its own colors and steps back when you pause; the title and artist sit centered under it, with Favorites and Add to playlist side by side. Add to playlist works without an account too: it offers your YouTube Music playlists and your collections in My Library
- a waveform seek bar: the loudness of the whole song drawn in the progress bar, for the built-in audio engine (switch in Settings)
- Listening recap: minutes, top artists and songs, streaks and the hours you listen, per year, month or all time
- For you starts with shelves worked out from your own listening: new songs, albums and videos from the artists you play, also without a YouTube account
- sort the next songs in the queue by tempo or genre, and Automix (in the Crossfade settings) picks the crossfade length from the songs' energy and starts it on the beat
- headphone correction: a parametric EQ from the AutoEq index or an Equalizer APO file, before the 15 sliders
- bit-perfect output on Windows: WASAPI exclusive mode at the song's own sample rate and bit depth, with a notice when the device refuses and Zenith falls back
- import playlists and albums from a Spotify, Apple Music, Deezer or TIDAL link, or from a pasted song list
- My Library: files from this computer get their own category and play without a YouTube account
- downloads can be saved as copies in any folder: MP3 320 kb/s, FLAC, WAV or the original file, with title, artist and cover
- several Google accounts, switched from the menu in the title bar
- sign in with the Google session from a Firefox, LibreWolf or Chromium profile on this computer (Chrome profiles with app-bound encryption can't be read)
- your own plugins: a folder with manifest.json and a script runs in a sandbox with only the permissions it declares ([docs/PLUGINS.md](docs/PLUGINS.md))
- a local REST API and MCP server on 127.0.0.1 with a token, off until you turn it on ([docs/LOCAL-API.md](docs/LOCAL-API.md))
- with the window closed to the tray, the phone remote, a hosted Listening Room, radio and casting keep going
- updates download in the background and install when Zenith closes (switch in Settings)
- interface in German, Spanish, French, Brazilian Portuguese and Italian, picked from a list in Settings
- YouTube Music pages, lyrics and the Google session are handled by the app's backend: the window no longer holds the cookies, and lyrics results are cached
- settings are stored in Zenith's database and saved per change; the old prefs.json is converted once and kept as prefs.json.bak
- signed in with YouTube Premium, songs play in 256 kb/s Opus (or AAC) like in the official app; without Premium Zenith takes the best free format
- crossfade also covers repeat one, late-loading streams, short songs and silent intros, never outlasts the outgoing song, and no longer starts the next song when you pause right before a transition
- Trim quiet endings, next to Skip silence in the Playback speed plugin: moves on when a song fades into a long, very quiet tail
- Settings, Logs: the last 1000 events with a level filter and a button that copies them anonymized, without cookies, tokens, e-mails, your user name or stream addresses, so ZENITH_DEBUG is no longer needed. Shift+I or a right-click on the cover opens stats for nerds: codec, itag, bitrate, sample rate, buffer, output latency, underruns and the client that got the stream
- a switch in Settings, off by default, adds songs you play to your YouTube Music history after half of the song, like the official app. Only when signed in, not for local files or offline plays
- Last.fm and ListenBrainz get titles without (Official Video), [4K] or - Remastered 2009 and artists without - Topic, while Live, Remix, Acoustic and feat. stay. Every loop of repeat one is scrobbled
- Discord keeps your card on pause, marked as paused with a pause icon and no running bar, and shows the album name on the cover while playing
- lyrics: search also tries the title without the mix note and each name around ~ or /, prefers synced lyrics that fit the song length, and keeps plain lyrics of the right artist over timed lyrics of another song with the same title. Romanized lyrics also cover Arabic, Persian and Urdu
- the lyrics view uses about 40% less CPU on high refresh rate monitors: line changes move in 60 steps a second instead of on every screen refresh
- For you gives mixes, Quick picks, albums, music videos, community playlists, songs and artists their own sections
- covers in the mini player and the lyrics overlay no longer show YouTube's gray placeholder
- the Now Playing cover shrinks with the window height, so Up next stays visible, also at 125% and 150% scaling
- mini player: the seek bar no longer nudges the title on hover, buttons show a focus ring, and the artist and lyric hints are easier to read
- Import from Spotify keeps long playlist names inside the dialog
- local music: folders are picked in a system window, and files without tags are recognized in flat folders, Genre/Artist/Album trees, multi-disc albums, Various Artists compilations and playlist folders
- Linux on ARM64: deb, rpm and AppImage for aarch64 that update themselves like the x86_64 builds
- the release workflow can update winget, the AUR and a Homebrew tap, and there is a Nix package
- Settings, Source and license links to the code, the phone remote pages do too, and every package carries the NOTICE and third-party notices next to the license

## 4.9.0 (2026-11-30)

- a Back button in the sidebar on every page, not only in the player: from an artist or album back to your search, a playlist or Home, where you left them. The back button on the mouse works too
- signed in, a For you page in the sidebar puts your mixes, Quick picks, albums, music videos and community playlists from YouTube Music in one place
- Playback speed plugin: reverb in three sizes and Skip silence, which cuts quiet stretches longer than a third of a second, also at the start and end of a song
- Home and Explore: the big card at the top shows the song's cover, shelf titles line up with their arrows, and wide screens fit more cards on a shelf instead of ever bigger ones
- the player view fits the window: the lyrics and Up next end at the same line and the list scrolls inside
- playback speed: change the key by semitones and keep the tempo
- gapless: with crossfade off every song flows into the next, not only songs on one album
- removed: the light theme and accent colours, the big listening stats page and the Last.fm history import. The Listening stats plugin keeps the total time and the number of songs played and no longer stores how long you listened to each song
- Discord: the status goes away on pause instead of showing a clock that keeps running
- less memory and CPU: closed pages, hover prefetches and old toasts are freed, the tray no longer piles up Discord threads or copies the whole queue on every save, and timers that only matter during playback stop while paused
- Linux: no more audio dropouts on a picked ALSA device, Flatpak and AUR builds leave updates to their package manager, and links opened from the deb and rpm builds no longer hand WebKit settings to your browser
- the website moved to zenithplayer.me

## 4.8.0 (2026-11-27)

- search works like in YouTube Music: suggestions and quick results with covers while you type, your recent searches, and chips above the results to show only songs, videos, albums, artists, playlists, podcasts or profiles, loading more as you scroll. A profile at the top opens the profile, offline search offers a retry, and typing no longer redraws the queue and the Home header
- radios and mixes can be tuned with the chips above Up next (Familiar, Popular, Discover, Deep cuts and more), the current song keeps playing
- Cast: send the music to a Chromecast or Google TV from the button in the player bar. Play, pause, seek, skip and volume go to the TV, also from the volume hotkeys and the system media panel, and when a song ends Zenith sends the next one
- light theme, or let Zenith follow the system (Settings, Appearance), and eight accent colours
- start with the system, optionally straight into the tray (Settings)
- signed in, Home and the mood pages show your own mixes like in YouTube Music: Mixed for you, Recaps, Supermixes, Forgotten favorites
- Home shows the last feed right away on start, its shelves get More buttons and song lists, and it keeps loading as you scroll. Hide a shelf you don't want and bring it back in Settings, it stays hidden after a language switch. In a short window Home starts with Quick picks
- My library: collections, folders and tags kept on this computer. Songs you have on disk play from the file instead of the stream
- listening stats with a taste map, rising artists and Last.fm history import that rides out rate limits. Repeat one counts every play, songs heard from the tray are logged at the time they started, and the last song before quitting counts too
- albums, playlists and artists open at once when you come back to them or hover them first
- playlists open their page like in YouTube Music, play buttons start them at once, and a playlist without its own cover shows its first song's cover. Go to album works for every song
- artist pages: More opens the artist's videos, live performances and playlists
- covers shimmer while they load, the music note is only for covers that are really missing
- all settings can be saved to one file and brought back on another computer. Restoring merges collections and favorites, and an old backup no longer brings back duplicate Last.fm plays
- queue and volume memory, preload, crossfade and close to tray moved from plugins into Settings, every lyrics setting now lives in the lyrics window
- Settings: space under the player, so an auto-hiding taskbar doesn't pop up over the buttons
- playback: the Rust engine starts the next song and does the crossfade. A radio that continues after an album crossfades again instead of being stitched like the album, and it no longer serves the same song in five remixes
- downloads: a button in the downloads settings opens the folder, and m4a files get the title, artist, album and cover as well
- Windows: the taskbar preview shows the cover, and the Taskbar buttons plugin keeps working while the window sleeps in the background. A window fully covered by others stops drawing until you can see it again
- plugins: switching one off leaves nothing running behind it, changing the sleep timer length no longer starts it while the plugin is off, Discord catches up within a second, the phone remote shows lyrics and the sleep countdown right away, scrobbles without an artist or title are no longer resent after every song, and switching the listening room off while joining no longer leaves it connected. Plugin search finds Polish names typed without Polish letters
- Discover plugin: a Home row from outside the YouTube Music bubble
- songs play again with YouTube's newest player, and getting YouTube's playback token takes about a third of the memory. A broken audio file no longer closes the app, and database work no longer freezes the window
- lots of smaller fixes: the song menu works with Escape and arrow keys, the equalizer shows its 15 bands side by side, the mini player window fits the parts you turned on, lyrics open in narrow windows and the current line stands out, the share card keeps long titles to two lines, plus narrow windows, loading placeholders that match the finished page, rounded scrollbars and the lyrics overlay

## 4.7.0 (2026-11-23)

- a lot less memory: closed to the tray the window goes away after 30 s and only the small Rust engine keeps playing, about 15 MB. On Windows the same happens after 90 s minimized, the taskbar button stays and a click brings the window back where you left it
- with the window open Zenith takes about 100 MB less, the WebView no longer runs a separate GPU process
- scrobbling, Discord, the webhook, listening stats, SponsorBlock, the sleep timer and blocked artists keep working while the window is gone
- the next song starts about 150 ms after the last one ends, also without crossfade, and its lyrics are already there
- new plugins, all off by default: Skip AI music (a community list from Soul Over AI and Spotify AI Blocker), Block artists, Music video in place of the cover, Taskbar buttons under the preview (Windows) and zenith:// links
- lyrics: put the 11 sources in your own order, star the one you like most and switch off the rest. Auto shows the first lyrics right away and moves up to a better source when it answers. All sources fit in the panel now and the button next to the arrows opens their settings
- Settings: pick the audio output device. Unplug the headphones and it goes to the default, plug them back and it comes back
- downloads can carry the title, artist and cover inside the file (switch in the downloads settings)
- playlists, albums and Favorites open as a track list with Play and Shuffle. The sidebar keeps just navigation and playlists, Moods & genres sits at the end of the chips on Home
- Now Playing: the artist and album of the current song open with a click
- one song that fails no longer floods YouTube with requests until nothing plays at all. A rate limit stops the queue with a message instead of skipping through everything, and Settings has a playback log to paste into bug reports
- Discord checks that the status actually went through and tries again, the card shows a bigger cover and a pause badge
- phone remote: nobody gets in while the server is off, and phones drop when you change the PIN
- smaller fixes: the seek bar no longer jumps back after a seek, playback that got stuck starts again, no more sign-out flicker, tiles missing on Home or lost scrobbles, a half-loaded playlist can't be saved short, episode cards play in Explore
- less CPU while playing or paused, API answers come compressed and the first song starts sooner

## 4.6.1 (2026-11-17)

- Home: the play button on artist cards sits in the middle of the round photo, before the circle cut it off in the corner
- plugin names in the Plugins window are written in sentence case
- clearer wording in the Windows installer, the missing WebView2 message, the error screen and the phone remote

## 4.6.0 (2026-11-17)

- artist pages got a proper header with the photo and subscribers, Play all plays every song of the artist like a playlist, next to it Shuffle, Radio and Show all
- age-restricted songs play without signing in: Zenith finds the same song on YouTube Music (it usually has no age gate) or uses the embedded player. You can turn it off in Settings → Bypass age restriction
- signed in, age-restricted songs go through the YouTube Studio client too, like the browser extensions do
- one age-restricted song no longer made the next songs fail for 10 minutes, YouTube's age check was taken for a bot block
- songs with an ad in front of them play again, before they failed on the first try
- when a song really can't play, Zenith says why (age restriction, removed, not in your country) on the first try instead of after three
- Windows: the firewall question for the phone remote really shows the Windows admin prompt, in the installer and in the portable exe. It used to open behind the window or not at all
- Windows: the phone remote works on networks Windows marks as Public (school, hotel) if you allow it there, and Zenith spots the blocking rule Windows adds when its own popup is cancelled
- Linux: global hotkeys are off by default, media keys and the desktop media widget work through MPRIS, so KDE and GNOME no longer ask to allow shortcuts on start. Turn them on in Plugins for extra key combos
- Linux: seeking, volume, shuffle and repeat work from the desktop media widget, its progress bar moves
- AppImage: carries its own glibc, so it runs on Ubuntu 22.04, Debian 12 and Mint 21 again, and 4.5.0 AppImages update to it on their own
- AppImage: built with WebKitGTK 2.54 without the Ubuntu patch, so NVIDIA cards draw the interface on the GPU instead of the CPU
- deb on Debian and Ubuntu with NVIDIA: Zenith turns off the distro patch that forced the whole interface onto the CPU

## 4.5.0 (2026-11-16)

- the portable exe updates itself in place instead of installing the setup next to it. Portable 4.4.0 and older can't do that yet, so download this one by hand once
- the portable exe asks once if Windows Firewall may let the phone remote through, before only the installer asked
- Linux: global hotkeys work on Wayland through the desktop's shortcut portal (KDE Plasma 6, GNOME 48 and newer, deb and rpm), the desktop asks once to allow them
- Linux on KDE Wayland: the mini player and the lyrics overlay stay on top and out of the taskbar
- Linux on Wayland: Zenith shows its own icon in the taskbar and Alt+Tab, lyrics on a second screen open fullscreen on that screen
- Linux on NVIDIA: Explore no longer hangs with Fedora's WebKit 2.54. If WebKit crashes or stops responding, Zenith restarts on a safer renderer and picks the song up where it was
- Linux on NVIDIA: WebKit on the 580 driver loses a file handle every frame, Zenith raises the limit so it no longer dies after a minute
- Linux on laptops where the screen runs on the Intel or AMD chip: the fallback skips the renderer mode that could freeze there
- AppImage: Spotify, Last.fm and donate links open in your browser, Fedora's Firefox didn't start from inside the AppImage
- rpm on Fedora 45 and newer: rpm refuses unsigned packages there, so Zenith links the new release instead of an update that would fail. Fedora 44 and older still update in one click
- the rpm no longer requires Fedora package names, so it installs on openSUSE too
- Linux: the deb and rpm install a udev rule, so the DualSense works without root and without replugging
- macOS: the default app menu with Quit and Hide is back, the Dock icon brings the window back from the tray, media keys go through Now Playing without asking for accessibility access, the pad isn't taken away from other apps
- Windows: reinstalling cleans up the old uninstaller, uninstalling asks for admin once to really remove the phone remote firewall rules and leaves other accounts' installs alone
- fewer GPU layers on every screen, loading placeholders no longer repaint every frame
- the playback position is saved on its own instead of rewriting the whole queue every time
- Explore: the trending list keeps fitting the window after paging, and each tab opens at the top instead of where the last one was scrolled
- Tauri 2.12 and updated dependencies

## 4.4.0 (2026-11-16)

- Linux on NVIDIA: when the fast renderer can't start, the fallback keeps drawing on the graphics card and only copies the frame through RAM. The old fallback drew the whole interface on the CPU, which made Zenith crawl on 4K screens
- Linux: opening Zenith a second time while it runs no longer pins the next start to the slow renderer
- Linux: the karaoke fill moves on the graphics card instead of repainting the line 30 times a second
- remember volume really remembers it, it used to jump back to 80% on every start
- remember volume can start at a fixed level you pick instead of the last one
- remember queue can start playing right away, start paused, or do what it did when you closed it
- auto lyrics pick the version most sources agree on line by line, so a single late or romanized copy no longer wins
- LyricsPlus asks a second server when the first one has cached a miss, songwriter lines at the top of the lyrics are dropped
- lyrics glide to the next line again with Windows animations turned off
- downloads are saved as "artist - title [id].webm" instead of "id.audio"
- the main window opens bigger on big screens and fits a 1080p screen at 200%
- covers are sharp on high DPI screens, the blur behind dialogs is lighter
- Linux: no invisible tray icon on plain GNOME, closing quits when there is no tray to hide in, the tray icon is sharp
- Linux: global hotkeys show as unavailable on Wayland instead of pretending to work, the lyrics overlay stays clickable there
- Linux: the phone remote address can be selected and copied, the share card has no hard glow strip, one wheel notch on the volume moves 2%

## 4.3.0 (2026-11-16)

- the mini player can show the current lyric line with the karaoke fill, and you pick which buttons it has (idea from Grex_Vibra on reddit)
- closing to the tray drops the main window after 30 s while the Rust engine keeps playing, tray, hotkeys and the mini player keep working
- with the main window and the mini open Zenith takes around 260 MB instead of 500, in the tray with just the mini around 55 MB, and with nothing open 15 MB
- far fewer wakeups while a song plays: the audio thread, the lyrics view and the phone remote only work when something changes
- romanized lyrics for Japanese, Korean, Chinese and Cyrillic, worked out on your computer, and translated lyrics through Google Translate
- plain lyrics without timing scroll and get romanization and translation too
- SponsorBlock skips talking, skits and sponsor breaks in music videos
- albums play gapless down to the sample, pausing fades out instead of cutting off
- right-click a track to download it for offline
- plain lyrics show as soon as they arrive, long instrumental breaks get a ♪ line, lyrics for the wrong version of a song get rejected more often
- the karaoke fill follows playback speed, right-to-left lyrics show without it, duet lines sung together share one line
- auto-generated YouTube captions are no longer shown as lyrics
- phone remote: the PIN no longer gets in when the one-time QR link is on, wrong PIN lockouts get longer each time, the firewall rule covers private networks only
- the Google sign-in window only opens Google's own pages
- player bar, sidebar, menus and dialogs work from the keyboard and with a screen reader, toasts stay up longer and wait while you hover them
- clearing the queue can be undone
- Polish texts read better, and errors show up in Polish instead of English
- Spotify import stops on a rate limit instead of quietly matching nothing, adding to a playlist skips songs already in it
- startup no longer waits for proxy auto-detection
- Linux: on NVIDIA under Wayland Zenith sets the WebKitGTK workarounds itself and starts natively instead of not starting at all, the JavaScript JIT is back on and the 100 MB WebKit memory cap is gone, both slowed the interface down
- the pause icon's bars no longer melt into one, text fields use the app font
- lots of smaller fixes in the library cache, likes, the playlist manager, downloads and the mini player position

## 4.2.1 (2026-11-15)

- "Open Zenith" at the end of the installer actually opens Zenith now
- the Windows installer has a dark look that matches the app, with a dark title bar
- fewer steps: no license page and no Start menu folder page, installing a newer version just updates in place
- a running Zenith gets closed by the installer itself, no white popup asking first
- the firewall question for the phone remote is an option on the last page instead of a popup in the middle
- picking Uninstall on the "already installed" page closes the installer when it's done
- the Next button in the welcome tour sits in the middle until there's a Back button next to it

## 4.2.0 (2026-11-15)

- six more places to get lyrics from: LyricsPlus, Boidu (Apple Music timing), Unison, NetEase, QQ Music and Kugou
- the last four only get asked when the usual ones have no synced lyrics, credit lines get dropped
- songs download from YouTube in 10 MiB pieces, so long tracks and mixes don't get slowed down halfway
- loudness normalization starts from the level YouTube reports when there is one, so the first seconds are not too loud
- stream links survive a restart, the first song after opening the app starts faster
- ListenBrainz scrobbling next to Last.fm, paste your token in the plugin settings
- import a Spotify playlist into YouTube Music from the playlist manager
- CI checks Rust formatting and clippy

## 4.1.3 (2026-11-14)

- phone remote refuses to pair if Windows can't give it a random code, instead of making a weak one
- playlists without a cover get their letter tile drawn by the app, the name no longer goes to ui-avatars.com
- the system media panel only gets real cover links

## 4.1.2 (2026-11-14)

- the lyrics view uses way less CPU and GPU while a song plays, looks exactly the same
- new look for the Windows installers (setup.exe and msi) and the macOS dmg
- installer pages reworded in English and Polish

## 4.1.1 (2026-11-14)

- EQ no longer turns the whole song down, a limiter keeps it from clipping instead
- bass boost has its own slider and hits the bass you can actually hear, changes glide without clicks
- lyrics switch lines right on time instead of half a second late, line changes are one smooth slide
- second screen lyrics can hide the title and artist
- mini player progress bar takes its colours from the cover
- ambient glow tints the background with the cover again
- Discord shows "Listening to <song>", clickable title and artist, the playlist you play from and two buttons
- phone remote got bigger buttons and sliders, no zoom on tap, works around the notch, two columns on tablets
- share card button is clearly visible and tells you if copying worked
- the cover in the player no longer shows a resize cursor
- karaoke mode plugin is gone, it did nothing the lyrics don't already do

## 4.1.0 (2026-11-14)

- DualSense works over Bluetooth, not only on a cable
- the lightbar takes its colour from the cover, dims on pause and flashes on next, previous and play
- the pad reconnects by itself after you turn it off and on again
- Duck on Voice listens to the mic in Rust and has a live meter with the threshold on it,
  so you can see when it kicks in
- right click the cover in the player to copy a clean link, also from the current time
- share card copies to the clipboard again, scrolling on the cover no longer scrolls the page
- support link in Settings, About
- new update signing key, older builds have to grab 4.1.0 by hand once

## 4.0.1 (2026-11-13)

- audio plays from a Rust engine now (symphonia + cpal), EQ and loudness normalization went with it.
  HTML audio is still there as a fallback
- stream links are resolved in Rust, no more yt-dlp, Python or Deno downloads
- crossfade starts where the song really ends, so no silence after long fade outs
- Next at the end of the queue keeps going with the song's radio
- lyrics overlay fills like the in-app lyrics without turning on karaoke mode,
  second screen fill reaches the end of the line, mini player bar is smooth
- overlay, second screen and mini player windows are created when you open them and gone when you close them
- phone remote plugin (LAN only, QR pairing, optional PIN)
- 15-band EQ, offline downloads, rebindable global hotkeys, Last.fm, playlist folders
- Windows x86 builds and a Linux rpm
- fixed: random "YouTube blocked playback", school networks with their own root cert, Linux
  clipboard shortcuts crashing the app, AppImage stuck at 0:00, Musixmatch picking the wrong song,
  duration stuck at 0:00 after a track change, new playlists losing their name

## 4.0.0 (2026-10-30)

- first public version: Home, Explore, Search, Library, playlists, queue, crossfade, A-B loop,
  sleep timer, speed
- synced lyrics with karaoke fill, overlay, second screen lyrics, mini player
- playlist manager with export to CSV, JSON and Spotify
- optional Google sign-in, cookies stay on the device
- signed auto-update, cover cache, close to tray
