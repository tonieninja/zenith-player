# ![Using Zenith with other apps](../assets/docs/integrations.webp)

Zenith reports the song through SMTC on Windows and MPRIS on Linux, so anything that reads those works without setup. The rest
needs the [Webhook plugin](PLUGINS.md) or the [local API](LOCAL-API.md), both off by default.

[OBS](#obs) · [Stream Deck](#stream-deck) · [Home Assistant](#home-assistant) · [Rainmeter](#rainmeter) · [Windows flyouts](#windows-media-flyouts-and-widgets) · [Scripts](#scripts) · [Wallpaper colors](#colors-from-your-wallpaper)

## OBS

1. In Zenith, turn on _Settings → Devices and controls → Local API and MCP server_ and press "Copy OBS widget address".
2. In OBS, add a _Browser_ source and paste the address. Width 480 and height 120 fit the card.
3. OBS must run on the same computer as Zenith.

Cover, title, artist and progress. The card hides when nothing is loaded or Zenith is closed. Options go at the end of the
address:

| Option           | Effect                                                    |
| ---------------- | --------------------------------------------------------- |
| `&bg=light`      | light card; `&bg=none` leaves only the text and the cover |
| `&accent=ff5577` | color of the progress bar, six hex digits without the `#` |
| `&hide=1`        | also hide the card while the music is paused              |

The key in the address is read-only, it can't control Zenith. "New token" in the settings cancels it and you have to copy the
address again.

## Stream Deck

Keys: play/pause, cover of the current song, previous, next, like, shuffle, repeat, mute, volume up and down. Stream Deck +
gets a dial: turn for volume, push to play or pause, touch to skip.

1. Download [zenith.streamDeckPlugin](https://github.com/tonieninja/zenith-player/releases/latest/download/zenith.streamDeckPlugin)
   and open it. It needs Stream Deck 7.1 or newer.
2. In Zenith, turn on _Settings → Devices and controls → Local API and MCP server_ and press "Copy token".
3. Put any key from the _Zenith_ group on the deck and paste the token into its settings, once for all keys.

Yellow triangle on a key: Zenith is closed or refused the command.

## Home Assistant

### Now playing sensor

Works from any computer at home. Zenith sends a request on every track change. Add this to `configuration.yaml` with your own long
random `webhook_id` and restart Home Assistant:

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

Then turn on the _Webhook_ plugin and enter `http://homeassistant.local:8123/api/webhook/<your webhook_id>`. Plain `http` only
works inside your own network, anything on the internet needs `https`. Pausing doesn't fire the webhook.

### Controlling Zenith

The local API only answers on the same computer. If Home Assistant runs there too, put `zenith_auth: Bearer <token>` in
`secrets.yaml` and add:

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

From another machine, send the command over SSH
([key setup](https://www.home-assistant.io/integrations/shell_command/)):

```yaml
shell_command:
  zenith_toggle: >-
    ssh -i /config/.ssh/id_ed25519 -o UserKnownHostsFile=/config/.ssh/known_hosts user@computer
    'curl -s -X POST -H "Authorization: Bearer <token>" -d "{\"cmd\":\"toggle\"}" http://127.0.0.1:47815/api/v1/command'
```

## Rainmeter

The built-in `NowPlaying` measure doesn't read SMTC. [WebNowPlaying](https://wnp.keifufu.dev/rainmeter/getting-started) does
(for [desktop players](https://wnp.keifufu.dev/desktop-players)) and takes the same options:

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

For `Cover`, `Progress`, `State` and buttons see its [usage page](https://wnp.keifufu.dev/rainmeter/usage). Volume can't be
changed this way, Windows doesn't offer it.

## Windows media flyouts and widgets

The volume flyout, the lock screen and apps like [FluentFlyout](https://fluentflyout.com/) read SMTC. Nothing to set up.

## Scripts

[`GET /api/v1/events`](LOCAL-API.md#events) sends the current song and every change, no polling needed:

```sh
curl -N -H "Authorization: Bearer $TOKEN" http://127.0.0.1:47815/api/v1/events
```

## Colors from your wallpaper

Set _Settings → Language and look → Colors → Colors of the window_ to _From the system_. Zenith uses the first of these it finds and
checks again each time you come back to its window:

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

[All docs](README.md)
