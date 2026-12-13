import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type MouseEvent as ReactMouseEvent,
  type PointerEvent as ReactPointerEvent,
  type RefObject,
} from 'react';
import { useLatest } from './useLatest';

type Drag = { from: number; over: number; pointerId: number; startY: number; moved: boolean };

export type ReorderHandlers = {
  onPointerDown: (e: ReactPointerEvent<HTMLElement>) => void;
  onPointerMove: (e: ReactPointerEvent<HTMLElement>) => void;
  onPointerUp: (e: ReactPointerEvent<HTMLElement>) => void;
  onPointerCancel: (e: ReactPointerEvent<HTMLElement>) => void;
  onClickCapture: (e: ReactMouseEvent<HTMLElement>) => void;
};

const scrollerOf = (el: HTMLElement | null) => {
  let box = el;
  while (
    box &&
    !(box.scrollHeight > box.clientHeight && /auto|scroll/.test(getComputedStyle(box).overflowY))
  )
    box = box.parentElement;
  return box;
};

/**
 * Przestawianie wierszy z atrybutem `data-reorder` (indeks) wskaźnikiem. Przeciąganie HTML5 w oknie Tauri
 * na Windows nie działa, bo zdarzenia upuszczania przejmuje obsługa plików.
 */
export function useReorder(
  listRef: RefObject<HTMLElement | null>,
  count: number,
  onMove?: (from: number, to: number) => void
) {
  const [drag, setDrag] = useState<Drag | null>(null);
  const dragRef = useRef<Drag | null>(null);
  const scrollRaf = useRef(0);
  const skipClick = useRef(false);
  const latest = useLatest({ count, onMove });

  const stopScroll = useCallback(() => {
    if (scrollRaf.current) cancelAnimationFrame(scrollRaf.current);
    scrollRaf.current = 0;
  }, []);
  useEffect(() => stopScroll, [stopScroll]);

  const grab = useCallback(
    (idx: number): ReorderHandlers => {
      const put = (next: Drag | null) => {
        dragRef.current = next;
        setDrag(next);
      };
      const slotAt = (y: number) => {
        const rows = [...(listRef.current?.querySelectorAll<HTMLElement>('[data-reorder]') ?? [])];
        if (!rows.length) return -1;
        for (const row of rows) {
          const r = row.getBoundingClientRect();
          if (y < r.top + r.height / 2) return Number(row.dataset.reorder);
        }
        return Number(rows[rows.length - 1].dataset.reorder) + 1;
      };
      const autoScroll = (y: number) => {
        stopScroll();
        const box = scrollerOf(listRef.current);
        if (!box) return;
        const r = box.getBoundingClientRect();
        const speed = y < r.top + 48 ? -10 : y > r.bottom - 48 ? 10 : 0;
        if (!speed) return;
        const step = () => {
          box.scrollTop += speed;
          scrollRaf.current = requestAnimationFrame(step);
        };
        scrollRaf.current = requestAnimationFrame(step);
      };
      const finish = (e: ReactPointerEvent<HTMLElement>, commit: boolean) => {
        const cur = dragRef.current;
        if (!cur || cur.pointerId !== e.pointerId) return;
        stopScroll();
        put(null);
        skipClick.current = cur.moved;
        if (!commit || !cur.moved) return;
        const to = Math.min(
          latest.current.count - 1,
          cur.over > cur.from ? cur.over - 1 : cur.over
        );
        if (to !== cur.from) latest.current.onMove?.(cur.from, to);
      };
      return {
        onPointerDown: (e) => {
          skipClick.current = false;
          if (!latest.current.onMove || e.button !== 0) return;
          const row = e.currentTarget;
          const target = e.target as HTMLElement;
          // menu otwarte z wiersza siedzi w <body>, a React i tak podaje tu jego zdarzenia
          if (!row.contains(target)) return;
          const inner = target.closest('button, input, a');
          if (inner && inner !== row && row.contains(inner)) return;
          e.currentTarget.setPointerCapture?.(e.pointerId);
          put({ from: idx, over: idx, pointerId: e.pointerId, startY: e.clientY, moved: false });
        },
        onPointerMove: (e) => {
          const cur = dragRef.current;
          if (!cur || cur.pointerId !== e.pointerId) return;
          const moved = cur.moved || Math.abs(e.clientY - cur.startY) > 4;
          if (!moved) return;
          const over = slotAt(e.clientY);
          autoScroll(e.clientY);
          if (over !== cur.over || !cur.moved)
            put({ ...cur, over: over < 0 ? cur.over : over, moved });
        },
        onPointerUp: (e) => finish(e, true),
        onPointerCancel: (e) => finish(e, false),
        onClickCapture: (e) => {
          if (!skipClick.current) return;
          skipClick.current = false;
          e.preventDefault();
          e.stopPropagation();
        },
      };
    },
    [latest, listRef, stopScroll]
  );

  const rowClass = (idx: number) => {
    if (!drag?.moved) return '';
    const slot = (i: number) => drag.over === i && i !== drag.from && i !== drag.from + 1;
    if (drag.from === idx) return 'is-dragging';
    if (slot(idx)) return 'drop-before';
    return idx === count - 1 && slot(count) ? 'drop-after' : '';
  };

  return { moving: !!drag?.moved, grab, rowClass };
}
