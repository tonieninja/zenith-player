import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { isYouTubeVideoId } from '../utils/covers';

export type Chapter = { t: number; title: string };
/** Rozdziały z opisu filmu i „najczęściej odtwarzane”: [sekunda, 0..1]. */
export type Marks = { chapters: Chapter[]; heat: [number, number][] };

const KEEP = 60;
const known = new Map<string, Marks>();

export async function songMarks(id: string): Promise<Marks> {
  const had = known.get(id);
  if (had) return had;
  const marks = await invoke<Marks>('track_marks', { videoId: id });
  known.set(id, marks);
  if (known.size > KEEP) known.delete(known.keys().next().value!);
  return marks;
}

/** Znaczniki utworu; pytanie idzie dopiero, gdy utwór chwilę gra i okno widać. */
export function useSongMarks(id: string | undefined): Marks | null {
  const [marks, setMarks] = useState<Marks | null>(null);
  useEffect(() => {
    const had = id ? known.get(id) : undefined;
    setMarks(had ?? null);
    if (!id || had || !isYouTubeVideoId(id)) return;
    let timer = 0;
    let live = true;
    const ask = () => {
      window.clearTimeout(timer);
      if (document.hidden) return;
      timer = window.setTimeout(() => {
        document.removeEventListener('visibilitychange', ask);
        songMarks(id).then(
          (m) => live && setMarks(m),
          () => undefined
        );
      }, 1500);
    };
    document.addEventListener('visibilitychange', ask);
    ask();
    return () => {
      live = false;
      window.clearTimeout(timer);
      document.removeEventListener('visibilitychange', ask);
    };
  }, [id]);
  return marks;
}

export const chapterAt = (list: Chapter[], t: number): Chapter | undefined =>
  list.filter((c) => c.t <= t + 0.05).at(-1);

/** Wstecz w trakcie rozdziału wraca na jego początek, jak przycisk poprzedniego utworu. */
export function chapterJump(list: Chapter[], t: number, dir: 1 | -1): Chapter | undefined {
  return dir > 0 ? list.find((c) => c.t > t + 0.5) : list.filter((c) => c.t < t - 3).at(-1);
}

/** Gładka linia w układzie 100 × 100, z zerem na dole. */
export function heatPath(heat: [number, number][], duration: number): string {
  const p = heat.map(([t, v]) => [(t / duration) * 100, 100 - v * 100]);
  if (p.length < 2 || !(duration > 0)) return '';
  const n = (v: number) => v.toFixed(2);
  let d = `M0,100L${n(p[0][0])},${n(p[0][1])}`;
  for (let i = 1; i < p.length; i++) {
    const [[x0, y0], [x1, y1]] = [p[i - 1], p[i]];
    d += `Q${n(x0)},${n(y0)} ${n((x0 + x1) / 2)},${n((y0 + y1) / 2)}`;
  }
  return `${d}L100,${n(p[p.length - 1][1])}L100,100Z`;
}
