# Polityka prywatności

To skrócona wersja po polsku. Pełna i wiążąca jest [wersja angielska](/privacy/), która wymienia każde połączenie osobno.

## W skrócie

- Nie ma konta Zenith, analityki ani reklam.
- Twoje dane zostają na Twoim komputerze. Na serwer autora trafiają tylko dwie rzeczy: raport po awarii albo zawieszeniu i licznik instalacji, wysyłany raz na wersję. Oba są włączone na start i oba wyłącza jeden przełącznik.
- Zenith łączy się z YouTube Music, ze źródłami tekstów i z GitHubem. Każde inne połączenie wymaga, żeby coś włączyć albo użyć danej funkcji.

## Co zostaje na komputerze

Ustawienia, ulubione, historia słuchania, pobrane utwory, zapisane okładki i teksty, wtyczki oraz dziennik do 2 MB. W dzienniku nie ma ciasteczek, tokenów, adresów e-mail ani nazwy użytkownika. Sesja prywatna nie zapisuje go na dysk.

Po zalogowaniu do Google ciasteczka sesji leżą w pliku zaszyfrowanym kontem Windows, Pękiem kluczy macOS, GNOME Keyring albo KWallet. Na Linuksie bez takiego magazynu plik nie jest zaszyfrowany i ustawienia o tym mówią. Ciasteczka trafiają tylko do Google i YouTube.

Żeby usunąć wszystko, wyloguj się i skasuj foldery Zenith. Ich ścieżki są w [wersji angielskiej](/privacy/#data-on-your-computer).

## Co Zenith wysyła bez włączania czegokolwiek

- YouTube Music i Google: Twoje zapytania, a po zalogowaniu także ciasteczka Google. YouTube wymaga tokena, zanim zacznie grać, więc Zenith otwiera pusty odtwarzacz YouTube w ukrytym oknie. Ta strona nie dostaje ciasteczek logowania.
- Źródła tekstów: tytuł, wykonawca i długość utworu. YouTube Music i Unison dostają też jego identyfikator z YouTube. Każde źródło ma osobny przełącznik.
- GitHub: sprawdzanie i pobieranie aktualizacji oraz poprawek do YouTube. Gdy GitHub nie odpowiada, Zenith pyta zenithplayer.me.

## Co działa dopiero, gdy tego użyjesz

- Połączone usługi, na przykład Last.fm, ListenBrainz, Spotify, Discord albo własny serwer z muzyką, dostają to, czego słuchasz lub o co prosisz.
- Link wklejony do wyszukiwarki i import playlist to zapytanie do serwisu, z którego pochodzi link. Rozpoznawanie utworu wysyła do Shazam odcisk dźwięku, bez nagrania.
- Pokój słuchania, pilot przez internet i wspólna biblioteka idą zaszyfrowane przez ntfy.sh albo Twój serwer. Taki pośrednik widzi adres IP, treści nie.
- Głośnik albo telewizor dostaje adres strumienia, tytuł i okładkę.
- Tłumaczenie tekstu wysyła wersy do Tłumacza Google.
- Teksty wysłane do publicznych baz i komentarze na YouTube widzą wszyscy.
- Karaoke i inne funkcje z mikrofonem liczą wszystko na komputerze. Niczego nie nagrywają i nie wysyłają.

Każda z tych usług ma własną politykę prywatności. [Pełna lista połączeń](/privacy/#network-connections) jest po angielsku.

## Raporty o awariach i licznik instalacji

Gdy Zenith się wysypie albo zawiesi na ponad 10 sekund, przy następnym starcie wysyła raport na crash.zenithplayer.me, mały serwer prowadzony przez tonieninja. Można to wyłączyć w instalatorze na Windows, na pierwszym ekranie i w ustawieniach. Sesja prywatna nigdy nie wysyła raportu.

- W raporcie jest wersja Zenith i systemu, rodzaj procesora, karty graficzne, miejsce błędu w kodzie, włączone wtyczki i 80 ostatnich wierszy dziennika bez ścieżek, linków, adresów e-mail, ciasteczek i identyfikatorów utworów. Czasem dochodzi zrzut pamięci wątku, w którym był błąd, wyczyszczony ze wszystkiego poza adresami w kodzie.
- Licznik instalacji to wersja Zenith i systemu, rodzaj procesora oraz to, czy była to nowa instalacja, czy aktualizacja. Nie ma w nim żadnego identyfikatora.
- Serwer nie zapisuje adresów IP. Raporty znikają po 30 dniach, służą tylko do naprawiania błędów i nikt ich nie sprzedaje ani nie udostępnia.

Podstawa prawna to uzasadniony interes, czyli działająca aplikacja (art. 6 ust. 1 lit. f RODO). Nic w raporcie nie wskazuje na Ciebie, więc pojedynczego raportu nie da się znaleźć ani usunąć na prośbę.

## Strona i dodatek do przeglądarki

zenithplayer.me nie ma ciasteczek ani analityki i nie wczytuje niczego z innych stron. Wyjątkiem jest strona pilota przez internet. Strona stoi na GitHub Pages, a GitHub zapisuje w dziennikach serwera adresy IP.

Dodatek Open in Zenith działa tylko na stronach YouTube i niczego nie wysyła przez sieć.

## Kontakt

privacy@zenithplayer.me (tonieninja). W Unii Europejskiej możesz też złożyć skargę do urzędu ochrony danych, w Polsce do UODO.
