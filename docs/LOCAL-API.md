# Local API and MCP

Turn on _Settings → Devices and controls → Local API and MCP server_. Zenith then listens on `http://127.0.0.1:47815`, only on this
computer, and every request needs the token from the settings in the header `Authorization: Bearer <token>`.
"New token" cancels the old one right away. With the switch off there's no server.

## REST

| Request                                | What it does                                                                                                                                                                                                                                                                                                                                       |
| -------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `GET /api/v1/now-playing`              | Track, position and length in seconds, playing, volume (0 to 1), muted, queue position                                                                                                                                                                                                                                                             |
| `POST /api/v1/command`                 | Body like the phone remote sends: `{"cmd":"toggle"}`, `play`, `pause`, `next`, `prev`, `mute`, `like`, `shuffle`, `loop`, `{"cmd":"seek","value":42}`, `{"cmd":"volume","value":0.5}`, `{"cmd":"jump","index":3}`, `{"cmd":"sleep","minutes":30}` (0 turns it off), `{"cmd":"playTrack","track":{"id":"<video id>"}}`, `addTrack`, `playNextTrack` |
| `GET /api/v1/search?q=<text>&limit=10` | YouTube search; ids work with `playTrack`                                                                                                                                                                                                                                                                                                          |
| `GET /api/v1/events`                   | Server-sent events, see below                                                                                                                                                                                                                                                                                                                      |

A command answers `204`, or `409` with `{"error": "..."}`. With the window closed to the tray, Zenith still
plays, pauses, skips, seeks, mutes, changes the volume and the loop mode, jumps in the queue and adds tracks;
`playTrack`, `like`, `shuffle` and `sleep` need the window and answer `409` without it.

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
