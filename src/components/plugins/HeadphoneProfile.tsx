import { useEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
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
  const file = useRef<HTMLInputElement>(null);

  useEffect(() => {
    const q = query.trim();
    if (q.length < 2) {
      setHits(null);
      return;
    }
    let live = true;
    // indeks AutoEq pobiera się przy pierwszym wyszukiwaniu, więc nie pytamy przy każdym znaku
    const timer = window.setTimeout(() => {
      invoke<Hit[]>('autoeq_search', { query: q })
        .then((h) => live && setHits(h))
        .catch((e) => live && pushToast(`${t.peqFailed}: ${errorText(t, e)}`, 'error'));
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
        <input
          type="search"
          className="np-input"
          placeholder={t.peqSearch}
          value={query}
          maxLength={100}
          onChange={(e) => setQuery(e.target.value)}
        />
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
      {hits && (
        <div className="peq-hits" role="listbox" aria-label={t.peqTitle}>
          {hits.length === 0 && <p className="plugin-desc">{t.peqNoHits}</p>}
          {hits.map((h) => (
            <button
              key={h.path}
              type="button"
              role="option"
              aria-selected={false}
              className="peq-hit"
              disabled={busy}
              onClick={() =>
                void run(async () =>
                  apply(
                    `${h.name} · ${h.source}`,
                    await invoke<Parsed>('autoeq_fetch', { path: h.path })
                  )
                )
              }
            >
              <span>{h.name}</span>
              <span className="plugin-desc">{h.source}</span>
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
