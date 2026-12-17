import { listen } from '@tauri-apps/api/event';
import { useEffect, useState } from 'react';
import { errorText, type translations } from '../../i18n';
import { formatBytes } from '../../plugins/offlineDownloads';
import { Select } from '../ui/Select';
import {
  getKaraokeLimit,
  karaokeInstall,
  karaokeRemove,
  karaokeStatus,
  KARAOKE_LIMITS_MB,
  setKaraokeLimit,
  type KaraokeEvent,
  type KaraokeStatus,
} from '../../plugins/karaoke';

type T = (typeof translations)['en'];

export function KaraokeSettings({ t }: { t: T }) {
  const [st, setSt] = useState<KaraokeStatus | null>(null);
  const [pct, setPct] = useState<number | null>(null);
  const [err, setErr] = useState('');
  const [limit, setLimit] = useState(getKaraokeLimit);
  const [used, setUsed] = useState<number | null>(null);
  useEffect(() => {
    void setKaraokeLimit(limit).then(setUsed, () => undefined);
  }, [limit]);
  useEffect(() => {
    let alive = true;
    void karaokeStatus()
      .then((s) => alive && setSt(s))
      .catch(() => undefined);
    const un = listen<KaraokeEvent>('zenith-karaoke', ({ payload: p }) => {
      if (p.kind === 'install' && p.total > 0) setPct(Math.floor((p.done / p.total) * 100));
    }).catch(() => null);
    return () => {
      alive = false;
      void un.then((f) => f?.());
    };
  }, []);
  if (!st) return null;
  if (!st.supported) return <p className="plugin-desc">{t.settingNotHere}</p>;
  const install = () => {
    setErr('');
    setPct(0);
    void karaokeInstall()
      .then(() => setSt({ ...st, installed: true }))
      .catch((e) => setErr(errorText(t, e)))
      .finally(() => setPct(null));
  };
  const remove = () =>
    void karaokeRemove()
      .then(() => setSt({ ...st, installed: false }))
      .catch((e) => setErr(errorText(t, e)));
  return (
    <>
      <div className="plugin-setting-row">
        <div className="plugin-setting-label">
          <span>{st.installed ? t.karaokeInstalled : t.karaokeNeedsDownload}</span>
          <span className="plugin-desc">{t.karaokeHow}</span>
        </div>
        {st.installed ? (
          <button type="button" className="np-cancel-btn" onClick={remove}>
            {t.karaokeRemove}
          </button>
        ) : (
          <button
            type="button"
            className="lang-option-btn settings-action-btn"
            disabled={pct !== null}
            onClick={install}
          >
            {pct === null
              ? t.karaokeDownload.replace('{mb}', String(st.downloadMb))
              : t.karaokeDownloading.replace('{pct}', String(pct))}
          </button>
        )}
      </div>
      {st.installed && (
        <div className="plugin-setting-row">
          <div className="plugin-setting-label">
            <span>{t.karaokeLimit}</span>
            <span className="plugin-desc">
              {t.karaokeLimitDesc.replace('{size}', () => formatBytes(used ?? 0))}
            </span>
          </div>
          <Select
            value={limit}
            ariaLabel={t.karaokeLimit}
            options={KARAOKE_LIMITS_MB.map((mb) => ({ value: mb, label: formatBytes(mb * 1e6) }))}
            onChange={setLimit}
          />
        </div>
      )}
      {err && <p className="plugin-desc">{err}</p>}
      <p className="plugin-desc">{t.karaokeCredit}</p>
    </>
  );
}
