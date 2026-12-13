import type { Track } from '../../api/youtube';
import { errorText, type Strings } from '../../i18n';
import {
  downloadTrack,
  exportDownload,
  getExportFormat,
  pickExportFolder,
} from '../../plugins/offlineDownloads';
import { pushToast } from '../Toast';

const failed = (t: Strings, e: unknown) =>
  pushToast(
    t.dlFailed.replace('{err}', () => errorText(t, e)),
    'error'
  );

export async function downloadNow(track: Track, t: Strings) {
  pushToast(
    t.dlStarted.replace('{title}', () => track.title),
    'info'
  );
  try {
    await downloadTrack(track, track.durationSec ?? 0);
    pushToast(t.dlSaved, 'success');
  } catch (e) {
    failed(t, e);
  }
}

export const exportingLabel = (t: Strings, n: number, total: number) =>
  t.dlExporting.replace('{n}', String(n)).replace('{total}', String(total));

/** Kopie pobranych utworów w folderze, o który pyta system. */
export async function saveCopies(
  ids: string[],
  t: Strings,
  onStep: (n: number) => void = (n) => pushToast(exportingLabel(t, n, ids.length), 'info')
) {
  const dir = await pickExportFolder().catch((e) => failed(t, e));
  if (!dir) return;
  let ok = 0;
  let error: unknown;
  // pliki idą po kolei: kodowanie MP3 i FLAC zajmuje rdzeń, a kilka naraz zablokowałoby odtwarzanie
  for (const [i, id] of ids.entries()) {
    onStep(i + 1);
    try {
      await exportDownload(id, getExportFormat(), dir);
      ok += 1;
    } catch (e) {
      error = e;
    }
  }
  if (ok)
    pushToast(
      t.dlExported.replace('{n}', String(ok)).replace('{dir}', () => dir),
      'success',
      6000
    );
  if (error) failed(t, error);
}
