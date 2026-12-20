# Keeping up with YouTube

YouTube changes its player script every few days and its API answers without notice. This is what Zenith depends
on, how a break shows up, and what to do about it.

| Part                 | Where                          | Breaks when                                                    |
| -------------------- | ------------------------------ | -------------------------------------------------------------- |
| Search, home, artist | `src-tauri/src/innertube`      | a shelf or row gets a new renderer name                        |
| Playback, first try  | `player.rs`, client `VISIONOS` | the client stops giving direct addresses                       |
| Playback, fallback   | `player.rs`, `resolve_plan.rs` | the player script changes shape, or a client loses its formats |
| Player script solver | `jsc.rs`, `src-tauri/src/ejs`  | the script's `n` or signature function moves                   |

## The daily check

`.github/workflows/youtube.yml` runs the real app code against YouTube every morning: search, home, the current
player script, and 64 KB of audio from four songs, as a guest. A failed run e-mails the repository owner. It tries
three times, four minutes apart, so one dropped connection isn't an alarm.

YouTube often refuses addresses of data centres. Then the check stays green, but the `playback-works` job is
skipped and the website doesn't claim that playback was checked. The badge in the README follows the whole run.

Run the same locally with `cargo test --lib daily_ -- --ignored --nocapture` in `src-tauri`.

## Updating the solver

The solver is [yt-dlp/ejs](https://github.com/yt-dlp/ejs). The daily check warns when there's a newer release.

1. Download `yt.solver.core.min.js` and `yt.solver.lib.min.js` from the release and compare their sha256 with the
   ones GitHub shows next to the files.
2. Put them in `src-tauri/src/ejs` as `core.min.js` and `lib.min.js`, and change the version in
   `THIRD_PARTY_NOTICES.md`.
3. Run `daily_player_script` from above with the old and the new files. The answers must be the same.

It runs in QuickJS, which has no `require` and no `structuredClone`. `HOST` in `jsc.rs` fills those in, and a new
release may need more of them. The player script is code from the internet, so it runs in a separate process
without files or network (`js_box`), which ends 90 s after the last use.

## Rules between releases

`.github/workflows/youtube-rules.yml` looks at yt-dlp every four hours. `scripts/youtube-rules.py` reads the client
table from yt-dlp `master` (as data, no yt-dlp code runs) and takes the last ejs release. When something changed, the
job runs `daily_player_script` and `daily_playback` with the new package, a second job signs it with the release key
and puts `rules.json` in the `youtube-rules` release.

The app (`src-tauri/src/rules.rs`) asks for the signature 90 s after start and every four hours, and downloads the
package only when it changed. It applies without a restart. A package has to be newer than the tables built into the
app, so after updating those raise `BUILT_IN`. If the solver from a package fails, or four songs in a row can't be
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

`src-tauri/src/potoken.rs` keeps one token for the guest and one for the account. YouTube accepts them for about
12 hours and for every song, so a few entries on disk are enough. `zenith --po-token` makes them: a separate process
with a hidden web view that opens YouTube's embedded player, asks it for the tokens and ends after a few seconds.
It runs shortly after start and then every six hours of listening.

A fake browser environment in QuickJS doesn't work. Every BotGuard challenge reads a few random properties of a real
page, and one missing property makes YouTube refuse the result.

## SABR

SABR is YouTube's streaming protocol that replaces direct audio addresses. The `web` client has had nothing else
for a long time, and since September 2026 `mweb` and `web_embedded` lose their addresses in some sessions
([yt-dlp #17666](https://github.com/yt-dlp/yt-dlp/issues/17666)). `VISIONOS` and `tv_samsung` still give them.

Zenith doesn't speak SABR yet. The signal to start is either of these:

- the daily check reports no direct streams while search still works,
- users' logs show the reason `sabr` for songs that play in the browser.

What it takes:

1. A reader for UMP, the framing of the response, and the protobuf messages inside. Only audio is needed, so one
   format at a time and no switching of quality.
2. A request loop that sends the player state, follows redirects and back-off answers, and asks again before the
   buffer runs out. It belongs in `stream_proxy.rs`: the engine, downloads and casting already read from there and
   wouldn't notice.
3. A PO token for the clients that want one, which `potoken.rs` already makes.

References: [LuanRT/googlevideo](https://github.com/LuanRT/googlevideo) (MIT) and the yt-dlp downloader in
[#13515](https://github.com/yt-dlp/yt-dlp/pull/13515).
