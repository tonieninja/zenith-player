# Plugins

Zenith ships 37 plugins. Toggle them in the Plugins panel, the enabled set is stored in
`localStorage` key `zenith_plugins_enabled`.

A fresh install turns on global hotkeys (not on Linux, where media keys go through MPRIS and the
desktop asks for the shortcuts only once you turn them on), loudness normalization, taskbar buttons
(Windows), the dynamic window title and the sleep timer button; the rest is off. An existing install keeps whatever you had.

### Built in

These used to be plugins and are now part of the player, in Settings under Playback (smart lyrics
search sits in the lyrics settings). The ones without a switch always run.

| Name                  | Id                   | Switch    | What it does                                                                                                                                                                                                                                                                                                                                     |
| --------------------- | -------------------- | --------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Remember player state | `remember-session`   | no        | Brings back what you had when you closed Zenith, each part with its own switch: queue and position (plays right away or waits paused, your pick), shuffle, repeat, volume (or a start level you set), mute and time left.                                                                                                                        |
| Preload next          | `preload-next`       | no        | Prefetches stream URLs for the next 1-3 tracks in the queue.                                                                                                                                                                                                                                                                                     |
| Skip disliked songs   | `skip-disliked`      | yes       | Disliking the song that's playing skips it right away, and songs you disliked (here or on your YouTube account) are skipped in every queue, also from the tray. On by default.                                                                                                                                                                   |
| Hide explicit songs   | `hide-explicit`      | yes       | Songs and albums YouTube Music marks with an E disappear from lists, search, the queue and radio. Off by default.                                                                                                                                                                                                                                |
| Restricted Mode       | `restricted-mode`    | yes       | YouTube's own filter for mature content in search, lists and playback; hides explicit songs too. Off by default.                                                                                                                                                                                                                                 |
| Crossfade             | `crossfade`          | yes       | Equal-power blends between tracks near the end and on manual skips (2 to 12 s). With it off, songs play gapless.                                                                                                                                                                                                                                 |
| Media session         | `media-session`      | no        | OS Now Playing / lock-screen controls and media keys integration.                                                                                                                                                                                                                                                                                |
| Keyboard shortcuts    | `keyboard-shortcuts` | no        | Space = play/pause, Ctrl+←/→ or P/N = prev/next, Shift+←/→ = seek ±10s, Ctrl+↑/↓ = volume, M = mute, Alt+←/→ or the side mouse buttons = back/forward, Ctrl+F or / = search. Plain arrows scroll lists.                                                                                                                                          |
| System tray           | `system-tray`        | yes       | Closing the window keeps Zenith playing in the tray (the first close asks once). The tray menu shows the track, play/pause, previous, next, Favorites, show and quit.                                                                                                                                                                            |
| Smart lyrics search   | `smart-lyrics`       | yes       | Cleans track titles before lyrics lookup (drops Artist - prefix and feat. credits). Turn off if a match is wrong.                                                                                                                                                                                                                                |
| YouTube Music history | `ytm-history`        | yes (off) | After half a song (4 min at most) reports the play to YouTube Music the way the official app does (`playbackTracking.videostatsPlaybackUrl` from `/player` with `ver=2`, `c=WEB_REMIX` and a random `cpn`), so it shows up in the account history. Signed in only; local files and offline plays are skipped and failed reports are not retried. |

### Playback

