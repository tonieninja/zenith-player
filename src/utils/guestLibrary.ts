import { useEffect, useRef, useSyncExternalStore } from 'react';
import { invoke } from '@tauri-apps/api/core';
import {
  newestEpisodes,
  setSaved,
  setSavedAsGuest,
  type LibraryCategory,
  type Section,
  type Track,
} from '../api/youtube';
import { translations, type Language } from '../i18n';
import { minutesLeft } from './episodes';
import type { Pin } from './playlists';
import { pushToast } from '../components/Toast';

type T = (typeof translations)['en'];
/** Klucz to id, którym zapisuje YouTube: kanał albo playlista, także ta należąca do albumu. */
type Saved = Record<string, Pin>;

const KEY = 'zenith_guest_library';

function load(): Saved {
  try {
    const v: unknown = JSON.parse(localStorage.getItem(KEY) || '{}');
    return v && typeof v === 'object' && !Array.isArray(v) ? (v as Saved) : {};
  } catch {
    return {};
  }
}

let saved: Saved | null = null;
const listeners = new Set<() => void>();
const get = () => (saved ??= load());

/** Zapis bez konta, tylko na tym komputerze; null usuwa. */
export function saveAsGuest(id: string, item: Pin | null) {
  const rest = { ...get() };
  // usunięcie przed dodaniem, żeby zapisany ponownie stanął na górze
  delete rest[id];
  if (item) {
    const { id: itemId, type, title, artist, cover } = item;
    rest[id] = { id: itemId, type, title, artist, cover };
  }
  saved = rest;
  localStorage.setItem(KEY, JSON.stringify(rest));
  listeners.forEach((l) => l());
}

const TYPES: Partial<Record<LibraryCategory, Track['type']>> = {
  playlists: 'playlist',
  albums: 'album',
  artists: 'artist',
  podcasts: 'podcast',
};

/** Ostatnio słuchane na tym komputerze, każdy utwór raz. */
export async function ownHistory(t: T): Promise<Section[]> {
  const items = await invoke<Track[]>('db_recent');
  return items.length ? [{ id: 'heard', title: t.libHistory, items }] : [];
}

/** Biblioteka bez konta: zapisane tutaj, lokalne ulubione i własna historia słuchania. */
export async function guestSections(
  category: LibraryCategory,
  favorites: Track[],
  lang: Language
): Promise<Section[]> {
  const t = translations[lang];
  if (category === 'history') return ownHistory(t).catch(() => []);
  const all = Object.values(get()).reverse();
  const of = (type: Track['type'] | undefined, title: string) => ({
    title,
    items: all.filter((x) => x.type === type),
  });
  const shown =
    category === 'landing'
      ? [
          of('playlist', t.libPlaylists),
          of('album', t.libAlbums),
          of('artist', t.libArtists),
          of('podcast', t.libPodcasts),
          { title: t.favs, items: favorites },
        ]
      : [of(TYPES[category], '')];
  if (category === 'podcasts') {
    const items = await freshEpisodes(shown[0].items, lang);
    if (items.length) shown[0].title = t.libPodcasts;
    shown.unshift({ title: t.newEpisodes, items });
  }
  return shown.filter((s) => s.items.length);
}

// strony audycji nie podają daty do sortowania, więc idą na przemian: najpierw najnowszy z każdej
async function freshEpisodes(shows: Track[], lang: Language): Promise<Track[]> {
  const lists = await Promise.all(
    shows.slice(0, 12).map((s) => newestEpisodes(s.id, 3, lang).catch(() => []))
  );
  return [0, 1, 2]
    .flatMap((n) => lists.flatMap((l) => l[n] ?? []))
    .filter((e) => minutesLeft(e.id) !== 0);
}

/** Przenosi zapisane na zalogowane konto, po jednym; co się nie uda, zostaje tutaj. */
export async function moveToAccount(lang: Language) {
  const t = translations[lang];
  try {
    for (const id of Object.keys(get())) {
      await setSaved(id, true, lang);
      saveAsGuest(id, null);
    }
    pushToast(t.guestMoved, 'success');
  } catch {
    pushToast(t.pmActionFailed, 'error');
  }
}

/** Bez konta przyciski „Zapisz” patrzą tutaj; po zalogowaniu pyta, czy dodać to do konta. */
export function useGuestLibrary(lang: Language, guest: boolean, signedIn: boolean) {
  const items = useSyncExternalStore((cb) => {
    listeners.add(cb);
    return () => void listeners.delete(cb);
  }, get);
  const wasGuest = useRef(false);
  useEffect(() => {
    setSavedAsGuest(guest ? items : {});
    if (guest) wasGuest.current = true;
    const n = Object.keys(items).length;
    if (!signedIn || !wasGuest.current) return;
    wasGuest.current = false;
    if (!n) return;
    const t = translations[lang];
    pushToast(t.guestToAccount.replace('{n}', String(n)), 'info', 20_000, {
      label: t.guestMove,
      onClick: () => void moveToAccount(lang),
    });
  }, [items, guest, signedIn, lang]);
}
