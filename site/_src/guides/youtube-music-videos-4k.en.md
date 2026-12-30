# YouTube Music videos in 1080p and 4K on a computer

Zenith Player plays music videos in up to 1080p, 1440p, 4K or 8K on Windows, and up to 720p on macOS and Linux. It starts in 360p, so you have to turn a higher quality on once.

## How do I turn on 1080p or 4K?

1. Open Settings, Language and look, Player, and find Picture quality.
2. Pick the highest quality you want. For 4K and 8K, Zenith first tells you how much more memory it needs.
3. Play a song and switch from Audio to Video in the player. F11 fills the screen with it.

## Why isn’t my video in 4K?

Most music videos on YouTube were never uploaded in 4K, and older ones often stop at 1080p or lower. The setting is a limit, so Zenith takes the best version that exists below it.

The other reason is your graphics card. If it can’t keep up, Zenith loads the video one step lower and shows a message saying so.

## What does my computer need?

A graphics card that decodes VP9 or AV1, the two formats YouTube uses above 1080p. Zenith asks the card which of them it knows and loads that one, so there’s nothing to set. With neither, you still get 1080p in H.264. The card does the decoding, so the processor has little to do. I tested it on a Radeon RX 6600 XT, and I haven’t been able to try Intel or NVIDIA cards yet. If it goes wrong on yours, [open an issue](https://github.com/tonieninja/zenith-player/issues).

## How much memory does it take?

In 1080p and 1440p Zenith stays under 60 MB in the Memory column of Task Manager. 4K and 8K can take more while the video plays, and Zenith gives it back when the video ends. If you only listen, none of this applies: with the video off, a song takes about 9 MB.

## Do I need an account or Premium for it?

No. Music videos play without signing in, 4K included.

## Can I watch the video and the lyrics together?

In the window, yes: the synced lyrics scroll next to the picture. Full screen leaves only the video. There’s also a short silent loop from the video that can replace the cover, if a whole video is too much.
