# YouTube Music als Desktop-App für Windows, Linux und Mac

Google bietet keine Desktop-App für YouTube Music an. Du kannst die Website aus dem Browser installieren oder einen inoffiziellen Player nehmen. Hier sind sechs davon, einen davon, Zenith Player, mache ich.

## Gibt es eine offizielle YouTube Music App für den PC?

Nein. Am Computer setzt Google auf die Website. Öffne in Chrome oder Edge music.youtube.com und wähle im Menü des Browsers die Installation. Die Seite bekommt ein eigenes Fenster und ein Symbol, läuft aber weiter im Browser. Google beschreibt das in [seiner Hilfe](https://support.google.com/youtubemusic/answer/9231765).

## Die inoffiziellen Programme

| Programm | Was es ist | Systeme | Lizenz |
| - | - | - | - |
| [Pear Desktop](https://github.com/pear-devs/pear-desktop) | Die Website von YouTube Music in Electron, mit rund 40 Plugins | Windows, Linux, macOS | MIT |
| [YouTube Music Desktop App](https://github.com/ytmdesktop/ytmdesktop) | Die Website in Electron | Windows, Linux, macOS | GPL-3.0 |
| [Aeri](https://github.com/grapedjuice/aeri), früher ytm-rs | Eigenes Fenster, in Rust geschrieben | Windows, Linux, macOS | GPL-3.0 |
| [limusic](https://github.com/SimoHypers/limusic) | Eigenes Fenster, in Rust geschrieben | Windows, Linux, macOS 15+ auf Apple silicon | GPL-3.0 |
| [Metrolist](https://github.com/MetrolistGroup/Metrolist) | Eine App für Android, iOS und den Computer | Windows 10+, Linux, macOS 15+ | GPL-3.0 |
| [Zenith Player](https://github.com/tonieninja/zenith-player) | Eigenes Fenster und eigene Audio-Engine, in Rust geschrieben | Windows 10+, Linux, macOS 11+ | AGPL-3.0 |

Alle sechs sind kostenlos und quelloffen. Zenith, Aeri, limusic und Pear Desktop stehen [Funktion für Funktion](/de/compare/) nebeneinander.

## Welche YouTube Music App soll ich nehmen?

Wenn du genau die Website von Google willst, nimm Pear Desktop. Wenn du dasselbe Programm auch auf dem Handy möchtest, sieh dir Metrolist an, für Android auch limusic und Aeri. Zenith passt, wenn der Player den ganzen Tag läuft und wenig Arbeitsspeicher brauchen soll, oder wenn deine FLAC-Dateien und YouTube Music in eine Bibliothek gehören. Mit offenem Fenster sind es unter Windows 11 rund {ram} MB ([so habe ich gemessen](/de/compare/#pomiar)).

## Kann ich YouTube Music am PC kostenlos und ohne Werbung hören?

Zenith spielt ohne Werbung, ohne Premium und ohne Konto. Die Nutzungsbedingungen von YouTube erlauben keine inoffiziellen Programme, du tust das also auf eigenes Risiko. Der Weg, den Google erlaubt, ist YouTube Music Premium.

## Muss ich mich anmelden?

Nein. Ohne Anmeldung bleiben die Songs, Alben und Playlists, die du speicherst, auf deinem Computer. Nach der Anmeldung bei Google zeigt Zenith deine Bibliothek, Likes und Playlists aus YouTube Music.

## Läuft es unter Linux und auf dem Mac?

Ja. Für Linux gibt es Pakete als deb, rpm, für Arch und als AppImage, für x64 und ARM64. Für macOS 11 oder neuer gibt es eine .dmg für Apple silicon und Intel. Ich habe keinen Mac, deshalb baut und prüft GitHub diese Version, und ich habe sie nie selbst gestartet.

## Gibt es eine Version ohne Installation?

Unter Windows ja: eine portable .exe für 64-Bit, 32-Bit oder ARM. Einstellungen, Playlists und Downloads liegen in einem Ordner daneben. Nimm beides auf einem USB-Stick mit, auf einem anderen Computer musst du dich nur neu anmelden. Unter Linux ist es das AppImage, dessen Einstellungen in deinem Home-Ordner bleiben.
