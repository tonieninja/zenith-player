import { useEffect, useRef, useSyncExternalStore } from 'react';
import { invoke } from '@tauri-apps/api/core';
import {
  setSaved,
  setSavedAsGuest,
  type LibraryCategory,
  type Section,
  type Track,
} from '../api/youtube';
import { translations, type Language } from '../i18n';
import type { Pin } from './playlists';
import { pushToast } from '../components/Toast';

type T = (typeof translations)['en'];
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

export function saveAsGuest(id: string, item: Pin | null) {
  const rest = { ...get() };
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

export async function ownHistory(t: T): Promise<Section[]> {
  const items = await invoke<Track[]>('db_recent');
  return items.length ? [{ id: 'heard', title: t.libHistory, items }] : [];
}

export async function guestSections(
  category: LibraryCategory,
  favorites: Track[],
  t: T
): Promise<Section[]> {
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
  return shown.filter((s) => s.items.length);
}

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
