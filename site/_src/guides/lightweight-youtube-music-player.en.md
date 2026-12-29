# A lightweight YouTube Music player for the desktop

On Windows 11 Zenith Player takes about {ram} MB of RAM with the window open and a song playing, and about {zasobnik} MB from the tray. YouTube Music in a browser took between 410 and 570 MB.

## Memory of six players

| Player | Memory |
| - | - |
| Zenith Player 5.1.0 | 7 to 10 MB |
| Aeri 0.5.1, once called ytm-rs | about 36 MB |
| limusic 2.0.1 | 124 to 126 MB |
| YTMDesktop 2.1.0 | 475 to 486 MB |
| Pear Desktop 3.12.1 | 513 to 547 MB |
| YouTube Music in Chromium, one tab | 557 to 572 MB |

I measured this between 25 and 29 December 2026 on Windows 11. Every player had the same song on for a minute, nobody was signed in, and I added up the Memory column in Task Manager for every process of the program. Zenith, Aeri and limusic had a full HD window with lyrics on screen and Chromium a full HD window. Pear Desktop and YTMDesktop had their default size. An earlier test put the browser at 410 MB, so treat its number as a range.

Aeri 0.5.0 still took about 80 MB. The [release notes of 0.5.1](https://github.com/grapedjuice/aeri/releases/tag/v0.5.1) say about 27 MB on average, and I got 36 MB twice. limusic 2 also draws its own window now, but publishes no number.

## Why does YouTube Music take so much RAM?

Because of the browser. It splits its work between many processes, 13 in my test, and keeps the whole website in memory while one song plays. Apps built with Electron bring a browser of their own, so Pear Desktop ends up at about the same number as a tab.

## What makes Zenith smaller?

It’s written in Rust, draws its own window and plays through its own sound engine, so it has no website to keep in memory. When you close it to the tray, the window and the covers leave the memory and the music plays on. A window you just opened takes about 15 MB. After 30 seconds without a click it gives unused memory back to Windows and stays between 7 and 10 MB.

## When does Zenith take more?

With the mini player open next to the main window it’s about {oba} MB. Karaoke, practice mode and VST3 effects take more while they work. A web page opens only when you sign in to Google, and for a few seconds when YouTube wants a playback token.

## Will it run on an old computer?

There are builds for 32-bit Windows 10 and for Linux from 2022 or newer. If lyrics keep the processor busy, turn on Light lyrics mode in Settings, Lyrics. Windows 8.1 and older don’t work.

## How do I check the memory of a player myself?

Open Task Manager, find the player on the Processes tab and look at the Memory column. A browser or an Electron app has many processes, and you have to count all of them. The [script I use](https://github.com/tonieninja/zenith-player/blob/main/scripts/bench/README.md) measures any player on Windows the same way.
