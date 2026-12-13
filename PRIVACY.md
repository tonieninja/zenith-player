# Privacy policy

Last updated: 11 December 2026

Zenith is a free, open source desktop player for YouTube Music, made by one person
([tonieninja](https://github.com/tonieninja)). This page says what data the app and its website touch, where that
data goes, and how to get rid of it. The source code is public, so every line below can be checked.

## The short version

- There is no Zenith account, no Zenith server, no telemetry, no analytics and no ads.
- Everything Zenith saves stays on your computer.
- Zenith talks to YouTube Music, the lyrics sources you leave on, and GitHub for updates. Everything else only
  happens after you turn it on.

## What stays on your computer

Zenith keeps its data in folders named after the app:

- Windows: `%APPDATA%\com.zenithplayer.desktop` and `%LOCALAPPDATA%\com.zenithplayer.desktop` (the portable
  build uses the same ones)
- Linux: `~/.local/share/com.zenithplayer.desktop`, `~/.config/com.zenithplayer.desktop` and
  `~/.cache/com.zenithplayer.desktop`
- macOS: `~/Library/Application Support/com.zenithplayer.desktop`, `~/Library/Caches/com.zenithplayer.desktop`,
  `~/Library/WebKit/com.zenithplayer.desktop` and `~/Library/Logs/com.zenithplayer.desktop`

Together they hold your settings and favorites, listening history and stats, saved offline tracks, the karaoke
model, cached covers and lyrics, window positions, plugin settings and your own plugins, the web view's own data,
and a log of recent events and errors (up to 2 MB) to help when you report a bug. Cookies, tokens, e-mail addresses,
your user name and stream addresses are removed before anything is logged; the ids of songs you play can be in it,
except in a private session, which isn't logged to disk. The log leaves your computer only if you paste it somewhere.

When you sign in, Zenith keeps your Google session cookies so you don't have to sign in again. The file is
encrypted: on Windows with your Windows account (DPAPI), on macOS and Linux with a key kept in the Keychain, GNOME
Keyring or KWallet, so a backup of the folder doesn't give the session away. A Linux system without a keyring
keeps the file unencrypted and readable only by your user; _Settings → Account and services_ says so. The
cookies are only sent to Google and YouTube. With more than one account, the list of accounts is kept the same
way, and only when you choose to stay signed in. So are the Last.fm, ListenBrainz and Spotify sign-ins, the
proxy address and the keys of paired phones and computers.

Signing in from a browser profile reads that profile's cookie file on this computer and keeps only the Google
and YouTube cookies from it.

To delete everything: sign out in the app, then remove the folders above.

## What leaves your computer

**Always, while you use the app:**

| Where                                          | What                                                                                                                                                                   | Why                                                                          |
| ---------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------- |
| YouTube Music and Google                       | your requests, and your Google cookies if you signed in                                                                                                                | music, search, your library, likes, playlists and files you choose to upload |
| Lyrics sources you leave on (Settings, Lyrics) | the title, artist and length of the song                                                                                                                               | finding the lyrics                                                           |
| GitHub                                         | a request for the latest release, on start and every 6 hours, and the new version when there is one; with beta versions on, also one to zenithplayer.me (GitHub Pages) | update check, and the download in the background unless you turn it off      |

The lyrics sources are LRCLib, Musixmatch, YouTube Music, LyricsPlus, Boidu, Unison, NetEase, QQ Music, Kugou,
Genius and lyrics.ovh, and each of them can be turned off.

**Only after you turn it on:**

| Feature                         | What goes where                                                                                      |
| ------------------------------- | ---------------------------------------------------------------------------------------------------- |
| Discord                         | the song you're playing, to the Discord app on your computer                                         |
| Last.fm, Libre.fm, ListenBrainz | the songs you play, also in other apps you pick, and your likes if you want, to your account         |
| Spotify                         | your playlists, when you export them there; a request for playlists and likes you move from it       |
| Playlist import                 | a request for the page of the link you paste, to Spotify, Apple Music, Deezer or TIDAL               |
| Webhook                         | the song you're playing, to the address you enter                                                    |
| Phone remote                    | the player state, to devices on your own network that you pair with the code                         |
| Cast                            | the stream address, to your Chromecast, Google TV, DLNA receiver or AirPlay TV                       |
| Karaoke                         | one download of the model from GitHub and ONNX Runtime from NuGet; songs are processed here          |
| Internet remote, Play Anywhere  | encrypted state, commands and songs, via ntfy.sh or your server; it sees your IP, not the content    |
| Lyrics translation              | the lyric lines, to Google Translate                                                                 |
| YouTube Music history           | the songs you play, to your YouTube Music history after half of each song (signed in only)           |
| Headphone correction            | your search in the AutoEq index on GitHub, and the download of the profile you pick                  |
| Listening Room                  | the song and its position, only within Zenith on this computer; it doesn't reach other computers yet |
| Proxy                           | everything above, through the server you enter; the WebView2 component may still contact Microsoft   |
| Local API and MCP server        | nothing; it answers only on 127.0.0.1 and only with the token                                        |
| Your own plugins                | nothing; they run with no file, network or window access                                             |
| Similar artists                 | the names of your top artists, to Deezer                                                             |
| Sort queue by genre             | the artist and title of the next songs in your queue, to Deezer                                      |
| SponsorBlock                    | the first 4 characters of a hash of the video id                                                     |
| Thumbs down count               | the id of each song you open in Now playing, to Return YouTube Dislike                               |
| Skip AI music                   | downloads a signed list from ailist.flow-tube.org, at most once a day; nothing is sent               |
| Japanese romanization           | downloads its dictionary from jsDelivr once; nothing is sent                                         |
| Recognize a song                | an audio fingerprint of what other apps play, to Shazam, when you press it; the recording stays here |
| Voice ducking                   | uses the microphone on your computer to lower the music while you talk; nothing is recorded or sent  |

Each of these services has its own privacy policy, which applies to what you send them.

## The website

The website, zenithplayer.me, is a static page hosted on GitHub Pages. It sets no cookies and runs no analytics,
and its pages load nothing from other sites, with two exceptions: the internet remote page (zenithplayer.me/remote)
connects to ntfy.sh or the server you set, and shows covers from YouTube's image servers, and the page a Chromecast
opens (zenithplayer.me/cast) loads Google's Cast script and the cover of the song. GitHub keeps server logs, including IP addresses, as described in the
[GitHub privacy statement](https://docs.github.com/site-policy/privacy-policies/github-general-privacy-statement).
Downloads come from GitHub Releases under the same terms.

## The browser extension

The Open in Zenith extension runs only on youtube.com and music.youtube.com, where it reads the page address to
find the video, and it reads a YouTube link when you choose Open in Zenith from its right-click menu. It stores
nothing and sends nothing over the network: the video id goes only to Zenith on your computer, through a
`zenith://` link.

## Children

Zenith doesn't collect personal data from anyone, including children.

## Changes

Changes to this policy go into this file, and [its history](https://github.com/tonieninja/zenith-player/commits/main/PRIVACY.md) shows every edit.

## Contact

Questions go to [GitHub issues](https://github.com/tonieninja/zenith-player/issues), and security problems to
the private report form described in [SECURITY.md](.github/SECURITY.md).

Zenith is an independent project, not affiliated with, endorsed by or sponsored by Google or YouTube.
