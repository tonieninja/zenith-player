# Łatki w skopiowanych skrzynkach

## i-slint-backend-winit 1.19.1

- `renderer/bands.rs` (nowy) i `renderer/sw.rs`, `lib.rs`: na Windows renderer programowy rysuje tylko zmienione
  piksele, wierszami, do pasa 64 wierszy i kopiuje go BitBlt prosto na powierzchnię okna trzymaną przez DWM.
  Bez tego softbuffer trzyma w procesie bufor wielkości okna (4K = 33 MB). Pomiar 18.12: okno 1080p 21,7 → 14,2 MB,
  4K 63,2 → 32,7 MB, CPU bez zmian. Skutek uboczny: tryb wierszy pomija elementy `Path`, więc ikony są obrazkami.
- Przy aktualizacji Slinta: skopiować nową wersję, przenieść te trzy zmiany (szukać „Zenith:”), zmierzyć ponownie.

## Odsłonięty obszar (renderer/sw.rs)

Pasy nie trzymają kopii okna, więc gdy Windows zgłasza nieaktualny obszar (`GetUpdateRect`, np. okno wróciło zza
krawędzi ekranu), klatka idzie jako `NewBuffer`, czyli w całości.

## Lustra prostokątów okna (renderer/bands.rs, renderer/sw.rs, lib.rs)

`mirror(id, hwnd, Some(rect))` każe pasom kopiować piksele prostokąta okna przy każdym jego przerysowaniu;
`mirror_take` oddaje kopię, gdy się zmieniła, a `on_mirror` woła się po takiej klatce. Menu i okna nad szyną tekstu
(app/src/menu.rs) pokazuje kompozytor jako taką kopię, bo szyna leży nad treścią okna. Nowe lustro wymusza raz pełne
przerysowanie, żeby kopia nie zaczynała się od pustych pikseli. Szukać „Zenith:”.

## Przezroczyste okno (renderer/bands.rs, lib.rs)

Pasy wymuszają pełną alfę pikseli, bo DWM bez rozmycia za oknem i tak jej nie używa. `translucent(true)` to wyłącza:
przy szkle Mica/Acrylic (app/src/chrome.rs) piksele idą z alfą premultiplikowaną, a puste rozmycie za oknem każe
DWM ją uwzględnić. Zmiana stanu wymusza pełne przerysowanie. Szukać „Zenith:”.
`translucent_window(hwnd, true)` robi to samo dla jednego okna (nakładka z tekstem nad pulpitem, app/src/overlay.rs),
bez ruszania głównego okna.

## Ikona paska zadań (winitwindowadapter.rs)

Ikona okna ustawiona, zanim winit utworzy okno, szła tylko do atrybutu `window_icon` (WM_SETICON ICON_SMALL), więc
pasek zadań i Alt+Tab nie miały dużej ikony. Teraz trafia też do `with_taskbar_icon`, jak przy istniejącym oknie.
Szukać „Zenith:”.

## Komponenty poza ekranem (lib.rs)

`offscreen(|| Komponent::new())` tworzy komponent z `MinimalSoftwareWindow` zamiast okna winit. Piksele daje
`Window::take_snapshot()`, tym samym rendererem co reszta UI; z tego są kafelki warstw kompozytora (tekst piosenki).

## i-slint-renderer-software 1.19.1

- `draw_functions.rs`, `text_coverage`: pokrycie glifów jasnego tekstu przez krzywą ^(1/2,4) przy mieszaniu.
  swash daje pokrycie liniowe, a WebView2 miesza krawędzie liter prawie w świetle liniowym, więc ten sam napis
  był o ~29% cieńszy niż we wzorcu (wycinki „Explore” i „Library” w pasku bocznym). Ciemny tekst bez zmian, do
  kalibracji przy jasnym motywie. Szukać „Zenith:”.
- `draw_functions.rs`, `draw_texture_line`: obraz RGB/RGBA rysowany w innej skali niż 1 jest próbkowany dwuliniowo
  (środki pikseli, premultiplied alfa), jak w przeglądarce. Najbliższy sąsiad szarpał powiększenie okładki karty
  przy hover i cofanie okładki przy pauzie. Obrazy w skali 1 idą starą, szybką ścieżką. Test `bilinear_*`.
- `draw_functions.rs`, `radial_runs` i `draw_radial_runs`, pole `runs` w `scene.rs`: gradient radialny jest liczony raz
  na klatkę jako pierścienie jednego koloru, a wiersz to kilka odcinków zamiast pierwiastka na każdy piksel. Dwie
  poświaty tła zajmowały większość klatki przewijania 1920x1080. Bufor RGB565 z ditheringiem idzie starą drogą.
  Test `radial_runs_match_every_pixel`.
