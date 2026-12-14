import { useEffect, useMemo, useState } from 'react';
import { getSearchSuggestions, type SearchSuggestions } from '../../api/youtube';
import type { Language } from '../../i18n';
import { dropExplicit } from '../../plugins/hideExplicit';

const SUGGEST_DELAY_MS = 120;
const NONE: SearchSuggestions = { texts: [], items: [] };

/** Podpowiedzi YouTube Music do wpisywanego tekstu; przy pustym o nic nie pyta. */
export function useSuggestions(q: string, lang: Language): SearchSuggestions {
  const [hints, setHints] = useState<{ q: string; data: SearchSuggestions } | null>(null);

  useEffect(() => {
    if (!q) return;
    let live = true;
    // każdy znak przestawia licznik, a odpowiedź na starsze zapytanie trafia już do zamkniętego efektu
    const timer = window.setTimeout(() => {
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
    if (!q || !hints || !lower.startsWith(hints.q.toLowerCase())) return NONE;
    return {
      // odpowiedź na to, co już wpisano, zostaje cała: poprawiona literówka nie zaczyna się od wpisanego tekstu
      texts: hints.data.texts.filter(
        (s) => hints.q === q || s.query.toLowerCase().startsWith(lower)
      ),
      items: dropExplicit(hints.data.items),
    };
  }, [q, hints]);
}
