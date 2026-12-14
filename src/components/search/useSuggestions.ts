import { useEffect, useMemo, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { getSearchSuggestions, type SearchSuggestions, type Track } from '../../api/youtube';
import type { Language } from '../../i18n';
import { dropExplicit } from '../../plugins/hideExplicit';

const SUGGEST_DELAY_MS = 120;
/** `own` to utwory z historii, biblioteki i dysku, znane bez pytania YouTube. */
type Suggestions = SearchSuggestions & { own: Track[] };
const NONE: Suggestions = { own: [], texts: [], items: [] };

/** Podpowiedzi do wpisywanego tekstu: własna muzyka i YouTube Music; przy pustym o nic nie pyta. */
export function useSuggestions(q: string, lang: Language): Suggestions {
  const [hints, setHints] = useState<{ q: string; data: SearchSuggestions } | null>(null);
  const [own, setOwn] = useState<{ q: string; items: Track[] } | null>(null);

  useEffect(() => {
    if (!q) return;
    let live = true;
    // każdy znak przestawia licznik, a odpowiedź na starsze zapytanie trafia już do zamkniętego efektu
    const timer = window.setTimeout(() => {
      invoke<Track[] | null>('db_known', { query: q }).then(
        (items) => {
          if (live) setOwn({ q, items: items ?? [] });
        },
        () => undefined
      );
      getSearchSuggestions(q, lang).then(
        (data) => {
          if (live) setHints({ q, data });
        },
        () => undefined
      );
    }, SUGGEST_DELAY_MS);
    return () => {
      live = false;
      window.clearTimeout(timer);
    };
  }, [q, lang]);

  return useMemo(() => {
    // podpowiedzi do początku wpisywanego tekstu mogą zostać do nowych, do innego zapytania już nie
    const lower = q.toLowerCase();
    const fits = (h: { q: string } | null) => !!q && !!h && lower.startsWith(h.q.toLowerCase());
    const mine = own && fits(own) ? dropExplicit(own.items) : [];
    if (!hints || !fits(hints)) return mine.length ? { ...NONE, own: mine } : NONE;
    const ids = new Set(mine.map((i) => i.id));
    return {
      own: mine,
      // odpowiedź na to, co już wpisano, zostaje cała: poprawiona literówka nie zaczyna się od wpisanego tekstu
      texts: hints.data.texts.filter(
        (s) => hints.q === q || s.query.toLowerCase().startsWith(lower)
      ),
      items: dropExplicit(hints.data.items).filter((i) => !ids.has(i.id)),
    };
  }, [q, hints, own]);
}
