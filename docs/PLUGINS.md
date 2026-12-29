# ![Features and plugins](../assets/docs/plugins.webp)

Zenith has 40 optional features. Each one has its own switch in Settings (Ctrl+,), in the section listed
below, sometimes under _More_, and the search there finds them in every language of the app. Settings are kept in `zenith.db`; the set of
enabled features is the `zenith_plugins_enabled` key, options have keys of their own.

A feature that can't work on this system or without the built-in audio engine stays on the list, grayed out,
with the reason. _Restore defaults_ in each section resets its switches and options; accounts, folders,
blocked artists, addresses and keys stay. _Reset all settings_ in _About_ does it for everything at once. An update
keeps whatever you had.

## Optional features

### Account and services

| Name                                    | Id                       | On by default | What it does                                                                                                                                                                                        |
| --------------------------------------- | ------------------------ | ------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Last.fm scrobbler                       | `lastfm-scrobbler`       | no            | Scrobbles what you listen to to your Last.fm profile and shows "now playing" there.                                                                                                                 |
| ListenBrainz                            | `listenbrainz-scrobbler` | no            | Sends what you listen to to your ListenBrainz profile. The token is stored encrypted on this computer.                                                                                              |
| Discord presence                        | `discord-rpc`            | no            | Shows the currently playing track, artist, cover art and a live progress bar on your Discord profile.                                                                                               |
| Send listening history to YouTube Music | `ytm-history`            | no            | After half a song (4 min at most) adds the play to your YouTube Music history, like the official app. Signed in only; local files and offline plays are skipped and failed reports are not retried. |
| Webhook                                 | `webhook`                | no            | POST JSON to a URL on every track change. Works with Stream Deck, Home Assistant and n8n.                                                                                                           |

### Playback and sound

| Name                       | Id                       | On by default | What it does                                                                                                                                                                                                              |
| -------------------------- | ------------------------ | ------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Loudness normalization     | `loudness-normalization` | yes           | Evens out volume between songs. Pick the level: Quiet, Normal or Loud, which also brings quiet songs up.                                                                                                                  |
| Equalizer                  | `equalizer`              | no            | 15-band graphic equalizer with presets (Bass Boost, treble, vocal, rock, electronic...).                                                                                                                                  |
| Night mode                 | -                        | no            | Makes loud parts quieter and quiet parts louder, so you can listen at a low volume.                                                                                                                                       |
| Mono audio                 | -                        | no            | Plays both channels on both sides. A slider below it moves the sound to the left or right.                                                                                                                                |
| Voice ducking              | `duck-on-voice`          | no            | Lowers music volume when your microphone detects speech (Discord, calls).                                                                                                                                                 |
| Crossfade                  | `crossfade`              | no            | Blends the end of a song into the next one for 1 to 15 s, by how loud both really are, also on manual skips and with bit-perfect output. The blend style and the skip have settings below it. With it off, songs play gapless. |
| Gapless playback           | -                        | yes           | Album tracks always flow into each other with no fade or silence. With crossfade off, every song does.                                                                                                                    |
| Keep playing similar music | -                        | yes           | When the queue ends, songs from the radio of the last one follow.                                                                                                                                                         |
| Skip silence               | -                        | no            | Cuts quiet stretches longer than a third of a second, including at the start and end of a track.                                                                                                                          |
| Trim quiet endings         | -                        | no            | Moves on to the next track when the end fades into a long, very quiet tail (under -45 dB for at least 1.5 s).                                                                                                             |
| Preload next               | `preload-next`           | always        | Prefetches stream URLs for the next 1-3 tracks in the queue.                                                                                                                                                              |
| Remember player state      | `remember-session`       | always        | Brings back what you had when you closed Zenith, each part with its own switch: queue and position (plays right away or waits paused, your pick), shuffle, repeat, volume (or a start level you set), mute and time left. |
| Fade on pause              | `fade-on-pause`          | yes           | Fades the volume out on pause and back in on resume, each for as long as you set (up to 2 s).                                                                                                                             |
| Smooth volume              | `smooth-volume`          | yes           | Ramps volume changes smoothly instead of jumping instantly.                                                                                                                                                               |
| Pause when unfocused       | `auto-pause-blur`        | no            | Pauses playback when you switch to another app or minimize Zenith, after a wait if you want one, and can play again when you come back.                                                                                   |
| Keep the screen on         | -                        | no            | While music plays and the Zenith window is visible, the screen doesn't dim or go to sleep.                                                                                                                                |

