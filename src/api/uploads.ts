import { invoke } from '@tauri-apps/api/core';
import type { Language, Strings } from '../i18n';
import { ytmAction } from './ytm/auth';
import type { Track } from './ytm/types';

export interface UploadReport {
  added: number;
  known: number;
  big: string[];
  failed: string[];
  stopped: boolean;
  expired: boolean;
}

export interface UploadProgress {
  done: number;
  total: number;
  percent: number;
  report: UploadReport | null;
}

export const addUploads = (lang: Language) => invoke<void>('uploads_add', { lang });
export const stopUploads = () => invoke<void>('uploads_stop');

const names = (list: string[]) => list.slice(0, 3).join(', ') + (list.length > 3 ? '…' : '');

export function uploadSummary(r: UploadReport, t: Strings): string {
  return [
    r.stopped && t.upStopped,
    r.added && t.upAdded.replace('{n}', String(r.added)),
    r.known && t.upKnown.replace('{n}', String(r.known)),
    r.big.length && t.upBig.replace('{names}', () => names(r.big)),
    r.failed.length && t.upFailed.replace('{names}', () => names(r.failed)),
  ]
    .filter(Boolean)
    .join(' ');
}

export async function deleteUploads(tracks: Track[], lang: Language) {
  const gone = new Set<string>();
  let error: unknown = null;
  for (const t of tracks.filter((x) => x.upload)) {
    try {
      await ytmAction('music/delete_privately_owned_entity', { entityId: t.upload }, lang);
      gone.add(t.id);
    } catch (e) {
      error = e;
      break;
    }
  }
  return { gone, error };
}
