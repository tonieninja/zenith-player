# Łatki w skopiowanych skrzynkach

## i-slint-backend-winit 1.19.1

- `renderer/bands.rs` (nowy) i `renderer/sw.rs`, `lib.rs`: na Windows renderer programowy rysuje tylko zmienione
  piksele, wierszami, do pasa 64 wierszy i kopiuje go BitBlt prosto na powierzchnię okna trzymaną przez DWM.
  Bez tego softbuffer trzyma w procesie bufor wielkości okna (4K = 33 MB). Pomiar: okno 1080p 21,7 → 14,2 MB,
  4K 63,2 → 32,7 MB, CPU bez zmian. Skutek uboczny: tryb wierszy pomija elementy `Path`, więc ikony są obrazkami.
- Przy aktualizacji Slinta: skopiować nową wersję, przenieść te trzy zmiany (szukać „Zenith:”), zmierzyć ponownie.

## Klatka na kilku wątkach (renderer/pool.rs, bands.rs, sw.rs; renderer-software: api.rs, lib.rs, scene.rs)

`SoftwareRenderer::prepare()` składa scenę na wątku okna, a `PreparedFrame::draw(wiersze, bufor)` rysuje jej część;
`render_by_line` to te dwa kroki po kolei. Na każde 400 tys. pikseli do narysowania (`PreparedFrame::area`) przypada jeden
wątek, a po ciężkiej klatce jeden na każde 1,5 ms jej malowania ze wszystkich wątków (`needed`), najwyżej cztery. Liczą
kolejne pasy po 64 wiersze, a jeden z nich kopiuje do okna gotowe i dolicza pas, gdy żaden nie
czeka (który: „Malowanie obok”). Bufor ma pas na wątek i jeden zapasowy. Poza Windows części trafiają prosto do bufora okna.
Wątek bez wolnego pasa śpi do następnej kopii (`room`, `more`). Dawniej kręcił się w miejscu, przy przewijaniu listy ponad
jedną trzecią swojego czasu, bo kopiowanie do okna trwa tyle co malowanie. Pomiar, 1080p przy 200 Hz: przewijanie listy
98 → 78% jednego rdzenia, czas klatki bez zmian.
Pas z kilkoma prostokątami idzie do okna jednym `BitBlt` z obszarem przycięcia: każde wywołanie to ok. 11 µs, a prostokąt 2 µs.
Test `a_frame_drawn_in_parts_is_the_same_frame`. Pomiar, 1080p przy 200 Hz: klatka przewijania Głównej 5,7 → 4,7 ms.
Liczbę pasów wybiera `Bands::lanes` dla każdej klatki, a sekundę po ostatniej dużej (`CALM` w sw.rs) bufor znika i mała
klatka zakłada jeden pas. Pomiar, 1080p w spoczynku: 2,34 → 0,47 MB, klatki przewijania bez zmian.
DC okna pasy trzymają od założenia do końca, jak softbuffer: `GetDC` w każdej klatce zajmował 0,15–0,25 ms. Szerokość pasa
jest wielokrotnością 128 pikseli (`STEP`), bo przy rozciąganiu okna każdy krok zakładał bufor od nowa.
Puste wektory narysowanej sceny (`spare`, `keep`, `Scene::recycle`) bierze następna klatka: rosły i znikały w każdej, co
przy ruchu myszy zajmowało ok. 0,1 ms. Test `the_next_scene_takes_over_empty_vectors`.

Klatkę ponad 1,2 mln pikseli (`WHOLE`) wątek zaczyna liczyć 1,5 ms przed odświeżeniem (`AHEAD`), a pierwszy pas oddaje
dopiero po nim. Sama trwa 5-6 ms, więc na ekranie 200 Hz ruszona po odświeżeniu nie zdążała na następne.

## Okno na macOS (renderer/strips.rs, sw.rs, winitwindowadapter.rs)

