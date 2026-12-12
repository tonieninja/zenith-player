import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';

export const WINDOW_THRESHOLD = 150;
const OVERSCAN = 12;
const INITIAL_ROWS = 40;

export type WindowedList = {
  enabled: boolean;
  start: number;
  end: number;
  padTop: number;
  padBottom: number;
  listRef: (el: HTMLElement | null) => void;
  /** Położenie wiersza w liście; null, dopóki wiersze nie są zmierzone. */
  rowTop: (index: number) => number | null;
};

/** Wiersze, nad którymi stoi nagłówek (element z data-vheader), i jego wysokość. */
type Headers = { at: number[]; height: number };

function findScroller(el: HTMLElement): HTMLElement | null {
  let p: HTMLElement | null = el.parentElement;
  while (p) {
    const oy = getComputedStyle(p).overflowY;
    if (oy === 'auto' || oy === 'scroll') return p;
    p = p.parentElement;
  }
  return null;
}

export function useWindowedList(
  count: number,
  opts: { threshold?: number; scrollSelf?: boolean; headers?: Headers } = {}
): WindowedList {
  const threshold = opts.threshold ?? WINDOW_THRESHOLD;
  const enabled = count > threshold;
  const [el, setEl] = useState<HTMLElement | null>(null);
  const [range, setRange] = useState<[number, number]>([
    0,
    enabled ? Math.min(count, INITIAL_ROWS) : count,
  ]);
  const metrics = useRef<{ stride: number; gap: number }>({ stride: 0, gap: 0 });
  // stara miara zostaje do nowej; wyzerowana zapadała listę i przewinięcie skakało w górę
  const stale = useRef(true);
  const [, setMeasured] = useState(0);
  const raf = useRef(0);

  const measure = useCallback(() => {
    if (!el) return false;
    const rows: HTMLElement[] = [];
    const heads: HTMLElement[] = [];
    for (const c of Array.from(el.children) as HTMLElement[]) {
      if (c.hasAttribute('data-vspacer')) continue;
      if (c.hasAttribute('data-vheader')) heads.push(c);
      else rows.push(c);
    }
    if (rows.length < 2) return false;
    const a = rows[0];
    const b = rows[rows.length - 1];
    // nagłówek między wierszami ma własną wysokość, ale ten sam odstęp co wiersz
    const between = heads.filter((h) => h.offsetTop > a.offsetTop && h.offsetTop < b.offsetTop);
    const extra = between.reduce((sum, h) => sum + h.offsetHeight - a.offsetHeight, 0);
    const stride = (b.offsetTop - a.offsetTop - extra) / (rows.length - 1 + between.length);
    if (!(stride > 0)) return false;
    const gap = Math.max(0, stride - a.offsetHeight);
    stale.current = false;
    const m = metrics.current;
    if (Math.abs(m.stride - stride) > 0.01 || Math.abs(m.gap - gap) > 0.01) {
      metrics.current = { stride, gap };
      setMeasured((n) => n + 1);
    }
    return true;
  }, [el]);

  const headCount = opts.headers?.at.length ?? 0;
  const headHeight = opts.headers?.height ?? 0;
  const update = useCallback(() => {
    raf.current = 0;
    if (!el || !enabled) return;
    if (stale.current && !measure() && !metrics.current.stride) return;
    const scroller = opts.scrollSelf ? el : findScroller(el);
    if (!scroller) return;
    const { stride, gap } = metrics.current;
    const firstRowOffset = parseFloat(getComputedStyle(el).paddingTop) || 0;
    const viewTop =
      scroller === el
        ? el.scrollTop - firstRowOffset
        : scroller.getBoundingClientRect().top - el.getBoundingClientRect().top - firstRowOffset;
    const viewBottom = viewTop + scroller.clientHeight;
    // nagłówki spychają wiersze w dół, więc okno zaczyna się o ich wysokość wcześniej
    const pushed = headCount * (headHeight + gap);
    const s = Math.max(0, Math.floor((viewTop - pushed) / stride) - OVERSCAN);
    const e = Math.min(count, Math.max(s + 1, Math.ceil(viewBottom / stride) + OVERSCAN));
    setRange((r) => (r[0] === s && r[1] === e ? r : [s, e]));
  }, [el, enabled, count, measure, opts.scrollSelf, headCount, headHeight]);

  const schedule = useCallback(() => {
    if (!raf.current) raf.current = requestAnimationFrame(update);
  }, [update]);

  useEffect(() => {
    if (!el || !enabled) return;
    const scroller = opts.scrollSelf ? el : findScroller(el);
    const target: HTMLElement | Window = scroller || window;
    target.addEventListener('scroll', schedule, { passive: true });
    const ro = new ResizeObserver(() => {
      stale.current = true;
      schedule();
    });
    ro.observe(el);
    if (scroller) ro.observe(scroller);
    schedule();
    return () => {
      target.removeEventListener('scroll', schedule);
      ro.disconnect();
      if (raf.current) cancelAnimationFrame(raf.current);
      raf.current = 0;
    };
  }, [el, enabled, schedule, opts.scrollSelf]);

  useLayoutEffect(() => {
    if (el && enabled) update();
  }, [el, enabled, update]);

  useLayoutEffect(() => {
    if (!enabled) {
      // po przekroczeniu progu pierwszy render ma jeszcze wszystkie dotychczasowe wiersze
      setRange((r) => (r[0] === 0 && r[1] === count ? r : [0, count]));
      return;
    }
    setRange((r) => {
      const e = Math.min(count, Math.max(r[1], Math.min(count, INITIAL_ROWS)));
      const s = Math.min(r[0], Math.max(0, e - 1));
      return r[0] === s && r[1] === e ? r : [s, e];
    });
    schedule();
  }, [count, enabled, schedule]);

  const { stride, gap } = metrics.current;
  const heads = (from: number, to: number) =>
    (opts.headers?.at.filter((i) => i >= from && i < to).length ?? 0) * (headHeight + gap);
  const rowTop = (index: number) => {
    if (enabled) return stride ? index * stride + heads(0, index + 1) : null;
    const rows = el?.querySelectorAll<HTMLElement>(':scope > :not([data-vspacer], [data-vheader])');
    const row = rows?.[index];
    if (!row || !el) return null;
    return row.getBoundingClientRect().top - el.getBoundingClientRect().top + el.scrollTop;
  };
  if (!enabled) {
    return { enabled, start: 0, end: count, padTop: 0, padBottom: 0, listRef: setEl, rowTop };
  }
  const [start, end] = range;
  const st = stride || 0;
  const padTop = start > 0 && st ? start * st + heads(0, start) - gap : 0;
  const padBottom = end < count && st ? (count - end) * st + heads(end, count) - gap : 0;
  return {
    enabled,
    start,
    end: st ? end : Math.min(end, count),
    padTop,
    padBottom,
    listRef: setEl,
    rowTop,
  };
}
