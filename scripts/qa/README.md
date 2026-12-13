# App checks

Playwright drives a built Zenith on Windows through WebView2's debugging port, so layout and audio are the
real thing, not jsdom.

```
pnpm qa:build   # debug build with its own identifier, com.zenithplayer.qa
pnpm qa         # about three minutes
```

`smoke.spec.ts` goes through a first start, a search, a song from YouTube Music, files opened from the system,
synced lyrics, the queue, the palette, a song dragged to Favorites, a swipe on the cover and the player view at four
window sizes, all at volume 0. The files are silent WAVs
made on the spot and the lyrics are made up, so only the search and the YouTube song need the network. CI runs
it on every push and leaves out the YouTube song, which YouTube refuses to play to data centres.

`tray.spec.ts` closes the window to the tray, lets the next song start without it, and opens it again twice: while
it sleeps and after it was dropped.

`mini.spec.ts` opens the mini player, changes its shape, turns the volume in it with the main window asleep and
dropped, and brings the window back from it.

`offline.spec.ts` plays a YouTube song from the tray through its own proxy, cuts the connection for a minute and
checks that the song waits and goes on from the same second. It needs YouTube, so CI skips it.

`update.spec.ts` runs only on CI, for a release tag: it installs the last release, gives it some history and
favorites, lets it update itself to the new installer from a local copy of GitHub, and looks for the same data.

The test app never touches an installed Zenith. Its own profile, `%APPDATA%\com.zenithplayer.qa` and the same
folder in `%LOCALAPPDATA%`, is deleted before each run.

| Variable      | Meaning                                                                                    |
| ------------- | ------------------------------------------------------------------------------------------ |
| `QA_EXE`      | another build to test, made with the same `--config`                                       |
| `QA_KEEP=1`   | keep the profile from the last run, for example a signed-in one                            |
| `QA_QUIET=1`  | start on a separate, invisible desktop, so the window doesn't take your screen or keyboard |
| `QA_PORT`     | debugging port, 9223 by default                                                            |
| `QA_SOAK_MIN` | also run `soak.spec.ts` for this many minutes, usually 480                                 |

To keep a check you've just made by hand, put it in a new `*.spec.ts` here. `test` from `app.ts` gives it the
window (`app.page`), Rust commands (`app.invoke`) and opening files (`app.open`).

## Speed

```
QA_SPEED=20 pnpm qa speed
QA_SPEED=20 QA_BASE_EXE=path/to/older/zenith-qa.exe pnpm qa speed
```

Starts Zenith 20 times with an empty profile and 20 times with a used one, clicks 20 local files, resumes 20
times after a pause and clicks 20 songs from YouTube Music. Prints the medians: setup in Rust, the first render,
the moment the window can be used, and the time from a click to the first sample handed to the sound card. The times come from marks that the
app only keeps with `ZENITH_TRACE=1` (`src-tauri/src/perf.rs` and `performance.mark` in the window).

With `QA_BASE_EXE` both builds start in turns and the run fails when a median gets worse by more than 10% and
5 ms, and the difference is too regular to be noise. CI does this on every push against the last build from
`main`, without the YouTube songs. If something is slower on purpose, run the workflow by hand on `main`: it
measures without comparing and the next runs compare with that build. Use a release build for numbers you want to publish; the default is a debug one.

## Memory

```
QA_SOAK_MIN=480 pnpm qa soak
```

Loops one song with the lyrics open and samples memory with [`scripts/bench/soak.ps1`](../bench/README.md).
The run fails when memory keeps growing after the first half hour. Leave the window visible: a hidden one lets
its memory go and stops drawing.
