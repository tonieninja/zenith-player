import { WebviewWindow } from '@tauri-apps/api/webviewWindow';
import { invoke } from '@tauri-apps/api/core';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { useEffect, useState } from 'react';
import type { MouseEvent as ReactMouseEvent } from 'react';

export const isMac = () => /\bMac/.test(navigator.userAgent);

export const AUX_STRINGS = {
  en: {
    lyricsIdle: 'Lyrics will appear here',
    lyricsIdleHint: 'Play something in Zenith',
    lyricsNone: 'No lyrics for this track',
    lyricsUnsynced: 'Only unsynced lyrics',
    lyricsLoading: 'Loading lyrics',
    miniIdle: 'Nothing playing',
    close: 'Close',
    drag: 'Drag to move',
    prev: 'Previous',
    next: 'Next',
    play: 'Play',
    pause: 'Pause',
    like: 'Favorites',
    seek: 'Seek',
    lyricsShow: 'Show lyrics',
    lyricsHide: 'Hide lyrics',
  },
  pl: {
    lyricsIdle: 'Tu pojawi się tekst',
    lyricsIdleHint: 'Włącz coś w Zenith',
    lyricsNone: 'Brak tekstu dla tego utworu',
    lyricsUnsynced: 'Tylko tekst bez synchronizacji',
    lyricsLoading: 'Wczytuję tekst',
    miniIdle: 'Nic nie gra',
    close: 'Zamknij',
    drag: 'Przeciągnij, aby przesunąć',
    prev: 'Poprzedni',
    next: 'Następny',
    play: 'Odtwórz',
    pause: 'Pauza',
    like: 'Ulubione',
    seek: 'Przewiń',
    lyricsShow: 'Pokaż tekst',
    lyricsHide: 'Ukryj tekst',
  },
  de: {
    lyricsIdle: 'Hier erscheint der Songtext',
    lyricsIdleHint: 'Spiel etwas in Zenith ab',
    lyricsNone: 'Kein Songtext für diesen Titel',
    lyricsUnsynced: 'Nur unsynchronisierter Songtext',
    lyricsLoading: 'Songtext wird geladen',
    miniIdle: 'Es läuft nichts',
    close: 'Schließen',
    drag: 'Zum Verschieben ziehen',
    prev: 'Zurück',
    next: 'Weiter',
    play: 'Abspielen',
    pause: 'Pause',
    like: 'Favoriten',
    seek: 'Spulen',
    lyricsShow: 'Songtext anzeigen',
    lyricsHide: 'Songtext ausblenden',
  },
  es: {
    lyricsIdle: 'Aquí aparecerá la letra',
    lyricsIdleHint: 'Reproduce algo en Zenith',
    lyricsNone: 'No hay letra para esta canción',
    lyricsUnsynced: 'Solo letra sin sincronizar',
    lyricsLoading: 'Cargando la letra',
    miniIdle: 'No suena nada',
    close: 'Cerrar',
    drag: 'Arrastra para mover',
    prev: 'Anterior',
    next: 'Siguiente',
    play: 'Reproducir',
    pause: 'Pausa',
    like: 'Favoritos',
    seek: 'Avanzar',
    lyricsShow: 'Mostrar letra',
    lyricsHide: 'Ocultar letra',
  },
  fr: {
    lyricsIdle: 'Les paroles apparaîtront ici',
    lyricsIdleHint: 'Lancez quelque chose dans Zenith',
    lyricsNone: 'Pas de paroles pour ce titre',
    lyricsUnsynced: 'Paroles non synchronisées uniquement',
    lyricsLoading: 'Chargement des paroles',
    miniIdle: 'Rien en cours de lecture',
    close: 'Fermer',
    drag: 'Faire glisser pour déplacer',
    prev: 'Précédent',
    next: 'Suivant',
    play: 'Lire',
    pause: 'Pause',
    like: 'Favoris',
    seek: 'Avancer',
    lyricsShow: 'Afficher les paroles',
    lyricsHide: 'Masquer les paroles',
  },
  'pt-BR': {
    lyricsIdle: 'A letra vai aparecer aqui',
    lyricsIdleHint: 'Toque algo no Zenith',
    lyricsNone: 'Sem letra para esta música',
    lyricsUnsynced: 'Só letra sem sincronia',
    lyricsLoading: 'Carregando a letra',
    miniIdle: 'Nada tocando',
    close: 'Fechar',
    drag: 'Arraste para mover',
    prev: 'Anterior',
    next: 'Próxima',
    play: 'Tocar',
    pause: 'Pausar',
    like: 'Favoritos',
    seek: 'Avançar',
    lyricsShow: 'Mostrar letra',
    lyricsHide: 'Ocultar letra',
  },
  it: {
    lyricsIdle: 'Il testo comparirà qui',
    lyricsIdleHint: 'Riproduci qualcosa in Zenith',
    lyricsNone: 'Nessun testo per questo brano',
    lyricsUnsynced: 'Solo testo non sincronizzato',
    lyricsLoading: 'Caricamento del testo',
    miniIdle: 'Niente in riproduzione',
    close: 'Chiudi',
    drag: 'Trascina per spostare',
    prev: 'Precedente',
    next: 'Successivo',
    play: 'Riproduci',
    pause: 'Pausa',
    like: 'Preferiti',
    seek: 'Vai a',
    lyricsShow: 'Mostra testo',
    lyricsHide: 'Nascondi testo',
  },
} as const;

