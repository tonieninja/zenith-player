# Lightweight YouTube Music player for the desktop

On Windows 11 Zenith Player takes about {ram} MB of RAM with the window open and a song playing, about {zasobnik} MB from the tray. YouTube Music in a browser took 410 to 570 MB.

## Memory usage of six players

| Player | Memory |
| - | - |
| Zenith Player 5.2.1 | 9 to 10 MB |
| Aeri 0.5.2 (formerly ytm-rs) | about 36 MB |
| limusic 2.0.1 | 124 to 126 MB |
| YTMDesktop 2.1.0 | 475 to 486 MB |
| Pear Desktop 3.12.1 | 513 to 547 MB |
| YouTube Music in Chromium, one tab | 557 to 572 MB |

Measured 25 to 31 December 2026 on Windows 11. Same song in every player for a minute, not signed in, Memory column in Task Manager, all processes of the program added up. Zenith, Aeri and limusic had a full HD window with lyrics on screen, Chromium a full HD window, Pear Desktop and YTMDesktop their default size. In an earlier test the browser took 410 MB, so its number is a range.

Aeri 0.5.0 took about 80 MB. The [release notes of 0.5.1](https://github.com/grapedjuice/aeri/releases/tag/v0.5.1) say about 27 MB on average, I got 36 MB in 0.5.1 and again in 0.5.2. limusic 2 also draws its own window now but doesn’t publish a number.

## Why does YouTube Music take so much RAM?

It’s the browser. In my test it ran 13 processes and kept the whole website in memory for one song. Electron apps ship their own browser, so Pear Desktop is about the same as a tab.

## Why does Zenith use less?

It’s a Rust program with its own window and sound engine, there’s no website in memory. Closing it to the tray drops the window and covers, the music keeps playing. Right after opening, the window takes about 15 MB. After 30 seconds without a click unused memory is freed and it stays at 7 to 10 MB.

## When Zenith takes more

- mini player next to the main window: about {oba} MB
- karaoke, practice mode and VST3 effects, while they work
- Google sign-in, and a few seconds when YouTube wants a playback token. Both open the system’s web view

## Will it run on an old computer?

There are builds for 32-bit Windows 10 and for Linux from 2022 or newer. Windows 8.1 and older don’t work. If lyrics use too much CPU, turn on Light lyrics mode in Settings, Lyrics.

## Checking it yourself

Task Manager, Processes tab, Memory column. Count all processes, a browser or an Electron app has many. My [script](https://github.com/tonieninja/zenith-player/blob/main/scripts/bench/README.md) does that for any player on Windows.