### Lyrics

| Name                 | Id                     | On by default | What it does                                                                                                                                                                                  |
| -------------------- | ---------------------- | ------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Translated lyrics    | -                      | no            | Adds a translation into the app language under each line in another language. Lines go to Google Translate.                                                                                   |
| Romanized lyrics     | -                      | no            | Adds a Latin-letter line under lyrics in other scripts, from Japanese, Korean and Chinese to Cyrillic, Arabic, Hindi, Tamil and Greek, and fills it with the karaoke. Done on your computer; Japanese downloads a 17 MB dictionary once. |
| Light lyrics mode    | -                      | no            | Lyrics scroll and the current line gets highlighted, minus the karaoke animation. Easier on the CPU.                                                                                          |
| Furigana             | -                      | no            | Small kana above the kanji in Japanese lyrics, in the window, on the second screen and in the overlay. Uses the same 17 MB dictionary as the romanization.                                    |
| Smart lyrics search  | `smart-lyrics`         | yes           | Cleans track titles before lyrics lookup (drops Artist - prefix and feat. credits). Turn off if a match is wrong.                                                                             |
| Lyrics overlay       | `lyrics-overlay`       | no            | Always-on-top transparent overlay with synced lyrics and automatic font size.                                                                                                                 |
| Second screen lyrics | `second-screen-lyrics` | no            | Fullscreen lyrics on your second monitor with large, centered text.                                                                                                                           |

### Language and look

