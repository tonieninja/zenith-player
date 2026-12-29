# YouTube Music on a Mac: which app to install

Google has no YouTube Music app for the Mac. You can put the website in the Dock or use an unofficial player: Kaset is made for macOS 15.4 and newer, and Zenith Player runs from macOS 11 up.

## Which YouTube Music player should I take on a Mac?

| What | [Kaset](https://github.com/sozercan/kaset) 0.16.1 | Zenith Player {wersja} |
| - | - | - |
| Needs | macOS 15.4 or newer | macOS 11 or newer |
| Made with | Swift, plays the website through WebKit | Rust, with a sound engine of its own |
| Siri, Shortcuts and AppleScript | Yes | No |
| Your own FLAC and MP3 files | Not in its README | Yes |
| Equalizer | 6 bands | 15 bands and headphone profiles |
| Notarized by Apple | No | No |
| License | MIT | AGPL-3.0 |

Kaset’s column comes from its README on 28 December 2026. I make Zenith and I don’t own a Mac, so take that into account: GitHub builds and tests the Mac version, and I have never run it on a real one. If your macOS is new enough, try Kaset first. Zenith is there for older Macs, and for people who use it on Windows or Linux too.

## How do I install Zenith Player on a Mac?

With [Homebrew](https://brew.sh), run `brew install --cask tonieninja/tap/zenith-player`. Without it:

1. Download the .dmg from the [download section](/#mac). It’s {dmg} MB, one file for every Mac.
2. Open it and drag Zenith to Applications.
3. Open Zenith once. macOS says it can’t check it, so close that message.
4. Go to System Settings, Privacy & Security, scroll down and click Open Anyway.

## Why does macOS block it?

Apple checks only programs whose author pays for a developer account, and I don’t. Homebrew doesn’t change that. If you’re comfortable with Terminal, `xattr -dr com.apple.quarantine /Applications/Zenith.app` does the same as the steps above.

## How do I put the YouTube Music website in the Dock?

In Safari on macOS 14 or newer, open music.youtube.com and choose File, Add to Dock. In Chrome, choose Install in the browser’s menu. You get a window of its own, with the same website and the same ads as in a tab.

## What doesn’t work on a Mac?

Song recognition and scrobbling for other apps, because macOS doesn’t let programs see what others play. VST3 effects and bit-perfect output are missing too. Synced lyrics, karaoke, the equalizer, downloads and the phone remote are in.

## Something is broken. Where do I say so?

In [a GitHub issue](https://github.com/tonieninja/zenith-player/issues/new/choose). Reports from Macs help the most, because I can’t see these problems myself.
