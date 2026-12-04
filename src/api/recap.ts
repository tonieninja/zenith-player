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

export function getRecap(p: RecapPeriod): Promise<Recap> {
  const [from, to] = periodRange(p);
  return invoke<Recap>('listening_recap', { from, to });
}
