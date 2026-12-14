const MARKS = 'zenith_dl_auto';

export type Mark = 'liked' | 'mix' | 'drop' | 'skip';

export function marks(): Record<string, Mark> {
  try {
    const v: unknown = JSON.parse(localStorage.getItem(MARKS) || '{}');
    return v && typeof v === 'object' && !Array.isArray(v) ? (v as Record<string, Mark>) : {};
  } catch {
    return {};
  }
}

export function changeMarks(change: (m: Record<string, Mark>) => void) {
  const m = marks();
  const before = JSON.stringify(m);
  change(m);
  const after = JSON.stringify(m);
  if (after !== before) localStorage.setItem(MARKS, after);
}

export const inOfflineMix = (ids: string[]) => {
  const m = marks();
  return ids.filter((id) => m[id] === 'mix');
};

export const keepDownloads = (ids: string[]) =>
  changeMarks((m) => ids.forEach((id) => delete m[id]));

export const refuseDownload = (id: string) => changeMarks((m) => void (m[id] = 'skip'));

export function dropLiked(id: string) {
  if (marks()[id] === 'liked') changeMarks((m) => void (m[id] = 'drop'));
}
