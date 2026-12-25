# Łatki w skopiowanych skrzynkach

## i-slint-backend-winit 1.19.1

- `renderer/bands.rs` (nowy) i `renderer/sw.rs`, `lib.rs`: na Windows renderer programowy rysuje tylko zmienione
  piksele, wierszami, do pasa 64 wierszy i kopiuje go BitBlt prosto na powierzchnię okna trzymaną przez DWM.
  Bez tego softbuffer trzyma w procesie bufor wielkości okna (4K = 33 MB). Pomiar: okno 1080p 21,7 → 14,2 MB,
  4K 63,2 → 32,7 MB, CPU bez zmian. Skutek uboczny: tryb wierszy pomija elementy `Path`, więc ikony są obrazkami.
- Przy aktualizacji Slinta: skopiować nową wersję, przenieść te trzy zmiany (szukać „Zenith:”), zmierzyć ponownie.

## Klatka na kilku wątkach (renderer/pool.rs, bands.rs, sw.rs; renderer-software: api.rs, lib.rs, scene.rs)

`SoftwareRenderer::prepare()` składa scenę na wątku okna, a `PreparedFrame::draw(wiersze, bufor)` rysuje jej część;
`render_by_line` to te dwa kroki po kolei. Gdy zmieniło się ponad 100 tys. pikseli, do czterech wątków liczy kolejne pasy
po 64 wiersze, a jeden z nich kopiuje do okna gotowe i dolicza pas, gdy żaden nie czeka (który: „Malowanie obok”). Bufor ma pas na
wątek i jeden zapasowy. Mniejsze klatki idą po staremu na jednym wątku. Poza Windows części trafiają prosto do bufora okna.
Test `a_frame_drawn_in_parts_is_the_same_frame`. Pomiar, 1080p przy 200 Hz: klatka przewijania Głównej 5,7 → 4,7 ms.
Liczbę pasów wybiera `Bands::lanes` dla każdej klatki, a sekundę po ostatniej dużej (`CALM` w sw.rs) bufor znika i mała
klatka zakłada jeden pas. Pomiar, 1080p w spoczynku: 2,34 → 0,47 MB, klatki przewijania bez zmian.

## Zegar klatek (frame_throttle.rs) i postęp animacji (i-slint-core properties_animations.rs)

Odstęp klatek liczony w nanosekundach i zgrany z odświeżaniem ekranu, bo pełne milisekundy dawały przy 144 Hz 6 ms
zamiast 6,944. Postęp animacji ma ułamek milisekundy: ucięty chwiał krokiem ruchu o 20% przy 200 Hz.

## Rytm klatek (frame_throttle.rs, winitwindowadapter.rs)

Klatka ruszała razem z odświeżeniem, więc każda dłuższa niż odstęp (5 ms przy 200 Hz) traciła swoje. Teraz `Pace` rusza ją
tak, żeby piksele trafiły do okna zaraz po odświeżeniu. Pierwsza klatka po wejściu nadal idzie od razu. `drawn()` woła
`WinitWindowAdapter::draw` po złożeniu klatki. Siatkę odświeżeń ustawia numer właśnie wysyłanej linii (`Screen`,
D3DKMTGetScanLine: 45 µs na otwarcie przy początku ruchu i 6 µs na klatkę). `DwmGetCompositionTimingInfo` zna tylko główny
ekran, a po bezruchu przez ok. 100 ms podawał odstęp do 17% za długi i fazę z błędem do 1 ms.

- `phase`: przy 200 Hz piksele mają być gotowe 1 ms po odświeżeniu, a nie w połowie odstępu, więc na dłuższą klatkę
  zostają 4 ms zamiast 2,5. Na ekranach do 125 Hz zostaje połowa odstępu.
- `not_before` (bands.rs): malowanie nie zaczyna się przed swoim odświeżeniem, bo klatka gotowa za wcześnie zastąpiłaby
  poprzednią, zanim ekran ją pokaże.
- `Pace::after` i `shown` liczą, które odświeżenie zajęła już oddana klatka. Połowa malowania zamiast jego końca jest celowa,
  a dalej niż o odstęp `after` nie sięga, bo klatki, które nic nie pokazały, przesuwałyby następną o dziesiątki ms.
- `shown` (bands.rs) podaje, kiedy klatka była w oknie. Praca zlecona po niej (`after_frame`, lustra) trwa do 4 ms, a liczona
  do klatki kazała następnej czekać na odświeżenie, które już minęło.
- `FROM`, `to_paint` i `finish_own` pytają o konkretne okno. Przy wspólnym stanie główne okno i mini czekały nawzajem na swoje
  odświeżenia i oba gubiły co drugą klatkę. Gdy oba są w ruchu, mała klatka nie czeka wcale, bo czekałaby na wątku okna.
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
  z przewijaną treścią (app/src/layers/windows.rs `shot`, app/src/sweep.rs).
- `scroll.rs`, `shift`: ruch w bok przesuwa piksele warstwy w miejscu, więc gdy trzyma je jeszcze malowana klatka, dostaje
  własną kopię. W pionie zmienia się tylko początek pierścienia. Test `a_shifted_layer_keeps_its_pixels`.
- `tidy()` i koniec ruchu zwalniają ostatnią klatkę, bo trzyma 6 MB pikseli warstwy.
- `each_frame()` to wejście dla miernika (app/src/frames.rs): początek składania, początek malowania, piksele w oknie
  i koniec pracy wątku okna (`Stage`).

## Odsłonięty obszar (renderer/sw.rs)

