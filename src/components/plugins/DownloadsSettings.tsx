import { useEffect, useState } from 'react';
import type { Track } from '../../api/youtube';
import { errorText, type translations } from '../../i18n';
import { formatTime } from '../../utils/playback';
import { pluginManager } from '../../plugins';
import {
  autoLiked,
  getMixSize,
  MIX_SIZES,
  setMixSize,
  useMixSize,
} from '../../plugins/autoDownloads';
import { changeMarks, inOfflineMix, refuseDownload } from '../../plugins/downloadMarks';
import {
  clearDownloads,
  deleteDownload,
  downloadLyrics,
  downloadTags,
  downloadTrack,
  DownloadEntry,
  DOWNLOAD_LIMITS_GB,
  entryToTrack,
  EXPORT_FORMATS,
  exportDownload,
  type ExportFormat,
  formatBytes,
  getDownloadLimitGb,
  getExportFormat,
  nearDownloadLimit,
  pickExportFolder,
  setDownloadLimitGb,
  setExportFormat,
  listDownloads,
  onDownloadProgress,
  openDownloadsFolder,
} from '../../plugins/offlineDownloads';
import { FlagRow } from '../ui/FlagRow';
import { OptionRow } from '../ui/OptionRow';
import { Select } from '../ui/Select';

type T = (typeof translations)['en'];

