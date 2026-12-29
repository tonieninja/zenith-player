# YouTube Music on Linux: Ubuntu, Fedora, Arch and others

Zenith Player is a free YouTube Music app with deb, rpm, Arch and AppImage packages for x64 and ARM64. It works without a Google account, on Wayland and X11.

## How do I install a YouTube Music app on Ubuntu, Debian or Mint?

Zenith has its own apt repository, so `apt upgrade` keeps it up to date. You need Ubuntu 22.04, Debian 12 or something newer. In a terminal:

1. `sudo curl -fsSLo /etc/apt/keyrings/zenith.asc https://github.com/tonieninja/zenith-player/releases/latest/download/zenith-repo.asc`
2. `echo 'deb [signed-by=/etc/apt/keyrings/zenith.asc] https://github.com/tonieninja/zenith-player/releases/latest/download/ /' | sudo tee /etc/apt/sources.list.d/zenith.list`
3. `sudo apt update && sudo apt install zenith`

Or take the .deb from the [download section](/#pobierz) and open it.

## How do I install it on Fedora or openSUSE?

On Fedora 36 or newer there is a dnf repository:

1. `sudo curl -fsSLo /etc/yum.repos.d/zenith.repo https://zenithplayer.me/rpm/zenith.repo`
2. `sudo dnf install zenith`

On openSUSE, download the .rpm.

## What about Arch and other distributions?

For Arch there is a ready package: download the .pkg.tar.zst and run `sudo pacman -U` with its name. Everywhere else use the AppImage, or the .tar.xz with an `install.sh` inside. Zenith isn’t on Flathub or in the AUR yet.

## Does it work on Wayland?

Yes. Global hotkeys need a desktop with the GlobalShortcuts portal, so KDE Plasma 6, GNOME 48 or Hyprland. On Wayland an app can’t keep its own window on top. On KDE Plasma Zenith asks the desktop to do it for the mini player, and for GNOME, Sway and Hyprland the setting is [on the help page](/help/#linux).

## Do media keys and playerctl work?

Yes, through MPRIS. For your own key bindings use `playerctl -p zenith play-pause`, `next` and `previous`.

## How well is it tested on Linux?

I work on Windows. Before a release GitHub installs the packages in Ubuntu, Debian, Fedora and Arch containers, and a few people run Zenith on their own machines, one of them on Fedora KDE with Wayland. The {ram} MB of memory on this site was measured on Windows, and I have no number for Linux. If something breaks on yours, [open an issue](https://github.com/tonieninja/zenith-player/issues/new/choose).

## What are the other YouTube Music players for Linux?

[Pear Desktop](https://github.com/pear-devs/pear-desktop) puts the website in Electron and is in the AUR and in Solus. [Aeri](https://github.com/grapedjuice/aeri) and [limusic](https://github.com/SimoHypers/limusic) draw their own windows like Zenith does, and both have deb and rpm packages. limusic needs glibc 2.39, so Ubuntu 24.04 or newer. The [comparison](/compare/) has all four, and [this page](/limusic-alternative/) shows which systems limusic and Zenith run on.
