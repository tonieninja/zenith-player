# ![Privacy policy](assets/docs/privacy.webp)

Last updated: 30 December 2026

This covers the Zenith desktop app, zenithplayer.me and the browser extension. All of it is made by one person,
[tonieninja](https://github.com/tonieninja), and the source is public.

## Summary

- No Zenith account, no analytics, no ads.
- Your data stays on your computer, with two exceptions: a report after a crash or freeze, and an install count once per
  version. Both go to my server, both are on by default, one switch turns them off ([crash reports](#crash-reports)).
- Zenith connects to YouTube Music, the lyrics sources you leave on, and GitHub (updates and YouTube fixes). Anything
  else needs you to turn it on or use it.

## Data on your computer

- Windows: `%APPDATA%\com.zenithplayer.desktop` and `%LOCALAPPDATA%\com.zenithplayer.desktop`
- Windows, portable: `Zenith data` next to the .exe. If it can't write there, or the .exe is in a OneDrive folder, the two
  folders above
- Linux: `~/.local/share/com.zenithplayer.desktop`, `~/.config/com.zenithplayer.desktop` and
  `~/.cache/com.zenithplayer.desktop`
- macOS: `~/Library/Application Support/com.zenithplayer.desktop`, `~/Library/Caches/com.zenithplayer.desktop`,
  `~/Library/WebKit/com.zenithplayer.desktop` and `~/Library/Logs/com.zenithplayer.desktop`

What's in them: settings, favorites, listening history and stats, downloads, the karaoke model, cached covers and lyrics,
window positions, plugin settings, your own plugins, and a log (up to 2 MB).

The log never contains cookies, tokens, e-mail addresses, your user name or stream addresses. It can contain the ids of songs
you play, except in a private session, which isn't logged to disk. It stays on your computer unless you paste it somewhere.

After you sign in, Zenith keeps your Google session cookies in an encrypted file. On Windows it's encrypted with your
Windows account (DPAPI), on macOS and Linux with a key from the Keychain, GNOME Keyring or KWallet. A copy of the folder isn't
enough to use the session. Linux without a keyring: the file is not encrypted, only your user can read it, and
_Settings → Account and services_ says so. Cookies are sent to Google and YouTube only.

Stored the same way: the list of accounts if you have more than one (only if you choose to stay signed in), Last.fm,
ListenBrainz and Spotify sign-ins, the proxy address, and keys of paired phones and computers.

Signing in from a browser profile reads that browser's cookie file locally and keeps only the Google and YouTube cookies.

To delete everything, sign out and remove the folders above.

## Network connections

**Always:**

| Where | What | Why |
| - | - | - |
| YouTube Music and Google | your requests, plus your Google cookies if you're signed in | music, search, library, likes, playlists, uploads |
| Lyrics sources you leave on (Settings, Lyrics) | title, artist and length of the song; YouTube Music and Unison also get its YouTube id | lyrics |
| GitHub | request for the latest release on start and every 6 hours, and the new version if there is one. With beta versions on, also zenithplayer.me (GitHub Pages) | updates; the background download can be turned off |
| GitHub | request for a signed file with YouTube fixes, 90 seconds after start and every 4 hours. Off switch: _YouTube fixes between updates_ | playback fixes without a new version |
| GitHub | yt-dlp (about 20 MB), only when YouTube refused every built-in way of playing a song. It asks YouTube without your account. Off switch: _yt-dlp as a last resort_ | songs that would be skipped |

If GitHub doesn't return the update file, the YouTube fixes or the plugin store list, Zenith asks zenithplayer.me for a copy.

Playback token: YouTube may want a token made by a real web page before it streams. To get one, Zenith opens YouTube's empty
embedded player in a hidden window for up to 25 seconds. That happens shortly after start, about every 6 hours of listening, and
sometimes before a song. The page gets an identifier of your guest session or account, or the song id. It doesn't get your
sign-in cookies, has its own folder for files and can only open Google's addresses.

Preloading: when you hover a song, Zenith asks YouTube for its address and downloads the first seconds. At most ten songs a
minute, never on a metered connection or at Low quality.

Lyrics sources: LRCLib, Musixmatch, YouTube Music, LyricsPlus, Boidu, Unison, NetEase, QQ Music, Kugou, Genius and
lyrics.ovh. Each has its own switch.

**Only if you turn it on or use it:**

| Feature | What goes where |
| - | - |
| Discord | current song, to the Discord app on your computer |
| Last.fm, Libre.fm, ListenBrainz | songs you play (also in other apps you pick) and optionally likes, to your account |
| Spotify | playlists you export, requests for lists you open or move, searches with the Spotify filter |
| Playing straight from Spotify | a sign-in with your Spotify account, then a request for each Spotify song you play or queue next. Songs aren't kept |
| Playlist import, song link pasted in the search | a request about that link to Spotify, Apple Music (also for Shazam links), Shazam, Deezer or TIDAL |
| Webhook | current song, to the address you enter |
| Phone remote | encrypted state and commands, to devices on your network. Pairing with the code is safer than a PIN alone |
| Cast | stream address, to your Chromecast, Google TV, DLNA receiver or AirPlay TV |
| Karaoke and practice mode | model downloads from GitHub or Hugging Face, ONNX Runtime from NuGet. Songs aren't uploaded |
| Internet remote, Play Anywhere | encrypted state, commands, songs and your computer's name, via ntfy.sh or your server. The relay sees your IP, not the content |
| Lyrics translation | lyric lines, to Google Translate |
| YouTube Music history | songs you play, to your YouTube Music history, after half of each one (signed in only) |
| Headphone correction | your search in the AutoEq index on GitHub and the profile you pick |
| Listening Room | song, position and your computer's name, encrypted, via ntfy.sh or your server to your guests |
| Google sign-in on Windows | WebView2 download from Microsoft, only if Windows doesn't have it and you press OK |
| Your own server | searches, streams and what you play, to your Plex, Jellyfin, Navidrome or OpenSubsonic server, or bandcamp.com if connected |
| Plex sign-in | the code you confirm on plex.tv, and a request for your server list |
| Concerts in search | search text and the recordings you play, to archive.org |
| Concerts of an artist | artist name, to Songkick, opened in your browser |
| Live radio | station name or country, to radio-browser.info. The station sees your IP address |
| Cast from YouTube Music | queue and position, through YouTube, like a TV. The phone sees the name Zenith |
| Shared library | favorites, collections, tags, ratings, history, podcast positions and own lyrics, encrypted, via ntfy.sh or your server to your other computers. The server keeps them up to 12 hours |
| Discord voice channel | music you play, to the channel you pick, through your own bot |
| Send to LRCLIB | lyrics you wrote with title, artist, album and length. These are public |
| Plugin store | requests for the list and for plugins and themes you install, to GitHub |
| Proxy | everything above, through the server you enter |
| Similar artists, sorting the queue by genre, smart playlists with a genre or a year | artist and title of those songs, or names of your top artists, to Deezer |
| SponsorBlock | first 4 characters of a hash of the video id |
| Thumbs down count | id of each song you open in Now playing, to Return YouTube Dislike |
| Recognize a song | audio fingerprint of what other apps play, to Shazam, when you press it. The recording isn't sent |

The local API, the MCP server, your own plugins and voice ducking (it listens to the microphone to lower the music while you
talk) send and record nothing. Skip AI music downloads a signed list from ailist.flow-tube.org, once a day at most. Japanese
romanization downloads a dictionary from jsDelivr, once.

These services have their own privacy policies.

## Crash reports

If Zenith crashes or freezes for more than 10 seconds, the next start sends a report to `crash.zenithplayer.me`, a small
server run by tonieninja. On by default. You can turn it off in the Windows installer, on the first screen or in Settings. A private
session never sends one. After an update from 4.x Zenith asks first and sends nothing until you agree.

What's in a report:

- Zenith version, system name and version, processor type, graphics cards
- where in the code it failed and which plugins were on
- the last 80 log lines, without paths, links, e-mail addresses, cookies or song, playlist and file ids
- for native crashes and freezes, a minidump of the thread that failed (up to 512 KB). Everything except code addresses is wiped
  from its stack and registers first, and a dump that can't be cleaned is deleted

No account, name or device id. The server doesn't log IP addresses. Reports are deleted after 30 days. A summary (version, system,
graphics card, place in the code, how often) goes to a private Discord channel only tonieninja can read. Reports are only used to
fix bugs, never sold or shared.

The install count has the same switch. It's sent once per version: Zenith version, system name and version, processor type, new
install or update. The server adds it to a daily total. There's no id, so it can't tell two computers apart or follow one
over time.

Legal basis: legitimate interest in keeping the app working, GDPR Art. 6(1)(f). Nothing in a report or count points to you, so I
can't find or delete a single one on request. Turning the switch off stops both.

## Website

zenithplayer.me is a static site on GitHub Pages. No cookies, no analytics, nothing loaded from other sites. One exception: the
internet remote page (zenithplayer.me/remote) connects to ntfy.sh or your server and shows covers from YouTube's image servers.
GitHub keeps server logs with IP addresses, see the
[GitHub privacy statement](https://docs.github.com/site-policy/privacy-policies/github-general-privacy-statement). Downloads
come from GitHub Releases, same terms.

## Browser extension

Open in Zenith runs only on youtube.com and music.youtube.com. It reads the page address to find the video, or the YouTube link you
right-click. It stores one thing in the browser: that Zenith has opened once. Nothing goes over the network, the video id is passed
to Zenith through a `zenith://` link. If Zenith isn't there, it opens the GitHub page in a new tab.

## Children

Zenith doesn't knowingly collect personal data from anyone, children included. Crash reports don't point to a person.

## Changes

They go into this file, see [its history](https://github.com/tonieninja/zenith-player/commits/main/PRIVACY.md).

## Contact

- Privacy: privacy@zenithplayer.me (tonieninja, who also runs the crash report server)
- Anything else: [GitHub issues](https://github.com/tonieninja/zenith-player/issues)
- Security problems: private report form, see [SECURITY.md](.github/SECURITY.md)

If you live in the EU, you can also complain to your data protection authority.

Zenith is an independent project, not affiliated with, endorsed by or sponsored by Google or YouTube.
