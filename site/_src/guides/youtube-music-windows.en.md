# How to install YouTube Music on Windows 10 and 11

Google has no YouTube Music program for Windows. You can install the website from Edge or Chrome, or use a player like Zenith Player. It’s free and needs no account or administrator rights.

## How do I install Zenith Player on Windows?

1. Download the installer from the [download section](/#windows), {exe} MB.
2. Open it. If you see Windows protected your PC, click More info, then Run anyway. The installer isn’t signed with a certificate yet.
3. Go through the installer. It installs for your user only, no administrator password.
4. Pick your language and click Start listening. Google sign-in is optional.

If the window says Smart App Control and has no Run anyway button, Windows 11 is set to block every program it doesn’t know. There are no exceptions for single programs, and turning it off can’t always be undone without a reset. I wouldn’t do that for a music player. Wait for a signed version or use another computer. More on the [help page](/help/#smartscreen-or-gatekeeper-blocks-zenith).

## Files

| Your computer | File |
| - | - |
| Most computers (Intel or AMD) | `x64-setup.exe` |
| Snapdragon laptops, Windows on ARM | `arm64-setup.exe` |
| 32-bit Windows 10 | `x86-setup.exe` |
| Can’t install programs | `portable.exe` for the same processor |
| Many computers in a company | `.msi`, from [all files](https://github.com/tonieninja/zenith-player/releases/latest) |

Not sure? Windows Settings, System, About, System type.

## From the command line

With [Scoop](https://scoop.sh):

1. `scoop bucket add zenith https://github.com/tonieninja/scoop-zenith`
2. `scoop install zenith/zenith`

## How do I install the YouTube Music website as an app?

Open music.youtube.com in Edge or Chrome, then Install in the browser’s menu. You get an icon and a window without tabs. It’s still the website, with ads unless you have Premium. It also uses as much memory as a browser: 557 to 572 MB in my test, Zenith took {ram} MB.

## Updates

It downloads new versions in the background and installs them when you close it. Same for the portable file. The .msi only tells you about them.

## Starting with Windows

Settings, System and updates, Start with the system. With Start in the tray the window stays closed until you click the icon next to the clock. Media keys work right away.

## Does it run on Windows 7 or 8.1?

No, only Windows 10 and 11. For 32-bit Windows 10 there’s the x86 installer.

## Uninstalling

Windows Settings, Apps, Installed apps, Uninstall. Settings and downloads stay unless you tick the box for deleting them. Portable: delete the .exe and the `Zenith data` folder next to it. If you used one older than 5.1.1, delete [these folders](/help/#starting-over) too.

## The sign-in window doesn’t open

It needs WebView2 from Microsoft. Windows 11 has it, some copies of Windows 10 don’t. Zenith offers to download it. Without an account you don’t need it to play music. More on the [help page](/help/).
