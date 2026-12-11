import { invoke } from '@tauri-apps/api/core';

export type RecapPeriod = 'year' | 'lastYear' | 'days30' | 'all';

export interface Recap {
  plays: number;
  minutes: number;
  artists: number;
  tracks: number;
  newArtists: number | null;
  topArtists: { name: string; plays: number; minutes: number }[];
  topTracks: { id: string; title: string; artist: string; plays: number }[];
  hours: number[];
  busiestDay: { date: string; minutes: number } | null;
  streak: number;
}

/** Granice okresu w czasie lokalnym, bo „ten rok” zaczyna się o północy 1 stycznia u słuchacza. */
export function periodRange(p: RecapPeriod, now = new Date()): [number, number] {
  const y = now.getFullYear();
  const end = now.getTime() + 1;
  switch (p) {
    case 'year':
      return [new Date(y, 0, 1).getTime(), end];
    case 'lastYear':
      return [new Date(y - 1, 0, 1).getTime(), new Date(y, 0, 1).getTime()];
    case 'days30':
      return [end - 30 * 86_400_000, end];
    case 'all':
      return [0, end];
  }
}

/** Baner „Twoje rok” w grudniu pokazuje bieżący rok, w styczniu miniony; w pozostałych miesiącach nic. */
export function recapBanner(now = new Date()): { period: RecapPeriod; year: number } | null {
  const m = now.getMonth();
  if (m === 11) return { period: 'year', year: now.getFullYear() };
  if (m === 0) return { period: 'lastYear', year: now.getFullYear() - 1 };
  return null;
}

// w styczniu „ten rok” ma kilka dni, więc podsumowanie otwiera się na minionym
export const defaultRecapPeriod = (now = new Date()): RecapPeriod =>
  now.getMonth() === 0 ? 'lastYear' : 'year';

/** Rok, którego dotyczy okres, albo null dla okresów bez roku. */
export function recapYear(p: RecapPeriod, now = new Date()): number | null {
  if (p === 'year') return now.getFullYear();
  if (p === 'lastYear') return now.getFullYear() - 1;
  return null;
}

export function getRecap(p: RecapPeriod, now = new Date()): Promise<Recap> {
  const [from, to] = periodRange(p, now);
  return invoke<Recap>('listening_recap', { from, to });
}
