# Plugins

Zenith ships 31 plugins. Toggle them in the Plugins panel; the enabled set is stored in
`localStorage` key `zenith_plugins_enabled`.

A fresh install turns on only what Zenith needs to feel right: fast starts (Preload Next),
remembering your queue and volume, smart lyrics search, media keys and OS controls, keyboard
shortcuts and the tray. Everything else is one click away. If you already
used Zenith, your own choices stay exactly as they were.

### Playback

| Name                 | Id                  | On by default | What it does                                                                                                                                       |
| -------------------- | ------------------- | ------------- | -------------------------------------------------------------------------------------------------------------------------------------------------- |
| Preload next         | `preload-next`      | yes           | Prefetches stream URLs for the next 1-3 tracks in the queue.                                                                                       |
| Remember queue       | `queue-persist`     | yes           | Restores your queue, position and resumes playback when you reopen Zenith.                                                                         |
| Remember volume      | `remember-volume`   | yes           | Restores your last volume level between sessions.                                                                                                  |
| Crossfade            | `crossfade`         | no            | Equal-power blends between tracks near the end and on manual skips (2 to 12 s). Albums play gapless even when this is off (setting in the plugin). |
| Sleep timer          | `sleep-timer`       | no            | Automatically stops playback after a set number of minutes.                                                                                        |
| Variable speed       | `playback-speed`    | no            | Play tracks faster or slower.                                                                                                                      |
| A-B loop             | `ab-loop`           | no            | Mark two points in a track and loop between them.                                                                                                  |
| Pause when unfocused | `auto-pause-blur`   | no            | Pauses playback when you switch to another app or minimize Zenith.                                                                                 |

### Sound

| Name                   | Id                       | On by default | What it does                                                                                                     |
| ---------------------- | ------------------------ | ------------- | ---------------------------------------------------------------------------------------------------------------- |
| Equalizer              | `equalizer`              | no            | 15-band graphic equalizer with presets (Bass Boost, treble, vocal, rock, electronic...).                         |
| Loudness normalization | `loudness-normalization` | no            | Evens out volume between tracks: loud masters are turned down to a common level (never boosted, so no clipping). |
| Fade on pause          | `fade-on-pause`          | no            | Smooth volume fade when pausing and a gentle fade-in when resuming.                                              |
| Smooth volume          | `smooth-volume`          | no            | Ramps volume changes smoothly instead of jumping instantly.                                                      |
| Duck on voice          | `duck-on-voice`          | no            | Lowers music volume when your microphone detects speech (Discord, calls).                                        |

### Lyrics

| Name                 | Id                     | On by default | What it does                                                                                                      |
| -------------------- | ---------------------- | ------------- | ----------------------------------------------------------------------------------------------------------------- |
| Smart lyrics search  | `smart-lyrics`         | yes           | Cleans track titles before lyrics lookup (drops Artist - prefix and feat. credits). Turn off if a match is wrong. |
| Lyrics karaoke       | `lyrics-karaoke`       | no            | Karaoke-style active line glow, next-line preview, beat pulse and high-contrast text for any screen.              |
| Lyrics overlay       | `lyrics-overlay`       | no            | Always-on-top transparent overlay with synced lyrics and automatic font size.                                     |
| Second screen lyrics | `second-screen-lyrics` | no            | Fullscreen lyrics on your second monitor with large, centered text.                                               |

### Control and remote

| Name                        | Id                   | On by default | What it does                                                                                                                                                                   |
| --------------------------- | -------------------- | ------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Media session               | `media-session`      | yes           | OS Now Playing / lock-screen controls and media keys integration.                                                                                                              |
| Keyboard shortcuts          | `keyboard-shortcuts` | yes           | Space = play/pause, ←/→ or P/N = prev/next, Shift+←/→ = seek ±10s, ↑/↓ = volume, M = mute, Ctrl+F or / = search.                                                               |
| Webhook / Stream Deck       | `webhook`            | no            | POST JSON to a URL on every track change - works with Stream Deck, Home Assistant, n8n.                                                                                        |

### Sharing and services

| Name                  | Id                 | On by default | What it does                                                                                          |
| --------------------- | ------------------ | ------------- | ----------------------------------------------------------------------------------------------------- |
| Discord Rich Presence | `discord-rpc`      | no            | Shows the currently playing track, artist, cover art and a live progress bar on your Discord profile. |
| Listening room        | `listening-room`   | no            | Sync playback with friends over a local WebSocket room (same PC / LAN).                               |
| Zenith Stage          | `zenith-stage`     | no            | Streamer pack: opens lyrics overlay, turns on karaoke, and enables the share card in one toggle.      |
| Share card            | `share-card`       | no            | Makes a 1080×1080 Now Playing card and copies it to the clipboard.                                    |
| Copy track link       | `copy-track-link`  | no            | Automatically copies the YouTube Music link when you start a new track (Ctrl+C still works).          |

### Window and stats

| Name                 | Id                  | On by default | What it does                                                                                  |
| -------------------- | ------------------- | ------------- | --------------------------------------------------------------------------------------------- |
| System tray          | `system-tray`       | yes           | Closing the window keeps Zenith playing in the tray, with play/pause, next and show controls. |
| Dynamic window title | `window-title`      | no            | Updates the window title to show the current artist and track name.                           |
| Ambient cover glow   | `ambient-glow`      | no            | Tints the player backdrop with colors sampled from the current album art.                     |
| Mini player          | `mini-player`       | no            | Compact always-on-top player with cover, progress and transport controls.                     |
| Listening stats      | `stats-tracker`     | no            | Tracks total listening time and per-track play counts in the background.                      |
| Listening history    | `listening-history` | no            | Keeps a rolling log of the last 80 tracks you played (stored locally).                        |

## Equalizer and loudness normalization

- All platforms play through the Rust engine (`src-tauri/src/native_audio`): peaking biquads
  (Q 1.4) in `dsp.rs` with a preamp that keeps boosted bands from clipping.
- `src/audio/webFx.ts` is only used when the Rust engine can't open an output device, and in the
  browser build used by the e2e tests.
- Normalization measures the first ~12 s of each track (RMS, gated below −50 dB), then turns tracks
  louder than −16 dBFS down by up to 10 dB, in ≤1 dB steps. Quiet tracks are never boosted.
  Element volume is divided out of the measurement (verified: Chromium applies `audio.volume`
  before the Web Audio graph).

## Writing a plugin

1. Create `src/plugins/myPlugin.ts` exporting an object that implements `ZenithPlugin`
   (`src/plugins/types.ts`):

```ts
import type { ZenithPlugin } from './types';

export const myPlugin: ZenithPlugin = {
  id: 'my-plugin',
  name: 'My Plugin',
  description: 'One sentence about what it does.',
  category: 'utility', // playback | visual | social | utility
  defaultEnabled: false,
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
3. Add the Polish name/description in `src/utils/pluginI18n.ts`.
4. Optional settings UI: `src/components/PluginsPanel.tsx` (`renderSettings`).
5. Keep hooks cheap: `onNowPlaying` runs on every progress tick. Plugins must not
   download media or send data anywhere unless that is their stated purpose.
