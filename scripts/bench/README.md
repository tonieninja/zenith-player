# ![Measuring Zenith and other players](../../assets/docs/measuring.webp)

Everything here works from the outside, so it measures any desktop player on Windows the same way.

## Compare players

```
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/bench/app.ps1 -Exe "C:\path\to\player.exe" -Download "C:\path\to\setup.exe"
```

Starts the program 20 times and takes the median time until its window shows up, then waits a minute for you to
play a song with the lyrics open and samples memory and CPU of all its processes for two minutes. The program is
killed between the starts, so save anything open in it first. The last line is a table row: run it once for every
player and put the rows under each other.

- `-Download` is the file you downloaded, for its size; without it that column says `?`
- `-Arguments` go to the program. This is YouTube Music in a browser with one tab and an empty profile, with every
  other window of that browser closed:

```
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/bench/app.ps1 -Exe "C:\path\to\chrome.exe" -Arguments "--user-data-dir=C:\empty https://music.youtube.com"
```

To compare them fairly:

- use the same computer, the same song and the same window size, with other programs closed
- sign out everywhere or sign in everywhere, and start each player once by hand before measuring
- an empty window counts as shown, so a player that shows a frame first and loads later looks faster than it is
- write down the version of each player and of Windows

With `ZENITH_TRACE=1` Zenith itself prints how long it takes from a click to the first sample.

## Frames

```
node scripts/bench/frames.mjs "C:\path\to\zenith.exe" --db="C:\path\to\profile\zenith.db"
```

Opens Zenith on a hidden desktop, muted, and lets it walk through scrolling, opening an album, the player, a menu, the
lyrics, the next song, the mini player and the tray. Prints one table: frames shown and lost, how long the window
thread worked on a frame, CPU as a share of one core, and private memory. Exits with 1 when a step is over the CPU or
memory limits at the top of `frames.mjs`, or slower than in an older log given with `--than=old.txt`. Run it before and
after a change that draws something.

- use a test profile that has already been through the welcome screens, because a dialog left open slows every frame
- `--slack=3` allows three times the CPU on a shared machine; CI checks every build this way, memory without slack
- `--db` adds a collection with 10,000 songs and a silent song with lyrics to that profile, and makes that song's folder
  the only one with local music; without it the lyrics step is skipped; a profile that isn't there yet is made by starting Zenith once
- `--short` stops after the lists, about 40 s, for many runs in turn of two builds
- a large frame is painted by another thread while the window thread builds the next one, so `p50` and `p99` are the part
  that can hold up input, and `lost` counts from the moment the pixels are in the window
- `--lost` lists every lost frame: the time since the pixels of the previous one, split into waiting, building and painting
- `ZENITH_FRAMES_ENDS=5` repeats the jumps to both ends of the long list
- `--screen2` measures on the second screen, `--size=720x460` in another window size
- `--mhz` is the base clock of the processor, if Node reports a different one
- `start` is the work before the first frame of a step (loading and laying out a page), not part of the motion
- `twice` counts frames that the screen never showed, because the next one was ready before the refresh
- `(window 2)` is the mini player, which has its own frames; its CPU and memory are in the row above

`node scripts/bench/frames.mjs log.txt` prints the table again from a saved log (`--out=log.txt`).

## Soak test

Samples a running Zenith on Windows (`zenith-player.exe` and every process under it) into a CSV,
then checks the run for leaks.

Start Zenith first and leave it doing what you want to test, for example a long queue playing or the window
hidden in the tray. Then:

```
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/bench/soak.ps1 -Minutes 480 -Out soak.csv
```

| Parameter   | Default                  | Meaning                             |
| ----------- | ------------------------ | ----------------------------------- |
| `-Interval` | 30                       | seconds between samples             |
| `-Minutes`  | 60                       | length of the run                   |
| `-Out`      | `zenith-soak-<date>.csv` | CSV path                            |
| `-SkipMin`  | 10                       | warm-up minutes the summary ignores |
| `-Name`     | `zenith-player`          | root process name without `.exe`    |

CSV columns, all summed over the process tree:

- `processes`: how many processes the tree had. 0 means Zenith was gone at that moment.
- `ws_private_mb`: private working set, the number Task Manager shows as Memory.
- `cpu_pct`: share of the whole machine since the previous sample, as in Task Manager. Empty on the first row.
- `handles`: handle count.

Rows are written as they're taken, so a run stopped with Ctrl+C keeps its data.

### Summary

Runs by itself at the end when `node` is on PATH. By hand:

```
node scripts/bench/summary.mjs soak.csv --skip-min=10 ws_private_mb=20 handles=200
```

For each column after the warm-up it prints min, median, max and the least-squares slope per hour. A column
growing faster than its limit gets `LEAK?` and the script exits with 1, as it does when Zenith was gone in
any sample. Default limits are 10 MB/h for `ws_private_mb` and 100/h for `handles`; `column=limit` changes
one or adds another (`processes=1`).
The slope of a run under an hour is rough, so give a real check a few hours.

Tests: `vitest run scripts/bench`.
