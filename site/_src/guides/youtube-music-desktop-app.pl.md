# Program do YouTube Music na komputer: co wybrać

Google nie robi programu YouTube Music na komputer. Możesz zainstalować stronę z przeglądarki albo użyć nieoficjalnego odtwarzacza. Tu jest sześć takich programów, a jeden z nich, Zenith Player, robię ja.

## Czy jest oficjalny program YouTube Music na komputer?

Nie ma. Na komputerze Google proponuje stronę. W Chrome albo Edge otwórz music.youtube.com i wybierz w menu przeglądarki instalację. Strona dostanie własne okno i ikonę, ale dalej działa w przeglądarce. Google opisuje to w [swojej pomocy](https://support.google.com/youtubemusic/answer/9231765).

## Programy nieoficjalne

| Program | Co to jest | Systemy | Licencja |
| - | - | - | - |
| [Pear Desktop](https://github.com/pear-devs/pear-desktop) | Strona YouTube Music w Electronie i około 40 wtyczek | Windows, Linux, macOS | MIT |
| [YouTube Music Desktop App](https://github.com/ytmdesktop/ytmdesktop) | Strona w Electronie | Windows, Linux, macOS | GPL-3.0 |
| [Aeri](https://github.com/grapedjuice/aeri), dawniej ytm-rs | Własne okno, napisane w Ruście | Windows, Linux, macOS | GPL-3.0 |
| [limusic](https://github.com/SimoHypers/limusic) | Własne okno, napisane w Ruście | Windows, Linux, macOS 15+ na Apple silicon | GPL-3.0 |
| [Metrolist](https://github.com/MetrolistGroup/Metrolist) | Jeden program na Androida, iOS i komputer | Windows 10+, Linux, macOS 15+ | GPL-3.0 |
| [Zenith Player](https://github.com/tonieninja/zenith-player) | Własne okno i własny silnik dźwięku, napisane w Ruście | Windows 10+, Linux, macOS 11+ | AGPL-3.0 |

Wszystkie sześć jest darmowych i ma otwarty kod. Zenith, Aeri, limusic i Pear Desktop są porównane [funkcja po funkcji](/pl/compare/).

## Który program do YouTube Music wybrać?

Jeśli chcesz dokładnie tę stronę, którą zrobił Google, weź Pear Desktop. Jeśli zależy ci na tym samym programie w telefonie, zobacz Metrolist, a na Androida też limusic i Aeri. Zenith pasuje wtedy, gdy odtwarzacz działa cały dzień i ma brać mało pamięci, albo gdy twoje pliki FLAC i YouTube Music mają być w jednej bibliotece. Z otwartym oknem zajmuje około {ram} MB pamięci na Windows 11 ([jak to zmierzyłem](/pl/compare/#pomiar)).

## Czy da się słuchać YouTube Music na komputerze za darmo i bez reklam?

Zenith gra bez reklam, bez Premium i bez konta. Regulamin YouTube nie pozwala na nieoficjalne programy, więc robisz to na własne ryzyko. Droga, na którą pozwala Google, to YouTube Music Premium.

## Czy muszę się logować?

Nie. Bez logowania piosenki, albumy i playlisty, które zapiszesz, zostają na twoim komputerze. Po zalogowaniu do Google Zenith pokazuje twoją bibliotekę, polubienia i playlisty z YouTube Music.

## Czy działa na Linuksie i na Macu?

Tak. Na Linuksa są paczki deb, rpm, Arch i AppImage, na x64 i ARM64. Na macOS 11 lub nowszy jest jeden plik .dmg dla Apple silicon i Intela. Nie mam Maca, więc tę wersję buduje i sprawdza GitHub, a sam nigdy jej nie uruchomiłem.

## Czy jest wersja bez instalacji?

Na Windows tak: jeden przenośny plik .exe na komputery 64-bitowe, 32-bitowe albo ARM. Ustawienia, playlisty i pobrane utwory leżą w folderze obok niego, więc bierzesz jedno i drugie na pendrive, a na innym komputerze tylko logujesz się od nowa. Na Linuksie weź AppImage, który trzyma ustawienia w katalogu domowym.
