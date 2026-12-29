# ![Using Zenith with other apps](../assets/docs/integrations.webp)

Two things need no setup at all. On Windows, Zenith reports the song to the system (SMTC), and on Linux over MPRIS, so
anything that reads those already sees it. The rest uses the [Webhook plugin](PLUGINS.md) or the
[local API](LOCAL-API.md), both off until you turn them on.

[OBS](#obs-now-playing-on-stream) · [Stream Deck](#stream-deck) · [Home Assistant](#home-assistant) · [Rainmeter](#rainmeter) · [Windows flyouts](#windows-media-flyouts-and-widgets) · [Your own script](#your-own-script) · [Wallpaper colors](#colors-from-your-wallpaper)

## OBS: "now playing" on stream

1. In Zenith, turn on _Settings → Devices and controls → Local API and MCP server_ and press "Copy OBS widget address".
2. In OBS, add a _Browser_ source and paste the address. Width 480 and height 120 fit the card.
3. OBS must run on the same computer as Zenith.

The card shows the cover, title, artist and progress, updates by itself and disappears when nothing is loaded or Zenith
is closed. Add these to the end of the address to change it:

| Option           | Effect                                                    |
| ---------------- | --------------------------------------------------------- |
| `&bg=light`      | light card; `&bg=none` leaves only the text and the cover |
| `&accent=ff5577` | color of the progress bar, six hex digits without the `#` |
| `&hide=1`        | also hide the card while the music is paused              |

The address contains a key that can only read what's playing, so it can't control Zenith. "New token" in the settings
cancels it; copy the address again afterwards.

## Stream Deck

A plugin with ready keys: play or pause, the cover of the current song, previous, next, like, shuffle, repeat, mute and
volume up or down. On a Stream Deck + one dial changes the volume, plays or pauses when pushed, and skips when touched.

1. Download [zenith.streamDeckPlugin](https://github.com/tonieninja/zenith-player/releases/latest/download/zenith.streamDeckPlugin)
   and open it. It needs Stream Deck 7.1 or newer.
2. In Zenith, turn on _Settings → Devices and controls → Local API and MCP server_ and press "Copy token".
3. Put any key from the _Zenith_ group on the deck and paste the token into its settings, once for all keys.

A yellow triangle on a key means Zenith is closed or refused the command.

## Home Assistant

### What's playing, from any computer at home

Zenith sends a request to Home Assistant on every track change. Add this to `configuration.yaml`, with your own long
random `webhook_id`, and restart Home Assistant:

```yaml
template:
  - triggers:
      - trigger: webhook
        webhook_id: zenith-CHANGE-ME-to-something-random
        allowed_methods: [POST]
        local_only: true
    sensor:
      - name: Zenith
        unique_id: zenith_now_playing
        icon: mdi:music
        state: '{{ trigger.json.title[:255] }}'
        attributes:
          artist: '{{ trigger.json.artist }}'
          cover: '{{ trigger.json.coverUrl }}'
          duration: '{{ trigger.json.duration }}'
```

Then turn on the _Webhook_ plugin and enter `http://homeassistant.local:8123/api/webhook/<your webhook_id>`. Plain
`http` works only for addresses inside your own network; anything on the internet needs `https`. The webhook fires on
track changes, not when you pause.

### Controlling Zenith

The local API answers only on the computer Zenith runs on. If Home Assistant runs there too, put
`zenith_auth: Bearer <token>` in `secrets.yaml` and add:

```yaml
rest_command:
  zenith:
    url: http://127.0.0.1:47815/api/v1/command
    method: POST
    headers:
      authorization: !secret zenith_auth
    content_type: application/json
    payload: '{"cmd": "{{ cmd }}"}'

rest:
  - resource: http://127.0.0.1:47815/api/v1/now-playing
    headers:
      authorization: !secret zenith_auth
    scan_interval: 10
    binary_sensor:
      - name: Zenith playing
        value_template: '{{ value_json.playing }}'
```

Call the action `rest_command.zenith` with `cmd: toggle`, `next`, `prev`, `play`, `pause` or `mute`.

If Home Assistant runs on another machine, let it log in to the computer over SSH and send the command from there
([how to set up the key](https://www.home-assistant.io/integrations/shell_command/)):

```yaml
shell_command:
  zenith_toggle: >-
    ssh -i /config/.ssh/id_ed25519 -o UserKnownHostsFile=/config/.ssh/known_hosts user@computer
    'curl -s -X POST -H "Authorization: Bearer <token>" -d "{\"cmd\":\"toggle\"}" http://127.0.0.1:47815/api/v1/command'
```

## Rainmeter

Rainmeter's own `NowPlaying` measure doesn't read SMTC, so a skin needs a plugin that does.
[WebNowPlaying](https://wnp.keifufu.dev/rainmeter/getting-started) reads
[desktop players](https://wnp.keifufu.dev/desktop-players) through SMTC and takes the options of `NowPlaying`:

```ini
[MeasureTitle]
Measure=Plugin
Plugin=WebNowPlaying
PlayerType=Title

[MeasureArtist]
Measure=Plugin
Plugin=WebNowPlaying
PlayerType=Artist
```

`Cover`, `Progress`, `State` and the buttons are in its [usage page](https://wnp.keifufu.dev/rainmeter/usage). It can't
change the volume, because Windows gives no way to do that.

## Windows media flyouts and widgets

The Windows volume flyout, the lock screen and apps such as [FluentFlyout](https://fluentflyout.com/) read SMTC and show
Zenith with its cover and buttons as soon as something plays.

## Your own script

[`GET /api/v1/events`](LOCAL-API.md#events) sends the current song and every change, so there's no need to ask in a
loop:

```sh
curl -N -H "Authorization: Bearer $TOKEN" http://127.0.0.1:47815/api/v1/events
```

## Colors from your wallpaper

Set _Settings → Language and look → Colors → Colors of the window_ to _From the system_. Zenith then takes the first
of these it finds, and looks again each time you come back to its window:

1. `colors.json` in its own settings folder: `~/.config/com.zenithplayer.desktop` on Linux,
   `%APPDATA%\com.zenithplayer.desktop` on Windows (`Zenith data` next to the .exe in the portable version),
   `~/Library/Application Support/com.zenithplayer.desktop` on macOS.
   One field is enough: `{ "accent": "#7aa2f7" }`.
2. `~/.cache/wal/colors.json`, which pywal writes. The strongest of its colors 1 to 6 becomes the accent.
3. The accent color of the system. Windows can pick it from the wallpaper: _Settings → Personalization → Colors →
   Accent color → Automatic_.

For matugen, save `{ "accent": "{{ colors.primary.default.hex }}" }` as `~/.config/matugen/templates/zenith.json` and add
this to its `config.toml`:

```toml
[templates.zenith]
input_path = "~/.config/matugen/templates/zenith.json"
output_path = "~/.config/com.zenithplayer.desktop/colors.json"
```

For wallust, save `{ "accent": "{{ color4 }}" }` as `~/.config/wallust/templates/zenith.json` and add this to its
`wallust.toml`:

```toml
[templates]
zenith = { template = "zenith.json", target = "~/.config/com.zenithplayer.desktop/colors.json" }
```

[All documents](README.md)
