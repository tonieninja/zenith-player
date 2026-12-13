import { useEffect, useRef } from 'react';
import { loadPlaylistItems, type Track } from '../api/youtube';
import type { Language } from '../i18n';
import { autoLiked, syncAutoDownloads, useMixSize } from '../plugins/autoDownloads';
import { getBulk, stopAutoBulk, subscribeBulk } from '../plugins/offlineDownloads';
import { mergeFavoriteTracks } from '../utils/favorites';
import { useLatest } from './useLatest';

const HOUR = 3_600_000;

/** Trzyma na dysku ulubione i miks offline; pierwszy raz minutę po starcie, potem co godzinę. */
export function useAutoDownloads(o: {
  lang: Language;
  saved: Track[];
  account: Track[];
  setAccount: (tracks: Track[]) => void;
  signedIn: boolean;
  playing: string | null;
  keep: (t: Track) => boolean;
}) {
  const { saved, account } = o;
  const liked = autoLiked.useValue();
  const size = useMixSize();
  const loadedAt = useRef(0);
  const ready = useRef(false);
  const missed = useRef(false);
  const run = useLatest(async () => {
    if (getBulk()) {
      missed.current = true;
      return;
    }
    let fromAccount = account;
    // pusta lista to także świeżo przełączone konto
    const stale = !account.length || Date.now() - loadedAt.current > 24 * HOUR;
    if (liked && o.signedIn && stale) {
      const list = await loadPlaylistItems('VLLM', o.lang).catch(() => null);
      const items = list?.items.filter((t) => t.type === 'track') ?? [];
      if (items.length) {
        loadedAt.current = Date.now();
        fromAccount = items;
        o.setAccount(items);
      }
    }
    const favorites = mergeFavoriteTracks(saved, fromAccount);
    await syncAutoDownloads({ lang: o.lang, favorites, playing: o.playing, keep: o.keep });
  });

  useEffect(() => {
    const go = () => {
      ready.current = true;
      void run.current();
    };
    const first = window.setTimeout(go, 60_000);
    const next = window.setInterval(go, HOUR);
    let later = 0;
    const unsubscribe = subscribeBulk(() => {
      if (getBulk() || !missed.current) return;
      missed.current = false;
      later = window.setTimeout(go, 3000);
    });
    return () => {
      window.clearTimeout(first);
      window.clearInterval(next);
      window.clearTimeout(later);
      unsubscribe();
    };
  }, [run]);

  // wyłączenie w połowie pięciuset utworów ma je zatrzymać, a nie czekać na ostatni
  useEffect(() => stopAutoBulk, [liked, size]);

  // zmiana ustawień i nowe serduszko działają po chwili, ale nie podczas startu aplikacji
  useEffect(() => {
    if (!ready.current) return;
    const id = window.setTimeout(() => void run.current(), 3000);
    return () => window.clearTimeout(id);
  }, [run, liked, size, saved, account]);
}
