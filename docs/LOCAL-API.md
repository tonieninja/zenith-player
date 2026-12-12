# Local API and MCP

Turn on _Settings → Advanced → Local API and MCP server_. Zenith then listens on `http://127.0.0.1:47815`, only on this
computer, and every request needs the token from the settings in the header `Authorization: Bearer <token>`.
"New token" cancels the old one right away. With the switch off there's no server.

## REST

| Request                                | What it does                                                                                                                                                                                                                                                          |
| -------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `GET /api/v1/now-playing`              | Track, position and length in seconds, playing, volume (0 to 1), muted, queue position                                                                                                                                                                                |
| `POST /api/v1/command`                 | Body like the phone remote sends: `{"cmd":"toggle"}`, `play`, `pause`, `next`, `prev`, `mute`, `like`, `shuffle`, `loop`, `{"cmd":"seek","value":42}`, `{"cmd":"volume","value":0.5}`, `{"cmd":"playTrack","track":{"id":"<video id>"}}`, `addTrack`, `playNextTrack` |
| `GET /api/v1/search?q=<text>&limit=10` | YouTube search; ids work with `playTrack`                                                                                                                                                                                                                             |

A command answers `204`, or `409` with `{"error": "..."}`. With the window closed to the tray, Zenith still
plays, pauses, skips, seeks, mutes, changes the volume and the loop mode, jumps in the queue and adds tracks;
`like`, `shuffle` and `sleep` need the window and answer `409` without it.

```sh
curl -H "Authorization: Bearer $TOKEN" http://127.0.0.1:47815/api/v1/now-playing
curl -X POST -H "Authorization: Bearer $TOKEN" -d '{"cmd":"next"}' http://127.0.0.1:47815/api/v1/command
```

## MCP

`http://127.0.0.1:47815/mcp` speaks MCP over Streamable HTTP (plain JSON answers, no event stream). "Copy MCP
config" puts a ready `mcpServers` entry with the token on the clipboard. Tools: `now_playing`, `play_pause`,
`next_track`, `previous_track`, `set_volume`, `seek`, `search`, `play_track`, `add_to_queue`.
