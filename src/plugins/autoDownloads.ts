import { useSyncExternalStore } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { getOfflineMix } from '../api/localRecs';
import type { Track } from '../api/youtube';
import type { Language } from '../i18n';
import { storedFlag } from '../lyrics/flag';
import { isYouTubeVideoId } from '../utils/covers';
import { changeMarks, marks, type Mark } from './downloadMarks';
import { deleteDownload, downloadAll, getBulk, listDownloads } from './offlineDownloads';

export const autoLiked = storedFlag('zenith_dl_liked');
export const MIX_SIZES = [0, 25, 50, 100];
// starsze ulubione zajęłyby dziesiątki GB, gdyby ktoś włączył to bez limitu miejsca
const LIKED_MAX = 500;
const DAY = 86_400_000;
const SIZE_KEY = 'zenith_dl_mix';
const MIXED_AT = 'zenith_dl_mix_at';

const sizeListeners = new Set<() => void>();
export function getMixSize(): number {
  const n = Number(localStorage.getItem(SIZE_KEY));
  return MIX_SIZES.includes(n) ? n : 0;
}

export function setMixSize(n: number) {
  localStorage.setItem(SIZE_KEY, String(n));
  // zmieniony rozmiar ma zadziałać od razu, a nie jutro
  localStorage.removeItem(MIXED_AT);
  sizeListeners.forEach((cb) => cb());
}

export const useMixSize = () =>
  useSyncExternalStore((cb) => {
    sizeListeners.add(cb);
    return () => void sizeListeners.delete(cb);
  }, getMixSize);

async function sweep(have: Set<string>, playing: string | null) {
  for (const [id, mark] of Object.entries(marks())) {
    if (mark === 'skip' || (mark !== 'drop' && have.has(id)) || id === playing) continue;
    try {
      if (have.has(id)) await deleteDownload(id);
      have.delete(id);
      changeMarks((m) => void delete m[id]);
    } catch {
      /* plik jeszcze otwarty: następne przejście spróbuje znowu */
    }
  }
}

let busy = false;

export async function syncAutoDownloads(o: {
  lang: Language;
  favorites: Track[];
  playing: string | null;
  keep: (t: Track) => boolean;
}): Promise<void> {
  const size = getMixSize();
  if (busy || getBulk()) return;
  busy = true;
  try {
    const have = new Set((await listDownloads()).map((d) => d.id));
    const liked = autoLiked.get() ? o.favorites.filter(o.keep).slice(0, LIKED_MAX) : [];
    changeMarks((m) => {
      if (!size) for (const id in m) if (m[id] === 'mix') m[id] = 'drop';
      // ulubiony plik nie może zniknąć z miksem ani przez serduszko zdjęte i oddane w tej samej chwili
      for (const t of liked) if (m[t.id] === 'mix' || m[t.id] === 'drop') m[t.id] = 'liked';
    });
    await sweep(have, o.playing);
    const online = navigator.onLine && (await invoke('network_metered').catch(() => null)) !== true;
    if (!online) return;
    const fetchAs = async (mark: Mark, tracks: Track[]) => {
      const known = marks();
      const add = tracks.filter(
        (t) => isYouTubeVideoId(t.id) && !have.has(t.id) && known[t.id] !== 'skip'
      );
      // znak przed pobraniem: po zamknięciu aplikacji w połowie plik nadal wiadomo czyj
      changeMarks((m) => {
        for (const t of add) m[t.id] = mark;
      });
      if (!add.length) return null;
      const res = await downloadAll('auto', add, true);
      // bez tego sprzątanie przed miksem uznałoby świeżo pobrane ulubione za nieudane
      for (const d of await listDownloads()) have.add(d.id);
      return res;
    };
    await fetchAs('liked', liked);
    if (!size || Date.now() - Number(localStorage.getItem(MIXED_AT)) < DAY) return;
    const mix = (await getOfflineMix(o.lang, size * 2)).filter(o.keep).slice(0, size);
    if (!mix.length) return;
    const fresh = new Set(mix.map((t) => t.id));
    changeMarks((m) => {
      for (const id in m) if (m[id] === 'mix' && !fresh.has(id)) m[id] = 'drop';
    });
    await sweep(have, o.playing);
    const res = await fetchAs('mix', mix);
    // nic nowego albo cokolwiek pobrane to miks na dziś; sama porażka spróbuje znowu za godzinę
    if (!res || res.saved) localStorage.setItem(MIXED_AT, String(Date.now()));
  } finally {
    busy = false;
  }
}
