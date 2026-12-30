# YouTube Music videos in 1080p and 4K on a computer

Zenith Player plays music videos in up to 8K on Windows and 720p on macOS and Linux. The default is 360p, a higher quality has to be turned on once.

## How do I turn on 1080p or 4K?

1. Settings, Language and look, Player, Picture quality.
2. Pick the highest quality you want. For 4K and 8K Zenith first tells you how much more memory it needs.
3. Play a song and switch from Audio to Video in the player. F11 for full screen.

## Why isn’t my video in 4K?

Most music videos were never uploaded in 4K, older ones often stop at 1080p or lower. The setting is a maximum, you get the best version below it.

Or your graphics card can’t keep up. Zenith loads the video one step lower then and tells you.

## What does my computer need?

Above 1080p, a graphics card that decodes VP9 or AV1. Zenith checks which one it supports, nothing to set. With neither you still get 1080p in H.264. The card does the decoding, so CPU use is low. I tested it on a Radeon RX 6600 XT. Intel and NVIDIA cards are untested, so [open an issue](https://github.com/tonieninja/zenith-player/issues) if something’s wrong.

## How much memory does it take?

1080p and 1440p stay under 60 MB in the Memory column of Task Manager. 4K and 8K can take more, it’s freed when the video ends. Without video a song takes about 9 MB.

## Do I need an account or Premium for it?

No, not even for 4K.

## Can I watch the video and the lyrics together?

In the window, yes. Full screen shows only the video. There’s also an option for a short silent loop from the video in place of the cover.
