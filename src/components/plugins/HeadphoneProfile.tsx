import { useEffect, useMemo, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Search } from 'lucide-react';
import { errorText, translations, type Language } from '../../i18n';
import { getPeq, setPeq, type PeqProfile } from '../../plugins/equalizer';
import { pushToast } from '../Toast';

type Hit = { name: string; source: string; path: string };
type Parsed = Omit<PeqProfile, 'name'>;

export function HeadphoneProfile({ lang }: { lang: Language }) {
  const t = translations[lang];
  const [profile, setProfile] = useState(getPeq);
  const [query, setQuery] = useState('');
  const [hits, setHits] = useState<Hit[] | null>(null);
  const [busy, setBusy] = useState(false);
  const [searching, setSearching] = useState(false);
  const file = useRef<HTMLInputElement>(null);
  // AutoEq ma ten sam model z kilku pomiarów; jeden wiersz na model, pomiary jako przyciski
  const models = useMemo(() => {
    const byName = new Map<string, Hit[]>();
    for (const h of hits ?? []) byName.set(h.name, [...(byName.get(h.name) ?? []), h]);
    return [...byName];
  }, [hits]);

  useEffect(() => {
    const q = query.trim();
    if (q.length < 2) {
      setHits(null);
      setSearching(false);
      return;
    }
    setSearching(true);
    let live = true;
    // indeks AutoEq pobiera się przy pierwszym wyszukiwaniu, więc nie pytamy przy każdym znaku
    const timer = window.setTimeout(() => {
      invoke<Hit[]>('autoeq_search', { query: q })
        .then((h) => live && setHits(h))
        .catch((e) => live && pushToast(`${t.peqFailed}: ${errorText(t, e)}`, 'error'))
        .finally(() => live && setSearching(false));
    }, 400);
    return () => {
      live = false;
      window.clearTimeout(timer);
    };
  }, [query, t]);

  const apply = (name: string, p: Parsed) => {
    const next = { name, ...p };
    setPeq(next);
    setProfile(next);
    setHits(null);
    setQuery('');
  };
  const run = async (job: () => Promise<void>) => {
    setBusy(true);
    try {
      await job();
    } catch (e) {
      pushToast(`${t.peqFailed}: ${errorText(t, e)}`, 'error', 6000);
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="peq-profile">
      <div className="plugin-setting-row">
        <div className="plugin-setting-label">
          <span>{t.peqTitle}</span>
          <span className="plugin-desc">{profile ? profile.name : t.peqNone}</span>
        </div>
        {profile && (
          <button
            className="np-cancel-btn"
            onClick={() => {
              setPeq(null);
              setProfile(null);
            }}
          >
            {t.peqRemove}
          </button>
        )}
      </div>
      <p className="plugin-desc">{t.peqDesc}</p>
      <div className="peq-search-row">
        <div className="peq-search">
          <Search size={14} className="peq-search-icon" aria-hidden />
          <input
            type="search"
            className="settings-text-input np-input"
            placeholder={t.peqSearch}
            aria-label={t.peqSearch}
            value={query}
            maxLength={100}
            onChange={(e) => setQuery(e.target.value)}
          />
        </div>
        <button className="np-cancel-btn" disabled={busy} onClick={() => file.current?.click()}>
          {t.peqLoad}
        </button>
        <input
          ref={file}
          type="file"
          accept=".txt"
          hidden
          onChange={(e) => {
            const f = e.target.files?.[0];
            e.target.value = '';
            if (!f) return;
            void run(async () =>
              apply(
                f.name.replace(/\.txt$/i, ''),
                await invoke<Parsed>('peq_parse', { text: await f.text() })
              )
            );
          }}
        />
      </div>
      {searching && !hits && <p className="plugin-desc peq-status">{t.peqSearching}</p>}
      {hits && hits.length === 0 && <p className="plugin-desc peq-status">{t.peqNoHits}</p>}
      {models.length > 0 && (
        <ul className="peq-hits" aria-label={t.peqTitle} aria-busy={searching}>
          {models.map(([name, list]) => (
            <li key={name} className="peq-hit">
              <span className="peq-hit-name" title={name}>
                {name}
              </span>
              <span className="peq-hit-sources">
                {list.map((h) => {
                  const label = `${h.name} · ${h.source}`;
                  return (
                    <button
                      key={h.path}
                      type="button"
                      className={`library-chip peq-source${profile?.name === label ? ' active' : ''}`}
                      aria-label={label}
                      disabled={busy}
                      onClick={() =>
                        void run(async () =>
                          apply(label, await invoke<Parsed>('autoeq_fetch', { path: h.path }))
                        )
                      }
                    >
                      {h.source}
                    </button>
                  );
                })}
              </span>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
