# YouTube Music on Linux: Ubuntu, Fedora, Arch and others

Zenith Player is a free YouTube Music app for Linux. deb, rpm, Arch and AppImage packages, x64 and ARM64, Wayland and X11. No Google account needed.

## How do I install a YouTube Music app on Ubuntu, Debian or Mint?

There’s an apt repository, updates come with `apt upgrade`. Ubuntu 22.04, Debian 12 or newer.

1. `sudo curl -fsSLo /etc/apt/keyrings/zenith.asc https://github.com/tonieninja/zenith-player/releases/latest/download/zenith-repo.asc`
2. `echo 'deb [signed-by=/etc/apt/keyrings/zenith.asc] https://github.com/tonieninja/zenith-player/releases/latest/download/ /' | sudo tee /etc/apt/sources.list.d/zenith.list`
3. `sudo apt update && sudo apt install zenith`

Or download the .deb from the [download section](/#pobierz).

## How do I install it on Fedora or openSUSE?

Fedora 36 or newer, dnf repository:

1. `sudo curl -fsSLo /etc/yum.repos.d/zenith.repo https://zenithplayer.me/rpm/zenith.repo`
2. `sudo dnf install zenith`

openSUSE: download the .rpm.

## What about Arch and other distributions?

Arch: download the .pkg.tar.zst and run `sudo pacman -U` with its name. Anything else: AppImage, or the .tar.xz with an `install.sh` inside. Not on Flathub or in the AUR yet.

## Does it work on Wayland?

Yes. Global hotkeys need the GlobalShortcuts portal (KDE Plasma 6, GNOME 48, Hyprland). Apps can’t keep their own windows on top on Wayland. On KDE Plasma Zenith asks the desktop to do it for the mini player. For GNOME, Sway and Hyprland see the [help page](/help/#linux).

## Do media keys and playerctl work?

Yes, through MPRIS. For your own key bindings: `playerctl -p zenith play-pause`, `next`, `previous`.

## How well is it tested on Linux?

I work on Windows. Before a release GitHub installs the packages in Ubuntu, Debian, Fedora and Arch containers, and a few people run Zenith on their own machines, one of them on Fedora KDE with Wayland. The {ram} MB on this site was measured on Windows, I don’t have a Linux number. If something breaks, [open an issue](https://github.com/tonieninja/zenith-player/issues/new/choose).

## What are the other YouTube Music players for Linux?

- [Pear Desktop](https://github.com/pear-devs/pear-desktop): website in Electron, in the AUR and Solus
- [Aeri](https://github.com/grapedjuice/aeri): own window, deb and rpm
- [limusic](https://github.com/SimoHypers/limusic): own window, deb and rpm, needs glibc 2.39 (Ubuntu 24.04 or newer)

[Comparison of all four](/compare/), [systems limusic and Zenith run on](/limusic-alternative/).
