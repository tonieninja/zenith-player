# YouTube Music als Desktop-App für Windows, Linux und Mac

Von Google gibt es keine Desktop-App für YouTube Music. Du kannst die Website aus dem Browser installieren oder einen inoffiziellen Player nehmen. Hier sind acht, einer davon (Zenith Player) ist von mir.

## Gibt es eine offizielle YouTube Music App für den PC?

Nein, nur die Website. In Chrome oder Edge music.youtube.com öffnen und im Browsermenü „Installieren“ wählen. Du bekommst ein eigenes Fenster und ein Symbol, es läuft aber weiter im Browser. Anleitung in der [Google-Hilfe](https://support.google.com/youtubemusic/answer/9231765).

## Inoffizielle Programme

| Programm | Was es ist | Systeme | Lizenz |
| - | - | - | - |
| [Pear Desktop](https://github.com/pear-devs/pear-desktop) | YouTube-Music-Website in Electron, rund 40 Plugins | Windows, Linux, macOS | MIT |
| [YouTube Music Desktop App](https://github.com/ytmdesktop/ytmdesktop) | Website in Electron | Windows, Linux, macOS | GPL-3.0 |
| [Aeri](https://github.com/grapedjuice/aeri) (früher ytm-rs) | Rust, eigenes Fenster | Windows, Linux, macOS | GPL-3.0 |
| [limusic](https://github.com/SimoHypers/limusic) | Rust, eigenes Fenster | Windows, Linux, macOS 15+ auf Apple silicon | GPL-3.0 |
| [Metrolist](https://github.com/MetrolistGroup/Metrolist) | Eine App für Android, iOS und PC | Windows 10+, Linux, macOS 15+ | GPL-3.0 |
| [YTubic](https://github.com/NUber-dev/YTubic) | Eigene Oberfläche in der Web-Ansicht des Systems (Tauri) | Windows 10+, Linux und macOS als Beta | GPL-3.0 |
| [SimpMusic](https://github.com/maxrave-dev/SimpMusic) | Eine App für Android, iOS und PC, noch Beta | Windows, Linux, macOS 15+ | GPL-3.0 |
| [Zenith Player](https://github.com/tonieninja/zenith-player) | Rust, eigenes Fenster und eigene Audio-Engine | Windows 10+, Linux, macOS 11+ | AGPL-3.0 |

Alle kostenlos und Open Source. Zenith, Aeri, limusic und Pear Desktop [im Vergleich](/de/compare/).

## Welche YouTube Music App soll ich nehmen?

- Die Website genau so, wie Google sie macht: Pear Desktop
- Dieselbe App auch auf dem Handy: Metrolist oder SimpMusic, für Android auch limusic und Aeri
- Wenig RAM oder FLAC-Dateien und YouTube Music in einer Mediathek: Zenith. Bei offenem Fenster unter Windows 11 rund {ram} MB ([Messung](/de/compare/#pomiar))

## Kann ich YouTube Music am PC kostenlos und ohne Werbung hören?

Mit Zenith ja, auch ohne Premium und ohne Konto. Die Nutzungsbedingungen von YouTube erlauben keine inoffiziellen Programme, das ist also dein eigenes Risiko. Offiziell geht es mit YouTube Music Premium.

## Muss ich mich anmelden?

Nein. Ohne Konto bleiben gespeicherte Songs, Alben und Playlists auf deinem Computer. Mit Google-Anmeldung kommen Mediathek, Likes und Playlists aus YouTube Music dazu.

## Linux und Mac

Linux: deb, rpm, Arch und AppImage, x64 und ARM64. macOS ab 11: eine .dmg für Apple silicon und Intel. Ich habe keinen Mac. GitHub baut und testet diese Version, selbst gestartet habe ich sie nie.

## Portable Version

Unter Windows eine .exe für 64-Bit, 32-Bit oder ARM. Einstellungen, Playlists und Downloads liegen im Ordner daneben, beides passt auf einen USB-Stick. An einem anderen Computer musst du dich nur neu anmelden. Unter Linux nimmst du das AppImage, die Einstellungen bleiben im Home-Ordner.
