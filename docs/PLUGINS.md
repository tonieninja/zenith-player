# Features and plugins

Zenith has 52 optional features. Each one has its own switch in Settings (Ctrl+,), in the category listed
below, and the search there finds them in all seven languages of the app. The set of enabled features is stored
in the `localStorage` key `zenith_plugins_enabled`, options without an id have keys of their own.

A feature that can't work on this system or without the built-in audio engine stays on the list, greyed out,
with the reason. _Restore defaults_ in each category resets its switches and options; accounts, folders,
blocked artists, addresses and keys stay. An update keeps whatever you had.

## Optional features

### Account and services

| Name                                    | Id                       | On by default | What it does                                                                                                                                                                                                                                                                                                                                     |
| --------------------------------------- | ------------------------ | ------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Send listening history to YouTube Music | `ytm-history`            | no            | After half a song (4 min at most) reports the play to YouTube Music the way the official app does (`playbackTracking.videostatsPlaybackUrl` from `/player` with `ver=2`, `c=WEB_REMIX` and a random `cpn`), so it shows up in the account history. Signed in only; local files and offline plays are skipped and failed reports are not retried. |
| Last.fm scrobbler                       | `lastfm-scrobbler`       | no            | Scrobbles what you listen to to your Last.fm profile and shows "now playing" there.                                                                                                                                                                                                                                                              |
| ListenBrainz                            | `listenbrainz-scrobbler` | no            | Sends what you listen to to your ListenBrainz profile. The token is stored encrypted on this computer.                                                                                                                                                                                                                                           |
| Discord presence                        | `discord-rpc`            | no            | Shows the currently playing track, artist, cover art and a live progress bar on your Discord profile.                                                                                                                                                                                                                                            |

### Playback

| Name                       | Id                 | On by default | What it does                                                                                                                                                                                                              |
| -------------------------- | ------------------ | ------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Remember player state      | `remember-session` | always        | Brings back what you had when you closed Zenith, each part with its own switch: queue and position (plays right away or waits paused, your pick), shuffle, repeat, volume (or a start level you set), mute and time left. |
| Keep playing similar music | -                  | yes           | When the queue ends, songs from the radio of the last one follow.                                                                                                                                                         |
| Crossfade                  | `crossfade`        | no            | Equal-power blends between tracks near the end and on manual skips (2 to 12 s). With it off, songs play gapless.                                                                                                          |
| Gapless playback           | -                  | yes           | Album tracks always flow into each other with no fade or silence. With crossfade off, every song does.                                                                                                                    |
| Skip silence               | -                  | no            | Cuts quiet stretches longer than a third of a second, including at the start and end of a track.                                                                                                                          |
| Trim quiet endings         | -                  | no            | Moves on to the next track when the end fades into a long, very quiet tail (under -45 dB for at least 1.5 s).                                                                                                             |
| Fade on pause              | `fade-on-pause`    | no            | Fades the volume out on pause and back in on resume.                                                                                                                                                                      |
| Smooth volume              | `smooth-volume`    | no            | Ramps volume changes smoothly instead of jumping instantly.                                                                                                                                                               |
| Pause when unfocused       | `auto-pause-blur`  | no            | Pauses playback when you switch to another app or minimize Zenith.                                                                                                                                                        |
| Keep the screen on         | -                  | no            | While music plays and the Zenith window is visible, the screen doesn't dim or go to sleep.                                                                                                                                |

### Sound

| Name                   | Id                       | On by default | What it does                                                                                             |
| ---------------------- | ------------------------ | ------------- | -------------------------------------------------------------------------------------------------------- |
| Loudness normalization | `loudness-normalization` | yes           | Evens out volume between songs. Pick the level: Quiet, Normal or Loud, which also brings quiet songs up. |
| Night mode             | -                        | no            | Makes loud parts quieter and quiet parts louder, so you can listen at a low volume.                      |
| Mono audio             | -                        | no            | Plays both channels on both sides. A slider below it moves the sound to the left or right.               |
| Equalizer              | `equalizer`              | no            | 15-band graphic equalizer with presets (Bass Boost, treble, vocal, rock, electronic...).                 |