softbuffer daje na każdą klatkę pusty bufor (`age` = 0) i jeden obraz wielkości okna, więc słupki przy utworze (13 × 12 px,
30 razy na sekundę) rysowały całe okno i wysyłały je do karty: przy 4K ok. 1 GB na sekundę (#17). `Strips` dzieli okno na
warstwy po 32 wiersze i oddaje tylko te, których dotyka zmiana. Warstwy leżą w warstwie softbuffera, bo ona pilnuje
rozmiaru i skali okna. Pas ma do trzech buforów `IOSurface` w sRGB: pisze do tego, którego system już nie czyta. Obraz
z pamięci (`CGImage`) system przerysowywał na kolory ekranu na procesorze, co zajmowało tyle, co całe malowanie okna.
Okno z ramką ma przezroczysty pasek i treść na całej wysokości (`with_fullsize_content_view`), a przyciski ustawia `app/src/platform/macos.rs`.

Pasy leżą od góry tylko wtedy, gdy warstwa okna ma odwróconą geometrię: widok winit bywa odwrócony, a warstwa nie, więc
`Strips` porównuje jedno z drugim. Rozmiar pasa liczy się ze skali ekranu, nie ze skali Slinta, w której jest powiększenie
interfejsu.

## Zegar klatek (frame_throttle.rs) i postęp animacji (i-slint-core properties_animations.rs)

Odstęp klatek liczony w nanosekundach i zgrany z odświeżaniem ekranu, bo pełne milisekundy dawały przy 144 Hz 6 ms
zamiast 6,944. Postęp animacji ma ułamek milisekundy: ucięty chwiał krokiem ruchu o 20% przy 200 Hz.

## Rytm klatek (frame_throttle.rs, winitwindowadapter.rs)

Klatka ruszała razem z odświeżeniem, więc każda dłuższa niż odstęp (5 ms przy 200 Hz) traciła swoje. Teraz `Pace` rusza ją
tak, żeby piksele trafiły do okna zaraz po odświeżeniu. Pierwsza klatka po wejściu nadal idzie od razu. `drawn()` woła
`WinitWindowAdapter::draw` po złożeniu klatki. Siatkę odświeżeń ustawia numer właśnie wysyłanej linii (`Screen`,
D3DKMTGetScanLine). `DwmGetCompositionTimingInfo` zna tylko główny
ekran, a po bezruchu przez ok. 100 ms podawał odstęp do 17% za długi i fazę z błędem do 1 ms. Linię czyta co 50 ms wątek
`zenith-clock`, a po ruchu czeka 10 s na następny (`SPARE`), bo pojedyncze przerysowania, np. sekunda w pasku, otwierały
sterownik i wątek od nowa po kilka razy na sekundę. Gdy inny program zajmuje kartę graficzną, pytanie trwa do 100 ms (pomiar w pętli
200 Hz: 427 ms przestojów w 4 minuty, próba kontrolna bez sterownika 18 ms).

- `phase`: przy 200 Hz piksele mają być gotowe 1 ms po odświeżeniu, a nie w połowie odstępu, więc na dłuższą klatkę
  zostają 4 ms zamiast 2,5. Na ekranach do 125 Hz zostaje połowa odstępu.
- `LEAD`: składanie rusza co najmniej 4 ms przed chwilą z `phase`. Po lekkich klatkach (2 ms) średnia kazała czekać do
  ostatniej chwili, a cięższa po nich, zwykle dwa razy dłuższa, omijała odświeżenie. W scenariuszu i na 16 stronach
  zostaje teraz co najmniej 1 ms zapasu, wcześniej bywało 0,3. Oddanie pikseli i tak wstrzymuje `not_before`, a pierwsza
  klatka po wejściu nadal nie czeka. Przypadek w teście `frames_near_the_usual_time_keep_every_refresh`.
- `not_before` (bands.rs): malowanie nie zaczyna się przed swoim odświeżeniem, bo klatka gotowa za wcześnie zastąpiłaby
  poprzednią, zanim ekran ją pokaże.
- `frame_due`: klatka jest już wezwana, a okno jej nie złożyło. Szyna tekstu rysuje wtedy kolejny wiersz dopiero po niej,
  bo dwa albo trzy kroki z rzędu (po 2–3 ms) zabierały jej odświeżenie.
  Czeka też klatka po pustej: puste bez czekania kończyły się coraz bliżej odświeżenia i co kilka klatek jedno omijały
  (koniec przewijania listy, build z 28.12 przed poprawką). Test `a_frame_after_an_unchanged_one_still_waits_for_its_refresh`.
- `Line::vblank` podaje chwilę, w której DWM czyta okna, a nie samo odświeżenie: `startTime` z `DCompositionGetStatistics`
  to 0,23–0,33 ms po linii 0, u co dziesiątej klatki 0,7–1 ms. Mała klatka po czekaniu była gotowa 0,02–0,1 ms po linii 0,
  więc zastępowała poprzednią przed pokazaniem. Stąd 0,25 ms w zegarze i `LATE` dla klatek malowanych przez wątek okna.
- `Pace::after` i `shown` liczą, które odświeżenie zajęła już oddana klatka. Połowa malowania zamiast jego końca jest celowa,
  a dalej niż o odstęp `after` nie sięga, bo klatki, które nic nie pokazały, przesuwałyby następną o dziesiątki ms.
- `shown` (bands.rs) podaje, kiedy klatka była w oknie. Praca zlecona po niej (`after_frame`, lustra) trwa do 4 ms, a liczona
  do klatki kazała następnej czekać na odświeżenie, które już minęło.
- `FROM`, `to_paint` i `finish_own` pytają o konkretne okno. Przy wspólnym stanie główne okno i mini czekały nawzajem na swoje
  odświeżenia i oba gubiły co drugą klatkę. Gdy oba są w ruchu, mała klatka nie czeka na wątku okna, więc `Pace::next` rusza ją dopiero
  ze swoim odświeżeniem: gotowa za wcześnie zastępowała poprzednią. Pusta klatka stojącego okna nie jest ruchem.
  Test `two_moving_windows_keep_every_refresh_after_a_long_frame`.
- `idled` odejmuje od czasu klatki czekanie na poprzednią i na odświeżenie; bez tego klatki ruszały coraz wcześniej.
- `typical`: zwykły czas rośnie od razu i maleje powoli, a czas malowania (`TOOK`) jest średnią. Jedna długa klatka na
  początku ruchu kazała kolejnej ominąć odświeżenie.
- `pool::hurry`: wątek okna i wątki malujące mają priorytet HIGHEST. Przy zajętych wszystkich rdzeniach klatka malowała
  się bez tego nawet 128 ms.

Testy w `frame_throttle.rs` liczą zgubione odświeżenia dla podanych czasów składania i malowania.

## Drzewo dostępności (probe.rs, accesskit.rs, winitwindowadapter.rs, lib.rs)

Usługa tekstowa Windows (MSCTF.dll) potrafi wysłać oknu z fokusem `WM_GETOBJECT` z `OBJID_CLIENT`, z jego własnego
wątku. AccessKit brał to za czytnik ekranu i włączał się na stałe, a potem przebudowywał węzły drzewa po każdej zmianie
w oknie. `probe::skip` zakłada procedurę nad AccessKit i odrzuca tylko to jedno pytanie: z wątku okna, gdy system nie
zgłasza czytnika (`SPI_GETSCREENREADER`). Pytania z innych procesów i `UiaRootObjectId` idą dalej jak dotąd.
Test: `app/tests/probe.rs`. Pomiar po takiej sondzie, 1280×800: pierwszy pas po kliknięciu „Odkrywaj” 28,1 → 9,9 ms,
procesor na jeden obrót kółka 234 → 143 ms.

Drzewo włącza też jedno pytanie z dowolnego programu, więc `accesskit.rs` przebudowuje je dopiero 40 ms po zmianie
(`SETTLE`) i raz dla wszystkich zmian z tego czasu. Wcześniej robił to przed klatką. Zmiana fokusu idzie od razu.

## Malowanie obok (renderer/bands.rs, sw.rs, lib.rs; renderer-software: scroll.rs)

Klatkę ponad 100 tys. pikseli maluje osobny wątek (`Painter`), a wątek okna składa już następną. W drodze jest najwyżej jedna:
`paint` czeka na poprzednią, a zwalnia ją wątek okna, bo scena ma w sobie `Rc`. Mniejsze klatki i te, których piksele ktoś
zaraz czyta (lustra, `after_frame`), idą po staremu na wątku okna.

- `finish_frame()` czeka na piksele w oknie. Trzeba je zawołać przed każdym czytaniem okna i przed `take_snapshot` okna
  z przewijaną treścią (app/src/graphics/layers/windows.rs `shot`, app/src/lyrics/line_fill.rs).
- `scroll.rs`, `shift`: ruch w bok przesuwa piksele warstwy w miejscu, więc gdy trzyma je jeszcze malowana klatka, dostaje
  własną kopię. W pionie zmienia się tylko początek pierścienia. Test `a_shifted_layer_keeps_its_pixels`.
- `tidy()` i koniec ruchu zwalniają ostatnią klatkę, bo trzyma 6 MB pikseli warstwy.
- `each_frame()` to wejście dla miernika (app/src/diagnostics/frame_meter.rs): początek składania, początek malowania, piksele w oknie
  i koniec pracy wątku okna (`Stage`).

## Odsłonięty obszar (renderer/sw.rs)

Pasy nie trzymają kopii okna, więc gdy Windows zgłasza nieaktualny obszar (`GetUpdateRect`, np. okno wróciło zza
krawędzi ekranu), klatka idzie jako `NewBuffer`, czyli w całości.

## Lustra prostokątów okna (renderer/bands.rs, renderer/sw.rs, lib.rs)

`mirror(id, hwnd, Some(rect))` każe pasom kopiować piksele prostokąta okna przy każdym jego przerysowaniu;
`mirror_take` oddaje kopię, gdy się zmieniła, a `on_mirror` woła się po takiej klatce. Menu i okna nad szyną tekstu
(app/src/menus/popup_menu.rs) pokazuje kompozytor jako taką kopię, bo szyna leży nad treścią okna. Nowe lustro brudzi raz swój
prostokąt (`blank`), żeby kopia nie zaczynała się od pustych pikseli. Szukać „Zenith:”.

## Przezroczyste okno (renderer/bands.rs, lib.rs)

Pasy wymuszają pełną alfę pikseli, bo DWM bez rozmycia za oknem i tak jej nie używa. `translucent(true)` to wyłącza:
przy szkle Mica/Acrylic (app/src/window/native_frame.rs) piksele idą z alfą premultiplikowaną, a puste rozmycie za oknem każe
DWM ją uwzględnić. Zmiana stanu wymusza pełne przerysowanie. Szukać „Zenith:”.
`translucent_window(hwnd, true)` robi to samo dla jednego okna (nakładka z tekstem nad pulpitem, app/src/lyrics/desktop_overlay.rs),
bez ruszania głównego okna.

## Ikona paska zadań (winitwindowadapter.rs)

Ikona okna ustawiona, zanim winit utworzy okno, szła tylko do atrybutu `window_icon` (WM_SETICON ICON_SMALL), więc
pasek zadań i Alt+Tab nie miały dużej ikony. Teraz trafia też do `with_taskbar_icon`, jak przy istniejącym oknie.
Szukać „Zenith:”.

## Komponenty poza ekranem (lib.rs)

`offscreen(|| Komponent::new())` tworzy komponent z `MinimalSoftwareWindow` zamiast okna winit. Piksele daje
`Window::take_snapshot()`, tym samym rendererem co reszta UI; z tego są kafelki warstw kompozytora (tekst piosenki).

## winit 0.30.13

Kopia bez przykładów, testów, listy zmian i platform `android`, `ios`, `orbital`, `web`.

- `platform_impl/windows/keyboard_layout.rs`, `warm_up`, wołane w `EventLoop::new`: tablica klawiszy (16 stanów
  modyfikatorów × 256 klawiszy, po dwa wywołania systemu) powstawała na wątku okna przy pierwszym fokusie, czyli zaraz po
  pierwszej klatce, i zatrzymywała go na 6–20 ms. Liczy ją osobny wątek od początku pętli. Szukać „Zenith:”.
- `platform_impl/windows/event_loop.rs`, `WM_NCCALCSIZE`: pełny ekran włączony ze zmaksymalizowanego okna kończył się nad
  paskiem zadań (1920 × 1032), bo obszar okna był przycinany do `rcWork`. Na pełnym ekranie liczy się `rcMonitor`.
- `platform_impl/windows/event_loop.rs`, `WM_NCACTIVATE`: okno bez ramki nie maluje jej wcale, bo na pełnym ekranie
  zostawał po niej pasek tytułu w starym wyglądzie.
- `platform_impl/windows/event_loop.rs`, `WM_SETCURSOR`: kursor systemowy był wczytywany od nowa (`LoadCursorW`, wywołanie
  jądra) przy każdej wiadomości myszy. Uchwyt jest wspólny i nigdy nie znika, więc zostaje do zmiany kształtu.

`windows/window.rs set_title`: ten sam tytuł nie idzie do systemu drugi raz (pół milisekundy przy każdej zmianie w oknie).

## i-slint-renderer-software 1.19.1

- `draw_functions.rs`, `text_coverage`: pokrycie glifów jasnego tekstu przez krzywą ^(1/2,4) przy mieszaniu.
  swash daje pokrycie liniowe, a WebView2 miesza krawędzie liter prawie w świetle liniowym, więc ten sam napis
  był o ~29% cieńszy niż we wzorcu (wycinki „Explore” i „Library” w pasku bocznym). Ciemny tekst bez zmian, do
  kalibracji przy jasnym motywie. Szukać „Zenith:”.
- `draw_functions.rs`, `draw_texture_line`: obraz RGB/RGBA rysowany w innej skali niż 1 jest próbkowany dwuliniowo
  (środki pikseli, premultiplied alfa), jak w przeglądarce. Najbliższy sąsiad szarpał powiększenie okładki karty
  przy hover i cofanie okładki przy pauzie. Obrazy w skali 1 idą starą, szybką ścieżką. Cztery piksele miesza `bilinear` na liczbach
  32-bitowych (dwa kanały w jednym mnożeniu), bo kanał po kanale kosztował 36 ns na piksel.
  `smooth_pixels` najpierw czyta sąsiadów 32 pikseli, a potem liczy je razem (AVX2, gdy procesor je ma): 9–19 → 5 ns na piksel.
  Obraz RGB czyta po cztery piksele naraz (`four_rgb`, SSE4.1): 4,1 → 1,5 ns, bo tło stylu Clear Glass idzie tędy przy rozciąganiu okna.
  Testy `bilinear_*`, `smooth_line_matches_every_pixel` i `four_rgb_pixels_at_once_match_every_pixel`.
- `scene.rs` (`Scene::hidden`, `opaque`), `lib.rs`: cień nie jest liczony pod kryjącym elementem, który leży zaraz nad nim
  (okładka karty), bo cienie kart to było 4,4 z 10,6 ms pikseli klatki przewijanej strony głównej (1920x1080), a zostało 1,7 ms. Test `shadow_is_hidden_only_under_an_opaque_item`.
- `draw_functions.rs`, `radial_runs` i `draw_radial_runs`, pole `runs` w `scene.rs`: gradient radialny jest liczony raz
  na klatkę jako pierścienie jednego koloru, a wiersz to kilka odcinków zamiast pierwiastka na każdy piksel. Dwie
  poświaty tła zajmowały większość klatki przewijania 1920x1080. Bufor RGB565 z ditheringiem idzie starą drogą.
  Limit pierścieni to średnica w pikselach: przy połowie promienia jasny motyw liczył poświatę po pikselu w całym oknie
  i pełna klatka malowała się 7 ms zamiast 2.
  Test `radial_runs_match_every_pixel`.
- `draw_functions.rs`, `blend_argb` i `blend_argb_slice` (SSE2, wołane z `renderer/sw.rs` backendu): cztery piksele naraz
  zamiast kanał po kanale, wynik co do bitu ten sam. Test `argb_blending_matches_the_channels`. Procesor z AVX2 dostaje
  zwykłą pętlę skompilowaną pod AVX2 (`blend_slice_avx2`, `blend_over_avx2`), dwa razy szybszą. Puste i kryjące kawałki
  rozpoznaje jednym porównaniem (0,16 → 0,04 i 0,29 → 0,12 ns na piksel), a kryjący kolor wypełnia po 32 bajty.

## i-slint-core 1.19.1

- `textlayout/sharedparley/shaping.rs`: każdy napis dostaje wariację `opsz` równą rozmiarowi czcionki w pikselach
  logicznych, tak jak `font-optical-sizing: auto` w Chromium. Bez tego Segoe UI Variable zostaje na domyślnym 10,5
  i duże napisy mają inne odstępy: tytuł karty Głównej (44 px) był w jednej linii o 6,5 px szerszy, w drugiej o 4 px
  węższy niż we wzorcu. Szukać „Zenith:”.
- `textlayout/sharedparley/draw.rs` i `sharedparley.rs`: `zenith_probe_arm`/`zenith_probe_take`. Po uzbrojeniu
  najbliższe rysowanie tekstu zapisuje prostokąty wierszy i pozycje kursora parley dla podanych bajtów. Wymazywanie
  karaoke (app/src/lyrics/karaoke.rs) potrzebuje ich do zawijania i podświetlania słów, a Slint
  nie udostępnia geometrii tekstu. Bez uzbrojenia nic się nie liczy.
- `graphics/image/svg.rs`: `ParsedSVG` trzyma ostatnie obrazki ikony, razem do 64×64 pikseli (najwyżej 16 KB). Każda nowa
  strona liczyła od zera te same ikony w tym samym rozmiarze. Pierwszy pas po kliknięciu „Główna” 9,4 → 8,2 ms.
  Kilka rozmiarów, bo przycisk na karcie rośnie sprężyną, a przy dwóch kartach naraz jeden obrazek nie trafiał nigdy.
  Testy `an_icon_of_the_same_size_is_drawn_once` i `a_growing_icon_is_drawn_once_per_size` w `tests/redraw.rs`.
- `properties.rs` (`take`, `give`): zwolnione węzły zależności czekają na następne, do 1024 po 32 B na wątek. Każda klatka
  zapisuje zależności od nowa, a sterta brała na to do 20% pracy wątku okna. Test `a_dropped_node_is_used_again`.
- `timers.rs`, `activate_expired`: lista zegarów ma od razu miejsce na wszystkie, bo rosła od zera w każdej klatce.
- `textlayout/sharedparley` (`shaping.rs`, `ellipsis`): „…” układany raz na klatkę i krój, a nie przy każdym ucinanym
  napisie.

## Ruch myszy (lib.rs `MOVES`, event_loop.rs)

Winit łączy tylko ruchy, które już czekają w kolejce, więc mysz 1000 Hz obchodziła drzewo okna kilka razy na klatkę.
Następny ruch czeka teraz na najbliższą klatkę albo 5 ms; klik, kółko i klawisz wysyłają go od razu.

## Kółko myszy (winitwindowadapter.rs)

Na Windows ząbek kółka przewija o 100/3 px na linię razy `SPI_GETWHEELSCROLLLINES`, jak Chromium (domyślnie
100 px). Slint brał stałe 60 px i ignorował ustawienie systemu. Inne systemy bez zmian. Szukać „Zenith:”.

`precise_wheel`: gładzik i kółko o wysokiej rozdzielczości wysyłają ułamki ząbka. Idą 1:1 (`TouchPhase::Cancelled`
bez gestu, czyli przesunięcie bez animacji), bo rozpęd daje im już system. Rozpoznanie trzyma się 250 ms, żeby
pełny ząbek w środku gestu nie uruchomił sprężyny.

## Przewijanie (i-slint-core/items/flickable.rs, animations/simulations)

- Ząbek kółka (`wheel_simulation`) to sprężyna o tłumieniu krytycznym zamiast ruchu o stałym czasie: kolejne ząbki
  dodają drogę i zachowują prędkość, ruch w drugą stronę porzuca resztę drogi, a cel jest przycięty do treści, więc
  na końcu listy hamuje. Dalekie cele (Home, End) skaczą na dwa ekrany przed cel (`near`), zawsze o całe piksele od niego:
  ostatni krok o ułamek omijał warstwę przewijania i rysował całą treść od nowa. Klawisze przewijania
  (app/src/input/shortcuts.rs) wysyłają to samo zdarzenie kółka.
- `spring_flick.rs`, `SpringFlick::with_velocity`: prędkość startowa i ruch o całe piksele ekranu, bo tekst w pół
  piksela byłby co klatkę rysowany od nowa. Test `a_spring_with_velocity_moves_by_whole_pixels_without_overshoot`.
  Z bezruchu zaczyna od chwili, w której minęłaby pierwszy piksel (najwyżej 10 ms): pierwsza klatka nic nie przesuwała, a
  druga rysowała całą warstwę i gubiła 1–2 odświeżenia. Test `a_spring_from_rest_moves_a_pixel_at_once`.
- `pan.rs` (nowy) i `takes_pan`/`handle_pan`: przewijanie środkowym przyciskiem, z przytrzymaniem albo po kliknięciu,
  z prędkością rosnącą z odległością od miejsca wciśnięcia. Test `pan_keeps_its_speed_and_stops_at_the_end`.
- `windows_settings.rs` usunięty: animacje wyłączone w Windows nic nie zmieniają, `MotionPreference` ustawia aplikacja
  (app/src/graphics/page_transition.rs, przełącznik „Ogranicz ruch”). Przy ograniczonym ruchu kółko i klawisze przeskakują od razu.

## Po klatce (i-slint-backend-winit/renderer/bands.rs, lib.rs)

`after_frame(hwnd, f)` woła `f` raz, zaraz po skopiowaniu najbliższej klatki do okna. Przejścia (app/src/graphics/page_transition.rs)
biorą wtedy nowe piksele okna do warstwy kompozytora. Szukać „Zenith:”.

`after_build(hwnd, f)` woła `f` raz, gdy okno złoży następną klatkę, i nie czeka na jej piksele, więc duża maluje się obok.
Półki strony (app/src/views/explore.rs) wchodzą dzięki temu po jednej na klatkę.

`hold_events()` (event_loop.rs) odkłada wywołania z innych wątków do `release_events()`, w kolejności, w jakiej przyszły.
Zasłona robi tak na ekranach powyżej 125 Hz od pierwszej klatki przejścia do następnej: zdjęcie strony trwa ok. 2 ms,
więc okładki i odpowiedzi z sieci w tej samej klatce nie zmieściłyby się w 5 ms. Test `held_calls_wait_in_order`.

## StyledText: interlinia i linki (i-slint-compiler, i-slint-core 1.19.1)

- `i-slint-compiler/builtin_elements.rs` i `i-slint-core/items/text.rs`: `StyledText` dostaje `line-height-factor`
  jak `Text`, bo komentarze w „Co gra” mają `line-height: 1.45`. Kompilator jest skopiowany bez `tests/` i `benches/`
  (i bez ich wpisów w Cargo.toml); działa tylko przy budowaniu.
- `i-slint-core/textlayout/sharedparley/shaping.rs`: link w `StyledText` bez podkreślenia, jak `.comment-time`.
  Linków używają tylko czasy w komentarzach. Szukać „Zenith:”.

## Powiększenie interfejsu (winitwindowadapter.rs, lib.rs)

`set_zoom(z)` mnoży skalę systemu przy tworzeniu okna i przy każdej zmianie DPI; rozmiary logiczne idące do winit
rosną o ten sam mnożnik. Aplikacja po zmianie wysyła `ScaleFactorChanged` z `skala systemu × z`, więc okno zostaje
tej samej wielkości, a treść układa się od nowa (jak zoom WebView). Najmniejszy rozmiar okna podaje się od nowa po
każdej zmianie skali; bez tego przy 150% dało się je ścisnąć do 427 px i pasek nachodził na siebie. Szukać „Zenith:”.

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

## Tab w oknie dialogowym (i-slint-core)

`i_slint_core::set_modal(true)` zatrzymuje Tab w otwartym oknie dialogowym. `window.rs` (`branch_of`, `move_focus`)
przyjmuje wtedy tylko elementy z tej samej warunkowej gałęzi drzewa co element z fokusem, więc fokus nie wchodzi pod
okno. Szukać „Zenith:”.

## Fokus po zamknięciu okna i odbite przerysowanie (i-slint-core, i-slint-renderer-software)

- `window.rs` (`last_focus`, `restore_focus`): gdy element z fokusem zniknął razem z menu albo oknem dialogowym, klawisz
  trafia do elementu, który miał fokus wcześniej. Bez tego skróty milczały do pierwszego kliknięcia.
- `lib.rs` renderera (`partial || mirrored()`): odbite okno zawsze liczy brudne obszary w układzie po odbiciu, bo pierwsza
  pełna klatka w układzie od lewej zostawiała puste pasy.

## Warstwa przewijania (i-slint-core: partial_renderer.rs, item_rendering.rs, flickable.rs; renderer-software: scroll.rs, lib.rs, api.rs, scene.rs, draw_functions.rs; renderer/sw.rs)

Każde przesunięcie treści rysowało od nowa cały przewijany obszar, bo tło pod nią (poświaty, okładka) stoi w miejscu
i pikseli okna nie da się po prostu przesunąć. Teraz ruszająca się treść `Flickable` ma własne piksele z alfą:

- `partial_renderer.rs` (`ScrollLayer`, `scrolls`): gdy treść przesunęła się o całe piksele ekranu, a okno przewijania
  stoi i ma ponad 100 tys. pikseli, jej elementy nie są brudne. Brudny jest odsłonięty pas i to, co naprawdę się zmieniło.
- `scroll.rs` (nowy): widoczny prostokąt treści, wiersze w pierścieniu, więc ruch w pionie niczego nie kopiuje.
  Sekundę po ostatnim ruchu piksele wracają do systemu (1920x1080 to ok. 6 MB). Test `a_shifted_layer_keeps_its_pixels`.
- `PreparedFrame::draw` maluje najpierw brudne wiersze warstwy, potem okno: tło, warstwę jednym poleceniem i to, co leży
  nad nią. Przycięcie rogów, przezroczystość i odbicie okna dotyczą warstwy jako całości.
- `Layer::moved`, `besides_scroll`, `Scene::recompute_ranges`: samo przesunięcie rysuje tylko miejsca, które zmieniły
  kolor. Wiersz warstwy ma 64 bloki; puste przed ruchem i po nim albo z tymi samymi pikselami zostają w oknie po
  poprzedniej klatce. Lista odświeża tak ok. 20% swojego obszaru, Główna 45%. Test `every_changed_pixel_is_drawn_again`.
  Przerwy do 8 bloków (`GAP`, `close`) rysują się razem z sąsiadami, bo prostokąt przycięcia w GDI kosztuje więcej.
- `blend_argb_over` (SSE2): cztery piksele warstwy naraz, puste i kryjące bez liczenia. Test `blending_a_layer_matches_the_pixels`.
- `blend_ramp` i `blend_argb_ramp` (AVX2): gradient po osiem pikseli naraz zamiast po jednym. Tło karty i strony to zwykle
  gradient, więc przy ruchu myszy zajmował 12% malowania. Test `a_ramp_drawn_at_once_matches_the_pixels`.
- `fade_line` (AVX2): obraz bez skalowania w trakcie rozjaśniania po 32 piksele naraz, ok. cztery razy szybciej niż po
  jednym. Test `a_fading_picture_matches_every_pixel`.

Gładzik i palec też przesuwają o całe piksele: ułamek czeka w `leftover` na następny ruch (`flickable.rs`, `scroll_move`,
test `small_moves_add_up_to_whole_pixels`). Przesunięcie o ułamek piksela (rozpęd po puszczeniu palca), obrót, ruch
albo zmiana rozmiaru samego okna przewijania idą starą drogą (test app/tests/redraw.rs). Szukać „Zenith:”.

## Rogi przecięte krawędzią listy (renderer-software: lib.rs, `process_rectangle_impl`)

`visit_flickable` przesuwa treść o 0,02 px, więc ucięcie kafelka wychodziło 0,98 zamiast 1 i obcinało się do zera: róg
narysowany od nowa leżał o wiersz niżej niż przewinięty. Ucięcie liczy się teraz z zaokrąglonych krawędzi.
`app/tests/redraw.rs` wymaga, żeby klatka częściowa nie różniła się od pełnej ani jednym pikselem.

## Pamięć schowanego okna (renderer/sw.rs, renderer-software: api.rs, fonts/vectorfont.rs)

Schowane okno (zasobnik, także w Windows, gdzie nie ma zdarzenia `Occluded`: `winitwindowadapter.rs`) oddaje
pas rysowania, ułożone teksty, glify, wektory sceny i pamięć częściowego rysowania (`SoftwareRenderer::free_memory`).
Pierwsza klatka po powrocie i tak jest pełna.

## Osiem brudnych prostokątów (i-slint-core: partial_renderer.rs; renderer-software: api.rs)

Slint trzyma najwyżej trzy, a czwarty łączy z najbliższym. Otwarcie odtwarzacza zmienia naraz pozycję w panelu bocznym,
pasek postępu, przycisk i tytuł źródła tekstu, więc każda klatka rysowała prostokąt na pół okna. `MAX_COUNT` to teraz 8,
a prostokąty, których suma nic nie dokłada, łączą się od razu (`add_box`, test `small_changes_far_apart_stay_small`).

## Omijanie drzew, w których nic się nie zmieniło (i-slint-core: partial_renderer.rs, item_tree.rs, properties.rs)

Każda klatka, nawet ruch paska postępu o piksel, pytała o miejsce każdego elementu okna: na Głównej ponad połowa czasu
wątku okna podczas grania. Teraz każde drzewo (`if`, wiersz `for`, treść okna) ma własne śledzenie właściwości (`Still`):

- drzewo odwiedzone na czysto, w tym samym miejscu, z tym samym przycięciem i kolejnością, klatka omija w całości,
  a zmiana w środku brudzi jego śledzenie, śledzenie drzew nad nim i okno;
- drzewo z czymś do narysowania albo zapisania na nowo nie ma czystego zapisu, więc następna klatka je obejdzie;
- nowe drzewo (`NEW_TREES`) i śledzenie założone dopiero przy rysowaniu każą obejść tylko drzewa nad sobą (`stir`),
  a całe okno dopiero po ponad 64 nowych drzewach naraz;
- w warstwie przewijania miejsce drzewa (`At`) liczy się od jej treści, więc samo przewinięcie niczego w nim nie zmienia;
  od nowa idą drzewa, które przecina krawędź okna przewijania albo które ją właśnie minęły (`View::shows`);
- `Still::extent` to zasięg drzewa razem z drzewami w nim: rysowanie omija te, które nie dotykają brudnego obszaru
  (`skips_tree`), a po usuniętym drzewie tyle jest do narysowania;
- po narysowaniu `settle()` zdejmuje śledzenie, które zabrudziło samo rysowanie (`take_dirty`): brudne nie przekazuje
  kolejnych zmian dalej, więc okno nie dowiedziałoby się o następnej.

`visit_trees` to `visit_items` z miejscem na tę decyzję, `evaluate_steady` pilnuje zmian w trakcie odwiedzin
(test `a_change_during_the_visit_is_noticed`). `app/tests/redraw.rs` porównuje 1500 losowych klatek częściowych z pełnymi.
Szukać „Zenith:”.

## Ikona zasobnika wraca sama (i-slint-core: items/system_tray/windows.rs)

`update()` próbuje `NIM_MODIFY`, a gdy pasek nie zna ikony, dodaje ją przez `NIM_ADD`. Bez tego ikona odrzucona przy
starcie (pasek jeszcze nie gotowy) nie pokazywała się już do końca pracy programu.

## Spowolnienie animacji czytane raz (i-slint-core: animations.rs)

`SLINT_SLOW_ANIMATIONS` jest brane ze środowiska przy pierwszym pytaniu, a nie w każdej klatce: na Windowsie każdy
odczyt to przydział pamięci i przejście przez wszystkie zmienne.

## Animacja bez zmiany wartości (i-slint-core: properties_animations.rs)

Slint pomija animację, gdy cel jest ten sam co poprzednio, ale przy pierwszej zmianie poprzedniego nie ma. Każdy świeży
wiersz listy „przechodził” więc 150 ms z tła przezroczystego w przezroczyste i malował się co klatkę. Teraz nie rusza też
animacja, której cel równa się obecnej wartości, chyba że sprężyna niesie prędkość. Test: `an_unchanged_value_does_not_animate`.

Skończona animacja zostawała też zależna od zegara, więc w następnej klatce element malował się drugi raz z tą samą wartością.
Przy przezroczystości całej strony (`fresh`, 0 ms pod zasłoną) było to 1,5 mln pikseli w klatce tuż po otwarciu listy.
Ostatni krok (`step`) zegara już nie śledzi. Test: `a_finished_animation_is_drawn_once`.

## Wciśnięcie krótsze niż klik (i-slint-core: animations.rs, window.rs, properties_animations.rs)

Klik trwa ok. 90 ms, animacja przycisku 150 ms. Praca po puszczeniu (7–14 ms) ucinała ją i gubiła 1–2 klatki.
Animacje zaczęte wciśnięciem trwają najwyżej 60 ms, sprężynowe 40 ms (dobiegają końca ok. 1,4 raza później).
Test: `a_press_ends_before_the_release`.

## Ramka z gradientem (renderer-software: scene.rs, lib.rs, draw_functions.rs)

Ramka brała pierwszą barwę gradientu. Teraz pionowy gradient z trzech barw (0, 50 i 100%) na zaokrąglonym prostokącie daje
jasną górę, ciemniejszy środek i jaśniejszy dół, jak krawędź szkła w stylu Clear Glass. Barwa jest stała w wierszu
(`RoundedRectangle::border_at`), więc rysowanie kosztuje tyle samo.
