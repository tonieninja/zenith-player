const KEY = 'zenith_lyrics_fixes';
const MAX = 300;

/** Poprawki do tekstu jednego utworu: czego szukać i o ile przesunąć linie. */
export type LyricsFix = { title?: string; artist?: string; offsetMs?: number };

function read(): [string, LyricsFix][] {
  try {
    const saved: unknown = JSON.parse(localStorage.getItem(KEY) ?? '[]');
    return Array.isArray(saved) ? saved.filter((e) => Array.isArray(e) && e[1]) : [];
  } catch {
    return [];
  }
}

export const lyricsFix = (id: string | null | undefined): LyricsFix =>
  (id && read().find(([k]) => k === id)?.[1]) || {};

export function saveLyricsFix(id: string, patch: LyricsFix) {
  const fix = { ...lyricsFix(id), ...patch };
  const rest = read().filter(([k]) => k !== id);
  // najnowsze z przodu, więc limit wyrzuca poprawkę, której najdłużej nikt nie ruszał
  const next = Object.values(fix).some(Boolean) ? [[id, fix], ...rest].slice(0, MAX) : rest;
  localStorage.setItem(KEY, JSON.stringify(next));
}
