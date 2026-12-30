# ![Keeping up with YouTube](../assets/docs/youtube.webp)

YouTube changes its player script every few days and its API answers without notice. This is what Zenith depends
on, how a break shows up, and what to do about it.

| Part                 | Where                                  | Breaks when                                                    |
| -------------------- | -------------------------------------- | -------------------------------------------------------------- |
| Search, home, artist | `src-tauri/src/innertube`              | a shelf or row gets a new renderer name                        |
| Playback, first try  | `player.rs`, client `VISIONOS`         | the client stops giving direct addresses                       |
| Playback, fallback   | `player.rs`, `resolve_plan.rs`         | the player script changes shape, or a client loses its formats |
| Player script solver | `js_challenge.rs`, `src-tauri/src/ejs` | the script's `n` or signature function moves                   |

## The daily check

`.github/workflows/youtube.yml` runs the real app code against YouTube every morning: search, home, the current
player script, and 64 KB of audio from four songs, as a guest. A failed run e-mails the repository owner. It tries
three times, four minutes apart, so one dropped connection isn't an alarm.

YouTube often refuses addresses of data centers. Then the check stays green, but the `playback-works` job is
skipped and the website doesn't claim that playback was checked. The badge in the README follows the whole run.

Run the same locally with `cargo test --lib daily_ -- --ignored --nocapture` in `src-tauri`.

## Updating the solver

The solver is [yt-dlp/ejs](https://github.com/yt-dlp/ejs). The daily check warns when there's a newer release.

1. Download `yt.solver.core.min.js` and `yt.solver.lib.min.js` from the release and compare their sha256 with the
   ones GitHub shows next to the files.
2. Put them in `src-tauri/src/ejs` as `core.min.js` and `lib.min.js`, and change the version in
   `THIRD_PARTY_NOTICES.md`.
3. Run `daily_player_script` from above with the old and the new files. The answers must be the same.

It runs in QuickJS, which has no `require` and no `structuredClone`. `HOST` in `js_challenge.rs` fills those in,
and a new release may need more of them. The player script is code from the internet, so it runs in a separate process
without files or network (`js_sandbox`), which ends 10 s after the last use.

## Rules between releases

`.github/workflows/youtube-rules.yml` looks at yt-dlp every four hours. `scripts/youtube-rules.py` reads the client
table from yt-dlp `master` (as data, no yt-dlp code runs) and takes the last ejs release. When something changed, the
job runs `daily_player_script` and `daily_playback` with the new package, a second job signs it with the release key
and puts `rules.json` in the `youtube-rules` release.

The app (`src-tauri/src/youtube_rules.rs`) asks for the signature 90 s after start and every four hours, and downloads
the package only when it changed. It applies without a restart. A package has to be newer than the tables built into
the app, so after updating those raise `BUILT_IN`. If the solver from a package fails, or four songs in a row can't be
played for a reason that isn't the network, the app goes back to the built-in tables and skips that package for good.
The solver still runs without files or network.

Test a package locally with `ZENITH_RULES=<path to rules.json>` and the daily tests.

## yt-dlp itself

When every client fails for a reason that isn't the network, a limit, age or region, the app asks the real yt-dlp
(`src-tauri/src/ytdlp`). It downloads the program on first use from the channel in Settings (`master` by default,
also `nightly`, `stable` or off), checks the release checksums against yt-dlp's signing key and keeps it up to date.
After two weeks without use it deletes it.

yt-dlp runs without the account: it never gets cookies. For the player script it calls Zenith back as its JavaScript
engine (`ZENITH_QJS`), so the script runs in the same sandbox as everywhere else.

## PO tokens

`src-tauri/src/po_token.rs` makes and keeps the tokens that stream addresses and SABR need. A token is good for about
12 hours and belongs to one identifier. Which one depends on the session: when its page has
`html5_generate_content_po_token=true` in `serializedExperimentFlags`, it's the video ID, otherwise the visitor data
(guest) or the data sync ID (account). With a token for the wrong one, the start of the song plays and the rest is 403.

The flag comes from the `music.youtube.com` pages that Zenith loads anyway: the guest's at start, the account's together
with its data sync ID. When it isn't known, Zenith tries the video ID first. A refused token spoils its
URL, so after a refusal the other identifier goes with a new one.

`zenith --po-token` makes the tokens: a separate process with a hidden web view that opens YouTube's embedded player,
asks it for them and ends after a few seconds. Tokens for a visitor or an account work for every song, so they are made
shortly after start and then every six hours of listening. A token for a video is made when the song needs it.

A fake browser environment in QuickJS doesn't work. Every BotGuard challenge reads a few random properties of a real
page, and one missing property makes YouTube refuse the result.

## SABR

SABR is YouTube's streaming protocol that replaces direct audio addresses. The `web` client has had nothing else
for a long time, and since September 2026 `mweb` and `web_embedded` lose their addresses in some sessions
([yt-dlp #17666](https://github.com/yt-dlp/yt-dlp/issues/17666)). `VISIONOS` and `tv_samsung` still give them.

`sabr.rs` turns such a stream into an ordinary file with byte ranges, so the engine, downloads and casting read it
through `stream_proxy.rs` like any other address.

- `fill` gives an address to every audio format that came without one: YouTube's SABR address, and behind `#sabr&`
  what the request needs. That part never leaves the computer. The choice between formats stays the usual one.
- An answer is a UMP stream with protobuf messages inside and holds about two pieces of the song, each with its place in
  the file. SABR is asked by time, so after a jump the time is worked out from the byte offset and corrected.
- When YouTube allows only a trial minute, the song gets a PO token and a check that its later part opens too.

A client whose SABR streams can't be opened is skipped, and the reason is in the log after `[sabr]`. The test
`live_sabr_gives_the_whole_file` downloads a song this way.

References: [LuanRT/googlevideo](https://github.com/LuanRT/googlevideo) (MIT) and the yt-dlp downloader in
[#13515](https://github.com/yt-dlp/yt-dlp/pull/13515).

[All documents](README.md)
