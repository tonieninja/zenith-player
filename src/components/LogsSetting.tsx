import { useEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { translations, type Language } from '../i18n';
import { pushToast } from './Toast';
import { Select } from './ui/Select';

export type LogLevel = 'error' | 'warn' | 'info' | 'debug';
export type LogEntry = { seq: number; t: number; level: LogLevel; msg: string };

// tyle samo trzyma bufor w Ruście
const MAX_LINES = 1000;

const RANK: Record<LogLevel, number> = { error: 0, warn: 1, info: 2, debug: 3 };

// poziom działa jak próg: przy ostrzeżeniach widać też błędy
export function filterLogs(list: LogEntry[], min: LogLevel): LogEntry[] {
  return list.filter((e) => RANK[e.level] <= RANK[min]);
}

const pad = (n: number) => String(n).padStart(2, '0');

export function formatLog(e: LogEntry): string {
  const d = new Date(e.t * 1000);
  const time = `${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
  return `${time} ${e.level.toUpperCase().padEnd(5)} ${e.msg}`;
}

export function LogsSetting({ lang }: { lang: Language }) {
  const t = translations[lang];
  const [open, setOpen] = useState(false);
  const [level, setLevel] = useState<LogLevel>('debug');
  const [logs, setLogs] = useState<LogEntry[]>([]);
  const lastSeq = useRef(0);

  useEffect(() => {
    if (!open) return;
    // co 2 s tylko nowe wpisy; bez nich lista się nie przerysowuje, a ukryte okno w ogóle nie pyta
    const load = () =>
      document.hidden ||
      void invoke<LogEntry[]>('diag_logs', { after: lastSeq.current }).then(
        (fresh) => {
          if (!fresh.length) return;
          lastSeq.current = fresh[fresh.length - 1].seq;
          setLogs((prev) => [...prev, ...fresh].slice(-MAX_LINES));
        },
        () => undefined
      );
    load();
    const id = window.setInterval(load, 2000);
    document.addEventListener('visibilitychange', load);
    return () => {
      window.clearInterval(id);
      document.removeEventListener('visibilitychange', load);
    };
  }, [open]);

  // Rust anonimizuje wpisy przy zapisie, więc kopia jest bezpieczna także bez otwierania listy
  const copy = () =>
    void invoke<LogEntry[]>('diag_logs')
      .then((list) =>
        navigator.clipboard.writeText(filterLogs(list, level).map(formatLog).join('\n') || '-')
      )
      .then(
        () => pushToast(t.logsCopied, 'success'),
        () => pushToast(t.loadFailed, 'error')
      );

  const shown = filterLogs(logs, level).reverse();
  return (
    <div className="settings-row-item local-files-row">
      <div className="settings-account-info">
        <span className="setting-label">{t.logsTitle}</span>
        <span className="plugin-desc">{t.logsDesc}</span>
        <span className="plugin-desc">
          {t.nerdStats}: {t.nerdStatsHint}
        </span>
      </div>
      <div className="local-files-add">
        <Select
          value={level}
          options={[
            { value: 'debug', label: t.logsLevelAll },
            { value: 'info', label: t.logsLevelInfo },
            { value: 'warn', label: t.logsLevelWarn },
            { value: 'error', label: t.logsLevelError },
          ]}
          onChange={setLevel}
          ariaLabel={t.logsLevel}
        />
        <button
          type="button"
          className="np-cancel-btn"
          aria-expanded={open}
          onClick={() => setOpen(!open)}
        >
          {open ? t.logsHide : t.logsShow}
        </button>
        <button type="button" className="lang-option-btn settings-action-btn" onClick={copy}>
          {t.logsCopy}
        </button>
      </div>
      {open && (
        <div className="diag-log" role="log" aria-label={t.logsTitle} tabIndex={0}>
          {shown.length ? (
            shown.map((e) => (
              <div key={e.seq} className={`diag-log-row is-${e.level}`}>
                {formatLog(e)}
              </div>
            ))
          ) : (
            <div className="plugin-desc">{t.logsEmpty}</div>
          )}
        </div>
      )}
    </div>
  );
}