- `draw_functions.rs`, `blend_argb` i `blend_argb_slice` (SSE2, wołane z `renderer/sw.rs` backendu): cztery piksele naraz
  zamiast kanał po kanale, wynik co do bitu ten sam. Test `argb_blending_matches_the_channels`.

## i-slint-core 1.19.1

- `textlayout/sharedparley/shaping.rs`: każdy napis dostaje wariację `opsz` równą rozmiarowi czcionki w pikselach
  logicznych, tak jak `font-optical-sizing: auto` w Chromium. Bez tego Segoe UI Variable zostaje na domyślnym 10,5
  i duże napisy mają inne odstępy: tytuł karty Głównej (44 px) był w jednej linii o 6,5 px szerszy, w drugiej o 4 px
  węższy niż we wzorcu. Szukać „Zenith:”.
- `textlayout/sharedparley/draw.rs` i `sharedparley.rs`: `zenith_probe_arm`/`zenith_probe_take`. Po uzbrojeniu
  najbliższe rysowanie tekstu zapisuje prostokąty wierszy i pozycje kursora parley dla podanych bajtów. Wymazywanie
  karaoke (app/src/karaoke.rs) potrzebuje ich tak jak `measureRows` i `wordMarks` w LyricKaraokeText.tsx, a Slint
  nie udostępnia geometrii tekstu. Bez uzbrojenia nic się nie liczy.

## Kółko myszy (winitwindowadapter.rs)

Na Windows ząbek kółka przewija o 100/3 px na linię razy `SPI_GETWHEELSCROLLLINES`, jak Chromium (domyślnie
100 px). Slint brał stałe 60 px i ignorował ustawienie systemu. Inne systemy bez zmian. Szukać „Zenith:”.

## StyledText: interlinia i linki (i-slint-compiler, i-slint-core 1.19.1)

- `i-slint-compiler/builtin_elements.rs` i `i-slint-core/items/text.rs`: `StyledText` dostaje `line-height-factor`
  jak `Text`, bo komentarze w „Co gra” mają `line-height: 1.45`. Kompilator jest skopiowany bez `tests/` i `benches/`
  (i bez ich wpisów w Cargo.toml); działa tylko przy budowaniu.
- `i-slint-core/textlayout/sharedparley/shaping.rs`: link w `StyledText` bez podkreślenia, jak `.comment-time`.
  Linków używają tylko czasy w komentarzach. Szukać „Zenith:”.

## Powiększenie interfejsu (winitwindowadapter.rs, lib.rs)

`set_zoom(z)` mnoży skalę systemu przy tworzeniu okna i przy każdej zmianie DPI; rozmiary logiczne idące do winit
rosną o ten sam mnożnik. Aplikacja po zmianie wysyła `ScaleFactorChanged` z `skala systemu × z`, więc okno zostaje
tej samej wielkości, a treść układa się od nowa (jak zoom WebView). Szukać „Zenith:”.

## Okno odbite dla pisma od prawej (i-slint-core, i-slint-renderer-software, i-slint-backend-winit)

`i_slint_core::set_mirrored(true)` odbija okna w poziomie dla arabskiego. Slint nie ma układu od prawej, a przerabianie
każdego widoku oznaczałoby dwa układy do utrzymania. Układ, trafienia myszy i `absolute-position` zostają takie same;
odbijane jest tylko to, co przechodzi przez granicę okna:

- `partial_renderer.rs` (`mirrored`) i `SceneBuilder::mirror`: każdy element rysuje się po drugiej stronie okna, ale jego
  wnętrze (litery, obrazek) nie jest odwrócone. Odbite są też brudne obszary, zaokrąglone przycięcia, promienie rogów,
  gradienty liniowe i przesunięcie cienia.
- `sharedparley/layout.rs`: wyrównanie `left`/`start` znaczy prawą stronę. Pola tekstowe i linki przeliczają punkt myszy.
- `winitwindowadapter.rs`: pozycja myszy i dotyku liczona od prawej, przewijanie w poziomie z przeciwnym znakiem,
  miejsce okienka IME; `accesskit.rs`: prostokąty dla czytnika ekranu.
- `renderer/sw.rs` (`turned`): po zmianie strony dwie pełne klatki.

Warstwy kompozytora i surowe zdarzenia winit leżą poza Slintem, więc odbija je aplikacja (`layers::flip_x`). Szukać „Zenith:”.
