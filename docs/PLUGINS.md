# ![Features and plugins](../assets/docs/plugins.webp)

40 optional features, each with a switch in Settings (Ctrl+,), sections as below. Some are under _More_, the settings search finds
all of them. If one can't work on your system or without the built-in audio engine it's grayed out, with the reason.

_Restore defaults_ resets the switches and options of a section. Accounts, folders, blocked artists, addresses and keys stay.
_Reset all settings_ in _About_ does it for everything. Updates don't change your settings.

Stored in `zenith.db`: enabled features in the `zenith_plugins_enabled` key, options in their own keys.

[Optional features](#optional-features) · [Built into the player](#built-into-the-player) · [Without the window](#when-the-window-is-closed) · [Your own plugins](#your-own-plugins) · [Plugin store](#the-plugin-store) · [Adding a built-in feature](#adding-a-built-in-feature)

## Optional features

### Account and services

| Name | Id | On by default | What it does |
| - | - | - | - |
| Last.fm scrobbler | `lastfm-scrobbler` | no | Scrobbling and "now playing" on Last.fm. |
| ListenBrainz | `listenbrainz-scrobbler` | no | Scrobbling to ListenBrainz. The token is stored encrypted on this computer. |
| Discord presence | `discord-rpc` | no | Track, artist, cover and progress on your Discord profile. |
| Send listening history to YouTube Music | `ytm-history` | no | Adds a play to your YouTube Music history after half a song (4 min at most), like the official app. Signed in only. Skips local files and offline plays, no retries. |
| Webhook | `webhook` | no | POST with JSON to a URL on every track change. For Stream Deck, Home Assistant, n8n. |

### Playback and sound

| Name | Id | On by default | What it does |
| - | - | - | - |
| Loudness normalization | `loudness-normalization` | yes | Same volume for every song. Quiet, Normal or Loud. Loud also brings quiet songs up. |
| Equalizer | `equalizer` | no | 15-band graphic EQ with presets (Bass Boost, treble, vocal, rock, electronic...). |
| Night mode | - | no | Loud parts quieter, quiet parts louder. For low volume. |
| Mono audio | - | no | Both channels on both sides. The slider below moves the sound left or right. |
| Voice ducking | `duck-on-voice` | no | Lowers the music when your microphone hears speech (Discord, calls). |
| Crossfade | `crossfade` | no | 1 to 15 s, matched by loudness, also on manual skips and with bit-perfect. Blend style and skip have settings below it. Off = gapless. |
| Gapless playback | - | yes | Album tracks play with no fade or silence. With crossfade off, every song does. |
| Keep playing similar music | - | yes | Radio of the last song when the queue ends. |
| Skip silence | - | no | Cuts quiet parts longer than a third of a second, start and end of a track included. |
| Trim quiet endings | - | no | Goes to the next track when the end fades into a long tail (under -45 dB for at least 1.5 s). |
| Preload next | `preload-next` | always | Prefetches stream URLs for the next 1-3 tracks. |
| Remember player state | `remember-session` | always | Restores queue and position (playing or paused, your pick), shuffle, repeat, volume (or a fixed start level), mute and time left. Separate switch for each. |
| Fade on pause | `fade-on-pause` | yes | Fade out on pause, fade in on resume, up to 2 s each. |
| Smooth volume | `smooth-volume` | yes | Volume changes ramp instead of jumping. |
| Pause when unfocused | `auto-pause-blur` | no | Pauses when you switch to another app or minimize Zenith. Optional delay, optional resume when you come back. |
| Keep the screen on | - | no | No dimming or sleep while music plays and the window is visible. |

### Lyrics

| Name | Id | On by default | What it does |
| - | - | - | - |
| Translated lyrics | - | no | Translation into the app language under each line. Uses Google Translate. |
| Romanized lyrics | - | no | Latin-letter line under Japanese, Korean, Chinese, Cyrillic, Arabic, Hindi, Tamil, Greek and more, with the karaoke fill. Done on your computer. Japanese downloads a 17 MB dictionary once. |
| Light lyrics mode | - | no | No karaoke animation, only scrolling and a highlighted line. Easier on the CPU. |
| Furigana | - | no | Kana above kanji, in the window, on the second screen and in the overlay. Same 17 MB dictionary as romanization. |
| Smart lyrics search | `smart-lyrics` | yes | Cleans titles before the lookup (drops "Artist -" and feat. credits). Turn off if a match is wrong. |
| Lyrics overlay | `lyrics-overlay` | no | Transparent, always on top, automatic font size. |
| Second screen lyrics | `second-screen-lyrics` | no | Fullscreen lyrics on the second monitor. |

### Language and look

| Name | Id | On by default | What it does |
| - | - | - | - |
| Ambient glow | `ambient-glow` | no | Player background tinted with colors from the cover. |
| Animated covers | `animated-cover` | no | Short silent loop from the music video, taken from its most replayed part. No video, no change. Nothing is downloaded while the window is hidden. |
| Music video | `music-video` | no | Music video in place of the cover. Audio and Video buttons under the cover switch it per song. A song without a picture is swapped for its music video. |
| Visualizer | `visualizer` | no | Bars at the bottom of the player view and in full screen. |
| Waveform seek bar | - | no | Loudness of the whole track in the seek bar, read from the file that is already playing. |
| Thumbs down count | `dislike-count` | no | YouTube likes and dislikes under the title in Now playing, estimated by [Return YouTube Dislike](https://returnyoutubedislike.com). Sends the id of each song you open there. |
| Similar artists | `discover` | no | Home row with artists close to the ones you play most, from Deezer, matched on YouTube Music. Sends the names of your six most played artists, cached for 6 hours. |
| Mini player | `mini-player` | no | Cover, timeline, volume, like, previous, play/pause, next, optional synced lyrics. Bar or square. Every control can be hidden. |
| Reduce motion | - | no | No animations. Zenith ignores the animation setting in Windows, use this one. |

### Library and filters

| Name | Id | On by default | What it does |
| - | - | - | - |
| Skip disliked songs | `skip-disliked` | yes | Disliking the current song skips it. Disliked songs (here or on your YouTube account) are skipped in every queue, also from the tray. |
| Hide explicit songs | `hide-explicit` | no | Hides songs and albums marked E in lists, search, queue and radio. |
| Restricted Mode | `restricted-mode` | no | YouTube's own filter for mature content in search, lists and playback. Hides explicit songs too. |
| Hide podcasts | - | no | Hides podcasts and episodes on Home, in search and in the library. Links to episodes still work. |
| Block artists | `block-artists` | no | Skips blocked artists, also in radio and mixes. Whole words only, so blocking Prince leaves Princess Nokia alone. |
| SponsorBlock | `sponsorblock` | no | Skips talking, skits and sponsor breaks in music videos. Seven categories with their own switches. Seek back into a part to play it. |
| Skip AI music | `skip-ai-music` | no | Skips artists that mainly publish AI-generated music. List: [aimusic](https://ailist.flow-tube.org) (from [Soul Over AI](https://souloverai.com), CC BY 4.0, and [Spotify AI Blocker](https://github.com/CennoxX/spotify-ai-blocker), MIT), signed, checked once a day. Matches the artist channel, so tracks without one still play. |
| Bypass age restriction | - | yes | Plays another upload of the same song (usually audio-only) when YouTube asks for your age. Nothing goes to other services. |
| Listening history | `play-history` | yes | Local database of what you play. Recap, For you and a radio without repeats need it. One button clears it. Paused in a private session and in safe mode. |

### Devices and controls

| Name | Id | On by default | What it does |
| - | - | - | - |
| Keyboard shortcuts | `keyboard-shortcuts` | always | Ctrl+K = palette. Space = play/pause, Ctrl+←/→ or P/N = prev/next, Shift+←/→ = seek ±10s, Ctrl+Shift+←/→ = chapters, Ctrl+↑/↓ = volume, M = mute, L = like, Shift+L = dislike, S = shuffle, R = repeat, I = now playing, Q = queue, Alt+←/→ or side mouse buttons = back/forward, / = search, Ctrl+F = find in the open list, Ctrl and + - 0 = interface size, ? = all shortcuts. All can be changed or turned off. Plain arrows scroll lists. |
| Global hotkeys | `global-hotkeys` | no | Play/pause, next, previous, volume, like, dislike, song recognition. Defaults: Ctrl+Alt+Space and Ctrl+Alt+←/→, all can be changed. Media keys go through Media controls, so other players keep them too. |
| Media controls | `media-session` | always | OS Now Playing panel, lock screen and media keys. |
| Taskbar buttons | `taskbar-buttons` | yes | Previous, play/pause and next under the taskbar preview. Windows only. |
| DualSense controller | `dualsense-pad` | no | Touchpad swipes (next/prev/play) and face buttons. The LED follows the cover. |
| Phone remote | `remote-control` | no | Volume, play/pause, skip, seek, queue, like and search from a browser on your network. |
| Listening room | `listening-room` | no | Friends hear the same song at the same second over the internet. Share the room code. |
| Cast from YouTube Music | `phone-cast` | no | Zenith shows up in YouTube Music on your phone like a TV. |
| OpenRGB lights | `openrgb` | no | Keyboard, fans and other lights pulse to the music in the cover color, through OpenRGB on this computer. Pulse and brightness can be changed. |

### System and updates

| Name | Id | On by default | What it does |
| - | - | - | - |
| System tray | `system-tray` | yes | Closing the window keeps playing in the tray (asks the first time). Tray menu: track, play/pause, previous, next, Favorites, show, quit. |
| Song notifications | `track-notify` | no | New song with its cover, only while Zenith is in the tray or minimized. If you skip several songs you get one, for the last. Windows and Linux. |
| New release notifications | - | no | Album, EP or single from an artist you follow (subscribed or pinned), on the day it comes out. Checks their public pages twice a day without your account, also from the tray. Several at once make one notification, click it to open the album. Windows and Linux. |
| Window title | `window-title` | yes | Artist and track in the window title, format can be changed. |
| zenith:// links | `zenith-links` | no | `zenith://play?v=<id>` from a browser or another app plays in Zenith, or goes next in the queue if something is playing. The handler is only registered while this is on. Windows and Linux. |

## Built into the player

Always there, no switch.

| Name | Where | What it does |
| - | - | - |
| Downloads | Right-click a cover or a song, the list is in the Library | Saves tracks to `downloads/` in the app data folder (_Open downloads folder_ in the settings) for offline playback. Long mixes resume after a dropped connection. Copies to any folder as MP3 320 kb/s, FLAC, WAV or the original file, with title, artist and cover. |
| A-B loop | Sliders button in the player bar | Loops between two points. |
| Sleep timer | Moon button in the player bar | Fades out and stops after 5-120 minutes, after this track or when the queue ends. Time left is on the button and in the tray. |
| Effects | Sliders button in the player bar | Speed with the pitch kept, key ±6 semitones with the tempo kept, reverb. Presets: Slowed, Nightcore, Sped up, Vaporwave. On top of any of them: 8D, Party next door, Old radio, Bass boosted. |
| Karaoke | Microphone button above the lyrics | Removes the vocals on this computer, the slider brings them back. [Three models](#karaoke-models), next two songs in the queue are prepared ahead. Needs the built-in audio engine. |
| Share card | Song menu of the current song | 1080x1080 card with cover, title and your text. Copy, PNG or moving GIF. |
| Link with the time | Right-click the cover in the player | YouTube Music link that starts at the current second. |

### Karaoke models

_Settings → Lyrics → Karaoke_. Times are per minute of music.

| Quality | Model | Radeon RX 6600 XT | Ryzen 5 3600 alone | Download |
| - | - | - | - | - |
| Light | [UVR-MDX-NET Karaoke 2](https://github.com/Anjok07/ultimatevocalremovergui), leaves the backing vocals | 3 s | 19 s | 74 MB |
| Balanced | UVR-MDX-NET Voc FT | 4 s | 28 s | 88 MB |
| Best | [Mel-Band RoFormer](https://huggingface.co/KimberleyJSN/melbandroformer) by Kimberley Jensen | 14 s | 120 s | 486 MB |

All MIT, run on ONNX Runtime, on the GPU (Windows and Linux) or CPU. Downloaded once, SHA-256 checked. Prepared songs are cached up
to a limit you set.

## Phone remote

Setup is in [REMOTE.md](REMOTE.md). This is the protocol, if you want to write your own page.

<details>
<summary>Routes, signing and commands</summary>
<br>

When enabled, `app/src/integrations/phone_remote.rs` starts the server in `src-tauri/src/remote.rs`,
which binds `0.0.0.0:<port>` (default 8765, set in its options) and answers only peers with
a loopback, private (RFC 1918), CGNAT or link-local address.

| Route | What |
| - | - |
| `GET /` | The remote page (`src-tauri/remote/index.html`, compiled into the binary) |
| `GET /api/nonce` | `{n, pair}`: a number to sign, good once, for a minute and only from the same address, and whether the phone has to be paired |
| `GET /api/state?n=&h=&id=` | Checks the signature: `204`, `401` when it's wrong, `429` for an address after 8 misses, 60 s doubling up to 64 min |
| `GET /api/pair?n=&h=` | Pairs a phone that signed the number with the code from the QR link. The code works once, and both sides work the phone's key out of it, so the key never travels |
| `GET /ws?n=&h=&id=` | WebSocket, every message encrypted. Server → phone: `{"type":"state",...}` on every change, `{"type":"search","req",items}`. Phone → server: `{"cmd":...}` |
| `GET /manifest.webmanifest`, `/icon.png`, `/icon-256.png`, `/icon-512.png`, `/icon-maskable.png` | Home-screen app (PWA) manifest and icons |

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

</details>

## Equalizer and loudness normalization

<details>
<summary>Filters, levels and limits</summary>
<br>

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

</details>

## Last.fm Scrobbler

Bring your own API account (<https://www.last.fm/api/account/create>; Last.fm gives new keys only to Pro
subscribers, so without one use Libre.fm or ListenBrainz). The key, shared secret
and session key are stored encrypted (`lastfm.bin` in the app data folder: DPAPI on Windows, AES-256-GCM with a
key from the Keychain or the Secret Service elsewhere, a plain 0600 file on Linux without one) and every request is signed in `src-tauri/src/lastfm.rs`. Scrobble rule: track longer than 30 s, listened (real playback, not seeks) for half its
length or 4 minutes. Failed scrobbles wait in the `zenith.lastfm.queue` key (max 50).

## When the window is closed

Closing to the tray drops the window with its covers and textures. The engine and the queue stay, and so do: media keys, global hotkeys, crossfade, Discord, Last.fm, ListenBrainz, YouTube
Music history, the webhook, listening history, SponsorBlock, the sleep timer, Block artists, Skip AI music, the phone
remote, casting and the listening room.

## Your own plugins

A plugin is a folder with `manifest.json` and one `.js` file. Add it in _Settings → System and updates → Your plugins → Add from
folder_ (Windows, macOS and Linux, needs the built-in audio engine). Zenith copies the two files. The plugin starts turned off so you can
check its permissions first, and it keeps running with the window closed to the tray.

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

Every plugin runs in its own process with a system sandbox on top of QuickJS: AppContainer on Windows, seccomp on Linux (no files, no
network, no new processes, no DPAPI), the system sandbox on macOS. If the system can't set that up, plugins don't start. Player commands are
limited to 10 a second.

### The plugin store

Plugins from [`store/`](../store) show up in _Settings → System and updates → Plugin store_. To suggest yours, open an issue with a link
to its folder (I don't merge pull requests). I read every plugin before adding it. It has to do what the description says, ask only for
permissions it needs, and not be minified.

`pnpm test store` checks the manifests, `.github/workflows/plugin-store.yml` signs the list with the release key. Zenith refuses an unsigned
list.

Themes live in [`store/themes.json`](../store/themes.json): a name, a skin (`coral`, `fjord`, `pixel`,
`contrast`, `mono`, `gazette`, `brut`, `glass`, `hifi`, `mochi`, `blueprint` or empty for the default one), `light` and two colors as lowercase `#rrggbb`. An
optional third one, `tint`, colors the panels. They show up in _Settings → Language and look → Colors_.

## Adding a built-in feature

1. Add a line to `app/src/settings/plugins.tsv`, with tabs between: id, name, one sentence about what it does, `true` or
   `false` for on by default, `true` when it has no switch, and the systems where it can run.
2. Put it in one category in `app/src/settings/mod.rs` (`plug`), with the keys it stores besides the switch, so _Restore
   defaults_ knows them. Its options go to `app/src/settings/plugin_options.rs`.
3. Ask `settings::plugin_on(id)` where the feature works. Anything that has to run without a window goes to
   `src-tauri/src/native_audio/plugins.rs`, which sees every song, pause and second.
4. Add `pluginName_<id>` and `pluginDesc_<id>` to every file in `locales`, a row to this page, and a row to
   [PRIVACY.md](../PRIVACY.md) when it talks to anything new.
5. Keep it cheap, people leave Zenith on all day. No downloading media or sending data unless that's what the feature is for.

[All docs](README.md)
