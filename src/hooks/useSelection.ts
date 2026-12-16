import { useEffect, useMemo, useRef, useState, type MouseEvent } from 'react';
import type { Track } from '../api/youtube';
import { isTrackRow } from '../utils/tracks';
import { useLatest } from './useLatest';

const NONE: ReadonlyMap<number, Track> = new Map();

let active: { clear: () => void; all: () => void; tracks: () => Track[] } | null = null;
export const activeSelection = () => active;

export function clearSelection(): boolean {
  const had = active;
  had?.clear();
  return !!had;
}

export function selectAllRows(): boolean {
  active?.all();
  return !!active;
}

export function useSelection(rows: Track[]) {
  const [picked, setPicked] = useState(NONE);
  const anchor = useRef(0);
  const valid = useMemo(() => [...picked].every(([i, x]) => rows[i]?.id === x.id), [picked, rows]);
  if (!valid) setPicked(NONE);
  const now = valid ? picked : NONE;
  const on = now.size > 0;

  const api = useLatest({
    clear: () => setPicked(NONE),
    all: () => setPicked(new Map([...rows.entries()].filter(([, x]) => isTrackRow(x)))),
    tracks: () => [...now.keys()].sort((a, b) => a - b).map((i) => rows[i]),
  });
  useEffect(() => {
    if (!on) return;
    const me = {
      clear: () => api.current.clear(),
      all: () => api.current.all(),
      tracks: () => api.current.tracks(),
    };
    active?.clear();
    active = me;
    return () => {
      if (active === me) active = null;
    };
  }, [on, api]);

  const onClickCapture = (e: MouseEvent<HTMLElement>) => {
    const at = (e.target as Element).closest<HTMLElement>('[data-row]')?.dataset.row;
    const ctrl = e.ctrlKey || e.metaKey;
    if (at === undefined || !(on || ctrl || e.shiftKey)) return;
    e.preventDefault();
    e.stopPropagation();
    const i = Number(at);
    const next = new Map(e.shiftKey && !ctrl ? NONE : now);
    if (e.shiftKey) {
      const from = on ? anchor.current : i;
      for (let k = Math.min(from, i); k <= Math.max(from, i); k += 1)
        if (isTrackRow(rows[k])) next.set(k, rows[k]);
      anchor.current = from;
    } else {
      if (!next.delete(i)) next.set(i, rows[i]);
      anchor.current = i;
    }
    setPicked(next);
  };

  const indices = useMemo(() => [...now.keys()].sort((a, b) => a - b), [now]);
  return {
    indices,
    tracks: useMemo(() => indices.map((i) => rows[i]), [indices, rows]),
    clear: api.current.clear,
    all: api.current.all,
    onClickCapture,
    row: (i: number) =>
      isTrackRow(rows[i]) ? { 'data-row': i, 'aria-pressed': on ? now.has(i) : undefined } : {},
  };
}

export type Selection = ReturnType<typeof useSelection>;
