import { listen } from '@tauri-apps/api/event';
import { useEffect, useState } from 'react';
import { errorText, type translations } from '../../i18n';
import { formatBytes } from '../../plugins/offlineDownloads';
import { FlagRow } from '../ui/FlagRow';
import { Select } from '../ui/Select';
import {
  getKaraokeLimit,
  getKaraokeModel,
  karaokeGpu,
  karaokeInstall,
  karaokeRemove,
  karaokeStatus,
  KARAOKE_LIMITS_MB,
  setKaraokeLimit,
  setKaraokeModel,
  type KaraokeEvent,
  type KaraokeModel,
  type KaraokeStatus,
} from '../../plugins/karaoke';

type T = (typeof translations)['en'];

export function KaraokeSettings({ t }: { t: T }) {
  const [st, setSt] = useState<KaraokeStatus | null>(null);
  const [picked, setPicked] = useState<KaraokeModel>(getKaraokeModel);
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
  const model = st.models.find((m) => m.id === picked)!;
  const names = { light: t.karaokeLight, balanced: t.karaokeBalanced, best: t.karaokeBest };
  const about = {
    light: t.karaokeLightDesc,
    balanced: t.karaokeBalancedDesc,
    best: t.karaokeBestDesc,
  };
  const mark = (id: KaraokeModel | null) =>
    setSt({
      ...st,
      models: st.models.map((m) => ({ ...m, installed: id ? m.installed || m.id === id : false })),
    });
  const pick = (id: KaraokeModel) => {
    setPicked(id);
    // niepobrany model wchodzi dopiero po pobraniu, do tego czasu karaoke liczy poprzednim
    if (st.models.some((m) => m.id === id && m.installed)) setKaraokeModel(id);
  };
  const install = () => {
    setErr('');
    setPct(0);
    void karaokeInstall(picked)
      .then(() => {
        mark(picked);
        setKaraokeModel(picked);
      })
      .catch((e) => setErr(errorText(t, e)))
      .finally(() => setPct(null));
  };
  const remove = () =>
    void karaokeRemove()
      .then(() => {
        mark(null);
        setUsed(0);
      })
      .catch((e) => setErr(errorText(t, e)));
  const any = st.models.some((m) => m.installed);
  return (
    <>
      <p className="plugin-desc">{t.karaokeHow}</p>
      <div className="plugin-setting-row">
        <div className="plugin-setting-label">
          <span>{t.karaokeModel}</span>
          <span className="plugin-desc">{about[picked]}</span>
        </div>
        <Select
          value={picked}
          ariaLabel={t.karaokeModel}
          options={st.models.map((m) => ({ value: m.id, label: names[m.id] }))}
          onChange={pick}
        />
      </div>
      {!model.installed && (
        <div className="plugin-setting-row">
          <div className="plugin-setting-label">
            <span>{t.karaokeNeedsDownload}</span>
          </div>
          <button
            type="button"
            className="lang-option-btn settings-action-btn"
            disabled={pct !== null}
            onClick={install}
          >
            {pct === null
              ? t.karaokeDownload.replace('{mb}', String(model.downloadMb))
              : t.karaokeDownloading.replace('{pct}', String(pct))}
          </button>
        </div>
      )}
      {st.gpu && <FlagRow flag={karaokeGpu} label={t.karaokeGpu} desc={t.karaokeGpuDesc} />}
      {any && (
        <>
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
              options={KARAOKE_LIMITS_MB.map((mb) => ({
                value: mb,
                label: mb < 1024 ? `${mb} MB` : `${mb / 1024} GB`,
              }))}
              onChange={setLimit}
            />
          </div>
          <div className="plugin-setting-row">
            <div className="plugin-setting-label">
              <span>{t.karaokeInstalled}</span>
            </div>
            <button type="button" className="np-cancel-btn" onClick={remove}>
              {t.karaokeRemove}
            </button>
          </div>
        </>
      )}
      {err && <p className="plugin-desc">{err}</p>}
      <p className="plugin-desc">{t.karaokeCredit}</p>
    </>
  );
}
