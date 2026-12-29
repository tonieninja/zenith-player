# ![Local API and MCP](../assets/docs/local-api.webp)

Turn on _Settings → Devices and controls → Local API and MCP server_. Zenith then listens on `http://127.0.0.1:47815`, only on this
computer, and every request needs the token from the settings in the header `Authorization: Bearer <token>`.
"New token" cancels the old one right away. With the switch off there's no server.

## REST

| Request                                | What it does                                                                           |
| -------------------------------------- | -------------------------------------------------------------------------------------- |
| `GET /api/v1/now-playing`              | Track, position and length in seconds, playing, volume (0 to 1), muted, queue position |
| `POST /api/v1/command`                 | Runs one of the [commands](#commands)                                                  |
| `GET /api/v1/search?q=<text>&limit=10` | YouTube search; ids work with `playTrack`                                              |
| `GET /api/v1/events`                   | Server-sent events, see below                                                          |

### Commands

The body is the same JSON the phone remote sends, for example `{"cmd":"toggle"}`.

| `cmd`                                    | Extra field                    | What it does                                     |
| ---------------------------------------- | ------------------------------ | ------------------------------------------------ |
| `toggle`, `play`, `pause`                |                                | plays and pauses                                 |
| `next`, `prev`                           |                                | moves through the queue                          |
| `mute`, `like`, `shuffle`, `loop`        |                                | the same as the buttons in the player            |
| `seek`                                   | `"value": 42`                  | goes to that second                              |
| `volume`                                 | `"value": 0.5`                 | 0 to 1                                           |
| `jump`                                   | `"index": 3`                   | plays that place in the queue                    |
| `sleep`                                  | `"minutes": 30`                | sleep timer, 0 turns it off                      |
| `playTrack`, `playNextTrack`, `addTrack` | `"track": {"id":"<video id>"}` | plays now, puts it next, or adds it to the queue |

A command answers `204`, or `409` with `{"error": "..."}`. Every command also works with the window
closed to the tray.

```sh
curl -H "Authorization: Bearer $TOKEN" http://127.0.0.1:47815/api/v1/now-playing
curl -X POST -H "Authorization: Bearer $TOKEN" -d '{"cmd":"next"}' http://127.0.0.1:47815/api/v1/command
```

Ready recipes for OBS, Stream Deck, Home Assistant, Rainmeter and others are in [INTEGRATIONS.md](INTEGRATIONS.md).

### Events

`GET /api/v1/events` keeps the connection open and sends `event: now-playing` with the same JSON as
`/api/v1/now-playing`: once right away, then on every change (song, play and pause, seek, volume, queue). The running
position isn't a change; add the time since the last event while `playing` is true. Changes arrive within half a second.

`EventSource` in a browser can't send headers, so `events` and `now-playing` also take a read-only key in the address:
`/api/v1/events?key=<key>`. It's in the address "Copy OBS widget address" gives you, can't send commands or search, and
stops working together with the token it was made from. Pages from other sites are still refused.

## MCP

`http://127.0.0.1:47815/mcp` speaks MCP over Streamable HTTP (plain JSON answers, no event stream). "Copy MCP
config" puts a ready `mcpServers` entry with the token on the clipboard. Tools: `now_playing`, `play_pause`,
`next_track`, `previous_track`, `set_volume`, `seek`, `search`, `play_track`, `add_to_queue`.

[All documents](README.md)
