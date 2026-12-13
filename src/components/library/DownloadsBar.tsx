import { useEffect, useState } from 'react';
import type { Track } from '../../api/youtube';
import { errorText, type Strings } from '../../i18n';
import { autoLiked, setMixSize } from '../../plugins/autoDownloads';
import { changeMarks } from '../../plugins/downloadMarks';
import {
  clearDownloads,
  EXPORT_FORMATS,
  type ExportFormat,
  getExportFormat,
  onDownloadProgress,
  openDownloadsFolder,
  setExportFormat,
} from '../../plugins/offlineDownloads';
import { isYouTubeVideoId } from '../../utils/covers';
import { pushToast } from '../Toast';
import { ArmedButton } from '../ui/ArmedButton';
import { Select } from '../ui/Select';
import { downloadNow, exportingLabel, saveCopies } from './downloads';

// FLAC i WAV z Opusa albo AAC nie odzyskają tego, co YouTube już wyciął
const formatLabel = (f: ExportFormat, t: Strings) =>
  f === 'original'
    ? t.dlFormatOriginal
    : f === 'mp3'
      ? 'MP3 320 kb/s'
      : t.dlFormatConverted.replace('{fmt}', () => f.toUpperCase());

/** Czynności nad listą pobranych; `items` bywa puste i wtedy zostaje samo pobieranie. */
export function DownloadsBar({
  items,
  current,
  reload,
  openSettings,
  t,
}: {
  items: Track[];
  current: Track | null;
  reload: () => void;
  openSettings: () => void;
  t: Strings;
}) {
  const [busy, setBusy] = useState<Record<string, number>>({});
  const [format, setFormat] = useState<ExportFormat>(getExportFormat);
  const [copying, setCopying] = useState(0);
  useEffect(
    () =>
      onDownloadProgress((p) =>
        setBusy(({ [p.id]: _, ...rest }) =>
          p.finished ? rest : { ...rest, [p.id]: p.total > 0 ? p.done / p.total : 0 }
        )
      ),
    []
  );
  const part = Object.values(busy).at(-1);
  const canGet = current && isYouTubeVideoId(current.id) && !items.some((x) => x.id === current.id);
  const failed = (e: unknown) => pushToast(errorText(t, e), 'error');

  return (
    <div className="library-bar" data-testid="downloads-bar">
      {part !== undefined ? (
        <span role="status">{t.dlBusy.replace('{pct}', () => `${Math.round(part * 100)}%`)}</span>
      ) : (
        canGet && (
          <button
            type="button"
            className="np-cancel-btn"
            data-testid="dl-current"
            onClick={() => void downloadNow(current, t)}
          >
            {t.dlCurrent}
          </button>
        )
      )}
      <button
        type="button"
        className="np-cancel-btn"
        data-testid="dl-open-folder"
        onClick={() => void openDownloadsFolder().catch(failed)}
      >
        {t.dlOpenFolder}
      </button>
      <button type="button" className="np-cancel-btn" onClick={openSettings}>
        {t.settings}
      </button>
      {items.length > 0 && (
        <>
          <Select
            value={format}
            ariaLabel={t.dlExportFormat}
            options={EXPORT_FORMATS.map((f) => ({ value: f, label: formatLabel(f, t) }))}
            onChange={(f) => {
              setFormat(f);
              setExportFormat(f);
            }}
          />
          <button
            type="button"
            className="np-cancel-btn"
            disabled={copying > 0}
            onClick={() =>
              void saveCopies(
                items.map((x) => x.id),
                t,
                setCopying
              ).finally(() => setCopying(0))
            }
          >
            {copying ? exportingLabel(t, copying, items.length) : t.dlExportAll}
          </button>
          <ArmedButton
            label={t.dlClearAll}
            armedLabel={t.dlClearConfirm}
            onConfirm={() => {
              // inaczej skasowane pliki zaczęłyby się pobierać od nowa
              autoLiked.set(false);
              setMixSize(0);
              changeMarks((m) => Object.keys(m).forEach((id) => delete m[id]));
              void clearDownloads().catch(failed).finally(reload);
            }}
          />
        </>
      )}
    </div>
  );
}
