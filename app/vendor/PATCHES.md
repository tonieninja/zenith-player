# Łatki w skopiowanych skrzynkach

## i-slint-backend-winit 1.19.1

- `renderer/bands.rs` (nowy) i `renderer/sw.rs`, `lib.rs`: na Windows renderer programowy rysuje tylko zmienione
  piksele, wierszami, do pasa 64 wierszy i kopiuje go BitBlt prosto na powierzchnię okna trzymaną przez DWM.
  Bez tego softbuffer trzyma w procesie bufor wielkości okna (4K = 33 MB). Pomiar 18.12: okno 1080p 21,7 → 14,2 MB,
  4K 63,2 → 32,7 MB, CPU bez zmian. Skutek uboczny: tryb wierszy pomija elementy `Path`, więc ikony są obrazkami.
- Przy aktualizacji Slinta: skopiować nową wersję, przenieść te trzy zmiany (szukać „Zenith:”), zmierzyć ponownie.
