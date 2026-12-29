# ![Open in Zenith](../assets/docs/extension.webp)

A browser extension for Chromium browsers and Firefox. On youtube.com and music.youtube.com it shows an
**Open in Zenith** button while a song or video is open, and it adds **Open in Zenith** to the right-click menu
of YouTube links on any page. Both send the song to Zenith as next in the queue, through a `zenith://play?v=<id>`
link.

Zenith needs **zenith:// links** turned on (Settings → System and updates, Windows and Linux). The browser asks once
whether it may open Zenith. If nothing answers the link, the extension opens Zenith's GitHub page instead.

## Install

The extension is not in the Chrome Web Store, and until it is on Firefox Add-ons, take `open-in-zenith-<version>.zip` from
[Releases](https://github.com/tonieninja/zenith-player/releases/latest) and unpack it:

- Chrome, Edge, Brave, Helium: `chrome://extensions`, turn on Developer mode, **Load unpacked** and pick the
  unpacked folder.
- Firefox: `about:debugging#/runtime/this-firefox`, **Load Temporary Add-on** and pick `manifest.json`. Firefox
  removes it on restart until the signed version is on Firefox Add-ons.

## What it can see

Only youtube.com and music.youtube.com, where it reads the page address to find the video. The right-click entry
appears for YouTube links anywhere, without access to the page they're on. It remembers in the browser that
Zenith has opened once, and nothing else. It sends nothing over the network; the video id goes only to Zenith on your
computer.

The texts are in `_locales/<code>/messages.json`, in the same languages as Zenith.