export function DownloadsSettings({
  t,
  currentTrack,
  onPlayTrack,
}: {
  t: T;
  currentTrack?: Track | null;
  onPlayTrack?: (track: Track, list: Track[]) => void;
}) {
  const [items, setItems] = useState<DownloadEntry[]>([]);
  const [busy, setBusy] = useState<Record<string, number>>({});
  const [err, setErr] = useState('');
  const [confirmClear, setConfirmClear] = useState(false);
  const [format, setFormat] = useState<ExportFormat>(getExportFormat);
  const [limitGb, setLimitGb] = useState(getDownloadLimitGb);
  const [exporting, setExporting] = useState<{ done: number; total: number } | null>(null);
  const [exported, setExported] = useState('');
  const tagsOn = downloadTags.useValue();
  const mixSize = useMixSize();

  useEffect(() => {
    void listDownloads().then(setItems);
    return onDownloadProgress((p) => {
      // pobranie z menu okładki też kończy się tutaj, więc lista odświeża się sama
      if (p.finished) {
        setBusy((b) => {
          const n = { ...b };
          delete n[p.id];
          return n;
        });
        void listDownloads().then(setItems);
        return;
      }
      setBusy((b) => ({ ...b, [p.id]: p.total > 0 ? p.done / p.total : 0 }));
    });
  }, []);

  const saved = new Set(items.map((i) => i.id));
  const cur = currentTrack && currentTrack.type === 'track' ? currentTrack : null;
  const curBusy = cur ? busy[cur.id] : undefined;
  const total = items.reduce((a, i) => a + i.size, 0);
  const inMix = new Set(inOfflineMix(items.map((i) => i.id)));
  const mix = items.filter((i) => inMix.has(i.id)).map(entryToTrack);
  // wyłączona wtyczka nie wczytałaby plików, które właśnie mają się pobierać
  const turnOn = () => pluginManager.setEnabled('offline-downloads', true);

  const start = async () => {
    if (!cur) return;
    setErr('');
    setBusy((b) => ({ ...b, [cur.id]: 0 }));
    try {
      await downloadTrack(cur, cur.durationSec ?? 0);
      setItems(await listDownloads());
    } catch (e) {
      setErr(t.dlFailed.replace('{err}', () => errorText(t, e)));
    } finally {
      setBusy((b) => {
        const n = { ...b };
        delete n[cur.id];
        return n;
      });
    }
  };

  // pliki idą po kolei: kodowanie MP3 i FLAC zajmuje rdzeń, a kilka naraz zablokowałoby odtwarzanie
  const saveCopies = async (ids: string[]) => {
    setErr('');
    setExported('');
    let dir: string | null;
    try {
      dir = await pickExportFolder();
    } catch (e) {
      setErr(t.dlFailed.replace('{err}', () => errorText(t, e)));
      return;
    }
    if (!dir) return;
    let ok = 0;
    for (const [i, id] of ids.entries()) {
      setExporting({ done: i, total: ids.length });
      try {
        await exportDownload(id, format, dir);
        ok += 1;
      } catch (e) {
        setErr(t.dlFailed.replace('{err}', () => errorText(t, e)));
      }
    }
    setExporting(null);
    if (ok) setExported(t.dlExported.replace('{n}', String(ok)).replace('{dir}', () => dir));
  };

  let label = t.dlCurrent;
  if (!cur) label = t.dlNothing;
  else if (saved.has(cur.id)) label = t.dlCurrentDone;
  else if (curBusy !== undefined)
    label = t.dlBusy.replace('{pct}', () => `${Math.round(curBusy * 100)}%`);

  return (
    <div className="plugin-setting-col" data-testid="downloads-settings">
      <p className="plugin-desc">{t.dlHint}</p>
      <FlagRow flag={downloadTags} label={t.dlTags} desc={t.dlTagsDesc} />
      {tagsOn && <FlagRow flag={downloadLyrics} label={t.dlLyrics} desc={t.dlLyricsDesc} />}
      <FlagRow flag={autoLiked} label={t.dlLiked} desc={t.dlLikedDesc} onChanged={turnOn} />
      <OptionRow label={t.dlMix} desc={t.dlMixDesc}>
        {mix.length > 0 && onPlayTrack && (
          <button type="button" className="np-cancel-btn" onClick={() => onPlayTrack(mix[0], mix)}>
            {t.dlPlay}
          </button>
        )}
        <Select
          value={mixSize}
          ariaLabel={t.dlMix}
          options={MIX_SIZES.map((n) => ({
            value: n,
            label: n ? t.dlMixSongs.replace('{n}', String(n)) : t.reverbOff,
          }))}
          onChange={(n) => {
            setMixSize(n);
            if (n) turnOn();
          }}
        />
      </OptionRow>
      <div>
        <button
          type="button"
          className="np-cancel-btn"
          data-testid="dl-current"
          disabled={!cur || saved.has(cur.id) || curBusy !== undefined}
          onClick={() => void start()}
        >
          {label}
        </button>{' '}
        <button
          type="button"
          className="np-cancel-btn"
          data-testid="dl-open-folder"
          onClick={() => void openDownloadsFolder().catch((e) => setErr(errorText(t, e)))}
        >
          {t.dlOpenFolder}
        </button>
      </div>
      {err && <p className="plugin-desc">{err}</p>}
      <div className="dl-export-row">
        <span className="plugin-desc">{t.dlLimit}</span>
        <Select
          value={limitGb}
          ariaLabel={t.dlLimit}
          options={DOWNLOAD_LIMITS_GB.map((gb) => ({
            value: gb,
            label: gb ? `${gb} GB` : t.dlLimitNone,
          }))}
          onChange={(gb) => {
            setDownloadLimitGb(gb);
            setLimitGb(gb);
          }}
        />
      </div>
      {nearDownloadLimit(total, limitGb) && (
        <p className="plugin-desc" data-testid="dl-limit-near">
          {t.dlLimitNear
            .replace('{size}', () => formatBytes(total))
            .replace('{limit}', () => `${limitGb} GB`)}
        </p>
      )}
      {items.length === 0 ? (
        <p className="plugin-desc" data-testid="dl-empty">
          {t.dlEmpty}
        </p>
      ) : (
        <>
          <p className="plugin-desc">
            {(items.length === 1 ? t.dlTotalOne : t.dlTotal)
              .replace('{n}', String(items.length))
              .replace('{size}', () => formatBytes(total))}
          </p>
          <div className="dl-export-row">
            <span className="plugin-desc">{t.dlExportFormat}</span>
            <Select
              value={format}
              ariaLabel={t.dlExportFormat}
              options={EXPORT_FORMATS.map((f) => ({
                value: f,
                // FLAC i WAV z Opusa albo AAC nie odzyskają tego, co YouTube już wyciął
                label:
                  f === 'original'
                    ? t.dlFormatOriginal
                    : f === 'mp3'
                      ? 'MP3 320 kb/s'
                      : t.dlFormatConverted.replace('{fmt}', () => f.toUpperCase()),
              }))}
              onChange={(f) => {
                setFormat(f);
                setExportFormat(f);
              }}
            />
            <button
              type="button"
              className="np-cancel-btn"
              disabled={exporting !== null}
              onClick={() => void saveCopies(items.map((i) => i.id))}
            >
              {exporting
                ? t.dlExporting
                    .replace('{n}', String(exporting.done + 1))
                    .replace('{total}', String(exporting.total))
                : t.dlExportAll}
            </button>
          </div>
          {exported && <p className="plugin-desc">{exported}</p>}
          <ol className="plugin-mini-list">
            {items.map((d) => (
              <li key={d.id} className="dl-row">
                <button
                  type="button"
                  className="plugin-mini-list-btn"
                  disabled={!onPlayTrack}
                  title={t.dlPlay}
                  onClick={() => onPlayTrack?.(entryToTrack(d), items.map(entryToTrack))}
                >
                  <span className="plugin-mini-list-title">{d.title}</span>
                  <span className="plugin-desc">
                    {d.artist}
                    {d.duration > 0 ? ` · ${fmtDur(d.duration)}` : ''} · {formatBytes(d.size)}
                  </span>
                </button>
                <button
                  type="button"
                  className="np-cancel-btn"
                  disabled={exporting !== null}
                  aria-label={`${t.dlExportOne} ${d.title}`}
                  onClick={() => void saveCopies([d.id])}
                >
                  {t.dlExportOne}
                </button>
                <button
                  type="button"
                  className="np-cancel-btn"
                  aria-label={`${t.dlDelete} ${d.title}`}
                  onClick={async () => {
                    await deleteDownload(d.id).catch((e) =>
                      setErr(t.dlFailed.replace('{err}', () => errorText(t, e)))
                    );
                    if (autoLiked.get() || getMixSize()) refuseDownload(d.id);
                    setItems(await listDownloads());
                  }}
                >
                  {t.dlDelete}
                </button>
              </li>
            ))}
          </ol>
          <div>
            <button
              type="button"
              className="np-cancel-btn"
              onClick={async () => {
                if (!confirmClear) {
                  setConfirmClear(true);
                  return;
                }
                setConfirmClear(false);
                // inaczej skasowane pliki zaczęłyby się pobierać od nowa
                autoLiked.set(false);
                setMixSize(0);
                changeMarks((m) => Object.keys(m).forEach((id) => delete m[id]));
                await clearDownloads().catch((e) =>
                  setErr(t.dlFailed.replace('{err}', () => errorText(t, e)))
                );
                setItems(await listDownloads());
              }}
            >
              {confirmClear ? t.dlClearConfirm : t.dlClearAll}
            </button>
          </div>
        </>
      )}
    </div>
  );
}

function fmtDur(secs: number): string {
  return formatTime(Math.round(secs));
}