| Name              | Id               | On by default | What it does                                                                                                                                                                                                              |
| ----------------- | ---------------- | ------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Ambient glow      | `ambient-glow`   | no            | Tints the player backdrop with colors sampled from the current album art.                                                                                                                                                 |
| Animated covers   | `animated-cover` | no            | Plays a short silent loop from the music video in place of the cover, cut from its most replayed moment. Songs without a music video keep their cover, and nothing is fetched while the window is hidden.                 |
| Music video       | `music-video`    | no            | Plays the music video in place of the cover art. The Audio and Video buttons under the cover switch it for any song; a song without a picture is swapped for its music video.                                             |
| Visualizer        | `visualizer`     | no            | Bars that move with the music at the bottom of the player view and in full screen.                                                                                                                                        |
| Waveform seek bar | -                | no            | Shows the loudness of the whole track in the seek bar, so you can see where the drop or the quiet part is. Read from the file that is already playing.                                                                    |
| Thumbs down count | `dislike-count`  | no            | Under the title in Now playing, how many people liked and disliked the song on YouTube, as estimated by [Return YouTube Dislike](https://returnyoutubedislike.com). Sends the id of each song you open there.             |
| Similar artists   | `discover`       | no            | A home row with artists close to the ones you play most, found through Deezer's related artists and matched on YouTube Music. Sends only the names of your six most played artists; the answer is kept for 6 hours.       |
| Mini player       | `mini-player`    | no            | Compact always-on-top player: cover, draggable timeline, volume, like, previous, play/pause, next and optional synced lyrics with the karaoke fill. A bar or a square filled with the cover. Every control can be hidden. |
| Reduce motion     | -                | no            | Pages, menus, scrolling and lyrics change at once, without animation. The animation setting in Windows has no effect on Zenith.                                                                                           |

### Library and filters

| Name                   | Id                | On by default | What it does                                                                                                                                                                                                                                                                                                                                            |
| ---------------------- | ----------------- | ------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Skip disliked songs    | `skip-disliked`   | yes           | Disliking the song that's playing skips it right away, and songs you disliked (here or on your YouTube account) are skipped in every queue, also from the tray.                                                                                                                                                                                         |
| Hide explicit songs    | `hide-explicit`   | no            | Songs and albums YouTube Music marks with an E disappear from lists, search, the queue and radio.                                                                                                                                                                                                                                                       |
| Restricted Mode        | `restricted-mode` | no            | YouTube's own filter for mature content in search, lists and playback; hides explicit songs too.                                                                                                                                                                                                                                                        |
| Hide podcasts          | -                 | no            | Podcasts and episodes disappear from Home, search and the library. An episode opened from a link still plays.                                                                                                                                                                                                                                           |
| Block artists          | `block-artists`   | no            | Skips tracks by artists you block, also in radio and mixes. Whole words only, so blocking Prince leaves Princess Nokia alone.                                                                                                                                                                                                                           |
| SponsorBlock           | `sponsorblock`    | no            | Skips talking, skits and sponsor breaks in music videos as marked by SponsorBlock, seven kinds of parts you switch on their own. Seek back into a part and it plays it.                                                                                                                                                                                 |
| Skip AI music          | `skip-ai-music`   | no            | Skips tracks by artists that mainly publish AI-generated music. The list is [aimusic](https://ailist.flow-tube.org) (from [Soul Over AI](https://souloverai.com), CC BY 4.0, and [Spotify AI Blocker](https://github.com/CennoxX/spotify-ai-blocker), MIT), signed and checked once a day. It matches the artist channel, so a track without one plays. |
| Bypass age restriction | -                 | yes           | When YouTube asks you to confirm your age, Zenith plays another upload of the same song (usually its audio-only version) instead of skipping it. Nothing is sent to other services.                                                                                                                                                                     |
| Listening history      | `play-history`    | yes           | Saves what you play in a database on this computer. The recap, the For you shelves and a radio without repeats are made from it. One button clears it. A private session and safe mode pause it.                                                                                                                                                        |

### Devices and controls

| Name                    | Id                   | On by default | What it does                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| ----------------------- | -------------------- | ------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Keyboard shortcuts      | `keyboard-shortcuts` | always        | Ctrl+K opens a palette that finds music, actions, your lists and settings. Space = play/pause, Ctrl+←/→ or P/N = prev/next, Shift+←/→ = seek ±10s, Ctrl+Shift+←/→ = chapters, Ctrl+↑/↓ = volume, M = mute, L = like, Shift+L = dislike, S = shuffle, R = repeat, I = now playing, Q = queue, Alt+←/→ or the side mouse buttons = back/forward, / = search, Ctrl+F = find in the open list, Ctrl and + - 0 = interface size, ? = all shortcuts. Every one can be changed or turned off. Plain arrows scroll lists. |
| Global hotkeys          | `global-hotkeys`     | no            | Play/pause, next, previous, volume, like, dislike and song recognition from any app. Defaults Ctrl+Alt+Space and Ctrl+Alt+←/→, every combo can be changed. Media keys work through Media controls, so other players keep them too.                                                                                                                                                                                                                                                                                |
| Media controls          | `media-session`      | always        | OS Now Playing / lock-screen controls and media keys integration.                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| Taskbar buttons         | `taskbar-buttons`    | yes           | Previous, play/pause and next under the window preview on the taskbar. Windows only.                                                                                                                                                                                                                                                                                                                                                                                                                              |
| DualSense controller    | `dualsense-pad`      | no            | Control Zenith with a DualSense: touchpad swipe (next/prev/play) + face buttons. The LED follows the cover art while playing.                                                                                                                                                                                                                                                                                                                                                                                     |
| Phone remote            | `remote-control`     | no            | Control Zenith from your phone or any device on your network: volume, play/pause, skip, seek, queue, like and search in a browser.                                                                                                                                                                                                                                                                                                                                                                                |
| Listening room          | `listening-room`     | no            | Friends hear the same song at the same second over the internet; share the room code.                                                                                                                                                                                                                                                                                                                                                                                                                             |
| Cast from YouTube Music | `phone-cast`         | no            | Zenith shows up in YouTube Music on your phone, like a TV. You pick songs there and they play here.                                                                                                                                                                                                                                                                                                                                                                                                               |
| OpenRGB lights          | `openrgb`            | no            | Keyboard, fans and other lights pulse to the music in the color of the cover, through OpenRGB on this computer. The pulse and the brightness can be changed.                                                                                                                                                                                                                                                                                                                                                      |

### System and updates

| Name                      | Id             | On by default | What it does                                                                                                                                                                                                                                                                                                       |
| ------------------------- | -------------- | ------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| System tray               | `system-tray`  | yes           | Closing the window keeps Zenith playing in the tray (the first close asks once). The tray menu shows the track, play/pause, previous, next, Favorites, show and quit.                                                                                                                                              |
| Song notifications        | `track-notify` | no            | A system notification with the new song and its cover while Zenith is in the tray or minimized. Skipping through several songs shows only the last one. Windows and Linux.                                                                                                                                         |
| New release notifications | -              | no            | A system notification on the day an artist you follow (a subscription or a pinned artist) releases an album, EP or single. Zenith looks at their public pages twice a day without your account, also from the tray; several releases at once make one notification. Click it to open the album. Windows and Linux. |
| Window title              | `window-title` | yes           | Shows the current artist and track name in the window title, in a format you can change.                                                                                                                                                                                                                           |
| zenith:// links           | `zenith-links` | no            | `zenith://play?v=<id>` from the browser or other apps opens in Zenith; while something plays, it goes next in the queue. The handler is registered only while it is on. Windows and Linux.                                                                                                                         |

## Built into the player

No switch, because nothing happens until you use them.

| Name               | Where                                                     | What it does                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| ------------------ | --------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Downloads          | Right-click a cover or a song; the list is in the Library | Saves tracks to disk (local app data folder, `downloads/`; _Open downloads folder_ in the settings shows it) and plays them with no connection. Long mixes resume after a dropped connection. Play, delete or save copies to any folder as MP3 320 kb/s, FLAC, WAV or the original file, with title, artist and cover.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| A-B loop           | The sliders button in the player bar                      | Marks two points in a song and plays what's between them in a loop.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| Sleep timer        | The moon button in the player bar                         | Fades the music out and stops it after 5-120 minutes, or stops it after this track or when the queue ends, with the time left on the button and in the tray.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| Effects            | The sliders button in the player bar                      | Faster or slower with the pitch kept, the key up or down by 6 semitones with the tempo kept, reverb. Presets: Slowed, Nightcore, Sped up, Vaporwave, and sounds that go with any of them: 8D, Party next door, Old radio, Bass boosted.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| Karaoke            | The microphone button above the lyrics                    | Removes the vocals on this computer. Three qualities to pick from in Settings, Lyrics, Karaoke: Light ([UVR-MDX-NET Karaoke 2](https://github.com/Anjok07/ultimatevocalremovergui), leaves the backing vocals), Balanced (UVR-MDX-NET Voc FT) and Best ([Mel-Band RoFormer](https://huggingface.co/KimberleyJSN/melbandroformer) by Kimberley Jensen), all MIT, run by ONNX Runtime on the graphics card (Windows and Linux) or the processor. On a Radeon RX 6600 XT a minute of music takes 3, 4 and 14 seconds, on a Ryzen 5 3600 alone 19, 28 and 120. Everything downloads once with checked SHA-256: about 74, 88 or 486 MB. The current song and the next two in the queue are prepared ahead and stay in the cache up to a limit you set. The slider next to the button brings back as much of the voice as you want. Needs the built-in audio engine. |
| Share card         | Song menu of the song that's playing                      | Makes a 1080x1080 card with the cover, the title and your own text. Copy it, or save it as a PNG or a moving GIF.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| Link with the time | Right-click the cover in the player                       | Copies a YouTube Music link that starts at the current second.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |

## Phone remote

When enabled, `app/src/remote.rs` starts the server in `src-tauri/src/remote.rs`,
which binds `0.0.0.0:<port>` (default 8765, set in its options) and answers only peers with
a loopback, private (RFC 1918), CGNAT or link-local address.

| Route                                                                                            | What                                                                                                                                                              |
| ------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `GET /`                                                                                          | The remote page (`src-tauri/remote/index.html`, compiled into the binary)                                                                                         |
| `GET /api/nonce`                                                                                 | `{n, pair}`: a number to sign, good once, for a minute and only from the same address, and whether the phone has to be paired                                     |
| `GET /api/state?n=&h=&id=`                                                                       | Checks the signature: `204`, `401` when it's wrong, `429` for an address after 8 misses, 60 s doubling up to 64 min                                               |
| `GET /api/pair?n=&h=`                                                                            | Pairs a phone that signed the number with the code from the QR link. The code works once, and both sides work the phone's key out of it, so the key never travels |
| `GET /ws?n=&h=&id=`                                                                              | WebSocket, every message encrypted. Server → phone: `{"type":"state",...}` on every change, `{"type":"search","req",items}`. Phone → server: `{"cmd":...}`        |
| `GET /manifest.webmanifest`, `/icon.png`, `/icon-256.png`, `/icon-512.png`, `/icon-maskable.png` | Home-screen app (PWA) manifest and icons                                                                                                                          |

`h` is an HMAC-SHA256 of the number: `key:<n>` with the key of a paired phone, which also sends its `id`, `pin:<n>` with the PIN,
or `pair:<n>` with the code from the QR link. With the QR link on, or with no PIN set, only paired phones get in; with it off only
the PIN counts. `/api/` also wants the header `x-zenith-remote`, so another website can't call it.

Commands:
`toggle`, `play`, `pause`, `next`, `prev`, `like`, `mute`, `shuffle`, `loop`, `volume {value 0-1}`,
`seek {value s}`, `jump {index, id}`, `sleep {minutes 0-600}`, `search {query, req}`, `playTrack|playNextTrack|addTrack {track}`.

State is pushed only when something visible changes (track, play/pause, seek,
volume, mute, like, shuffle, queue, duration); progress is a timestamped anchor the page
interpolates, so a connected but idle phone costs nothing. Turning the remote off stops the server
and closes every socket. Settings (port, PIN, pair mode) are the keys `zenith_remote_port`,
`zenith_remote_pin` and `zenith_remote_pair`. The keys of paired phones are stored in
`remote_devices.json` in the app data folder (max 32, one unused for 90 days is dropped; _Forget all_ clears it). Synced
lyrics are pushed once per track as `{"type":"lyrics",synced:[{t,x}],plain}`. The server announces
`zenith.local` / `_http._tcp` "Zenith Remote" over mDNS (`ZENITH_REMOTE_MDNS=0` disables it).

Tests: `cargo test --lib remote` (routes, PIN, pairing, manifest) and `pnpm e2e` (Playwright on a
phone viewport against the real server: PIN gate, controls, hold-to-scrub, sleep sheet, lyrics).

## Equalizer and loudness normalization

- All platforms play through the Rust engine (`src-tauri/src/native_audio`): peaking biquads
  (Q 1.4) in `dsp.rs` with a preamp that keeps boosted bands from clipping.
- Headphone correction: a parametric EQ (peak, low and high shelf, up to 20 filters plus a preamp)
  runs before the sliders. Profiles come from the AutoEq index on GitHub, fetched only when you
  search, or from an EqualizerAPO `ParametricEQ.txt` you load. It's off together with the
  equalizer and needs the Rust engine.
- Normalization starts from the `loudnessDb` YouTube sends with the stream, then measures the
  first ~12 s of each track (RMS, gated below -50 dB), 1 dB per step. Quiet aims at -21 dBFS, Normal at
  -16 and both only turn songs down. Loud aims at -12 and also brings songs up, by 9 dB at most.
- Night mode is a 2.5:1 compressor above -32 dBFS with the gain given back, so music at the usual -16 dBFS
  stays where it was. It sits after the equalizer, then mono and balance, then the limiter.

## Last.fm Scrobbler

Bring your own API account (<https://www.last.fm/api/account/create>; Last.fm gives new keys only to Pro
subscribers, so without one use Libre.fm or ListenBrainz). The key, shared secret
and session key are stored encrypted (`lastfm.bin` in the app data folder: DPAPI on Windows, AES-256-GCM with a
key from the Keychain or the Secret Service elsewhere, a plain 0600 file on Linux without one) and every request is signed in `src-tauri/src/lastfm.rs`. Scrobble rule: track longer than 30 s, listened (real playback, not seeks) for half its
length or 4 minutes. Failed scrobbles wait in the `zenith.lastfm.queue` key (max 50).

## Your own plugins

You can add a plugin without building Zenith: a folder with `manifest.json` and one `.js` file,
added with **Settings → System and updates → Your plugins → Add from folder** (Windows, macOS and Linux with the
built-in audio engine). Zenith copies those two files, and the plugin stays off until you turn it on,
so you see its permissions first. It keeps running when the window is closed to the tray.

```json
{
  "id": "skip-intros",
  "name": "Skip intros",
  "version": "1.0.0",
  "author": "you",
  "description": "Jumps 10 seconds into every song.",
  "permissions": ["player"],
  "main": "main.js",
  "apiVersion": 1,
  "minZenith": "5.0.0"
}
```

```js
zenith.on('track', (track) => {
  zenith.log('now playing', track.title);
  zenith.player.seek(10);
});
```

- `id`: 1-40 characters, `a-z`, `0-9` and `-`. Installing the same id again replaces the plugin.
- `name` up to 60 characters, `version` up to 20, `author` up to 60, `description` up to 300. `main` is a `.js`
  file next to `manifest.json`, up to 60 characters of `A-Z`, `a-z`, `0-9`, `-`, `_` and `.`, not starting with
  a dot. Windows device names (`con`, `nul`, `com1`...) don't work as `id` or `main`.
- `permissions`: `player` adds `zenith.player` (`play`, `pause`, `toggle`, `next`, `previous`,
  `seek(seconds)`, `setVolume(0..1)`, `toggleMute`); `storage` adds `zenith.storage.get(key)` and
  `set(key, value)`, up to 64 KB of JSON per plugin.
- `settings`: up to 12 choices shown under your plugin, for example
  `[{ "key": "shortest", "name": "Shortest song in seconds", "options": [30, 60, 90], "default": 60 }]`. Without
  `options` it's a switch and `default` is `true` or `false`. The script reads `zenith.settings.shortest`; a change
  starts it again. Needs `"apiVersion": 2`.
- `apiVersion` is the version of `zenith.*` you wrote for, now 2; older ones keep working. `minZenith` is the
  oldest Zenith it runs on. Zenith refuses a plugin made for a newer one. Both may be left out.
- [`zenith-plugin.d.ts`](zenith-plugin.d.ts) has the types, so your editor can complete and check them.
- Events for `zenith.on`: `track` (`id`, `title`, `artist`, `album`, `cover`), `state`
  (`playing`, `position`, `duration`) and `tick` (`position`, `duration`, once a second while playing).
- `zenith.log(...)` writes to the app log (Settings → System and updates → Logs), at most 30 lines a minute.

The script runs in QuickJS with no file, network or window access. Everyday JavaScript is there (`JSON`,
`Math`, `Date`, `RegExp`, `Map`, `Set`, `Promise` and `async` functions); `Proxy`, typed arrays, `WeakRef` and
`performance` are not. `manifest.json` may be up to 16 KB and the script up to 512 KB. Each plugin gets 16 MB
of memory, a 256 KB stack, 1 s to load and 100 ms per event; after three overruns it is stopped until you turn
it on again.

Every plugin has its own process, and the system holds it back too, in case someone breaks out of QuickJS. On
Windows it is an AppContainer, on Linux a seccomp filter: no files, no network, no new processes and no DPAPI.
On macOS it runs in the system sandbox. When the system can't do that, plugins don't start.
Player commands are limited to 10 a second.

### The plugin store

Plugins under [`store/`](../store) can be installed with one click in **Settings → System and updates → Plugin store**. I don't merge pull
requests, so to suggest yours open an issue with a link to its folder. I read every plugin before it goes in: it has to do
what the description says, ask for no more permissions than it needs, and stay readable (no minified code).
`pnpm test store` checks the manifests. Then `.github/workflows/plugin-store.yml` signs the list with the release key, and
Zenith refuses a list without that signature.

Themes live in [`store/themes.json`](../store/themes.json): a name, a skin (`coral`, `fjord`, `pixel`,
`contrast`, `mono`, `gazette`, `brut`, `glass`, `hifi`, `mochi`, `blueprint` or empty for the default one), `light` and two colors as lowercase `#rrggbb`. An
optional third one, `tint`, colors the panels. They show up in **Settings → Language and look → Colors**.

## Adding a built-in feature

1. Add a line to `app/src/plugins-table.txt`, with tabs between: id, name, one sentence about what it does, `true` or
   `false` for on by default, `true` when it has no switch, and the systems where it can run.
2. Put it in one category in `app/src/settings.rs` (`plug`), with the keys it stores besides the switch, so _Restore
   defaults_ knows them. Its options go to `app/src/plugin_opts.rs`.
3. Ask `settings::plugin_on(id)` where the feature works. Anything that has to run without a window goes to
   `src-tauri/src/native_audio/plugins.rs`, which sees every song, pause and second.
4. Add `pluginName_<id>` and `pluginDesc_<id>` to every file in `src/i18n/locales`, a row to this page, and a row to
   [PRIVACY.md](../PRIVACY.md) when it talks to anything new.
5. Keep it cheap: what runs once a second runs all day. A feature must not download media or send data anywhere
   unless that is its stated purpose.

### When the window is closed

The engine owns the queue, so closing to the tray only drops the window with its covers and textures. Everything that
follows the music keeps working there: media keys, global hotkeys, crossfade, Discord, Last.fm, ListenBrainz, YouTube
Music history, the webhook, listening history, SponsorBlock, the sleep timer, Block artists, Skip AI music, the phone
remote, casting and the listening room.
