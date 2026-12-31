# Program do YouTube Music na komputer (Windows, Linux, Mac)

Google nie ma programu YouTube Music na komputer. Można zainstalować stronę z przeglądarki albo użyć nieoficjalnego odtwarzacza. Tu jest osiem, jeden z nich (Zenith Player) robię ja.

## Czy jest oficjalny program YouTube Music na komputer?

Nie, tylko strona. W Chrome albo Edge otwórz music.youtube.com i wybierz „Zainstaluj” w menu przeglądarki. Dostaniesz osobne okno i ikonę, ale to dalej działa w przeglądarce. Opis w [pomocy Google](https://support.google.com/youtubemusic/answer/9231765).

## Programy nieoficjalne

| Program | Co to jest | Systemy | Licencja |
| - | - | - | - |
| [Pear Desktop](https://github.com/pear-devs/pear-desktop) | Strona YouTube Music w Electronie, ok. 40 wtyczek | Windows, Linux, macOS | MIT |
| [YouTube Music Desktop App](https://github.com/ytmdesktop/ytmdesktop) | Strona w Electronie | Windows, Linux, macOS | GPL-3.0 |
| [Aeri](https://github.com/grapedjuice/aeri) (dawniej ytm-rs) | Rust, własne okno | Windows, Linux, macOS | GPL-3.0 |
| [limusic](https://github.com/SimoHypers/limusic) | Rust, własne okno | Windows, Linux, macOS 15+ na Apple silicon | GPL-3.0 |
| [Metrolist](https://github.com/MetrolistGroup/Metrolist) | Jeden program na Androida, iOS i komputer | Windows 10+, Linux, macOS 15+ | GPL-3.0 |
| [YTubic](https://github.com/NUber-dev/YTubic) | Własny interfejs w systemowym silniku przeglądarki (Tauri) | Windows 10+, Linux i macOS w wersji beta | GPL-3.0 |
| [SimpMusic](https://github.com/maxrave-dev/SimpMusic) | Jeden program na Androida, iOS i komputer, w wersji beta | Windows, Linux, macOS 15+ | GPL-3.0 |
| [Zenith Player](https://github.com/tonieninja/zenith-player) | Rust, własne okno i silnik dźwięku | Windows 10+, Linux, macOS 11+ | AGPL-3.0 |

Wszystkie darmowe i otwarte. Zenith, Aeri, limusic i Pear Desktop są w [tabeli porównawczej](/pl/compare/).

## Który program do YouTube Music wybrać?

- Dokładnie ta strona, którą robi Google: Pear Desktop
- Ten sam program w telefonie: Metrolist albo SimpMusic, a na Androida też limusic i Aeri
- Małe zużycie pamięci albo pliki FLAC i YouTube Music w jednej bibliotece: Zenith. Około {ram} MB na Windows 11 z otwartym oknem ([jak mierzyłem](/pl/compare/#pomiar))

## Czy da się słuchać YouTube Music na komputerze za darmo i bez reklam?

W Zenith tak, bez Premium i bez konta. Regulamin YouTube nie pozwala na nieoficjalne programy, więc na własne ryzyko. Oficjalnie bez reklam jest YouTube Music Premium.

## Czy muszę się logować?

Nie. Bez konta zapisane piosenki, albumy i playlisty zostają na komputerze. Po zalogowaniu do Google dochodzi biblioteka, polubienia i playlisty z YouTube Music.

## Linux i Mac

Linux: deb, rpm, Arch i AppImage, x64 i ARM64. macOS 11 i nowsze: jeden .dmg na Apple silicon i Intela. Nie mam Maca. Tę wersję buduje i testuje GitHub, sam nigdy jej nie uruchomiłem.

## Wersja bez instalacji

Na Windows to jeden plik .exe na 64 bity, 32 bity albo ARM. Ustawienia, playlisty i pobrane utwory są w folderze obok, więc jedno i drugie zmieścisz na pendrivie. Na innym komputerze trzeba się tylko zalogować od nowa. Na Linuksie weź AppImage, ustawienia trzyma w katalogu domowym.
