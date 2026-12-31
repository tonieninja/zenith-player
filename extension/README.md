# ![Open in Zenith](../assets/docs/extension.webp)

Extension for Chromium browsers and Firefox. Adds an _Open in Zenith_ button on youtube.com and music.youtube.com, and the same entry in
the right-click menu of YouTube links on any page. The song goes next in the queue, through a `zenith://play?v=<id>` link.

Turn on _zenith:// links_ in Zenith first (Settings → System and updates, Windows and Linux). The browser asks once if it may open Zenith.
If nothing answers, you get Zenith's GitHub page instead.

## Install

- Firefox: [Open in Zenith](https://addons.mozilla.org/firefox/addon/open-in-zenith/) on Firefox Add-ons
- Chrome, Edge, Brave, Helium: not in a store. Download `open-in-zenith-<version>.zip` from
  [Releases](https://github.com/tonieninja/zenith-player/releases/latest) and unpack it. Then `chrome://extensions`, Developer mode
  on, _Load unpacked_, pick the folder

## Permissions

Reads the page address on youtube.com and music.youtube.com to find the video. The right-click entry works on links anywhere, without access
to the page they're on. Stores one thing in the browser: that Zenith has opened once. Nothing is sent over the network, the video id only
goes to Zenith on your computer.

Texts: `_locales/<code>/messages.json`, same languages as Zenith.
