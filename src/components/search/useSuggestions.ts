import { useEffect, useMemo, useState } from 'react';
import { getSearchSuggestions, type SearchSuggestions } from '../../api/youtube';
import type { Language } from '../../i18n';
import { dropExplicit } from '../../plugins/hideExplicit';

const SUGGEST_DELAY_MS = 120;
const NONE: SearchSuggestions = { texts: [], items: [] };

export function useSuggestions(q: string, lang: Language): SearchSuggestions {
  const [hints, setHints] = useState<{ q: string; data: SearchSuggestions } | null>(null);

  useEffect(() => {
    if (!q) return;
    let live = true;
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
    const lower = q.toLowerCase();
    if (!q || !hints || !lower.startsWith(hints.q.toLowerCase())) return NONE;
    return {
      texts: hints.data.texts.filter(
        (s) => hints.q === q || s.query.toLowerCase().startsWith(lower)
      ),
      items: dropExplicit(hints.data.items),
    };
  }, [q, hints]);
}