export type AuxLang = keyof typeof AUX_STRINGS;

// okna mini i nakładki nie ładują całych plików tłumaczeń; język bez tych napisów dostaje angielskie
function readLang(): AuxLang {
  const v = localStorage.getItem('zenith_lang') ?? '';
  return Object.prototype.hasOwnProperty.call(AUX_STRINGS, v) ? (v as AuxLang) : 'en';
}

export function useAuxLang(): AuxLang {
  const [lang, setLang] = useState<AuxLang>(readLang);
  useEffect(() => {
    const onStorage = (e: StorageEvent) => {
      if (e.key === null || e.key === 'zenith_lang') setLang(readLang());
    };
    window.addEventListener('storage', onStorage);
    return () => window.removeEventListener('storage', onStorage);
  }, []);
  return lang;
}

export function startWindowDrag(e: ReactMouseEvent) {
  if (e.button !== 0) return;
  const target = e.target as HTMLElement | null;
  if (target?.closest('button, a, input, select, textarea, [data-no-drag]')) return;
  e.preventDefault();
  void getCurrentWindow().startDragging();
}

export const closeThisWindow = () =>
  invoke('close_window', { label: getCurrentWindow().label }).catch(() => undefined);

/** Zwykłe `emit` jest w małych oknach zamknięte; Rust przepuszcza tylko ich własne zdarzenia. */
export const auxEmit = (event: string, payload?: string) =>
  invoke('aux_emit', { event, payload }).catch(() => undefined);

export function currentWindowLabel(): string {
  try {
    return getCurrentWindow().label;
  } catch {
    return '';
  }
}

export function isLinuxDesktop(ua = navigator.userAgent || ''): boolean {
  return /\bLinux\b/.test(ua) && !/Android/.test(ua);
}

export function markOpaqueAuxWindow() {
  if (!isLinuxDesktop()) return;
  document.documentElement.classList.add('opaque-window');
  document.documentElement.style.background = 'rgb(var(--bg, 10 11 16))';
  if (document.body) document.body.style.background = 'rgb(var(--bg, 10 11 16))';
  const root = document.getElementById('root');
  if (root) root.style.background = 'rgb(var(--bg, 10 11 16))';
}

export const auxWindowExists = (label: string) =>
  WebviewWindow.getByLabel(label).then(Boolean, () => false);
