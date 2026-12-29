# An open source player for FLAC files and YouTube Music

Zenith Player keeps your FLAC, ALAC and WAV files in one library with YouTube Music, and can play them bit-perfect. YouTube Music itself isn’t lossless, in this player or any other.

## Is YouTube Music lossless?

No. The highest quality [Google lists](https://support.google.com/youtubemusic/answer/9076559) is 256 kb/s in AAC or Opus, and it’s for Premium. Without Premium, Zenith gets Opus at about 130 kb/s. No player can make it lossless, because YouTube doesn’t send more than that.

## How do I get lossless sound in Zenith?

From your own files or your own server. Add a folder with music, or connect Plex, Jellyfin, Navidrome or another server that speaks OpenSubsonic. When a song from YouTube Music is also among your files as FLAC, ALAC or WAV, Zenith plays your copy. You choose which one goes first.

## Which formats does it play?

FLAC, ALAC, WavPack, APE, DSD, WAV, MP3, Opus, Ogg and M4A, also a whole album in one file with a CUE sheet. It reads ReplayGain tags and plays albums without gaps.

## What does bit-perfect mean here?

The samples from the file reach your sound card unchanged, at the song’s own sample rate and bit depth. On Windows that’s WASAPI exclusive mode. On Linux Zenith opens the ALSA card directly, but this is new and nobody has tried it on a real sound card yet. An equalizer or crossfade changes the samples, so when something gets in the way Zenith tells you what.

## When is another player a better choice?

If you only play files and never stream, a player built around a local library, such as MusicBee on Windows or Strawberry on Linux, gives you more tools for tags and sorting. Zenith makes sense when you use both files and YouTube Music.
