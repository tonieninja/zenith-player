# ![Privacy policy](assets/docs/privacy.webp)

Last updated: 28 December 2026

Zenith is a free, open source desktop player for YouTube Music, made by one person
([tonieninja](https://github.com/tonieninja)). This page says what data the app and its website touch, where that
data goes, and how to get rid of it. The source code is public, so every line below can be checked.

## The short version

- There is no Zenith account, no analytics and no ads.
- What Zenith saves stays on your computer. Two things go to my server: a report after Zenith crashes or freezes, and
  once per version a count of the install. One switch turns both off (see [Crash reports](#crash-reports)).
- Zenith talks to YouTube Music, the lyrics sources you leave on, and GitHub for updates and YouTube fixes. Everything
  else only happens after you turn it on or use it.

## What stays on your computer

Zenith keeps its data in folders named after the app:

- Windows: `%APPDATA%\com.zenithplayer.desktop` and `%LOCALAPPDATA%\com.zenithplayer.desktop`
- Windows, portable: `Zenith data` next to the .exe, or the two folders above when it can't write there or the .exe is
  in a OneDrive folder
- Linux: `~/.local/share/com.zenithplayer.desktop`, `~/.config/com.zenithplayer.desktop` and
  `~/.cache/com.zenithplayer.desktop`
- macOS: `~/Library/Application Support/com.zenithplayer.desktop`, `~/Library/Caches/com.zenithplayer.desktop`,
  `~/Library/WebKit/com.zenithplayer.desktop` and `~/Library/Logs/com.zenithplayer.desktop`

Together they hold your settings and favorites, listening history and stats, saved offline tracks, the karaoke
model, cached covers and lyrics, window positions, plugin settings and your own plugins, and a log of recent events and errors (up to 2 MB) to help when you report a bug. Cookies, tokens, e-mail addresses,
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

| Where                                          | What                                                                                                                                                                                                             | Why                                                                          |
| ---------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------- |
| YouTube Music and Google                       | your requests, and your Google cookies if you signed in                                                                                                                                                          | music, search, your library, likes, playlists and files you choose to upload |
| Lyrics sources you leave on (Settings, Lyrics) | the title, artist and length of the song; YouTube Music and Unison also get its YouTube id                                                                                                                       | finding the lyrics                                                           |
| GitHub                                         | a request for the latest release, on start and every 6 hours, and the new version when there is one; with beta versions on, also one to zenithplayer.me (GitHub Pages)                                           | update check, and the download in the background unless you turn it off      |
| GitHub                                         | a request for a signed file with YouTube fixes, 90 seconds after the start and every 4 hours; _YouTube fixes between updates_ in Settings turns it off                                                           | playing songs again without waiting for a new version                        |
| GitHub                                         | the download of yt-dlp (about 20 MB), only when YouTube refused every built-in way of playing a song; it then asks YouTube for the song without your account. _yt-dlp as a last resort_ in Settings turns it off | playing a song that would be skipped                                         |

When GitHub doesn't give the update file or the YouTube fixes, Zenith asks zenithplayer.me for a copy.

A few seconds after the start, about every 6 hours while you listen, and sometimes before a song, Zenith opens YouTube's
empty embedded player in a hidden window, for 25 seconds at most. YouTube may want a token made by a real web page before
it streams music, and that page makes it. The page gets an identifier of your guest session or account, or the id of that
song, to make the token for, but not your sign-in cookies. It keeps its files in a folder of its own and can only open
Google's addresses.

When the mouse rests on a song, Zenith asks YouTube where to play it from and downloads its first seconds, so it starts
as soon as you click. It does that for ten songs a minute at most, and never on a metered connection or at Low quality.

The lyrics sources are LRCLib, Musixmatch, YouTube Music, LyricsPlus, Boidu, Unison, NetEase, QQ Music, Kugou,
Genius and lyrics.ovh, and each of them can be turned off.

**Only after you turn it on or use it:**

| Feature                                                                             | What goes where                                                                                                                                                                                |
| ----------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Discord                                                                             | the song you're playing, to the Discord app on your computer                                                                                                                                   |
| Last.fm, Libre.fm, ListenBrainz                                                     | the songs you play, also in other apps you pick, and your likes if you want, to your account                                                                                                   |
| Spotify                                                                             | playlists you export there, requests for lists you open or move, searches with the Spotify filter on                                                                                           |
| Playing straight from Spotify                                                       | a sign-in with your Spotify account, then a request for each Spotify song you play or queue up next; songs are not kept here                                                                   |
| Playlist import, a song link pasted in the search                                   | a request about the link you paste, to Spotify, Apple Music (also for a Shazam link), Shazam, Deezer or TIDAL                                                                                  |
| Webhook                                                                             | the song you're playing, to the address you enter                                                                                                                                              |
| Phone remote                                                                        | encrypted state and commands, to devices on your network; pairing with the code beats a PIN alone                                                                                              |
| Cast                                                                                | the stream address, to your Chromecast, Google TV, DLNA receiver or AirPlay TV                                                                                                                 |
| Karaoke and practice mode                                                           | downloads of the models from GitHub or Hugging Face and of ONNX Runtime from NuGet; songs stay here                                                                                            |
| Internet remote, Play Anywhere                                                      | encrypted state, commands, songs and your computer's name, via ntfy.sh or your server; it sees your IP, not the content                                                                        |
| Lyrics translation                                                                  | the lyric lines, to Google Translate                                                                                                                                                           |
| YouTube Music history                                                               | the songs you play, to your YouTube Music history after half of each song (signed in only)                                                                                                     |
| Headphone correction                                                                | your search in the AutoEq index on GitHub, and the download of the profile you pick                                                                                                            |
| Listening Room                                                                      | the song, its position and your computer's name, encrypted, via ntfy.sh or your server to your guests                                                                                          |
| Google sign-in on Windows                                                           | one download of WebView2 from Microsoft, only when Windows doesn't have it and after you press OK                                                                                              |
| Your own server                                                                     | searches, streams and what you play, to your Plex, Jellyfin, Navidrome or OpenSubsonic server, or to bandcamp.com if you connect it                                                            |
| Plex sign-in                                                                        | the code you confirm on plex.tv, and a request for the list of your servers                                                                                                                    |
| Concerts in search                                                                  | the search text, and the recordings you play, to archive.org                                                                                                                                   |
| Concerts of an artist                                                               | the artist's name, to Songkick, which opens in your browser                                                                                                                                    |
| Live radio                                                                          | the station name or country you look for, to radio-browser.info; the station's server sees your IP address, like in a browser                                                                  |
| Cast from YouTube Music                                                             | the queue and its position, through YouTube, like a TV; the phone sees it under the name Zenith                                                                                                |
| Shared library                                                                      | your favorites, collections, tags, ratings, history, podcast positions and own lyrics, encrypted, via ntfy.sh or your server to your other computers; the server keeps them for up to 12 hours |
| Discord voice channel                                                               | the music you play, to the channel you pick, through your own Discord bot                                                                                                                      |
| Send to LRCLIB                                                                      | the lyrics you wrote with the title, artist, album and length; anyone can read them there                                                                                                      |
| Plugin store                                                                        | a request for the list and the plugins and themes you install, to GitHub                                                                                                                       |
| Proxy                                                                               | everything above, through the server you enter                                                                                                                                                 |
| Similar artists, sorting the queue by genre, smart playlists with a genre or a year | the artist and title of the songs they look at, or the names of your top artists, to Deezer                                                                                                    |
| SponsorBlock                                                                        | the first 4 characters of a hash of the video id                                                                                                                                               |
| Thumbs down count                                                                   | the id of each song you open in Now playing, to Return YouTube Dislike                                                                                                                         |
| Recognize a song                                                                    | an audio fingerprint of what other apps play, to Shazam, when you press it; the recording stays here                                                                                           |

The local API, the MCP server, your own plugins and voice ducking, which listens to the microphone to lower the music while you
talk, send nothing anywhere and record nothing. Skip AI music downloads a signed list from ailist.flow-tube.org at most once a
day, and Japanese romanization its dictionary from jsDelivr once.

Each of these services has its own privacy policy, which applies to what you send them.

## Crash reports

When Zenith crashes or freezes for more than 10 seconds, it notes this in the log, and the next
start sends a report to `crash.zenithplayer.me`, a small server run by tonieninja. This is on until you turn it off,
in the Windows installer, on the first screen or in Settings; a private session never sends one. After an update from
4.x Zenith asks first, and sends nothing until you say yes.

A report holds the Zenith version, the system name and version, the processor type, the names of the graphics
cards, where in the code it failed, the plugins you have on, and the 80 log lines before the crash with paths,
links, e-mail addresses, cookies and song, playlist and file ids taken out. For a crash in native code or a
freeze it also holds a minidump of the one thread that failed (up to 512 KB). Before it's sent, everything but code
addresses is wiped from that thread's stack and registers, and a dump that can't be cleaned is deleted.

The server doesn't log IP addresses, and reports carry no account, name or device id. Each report is deleted after
30 days. A summary (version, system, graphics card, place in the code and how often it happened) goes to a private
Discord channel that only tonieninja can read. Reports are used only to find and fix bugs, and are never sold or
shared.

Once per version, the same switch also sends a count: the Zenith version, the system name and version, the
processor type and whether this is a new install or an update. The server only adds it to a daily total; there is
no id, so it can't tell two computers apart or follow one over time.

The legal basis is legitimate interest in keeping the app working (GDPR Art. 6(1)(f)). Because nothing in a report
or count points to you, a single one can't be found or deleted on request; turning the switch off stops both for
good.

## The website

The website, zenithplayer.me, is a static page hosted on GitHub Pages. It sets no cookies and runs no analytics,
and its pages load nothing from other sites, with one exception: the internet remote page (zenithplayer.me/remote)
connects to ntfy.sh or the server you set, and shows covers from YouTube's image servers. GitHub keeps server logs, including IP addresses, as described in the
[GitHub privacy statement](https://docs.github.com/site-policy/privacy-policies/github-general-privacy-statement).
Downloads come from GitHub Releases under the same terms.

## The browser extension

The Open in Zenith extension runs only on youtube.com and music.youtube.com, where it reads the page address to
find the video, and it reads a YouTube link when you choose Open in Zenith from its right-click menu. It
remembers in the browser that Zenith has opened once, and nothing else. It sends nothing over the network: the video
id goes only to Zenith on your computer, through a `zenith://` link. If Zenith isn't there, it opens Zenith's GitHub
page in a new tab.

## Children

Zenith doesn't knowingly collect personal data from anyone, including children; crash reports are built so they
don't point to a person.

## Changes

Changes to this policy go into this file, and [its history](https://github.com/tonieninja/zenith-player/commits/main/PRIVACY.md) shows every edit.

## Contact

Zenith and the crash report server are run by tonieninja. Privacy questions go to privacy@zenithplayer.me, other
questions to [GitHub issues](https://github.com/tonieninja/zenith-player/issues), and security problems to the
private report form described in [SECURITY.md](.github/SECURITY.md). If you live in the EU, you can also complain to
your data protection authority.

Zenith is an independent project, not affiliated with, endorsed by or sponsored by Google or YouTube.
