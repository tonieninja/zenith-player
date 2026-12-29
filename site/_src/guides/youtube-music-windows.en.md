# YouTube Music for Windows 10 and 11: how to install it

Google has no YouTube Music program for Windows. You can install its website from Edge or Chrome, or a player such as Zenith Player, which is free and needs neither an account nor administrator rights.

## How do I install Zenith Player on Windows?

1. Download the installer from the [download section](/#windows). It’s {exe} MB.
2. Open it. If a blue window says Windows protected your PC, click More info, then Run anyway. It shows up because the installer isn’t signed with a certificate yet.
3. Go through the installer. It installs Zenith for your user only, so Windows doesn’t ask for an administrator password.
4. Pick your language and click Start listening. Signing in to Google can wait, or never happen.

## Which file should I download?

| Your computer | File |
| - | - |
| Most computers, with an Intel or AMD processor | `x64-setup.exe` |
| Snapdragon laptops and other Windows on ARM | `arm64-setup.exe` |
| Old computers with 32-bit Windows 10 | `x86-setup.exe` |
| One where you can’t install programs | the `portable.exe` for the same processor |
| Many computers in a company | the `.msi`, from [all files](https://github.com/tonieninja/zenith-player/releases/latest) |

If you don’t know the processor, look at System type in Windows Settings, System, About.

## Can I install it from the command line?

With [Scoop](https://scoop.sh), run these two:

1. `scoop bucket add zenith https://github.com/tonieninja/scoop-zenith`
2. `scoop install zenith/zenith`

## How do I install the YouTube Music website as an app?

Open music.youtube.com in Edge or Chrome and choose Install in the browser’s menu. You get an icon and a window without tabs, but it’s still the website: with ads unless you pay for Premium, and with the memory of a browser. In my test that was 557 to 572 MB, and Zenith took {ram} MB.

## How does Zenith Player update?

New versions download in the background and install when you close Zenith, also in the portable file. The .msi only tells you about them.

## How do I start YouTube Music together with Windows?

In Zenith open Settings, System and updates, and turn on Start with the system. Start in the tray below it keeps the window closed until you click the icon next to the clock. Media keys and the media panel of Windows work right away.

## Does it run on Windows 7 or 8.1?

No, it needs Windows 10 or 11. On an old computer with 32-bit Windows 10 take the x86 installer.

## How do I remove it?

Uninstall Zenith in Windows Settings, Apps, Installed apps. Your settings and downloads stay unless you tick the box for deleting them. With the portable file, delete the .exe and the `Zenith data` folder next to it. If you used one older than 5.1.1, delete [these folders](/help/#starting-over) too.

## The sign-in window doesn’t open. What now?

It needs WebView2 from Microsoft. Windows 11 has it, some copies of Windows 10 don’t, and Zenith offers to download it. Playing without an account works either way. More fixes are on the [help page](/help/).
