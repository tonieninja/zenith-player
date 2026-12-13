import { useEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { translations, type Language } from '../i18n';
import { withKey } from '../plugins/keyboardShortcuts';
import { pushToast } from './Toast';
import { Select } from './ui/Select';
import {
  copyReport,
  filterLogs,
  formatLog,
  reportProblem,
  type LogEntry,
  type LogLevel,
} from '../utils/report';

// tyle samo trzyma bufor w Ruście
const MAX_LINES = 1000;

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

  const copy = () =>
    void copyReport(level).then(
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
          {withKey(t.nerdStats, 'nerd-stats')}: {t.nerdStatsHint}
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

export function ReportSetting({ lang }: { lang: Language }) {
  const t = translations[lang];
  return (
    <div className="settings-row-item settings-toggle-row">
      <div className="settings-account-info">
        <span className="setting-label">{t.reportTitle}</span>
        <span className="plugin-desc">{t.reportDesc}</span>
      </div>
      <button
        type="button"
        className="lang-option-btn settings-action-btn"
        onClick={() =>
          void reportProblem().then(
            () => pushToast(t.reportCopied, 'success'),
            () => pushToast(t.loadFailed, 'error')
          )
        }
      >
        {t.reportButton}
      </button>
    </div>
  );
}
