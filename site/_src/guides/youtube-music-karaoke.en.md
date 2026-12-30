# Karaoke and synced lyrics for YouTube Music

Zenith Player shows synced lyrics from {zrodel} sources and can remove the vocals from the song you’re playing. Free, runs on your own computer, on Windows, Linux and macOS.

## How do I play a YouTube Music song without the vocals?

Play it in Zenith and click the microphone button above the lyrics. The first time it downloads a model, 74 to 486 MB depending on quality. A slider sets how much of the voice you hear. The next songs in the queue are prepared while you listen. Nothing is uploaded.

## Which quality should I pick?

Settings, Lyrics, Karaoke:

- Light: quickest, keeps backing vocals
- Balanced: removes all vocals
- Best: cleanest result, meant for a graphics card. On the processor alone a song takes longer to prepare than to play

Two of the models come from [Ultimate Vocal Remover](https://github.com/Anjok07/ultimatevocalremovergui), the third from Kimberley Jensen.

## What does karaoke need?

On Windows the Microsoft Visual C++ Redistributable, Zenith tells you if it’s missing. Preparing a song takes a lot more memory and CPU than playing, and it’s freed afterwards. Very long songs are skipped.

## Where do the lyrics come from?

{zrodla}. You set the order and can turn sources off. An .lrc file next to a local song goes first.

## Can lyrics light up word by word?

Yes, turn it on in Settings. It’s off by default because many sources have loose timing. You can also add a translation, Latin letters or furigana to each line.

## What if a song has no lyrics?

Write them in Lyrics Studio. Type or paste the words, then tap Space along with the song. Save as .lrc or send to LRCLIB, other players use it too.

## Can I see the lyrics over other windows?

Yes, there’s a transparent overlay, and a window with large lyrics for a second screen. Both are off by default.