### Filters and blocking

| Name                   | Id                | On by default | What it does                                                                                                                                                                                                                                                                                                                                            |
| ---------------------- | ----------------- | ------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Skip disliked songs    | `skip-disliked`   | yes           | Disliking the song that's playing skips it right away, and songs you disliked (here or on your YouTube account) are skipped in every queue, also from the tray.                                                                                                                                                                                         |
| Hide explicit songs    | `hide-explicit`   | no            | Songs and albums YouTube Music marks with an E disappear from lists, search, the queue and radio.                                                                                                                                                                                                                                                       |
| Restricted Mode        | `restricted-mode` | no            | YouTube's own filter for mature content in search, lists and playback; hides explicit songs too.                                                                                                                                                                                                                                                        |
| Block artists          | `block-artists`   | no            | Skips tracks by artists you block, also in radio and mixes. Whole words only, so blocking Prince leaves Princess Nokia alone.                                                                                                                                                                                                                           |
| Skip AI music          | `skip-ai-music`   | no            | Skips tracks by artists that mainly publish AI-generated music. The list is [aimusic](https://ailist.flow-tube.org) (from [Soul Over AI](https://souloverai.com), CC BY 4.0, and [Spotify AI Blocker](https://github.com/CennoxX/spotify-ai-blocker), MIT), signed and checked once a day. It matches the artist channel, so a track without one plays. |
| SponsorBlock           | `sponsorblock`    | no            | Skips talking, skits and sponsor breaks in music videos as marked by SponsorBlock. Seek back into a part and it plays it.                                                                                                                                                                                                                               |
| Bypass age restriction | -                 | yes           | When YouTube asks you to confirm your age, Zenith plays another upload of the same song (usually its audio-only version) instead of skipping it. Nothing is sent to other services.                                                                                                                                                                     |

### Lyrics

| Name                 | Id                     | On by default | What it does                                                                                                                                                                                  |
| -------------------- | ---------------------- | ------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Smart lyrics search  | `smart-lyrics`         | yes           | Cleans track titles before lyrics lookup (drops Artist - prefix and feat. credits). Turn off if a match is wrong.                                                                             |
| Translated lyrics    | -                      | no            | Adds a translation into the app language under each line in another language. Lines go to Google Translate.                                                                                   |
| Romanized lyrics     | -                      | no            | Adds a Latin-letter line under Japanese, Korean, Chinese, Cyrillic and Arabic-script lyrics and fills it with the karaoke. Done on your computer; Japanese downloads a 17 MB dictionary once. |
| Furigana             | -                      | no            | Small kana above the kanji in Japanese lyrics, in the window, on the second screen and in the overlay. Uses the same 17 MB dictionary as the romanization.                                    |
| Light lyrics mode    | -                      | no            | Lyrics scroll and the current line gets highlighted, minus the karaoke animation. Easier on the CPU.                                                                                          |
| Lyrics overlay       | `lyrics-overlay`       | no            | Always-on-top transparent overlay with synced lyrics and automatic font size.                                                                                                                 |
| Second screen lyrics | `second-screen-lyrics` | no            | Fullscreen lyrics on your second monitor with large, centered text.                                                                                                                           |

### Language and look

| Name              | Id               | On by default | What it does                                                                                                                                                                                                                                  |
| ----------------- | ---------------- | ------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Similar artists   | `discover`       | no            | A home row with artists close to the ones you play most, found through Deezer's related artists and matched on YouTube Music. Sends only the names of your six most played artists; the answer is kept for 6 hours.                           |
| Ambient glow      | `ambient-glow`   | no            | Tints the player backdrop with colors sampled from the current album art.                                                                                                                                                                     |
| Animated covers   | `animated-cover` | no            | Plays a short silent loop from the music video in place of the cover, cut from its most replayed moment. Songs without a music video keep their cover; nothing is fetched while the window is hidden or when the system asks for less motion. |
| Music video       | `music-video`    | no            | Plays the music video in place of the cover art, up to 1440p in full screen. The Audio and Video buttons under the cover switch it for any song; a song without a picture is swapped for its music video.                                     |
| Visualizer        | `visualizer`     | no            | Bars that move with the music at the bottom of the player view and in full screen.                                                                                                                                                            |
| Thumbs down count | `dislike-count`  | no            | Under the title in Now playing, how many people liked and disliked the song on YouTube, as estimated by [Return YouTube Dislike](https://returnyoutubedislike.com). Sends the id of each song you open there.                                 |
| Waveform seek bar | -                | no            | Shows the loudness of the whole track in the seek bar, so you can see where the drop or the quiet part is. Read from the file that is already playing.                                                                                        |
| Mini player       | `mini-player`    | no            | Compact always-on-top player: cover, draggable timeline, volume, like, previous, play/pause, next and optional synced lyrics with the karaoke fill. A bar or a square filled with the cover. Every control can be hidden.                     |

### Library and files

| Name              | Id             | On by default | What it does                                                                                                                                                                                     |
| ----------------- | -------------- | ------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Listening history | `play-history` | yes           | Saves what you play in a database on this computer. The recap, the For you shelves and a radio without repeats are made from it. One button clears it. A private session and safe mode pause it. |

### Shortcuts

| Name               | Id                   | On by default  | What it does                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| ------------------ | -------------------- | -------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Keyboard shortcuts | `keyboard-shortcuts` | always         | Ctrl+K opens a palette that finds music, actions, your lists and settings. Space = play/pause, Ctrl+←/→ or P/N = prev/next, Shift+←/→ = seek ±10s, Ctrl+Shift+←/→ = chapters, Ctrl+↑/↓ = volume, M = mute, L = like, Shift+L = dislike, S = shuffle, R = repeat, I = now playing, Q = queue, Alt+←/→ or the side mouse buttons = back/forward, / = search, Ctrl+F = find in the open list, Ctrl and + - 0 = interface size, ? = all shortcuts. Every one can be changed or turned off. Plain arrows scroll lists. |
| Global hotkeys     | `global-hotkeys`     | yes, not Linux | Play/pause, next, previous, volume, like and dislike from any app. Defaults Ctrl+Alt+Space and Ctrl+Alt+←/→, every combo can be changed. Media keys work through Media session, so other players keep them too.                                                                                                                                                                                                                                                                                                   |
| Media controls     | `media-session`      | always         | OS Now Playing / lock-screen controls and media keys integration.                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| Taskbar buttons    | `taskbar-buttons`    | yes            | Previous, play/pause and next under the window preview on the taskbar. Windows only.                                                                                                                                                                                                                                                                                                                                                                                                                              |

### Phone and devices

| Name         | Id               | On by default | What it does                                                                                                                       |
| ------------ | ---------------- | ------------- | ---------------------------------------------------------------------------------------------------------------------------------- |
| Phone remote | `remote-control` | no            | Control Zenith from your phone or any device on your network: volume, play/pause, skip, seek, queue, like and search in a browser. |

### System and updates

| Name                      | Id             | On by default | What it does                                                                                                                                                                                                                                                                                                       |
| ------------------------- | -------------- | ------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| System tray               | `system-tray`  | yes           | Closing the window keeps Zenith playing in the tray (the first close asks once). The tray menu shows the track, play/pause, previous, next, Favorites, show and quit.                                                                                                                                              |
| Song notifications        | `track-notify` | no            | A system notification with the new song and its cover while Zenith is in the tray or minimized. Skipping through several songs shows only the last one. Windows and Linux.                                                                                                                                         |
| New release notifications | -              | no            | A system notification on the day an artist you follow (a subscription or a pinned artist) releases an album, EP or single. Zenith looks at their public pages twice a day without your account, also from the tray; several releases at once make one notification. Click it to open the album. Windows and Linux. |
| Window title              | `window-title` | yes           | Updates the window title to show the current artist and track name.                                                                                                                                                                                                                                                |
| zenith:// links           | `zenith-links` | no            | `zenith://play?v=<id>` from the browser or other apps opens in Zenith; while something plays, it goes next in the queue. The handler is registered only while it is on. Windows and Linux.                                                                                                                         |

### Advanced

| Name         | Id             | On by default | What it does                                                                              |
| ------------ | -------------- | ------------- | ----------------------------------------------------------------------------------------- |
| Webhook      | `webhook`      | no            | POST JSON to a URL on every track change. Works with Stream Deck, Home Assistant and n8n. |
| Preload next | `preload-next` | always        | Prefetches stream URLs for the next 1-3 tracks in the queue.                              |

### Plugins

| Name                 | Id               | On by default | What it does                                                                                                                  |
| -------------------- | ---------------- | ------------- | ----------------------------------------------------------------------------------------------------------------------------- |
| Voice ducking        | `duck-on-voice`  | no            | Lowers music volume when your microphone detects speech (Discord, calls).                                                     |
| DualSense controller | `dualsense-pad`  | no            | Control Zenith with a DualSense: touchpad swipe (next/prev/play) + face buttons. The LED follows the cover art while playing. |
| Listening room       | `listening-room` | no            | Friends hear the same song at the same second over the internet; share the room code.                                         |

## Built into the player

No switch, because nothing happens until you use them.

| Name                 | Where                                                                     | What it does                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| -------------------- | ------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Downloads            | Right-click a cover or a song; the list is in Settings, Library and files | Saves tracks to disk (local app data folder, `downloads/`; _Open downloads folder_ in the settings shows it) and plays them with no connection. Long mixes resume after a dropped connection. Play, delete or save copies to any folder as MP3 320 kb/s, FLAC, WAV or the original file, with title, artist and cover.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| Sleep timer          | The moon button in the player bar                                         | Stops the music after 15-90 minutes, after this track or when the queue ends, with the time left on the button and in the tray.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| Effects and A-B loop | The sliders button in the player bar                                      | Faster or slower with the pitch kept, the key up or down by 6 semitones with the tempo kept, reverb, Slowed and Nightcore presets, and a loop between two points of a song.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| Karaoke              | The microphone button above the lyrics                                    | Removes the vocals on this computer. Three qualities to pick from in the plugin's settings: Light ([UVR-MDX-NET Karaoke 2](https://github.com/Anjok07/ultimatevocalremovergui), leaves the backing vocals), Balanced (UVR-MDX-NET Voc FT) and Best ([Mel-Band RoFormer](https://huggingface.co/KimberleyJSN/melbandroformer) by Kimberley Jensen), all MIT, run by ONNX Runtime on the graphics card (Windows and Linux) or the processor. On a Radeon RX 6600 XT a minute of music takes 3, 4 and 14 seconds, on a Ryzen 5 3600 alone 19, 28 and 120. Everything downloads once with checked SHA-256: about 74, 88 or 486 MB. The current song and the next two in the queue are prepared ahead and stay in the cache up to a limit you set. The slider next to the button brings back as much of the voice as you want. Needs the built-in audio engine. |
| Share card           | Song menu of the song that's playing                                      | Makes a 1080x1080 card with the cover, the title and your own text. Copy it, or save it as a PNG or a moving GIF.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| Link with the time   | Right-click the cover in the player                                       | Copies a YouTube Music link that starts at the current second.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |

## Phone remote

When enabled, `src/plugins/remoteControl.ts` calls `remote_start` (Rust, `src-tauri/src/remote.rs`),
which binds `0.0.0.0:<port>` (default 8765, set in its options) and answers only peers with
a loopback, private (RFC 1918), CGNAT or link-local address.

| Route                                                         | What                                                                                                                              |
| ------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------- |
| `GET /`                                                       | The remote page (`src-tauri/remote/index.html`, compiled into the binary)                                                         |
| `GET /api/state?pin=`                                         | Last state snapshot as JSON (`401` wrong PIN, `429` per address after 8 misses, 60 s doubling up to 64 min)                       |
| `GET /api/pair?t=`                                            | One-time link mode: trades the single-use QR token for a per-device key (`{key}`), then rotates the token                         |
| `GET /manifest.webmanifest`, `/icon-256.png`, `/icon-512.png` | Home-screen app (PWA) manifest and icons                                                                                          |
| `GET /ws?pin=`                                                | WebSocket. Server → phone: `{"type":"state",...}` on every change, `{"type":"search","req",items}`. Phone → server: `{"cmd":...}` |

Commands (validated and clamped in Rust, then emitted to the main window as `zenith-remote-cmd`):
`toggle`, `play`, `pause`, `next`, `prev`, `like`, `mute`, `shuffle`, `loop`, `volume {value 0-1}`,
`seek {value s}`, `jump {index, id}`, `sleep {minutes 0-600}`, `search {query, req}`, `playTrack|playNextTrack|addTrack {track}`.

State is pushed by `App.tsx` only when something visible changes (track, play/pause, seek,
volume, mute, like, shuffle, queue, duration); progress is a timestamped anchor the page
interpolates, so a connected but idle phone costs nothing. Turning the remote off stops the server
and closes every socket. Settings (port, PIN, pair mode) live in `localStorage` (`zenith_remote_port`,
`zenith_remote_pin`, `zenith_remote_pair`). Every request authenticates with `?key=` (paired device); with pair mode off also with
`?pin=`, or with nothing when there is no PIN. Paired device keys are stored in
`remote_devices.json` in the app data folder (max 32; _Forget all devices_ clears it). Synced
lyrics are pushed once per track as `{"type":"lyrics",synced:[{t,x}],plain}`. The server announces
`zenith.local` / `_http._tcp` "Zenith Remote" over mDNS (`ZENITH_REMOTE_MDNS=0` disables it).

Tests: `cargo test --lib remote` (routes, PIN, pairing, manifest) and `pnpm e2e` (Playwright on a
phone viewport against the real server: PIN gate, controls, hold-to-scrub, sleep sheet, lyrics).

## Equalizer and loudness normalization

- All platforms play through the Rust engine (`src-tauri/src/native_audio`): peaking biquads
  (Q 1.4) in `dsp.rs` with a preamp that keeps boosted bands from clipping.
- `src/audio/webFx.ts` is only used when the Rust engine can't open an output device, and in the
  browser build used by the e2e tests.
- Headphone correction: a parametric EQ (peak, low and high shelf, up to 20 filters plus a preamp)
  runs before the sliders. Profiles come from the AutoEq index on GitHub, fetched only when you
  search, or from an EqualizerAPO `ParametricEQ.txt` you load. It's off together with the
  equalizer and needs the Rust engine.
- Normalization starts from the `loudnessDb` YouTube sends with the stream, then measures the
  first ~12 s of each track (RMS, gated below -50 dB), 1 dB per step. Quiet aims at -21 dBFS, Normal at
  -16 and both only turn songs down. Loud aims at -12 and also brings songs up, by 9 dB at most.
- Night mode is a 2.5:1 compressor above -32 dBFS with the gain given back, so music at the usual -16 dBFS
  stays where it was. It sits after the equalizer, then mono and balance, then the limiter.
- In the web fallback the element volume is divided out of the measurement, Chromium applies
  `audio.volume` before the Web Audio graph.

## Last.fm Scrobbler

Bring your own API account (<https://www.last.fm/api/account/create>; Last.fm gives new keys only to Pro
subscribers, so without one use Libre.fm or ListenBrainz). The key, shared secret
and session key are stored encrypted (`lastfm.bin` in the app data folder: DPAPI on Windows, AES-256-GCM with a
key from the Keychain or the Secret Service elsewhere, a plain 0600 file on Linux without one) and every request is signed in Rust (`src-tauri/src/lastfm.rs`); the web view never
sees them. Scrobble rule: track longer than 30 s, listened (real playback, not seeks) for half its
length or 4 minutes. Failed scrobbles wait in `localStorage` `zenith.lastfm.queue` (max 50).

## Your own plugins

You can add a plugin without building Zenith: a folder with `manifest.json` and one `.js` file,
added with **Plugins → Your plugins → Add from folder** (Windows, macOS and Linux with the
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
  "main": "main.js"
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
- Events for `zenith.on`: `track` (`id`, `title`, `artist`, `album`, `cover`), `state`
  (`playing`, `position`, `duration`) and `tick` (`position`, `duration`, once a second while playing).
- `zenith.log(...)` writes to the app log (Settings → Advanced → Logs), at most 30 lines a minute.

The script runs in QuickJS with no file, network or window access. Everyday JavaScript is there (`JSON`,
`Math`, `Date`, `RegExp`, `Map`, `Set`, `Promise` and `async` functions); `Proxy`, typed arrays, `WeakRef` and
`performance` are not. `manifest.json` may be up to 16 KB and the script up to 512 KB. Each plugin gets 16 MB
of memory, a 256 KB stack, 1 s to load and 100 ms per event; after three overruns it is stopped until you turn
it on again.

Every plugin has its own process, and the system holds it back too, in case someone breaks out of QuickJS. On
Windows it is an AppContainer, on Linux a seccomp filter: no files, no network, no new processes and no DPAPI.
When the system can't do that, plugins don't start. On macOS it is a separate process without those limits for now.
Player commands are limited to 10 a second.

## Adding a built-in feature

1. Create `src/plugins/myPlugin.ts` exporting an object that implements `ZenithPlugin`
   (`src/plugins/types.ts`):

```ts
import type { ZenithPlugin } from './types';

export const myPlugin: ZenithPlugin = {
  id: 'my-plugin',
  name: 'My Plugin',
  description: 'One sentence about what it does.',
  defaultEnabled: false,
  // always: true, // part of the player, no switch
  // extra: 'control', // sound | control | integrations: listed under Plugins instead of a settings category
  // platforms: ['windows'], // systems where it can run; elsewhere it is greyed out with the reason
  onTrackChange(info, previousId) {
    /* fires on track id change */
  },
  onPlayStateChange(isPlaying) {},
  onSeek(position) {},
  onNowPlaying(info) {
    /* progress ticks */
  },
  onAppFocus(focused) {},
  onEnable() {},
  onDisable() {
    /* undo everything onEnable did */
  },
};
```

2. Register it in `src/plugins/index.ts` (`ALL_PLUGINS`, alphabetical).
3. Put it in one category in `src/components/settings/registry.ts`, with the texts of its options (search reads
   them) and a `reset` for anything it stores besides the switch.
4. Add `pluginName_<id>` and `pluginDesc_<id>` to every file in `src/i18n/locales`.
5. Optional options UI: a component in `PLUGIN_OPTIONS` (`src/components/settings/PluginOptions.tsx`).
6. Keep hooks cheap: `onNowPlaying` runs on every progress tick. Plugins must not
   download media or send data anywhere unless that is their stated purpose.

### When the window is gone

On Windows and Linux, closing to the tray (after 30 s on Windows, 3 s on Linux), or keeping Zenith minimized
for 90 seconds on Windows, puts the window away and the Rust engine plays the queue on its own. On Windows the
WebView sleeps for the first ten minutes, so the window comes back at once, and then goes like on Linux. macOS
keeps the WebView. These features keep working there: media session,
global hotkeys, crossfade, Discord, Last.fm, ListenBrainz, YouTube Music history, the webhook, listening history,
SponsorBlock, the sleep timer, Block artists, Skip AI music, the phone remote (playback, volume, seek,
jumping in the queue, adding songs, search and lyrics) and hosting a listening room. Two songs before
the queue runs out, the engine adds more from the current song's radio, like the window does. While
casting, the engine loads the next song on the TV and sends play, pause, seek and volume there. A like, shuffle,
"play now" or the sleep timer from the phone brings the window back hidden, and it goes away again
when it's done. Only a pad that isn't a DualSense over HID, voice ducking with the browser audio
engine and joining someone else's listening room keep the window around.