| Name                 | Id                  | On by default | What it does                                                                                                                                                                                                                                                                                                                                                                                                                 |
| -------------------- | ------------------- | ------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Offline downloads    | `offline-downloads` | no            | Saves tracks to disk (local app data folder, `downloads/`; _Open downloads folder_ in the settings shows it) and plays them with no connection. Right-click a cover or a track to download; long mixes resume after a dropped connection. List, play and delete them in the plugin settings, or save copies to any folder as MP3 320 kb/s, FLAC, WAV or the original file, with title, artist and cover.                     |
| Sleep timer          | `sleep-timer`       | yes           | A moon button in the player bar stops the music after 15-90 minutes, after this track or when the queue ends, with the time left on the button and in the tray.                                                                                                                                                                                                                                                              |
| Variable speed       | `playback-speed`    | no            | Play tracks faster or slower with the pitch kept, change the key by up to 6 semitones and keep the tempo, add reverb, or skip silent stretches.                                                                                                                                                                                                                                                                              |
| A-B loop             | `ab-loop`           | no            | Mark two points in a track and loop between them.                                                                                                                                                                                                                                                                                                                                                                            |
| Karaoke              | `karaoke`           | no            | Removes the lead vocals on this computer with the UVR-MDX-NET Karaoke 2 model ([Ultimate Vocal Remover](https://github.com/Anjok07/ultimatevocalremovergui), MIT) through ONNX Runtime 1.22 (MIT). Both download once, about 58 MB, with checked SHA-256. A song takes about a minute; the current one and the next two in the queue are prepared ahead, and the last 30 stay in the cache. Needs the built-in audio engine. |
| SponsorBlock         | `sponsorblock`      | no            | Skips talking, skits and sponsor breaks in music videos as marked by SponsorBlock. Seek back into a part and it plays it.                                                                                                                                                                                                                                                                                                    |
| Block artists        | `block-artists`     | no            | Skips tracks by artists you block, also in radio and mixes. Whole words only, so blocking Prince leaves Princess Nokia alone.                                                                                                                                                                                                                                                                                                |
| Skip AI music        | `skip-ai-music`     | no            | Skips tracks by artists that mainly publish AI-generated music. The list is [aimusic](https://ailist.flow-tube.org) (from [Soul Over AI](https://souloverai.com), CC BY 4.0, and [Spotify AI Blocker](https://github.com/CennoxX/spotify-ai-blocker), MIT), signed and checked once a day. It matches the artist channel, so a track without one plays.                                                                      |
| Pause when unfocused | `auto-pause-blur`   | no            | Pauses playback when you switch to another app or minimize Zenith.                                                                                                                                                                                                                                                                                                                                                           |

### Sound

| Name                   | Id                       | On by default | What it does                                                                                                     |
| ---------------------- | ------------------------ | ------------- | ---------------------------------------------------------------------------------------------------------------- |
| Equalizer              | `equalizer`              | no            | 15-band graphic equalizer with presets (Bass Boost, treble, vocal, rock, electronic...).                         |
| Loudness normalization | `loudness-normalization` | yes           | Evens out volume between tracks: loud masters are turned down to a common level (never boosted, so no clipping). |
| Fade on pause          | `fade-on-pause`          | no            | Fades the volume out on pause and back in on resume.                                                             |
| Smooth volume          | `smooth-volume`          | no            | Ramps volume changes smoothly instead of jumping instantly.                                                      |
| Voice ducking          | `duck-on-voice`          | no            | Lowers music volume when your microphone detects speech (Discord, calls).                                        |

### Lyrics

| Name                 | Id                     | On by default | What it does                                                                  |
| -------------------- | ---------------------- | ------------- | ----------------------------------------------------------------------------- |
| Lyrics overlay       | `lyrics-overlay`       | no            | Always-on-top transparent overlay with synced lyrics and automatic font size. |
| Second screen lyrics | `second-screen-lyrics` | no            | Fullscreen lyrics on your second monitor with large, centered text.           |

### Control and remote

| Name                  | Id                | On by default  | What it does                                                                                                                                                                                                                  |
| --------------------- | ----------------- | -------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Global hotkeys        | `global-hotkeys`  | yes, not Linux | Play/pause, next, previous, volume and like from any app. Defaults Ctrl+Alt+Space and Ctrl+Alt+←/→, every combo can be changed in the plugin settings. Media keys work through Media session, so other players keep them too. |
| Phone remote          | `remote-control`  | no             | Control Zenith from your phone or any device on your network: volume, play/pause, skip, seek, queue, like and search in a browser.                                                                                            |
| DualSense pad         | `dualsense-pad`   | no             | Control Zenith with a DualSense: touchpad swipe (next/prev/play) + face buttons. LED follows cover art while playing.                                                                                                         |
| Webhook / Stream Deck | `webhook`         | no             | POST JSON to a URL on every track change. Works with Stream Deck, Home Assistant and n8n.                                                                                                                                     |
| Taskbar buttons       | `taskbar-buttons` | yes            | Previous, play/pause and next under the window preview on the taskbar. Windows only.                                                                                                                                          |
| zenith:// links       | `zenith-links`    | no             | `zenith://play?v=<id>` from the browser or other apps opens in Zenith; while something plays, it goes next in the queue. The handler is registered only while the plugin is on. Windows and Linux.                            |

### Sharing and services

| Name                  | Id                       | On by default | What it does                                                                                                                                                                                                        |
| --------------------- | ------------------------ | ------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Last.fm scrobbler     | `lastfm-scrobbler`       | no            | Scrobbles what you listen to to your Last.fm profile and shows "now playing" there.                                                                                                                                 |
| ListenBrainz          | `listenbrainz-scrobbler` | no            | Sends what you listen to to your ListenBrainz profile. The token is stored encrypted on this computer.                                                                                                              |
| Discover              | `discover`               | no            | A home row with artists close to the ones you play most, found through Deezer's related artists and matched on YouTube Music. Sends only the names of your six most played artists; the answer is kept for 6 hours. |
| Thumbs down count     | `dislike-count`          | no            | Under the title in Now playing, how many people liked and disliked the song on YouTube, as estimated by [Return YouTube Dislike](https://returnyoutubedislike.com). Sends the id of each song you open there.       |
| Discord Rich Presence | `discord-rpc`            | no            | Shows the currently playing track, artist, cover art and a live progress bar on your Discord profile.                                                                                                               |
| Listening room        | `listening-room`         | no            | A room on this computer that keeps playback in sync; it doesn't connect to other computers yet.                                                                                                                     |
| Zenith Stage          | `zenith-stage`           | no            | Streamer pack: opens lyrics overlay and enables the share card in one toggle.                                                                                                                                       |
| Share card            | `share-card`             | no            | Makes a 1080x1080 Now Playing card and copies it to the clipboard.                                                                                                                                                  |
| Copy track link       | `copy-track-link`        | no            | Right click the cover in the player to copy a clean YouTube Music link, with or without the current time.                                                                                                           |

### Window and stats

| Name                 | Id                  | On by default | What it does                                                                                                                                                                                    |
| -------------------- | ------------------- | ------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Dynamic window title | `window-title`      | yes           | Updates the window title to show the current artist and track name.                                                                                                                             |
| Ambient cover glow   | `ambient-glow`      | no            | Tints the player backdrop with colors sampled from the current album art.                                                                                                                       |
| Music video          | `music-video`       | no            | Plays the music video in place of the cover art. The sound stays the same.                                                                                                                      |
| Mini player          | `mini-player`       | no            | Compact always-on-top player: cover, draggable timeline, like, previous, play/pause, next and optional synced lyrics with the karaoke fill. Every control can be hidden in the plugin settings. |
| Listening stats      | `stats-tracker`     | no            | Shows total listening time and the number of tracks played.                                                                                                                                     |
| Listening history    | `listening-history` | no            | Keeps a rolling log of the last 80 tracks you played (stored locally).                                                                                                                          |

## Phone remote

When enabled, `src/plugins/remoteControl.ts` calls `remote_start` (Rust, `src-tauri/src/remote.rs`),
which binds `0.0.0.0:<port>` (default 8765, set in the plugin settings) and answers only peers with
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
interpolates, so a connected but idle phone costs nothing. Turning the plugin off stops the server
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
  first ~12 s of each track (RMS, gated below -50 dB) and turns tracks louder than -16 dBFS down by
  up to 10 dB, 1 dB per step. Quiet tracks are never boosted.
- In the web fallback the element volume is divided out of the measurement, Chromium applies
  `audio.volume` before the Web Audio graph.

## Last.fm Scrobbler

Bring your own API account (free, <https://www.last.fm/api/account/create>). The key, shared secret
and session key are stored encrypted (`lastfm.bin` in the app data folder, DPAPI on Windows, 0600
file elsewhere) and every request is signed in Rust (`src-tauri/src/lastfm.rs`); the web view never
sees them. Scrobble rule: track longer than 30 s, listened (real playback, not seeks) for half its
length or 4 minutes. Failed scrobbles wait in `localStorage` `zenith.lastfm.queue` (max 50).

## Your own plugins

You can add a plugin without building Zenith: a folder with `manifest.json` and one `.js` file,
added under **Plugins → Your plugins → Add from folder** (Windows, macOS and Linux with the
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
- `zenith.log(...)` writes to the app log (Settings → Logs), at most 30 lines a minute.

The script runs in QuickJS with no file, network or window access. Everyday JavaScript is there (`JSON`,
`Math`, `Date`, `RegExp`, `Map`, `Set`, `Promise` and `async` functions); `Proxy`, typed arrays, `WeakRef` and
`performance` are not. `manifest.json` may be up to 16 KB and the script up to 512 KB. Each plugin gets 16 MB of memory, a 256 KB stack, 1 s to load and 100 ms per event;
after three overruns it is stopped until you turn it on again.
Player commands are limited to 10 a second.

## Writing a built-in plugin

1. Create `src/plugins/myPlugin.ts` exporting an object that implements `ZenithPlugin`
   (`src/plugins/types.ts`):

```ts
import type { ZenithPlugin } from './types';

export const myPlugin: ZenithPlugin = {
  id: 'my-plugin',
  name: 'My Plugin',
  description: 'One sentence about what it does.',
  category: 'playback', // playback | sound | lyrics | control | integrations | interface
  defaultEnabled: false,
  // core: 'always' | 'toggle', // part of the player: always on, or a switch in Settings instead of Plugins
  // platforms: ['windows'], // systems where it can run; elsewhere it isn't listed at all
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
3. Add `pluginName_<id>` and `pluginDesc_<id>` to `src/i18n/locales/en.json` and `pl.json`; other languages
   show English until they're translated.
4. Optional settings UI: `src/components/PluginsPanel.tsx` (`renderSettings`).
5. Keep hooks cheap: `onNowPlaying` runs on every progress tick. Plugins must not
   download media or send data anywhere unless that is their stated purpose.

### When the window is gone

On Windows and Linux, closing to the tray (after 30 s on Windows, 3 s on Linux), or keeping Zenith minimized
for 90 seconds on Windows, lets go of the WebView and the Rust engine plays the queue on its own. macOS keeps
the WebView. These plugins keep working there: media session,
global hotkeys, crossfade, Discord, Last.fm, ListenBrainz, YouTube Music history, the webhook, listening stats,
SponsorBlock, the sleep timer, Block artists, Skip AI music, the phone remote (playback, volume, seek,
jumping in the queue, adding songs, search and lyrics) and hosting a listening room. Two songs before
the queue runs out, the engine adds more from the current song's radio, like the window does. While
casting, the engine loads the next song on the TV and sends play, pause, seek and volume there. A like, shuffle,
"play now" or the sleep timer from the phone brings the window back hidden, and it goes away again
when it's done. Only a pad that isn't a DualSense over HID, voice ducking with the browser audio
engine and joining someone else's listening room keep the window around.