Pasy nie trzymają kopii okna, więc gdy Windows zgłasza nieaktualny obszar (`GetUpdateRect`, np. okno wróciło zza
krawędzi ekranu), klatka idzie jako `NewBuffer`, czyli w całości.

## Lustra prostokątów okna (renderer/bands.rs, renderer/sw.rs, lib.rs)

`mirror(id, hwnd, Some(rect))` każe pasom kopiować piksele prostokąta okna przy każdym jego przerysowaniu;
`mirror_take` oddaje kopię, gdy się zmieniła, a `on_mirror` woła się po takiej klatce. Menu i okna nad szyną tekstu
(app/src/menu.rs) pokazuje kompozytor jako taką kopię, bo szyna leży nad treścią okna. Nowe lustro brudzi raz swój
prostokąt (`blank`), żeby kopia nie zaczynała się od pustych pikseli. Szukać „Zenith:”.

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
  przy hover i cofanie okładki przy pauzie. Obrazy w skali 1 idą starą, szybką ścieżką. Cztery piksele miesza `bilinear` na liczbach
  32-bitowych (dwa kanały w jednym mnożeniu), bo kanał po kanale kosztował 36 ns na piksel. Test `bilinear_*`.
- `scene.rs` (`Scene::hidden`, `opaque`), `lib.rs`: cień nie jest liczony pod kryjącym elementem, który leży zaraz nad nim
  (okładka karty), bo cienie kart to było 4,4 z 10,6 ms pikseli klatki przewijanej strony głównej (1920x1080), a zostało 1,7 ms. Test `shadow_is_hidden_only_under_an_opaque_item`.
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
  karaoke (app/src/karaoke.rs) potrzebuje ich do zawijania i podświetlania słów, a Slint
  nie udostępnia geometrii tekstu. Bez uzbrojenia nic się nie liczy.
- `graphics/image/svg.rs`: `ParsedSVG` trzyma ostatni obrazek ikony do 64×64 pikseli (najwyżej 16 KB). Każda nowa strona
  liczyła od zera te same ikony w tym samym rozmiarze. Pierwszy pas po kliknięciu „Główna” 9,4 → 8,2 ms.
  Test `an_icon_of_the_same_size_is_drawn_once` w `tests/redraw.rs`.
- `textlayout/sharedparley` (`shaping.rs`, `ellipsis`): „…” układany raz na klatkę i krój, a nie przy każdym ucinanym
  napisie.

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
  (app/src/keys.rs) wysyłają to samo zdarzenie kółka.
- `spring_flick.rs`, `SpringFlick::with_velocity`: prędkość startowa i ruch o całe piksele ekranu, bo tekst w pół
  piksela byłby co klatkę rysowany od nowa. Test `a_spring_with_velocity_moves_by_whole_pixels_without_overshoot`.
  Z bezruchu zaczyna od chwili, w której minęłaby pierwszy piksel (najwyżej 10 ms): pierwsza klatka nic nie przesuwała, a
  druga rysowała całą warstwę i gubiła 1–2 odświeżenia. Test `a_spring_from_rest_moves_a_pixel_at_once`.
- `pan.rs` (nowy) i `takes_pan`/`handle_pan`: przewijanie środkowym przyciskiem, z przytrzymaniem albo po kliknięciu,
  z prędkością rosnącą z odległością od miejsca wciśnięcia. Test `pan_keeps_its_speed_and_stops_at_the_end`.
- `windows_settings.rs` usunięty: animacje wyłączone w Windows nic nie zmieniają, `MotionPreference` ustawia aplikacja
  (app/src/veil.rs, przełącznik „Ogranicz ruch”). Przy ograniczonym ruchu kółko i klawisze przeskakują od razu.

## Po klatce (i-slint-backend-winit/renderer/bands.rs, lib.rs)

`after_frame(hwnd, f)` woła `f` raz, zaraz po skopiowaniu najbliższej klatki do okna. Przejścia (app/src/veil.rs)
biorą wtedy nowe piksele okna do warstwy kompozytora. Szukać „Zenith:”.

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
- `blend_argb_over` (SSE2): cztery piksele warstwy naraz, puste i kryjące bez liczenia. Test `blending_a_layer_matches_the_pixels`.

Gładzik i palec też przesuwają o całe piksele: ułamek czeka w `leftover` na następny ruch (`flickable.rs`, `scroll_move`,
test `small_moves_add_up_to_whole_pixels`). Przesunięcie o ułamek piksela (rozpęd po puszczeniu palca), obrót, ruch
albo zmiana rozmiaru samego okna przewijania idą starą drogą (test app/tests/redraw.rs). Szukać „Zenith:”.

## Rogi przecięte krawędzią listy (renderer-software: lib.rs, `process_rectangle_impl`)

`visit_flickable` przesuwa treść o 0,02 px, więc ucięcie kafelka wychodziło 0,98 zamiast 1 i obcinało się do zera: róg
narysowany od nowa leżał o wiersz niżej niż przewinięty. Ucięcie liczy się teraz z zaokrąglonych krawędzi.
`app/tests/redraw.rs` wymaga, żeby klatka częściowa nie różniła się od pełnej ani jednym pikselem.

## Pamięć schowanego okna (renderer/sw.rs, renderer-software: api.rs, fonts/vectorfont.rs)

Schowane okno (zasobnik, także w Windows, gdzie nie ma zdarzenia `Occluded`: `winitwindowadapter.rs`) oddaje
pas rysowania, ułożone teksty, glify i pamięć częściowego rysowania (`SoftwareRenderer::free_memory`).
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
