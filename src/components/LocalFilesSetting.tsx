import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { X } from 'lucide-react';
import { errorText, translations, type Language } from '../i18n';
import { pushToast } from './Toast';

const KEY = 'zenith_local_folders';

function readFolders(): string[] {
  try {
    const v = JSON.parse(localStorage.getItem(KEY) || '[]');
    return Array.isArray(v) ? v.filter((x): x is string => typeof x === 'string') : [];
  } catch {
    return [];
  }
}

let retryTimer = 0;

// Rust skanuje jeden zestaw naraz; lista zmieniona w trakcie skanu czeka na jego koniec, a nie na restart
function scanFolders(): Promise<void> {
  window.clearTimeout(retryTimer);
  return invoke('local_scan', { folders: readFolders() }).then(
    () => undefined,
    (e) => {
      if (!/already running/i.test(String(e))) throw e;
      retryTimer = window.setTimeout(() => void scanFolders().catch(() => undefined), 1000);
    }
  );
}

/** Dopisuje foldery (np. upuszczone na okno) i skanuje; false, gdy wszystkie już były na liście. */
export function addLocalFolders(paths: string[]): boolean {
  const have = readFolders();
  const fresh = paths.filter((p) => !have.includes(p));
  if (!fresh.length) return false;
  localStorage.setItem(KEY, JSON.stringify([...have, ...fresh]));
  void scanFolders().catch(() => undefined);
  return true;
}

/** Przy starcie dopisuje nowe pliki; niezmienione Rust pomija po dacie modyfikacji. */
export function rescanLocalFolders() {
  if (readFolders().length) void scanFolders().catch(() => undefined);
}

export function LocalFilesSetting({ lang }: { lang: Language }) {
  const t = translations[lang];
  const [folders, setFolders] = useState(readFolders);
  const [path, setPath] = useState('');
  const [manual, setManual] = useState(false);
  const [picking, setPicking] = useState(false);
  const [count, setCount] = useState(0);
  const [counts, setCounts] = useState<number[]>([]);
  const [skipped, setSkipped] = useState(0);
  const [scan, setScan] = useState<{ seen: number; total: number } | null>(null);

  useEffect(() => {
    const status = () =>
      void invoke<{ count: number; folders: number[]; skipped: number }>('local_status', {
        folders: readFolders(),
      }).then(
        (s) => {
          setCount(s?.count ?? 0);
          setCounts(s?.folders ?? []);
          setSkipped(s?.skipped ?? 0);
        },
        () => undefined
      );
    status();
    const off = listen<{ done: boolean; seen: number; total: number }>('local-scan', (e) => {
      if (e.payload.done) {
        setScan(null);
        status();
      } else setScan(e.payload);
    });
    return () => void off.then((f) => f());
  }, []);

  const save = (next: string[]) => {
    setFolders(next);
    localStorage.setItem(KEY, JSON.stringify(next));
    // zdarzenie końca pustego skanu potrafi przyjść przed odpowiedzią komendy, więc stan ustawiamy wcześniej
    setScan({ seen: 0, total: 0 });
    scanFolders().catch((e) => {
      setScan(null);
      pushToast(errorText(t, e), 'error');
    });
  };

  const add = (p: string) => {
    const v = p.trim();
    if (v && !folders.includes(v)) save([...folders, v]);
  };

  return (
    <div className="settings-row-item local-files-row">
      <div className="settings-account-info">
        <span className="setting-label">{t.localTitle}</span>
        <span className="plugin-desc">{t.localDesc}</span>
        <span className="plugin-desc">
          {scan
            ? t.localScanning
                .replace('{seen}', String(scan.seen))
                .replace('{total}', String(scan.total))
            : t.localCount.replace('{n}', String(count))}
        </span>
        {!scan && skipped > 0 && (
          <span className="plugin-desc">{t.localSkipped.replace('{n}', String(skipped))}</span>
        )}
      </div>
      {folders.map((f, i) => (
        <div key={f} className="local-files-folder">
          <span title={f}>{f}</span>
          {/* liczby przychodzą po skanie; przy zmienionej liście indeksy wskazywałyby inne foldery */}
          {!scan && counts.length === folders.length && (
            <span className="local-files-n">
              {t.localFolderCount.replace('{n}', String(counts[i]))}
            </span>
          )}
          <button
            type="button"
            className="local-lib-icon"
            aria-label={t.localRemove}
            title={t.localRemove}
            onClick={() => save(folders.filter((x) => x !== f))}
          >
            <X size={14} />
          </button>
        </div>
      ))}
      {manual ? (
        <form
          className="local-files-add"
          onSubmit={(e) => {
            e.preventDefault();
            setPath('');
            add(path);
          }}
        >
          <input
            autoFocus
            className="lib-input"
            aria-label={t.localPathPlaceholder}
            placeholder={t.localPathPlaceholder}
            value={path}
            onChange={(e) => setPath(e.target.value)}
          />
          <button type="submit" className="np-cancel-btn" disabled={!path.trim()}>
            {t.localAdd}
          </button>
        </form>
      ) : (
        <button
          type="button"
          className="np-cancel-btn local-files-pick"
          disabled={picking}
          onClick={() => {
            setPicking(true);
            void invoke<string | null>('local_pick_folder')
              .then(
                (p) => p && add(p),
                (e) => {
                  // bez systemowego okna (np. brak GTK) folder da się jeszcze dodać ścieżką
                  setManual(true);
                  pushToast(`${t.localPickFailed} ${errorText(t, e)}`, 'error');
                }
              )
              .finally(() => setPicking(false));
          }}
        >
          {t.localAdd}
        </button>
      )}
    </div>
  );
}
