# YouTube Music app for Mac

Google has no YouTube Music app for the Mac. You can add the website to the Dock or use an unofficial player. Kaset needs macOS 15.4 or newer, Zenith Player works from macOS 11.

## Which YouTube Music player should I use on a Mac?

| Feature | [Kaset](https://github.com/sozercan/kaset) 0.16.1 | Zenith Player {wersja} |
| - | - | - |
| Needs | macOS 15.4 or newer | macOS 11 or newer |
| Made with | Swift, plays the website through WebKit | Rust, own sound engine |
| Siri, Shortcuts and AppleScript | Yes | No |
| Local FLAC and MP3 files | Not in its README | Yes |
| Equalizer | 6 bands | 15 bands, headphone profiles |
| Notarized by Apple | No | No |
| License | MIT | AGPL-3.0 |

Kaset’s column is from its README, 28 December 2026. I make Zenith and don’t own a Mac. GitHub builds and tests the Mac version, I have never run it on a real one. If your macOS is new enough, try Kaset first. Zenith is for older Macs, or if you use it on Windows or Linux too.

## How do I install Zenith Player on a Mac?

[Homebrew](https://brew.sh): `brew install --cask tonieninja/tap/zenith-player`. Without it:

1. Download the .dmg from the [download section](/#mac), {dmg} MB, same file for every Mac.
2. Open it and drag Zenith to Applications.
3. Open Zenith once. macOS says it can’t check it, close that message.
4. System Settings, Privacy & Security, scroll down, Open Anyway.

## Why does macOS block it?

Apple only checks apps from paid developer accounts, and I don’t have one. Same with Homebrew. If you’re fine with Terminal, `xattr -dr com.apple.quarantine /Applications/Zenith.app` does the same as the steps above.

## How do I put the YouTube Music website in the Dock?

Safari on macOS 14 or newer: open music.youtube.com, then File, Add to Dock. Chrome: Install in the browser’s menu. It’s the same website with the same ads, in its own window.

## What doesn’t work on a Mac?

Song recognition and scrobbling for other apps (macOS doesn’t let programs see what others play), VST3 effects, bit-perfect output. Synced lyrics, karaoke, equalizer, downloads and the phone remote are there.

## Something is broken. Where do I report it?

[GitHub issues](https://github.com/tonieninja/zenith-player/issues/new/choose). Mac reports help a lot, I can’t see those problems myself.
