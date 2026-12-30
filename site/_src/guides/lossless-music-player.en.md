# Open source player for FLAC files and YouTube Music

Zenith Player keeps your FLAC, ALAC and WAV files in one library with YouTube Music and can play them bit-perfect. YouTube Music itself isn’t lossless in any player.

## Is YouTube Music lossless?

No. The highest quality [Google lists](https://support.google.com/youtubemusic/answer/9076559) is 256 kb/s AAC or Opus, with Premium. Without Premium, Zenith gets Opus at about 130 kb/s. A player can’t add quality YouTube doesn’t send.

## How do I get lossless sound in Zenith?

Add a folder with music, or connect Plex, Jellyfin, Navidrome or another OpenSubsonic server. If you have a YouTube Music song as FLAC, ALAC or WAV, Zenith plays your copy. You choose which source goes first.

## Which formats does it play?

FLAC, ALAC, WavPack, APE, DSD, WAV, MP3, Opus, Ogg and M4A. Whole albums in one file with a CUE sheet too. ReplayGain tags are read, albums are gapless.

## What does bit-perfect mean here?

Samples from the file go to the sound card unchanged, at the song’s own sample rate and bit depth. Windows: WASAPI exclusive mode. Linux: Zenith opens the ALSA card directly, but that’s new and nobody has tried it on a real sound card yet. An equalizer or crossfade changes the samples. If something gets in the way, Zenith tells you what.

## When is another player a better choice?

If you only play files. MusicBee on Windows or Strawberry on Linux have more tools for tags and sorting.
