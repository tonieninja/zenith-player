import { invoke } from '@tauri-apps/api/core';
import { useEffect, useState } from 'react';
import { errorText, translations, type Language } from '../i18n';
import { pushToast } from './Toast';

type TastePick = { name: string; cover: string; selection: string; impression: string };

/** Pytanie YouTube Music „kogo lubisz”: zaznaczeni wykonawcy kształtują polecenia na koncie. */
export function TastePicker({ lang, onSaved }: { lang: Language; onSaved: () => void }) {
  const t = translations[lang];
  const [picks, setPicks] = useState<TastePick[] | null>(null);
  const [on, setOn] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    let live = true;
    invoke<TastePick[]>('ytm_taste', { lang }).then(
      (p) => live && setPicks(p),
      () => live && setPicks([])
    );
    return () => {
      live = false;
    };
  }, [lang]);
  if (!picks?.length) return <p role="status">{picks ? t.tasteEmpty : t.loadingMore}</p>;
  const save = async () => {
    setBusy(true);
    try {
      await invoke('ytm_taste_save', { lang, shown: picks.map((p) => p.impression), picked: on });
      pushToast(t.tasteSaved, 'success');
      onSaved();
    } catch (e) {
      pushToast(errorText(t, e), 'error');
      setBusy(false);
    }
  };
  return (
    <>
      <div className="taste-grid">
        {picks.map((p) => (
          <button
            key={p.selection}
            type="button"
            className="taste-pick"
            aria-pressed={on.includes(p.selection)}
            onClick={() =>
              setOn((l) =>
                l.includes(p.selection) ? l.filter((x) => x !== p.selection) : [...l, p.selection]
              )
            }
          >
            <img alt="" loading="lazy" src={p.cover} />
            <span>{p.name}</span>
          </button>
        ))}
      </div>
      <button
        type="button"
        className="np-create-btn"
        disabled={!on.length || busy}
        onClick={() => void save()}
      >
        {t.libSave}
      </button>
    </>
  );
}
