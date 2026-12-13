import { type PointerEvent, useRef } from 'react';

const SWIPE_PX = 48;
type Swipes = Partial<Record<'left' | 'right' | 'up' | 'down', () => void>>;

/** Przeciągnięcie palcem w jedną stronę; mysz i pióro mają w tych miejscach kliknięcie i przyciski. */
export function useSwipe(on: Swipes) {
  const start = useRef<{ id: number; x: number; y: number } | null>(null);
  return {
    onPointerDown: (e: PointerEvent) => {
      // drugi palec to powiększanie, a nie przeciągnięcie
      start.current =
        e.pointerType === 'touch' && e.isPrimary
          ? { id: e.pointerId, x: e.clientX, y: e.clientY }
          : null;
    },
    onPointerUp: (e: PointerEvent) => {
      const s = start.current;
      start.current = null;
      if (!s || s.id !== e.pointerId) return;
      const dx = e.clientX - s.x;
      const dy = e.clientY - s.y;
      const [far, near] = [Math.abs(dx), Math.abs(dy)].sort((a, b) => b - a);
      // ruch po skosie nie ma jednego kierunku
      if (far < SWIPE_PX || near > far / 2) return;
      if (Math.abs(dx) > Math.abs(dy)) (dx < 0 ? on.left : on.right)?.();
      else (dy < 0 ? on.up : on.down)?.();
    },
  };
}
