import { type RefObject, useCallback, useEffect, useRef, useState } from 'react';
import { useLatest } from './useLatest';

// w trakcie ciągnięcia tylko podgląd; seek dopiero po puszczeniu, bo w silniku natywnym to często nowe żądanie HTTP
export function useScrubBar(
  durationRef: RefObject<number>,
  onSeek: (time: number) => void,
  onScrub: (time: number) => void,
  onHover?: (time: number | null) => void
) {
  const trackRef = useRef<HTMLDivElement | null>(null);
  const scrubbingRef = useRef(false);
  const pendingRef = useRef<number | null>(null);
  const [scrubbing, setScrubbing] = useState(false);

  const timeAt = useCallback(
    (clientX: number) => {
      const el = trackRef.current;
      const duration = durationRef.current;
      if (!el || !duration) return null;
      const rect = el.getBoundingClientRect();
      return Math.max(0, Math.min(1, (clientX - rect.left) / rect.width)) * duration;
    },
    [durationRef]
  );

  const preview = useCallback(
    (clientX: number) => {
      const time = timeAt(clientX);
      if (time == null) return;
      pendingRef.current = time;
      onScrub(time);
      onHover?.(time);
    },
    [timeAt, onScrub, onHover]
  );

  const finish = useCallback(
    (commit: boolean) => {
      if (!scrubbingRef.current) return;
      scrubbingRef.current = false;
      setScrubbing(false);
      const time = pendingRef.current;
      pendingRef.current = null;
      onHover?.(null);
      if (commit && time != null) onSeek(time);
    },
    [onSeek, onHover]
  );
  const finishRef = useLatest(finish);

  const onPointerDown = useCallback(
    (e: React.PointerEvent<HTMLDivElement>) => {
      // prawy klik otwiera menu, środkowy przewija stronę; żaden nie przesuwa utworu
      if (!durationRef.current || e.button !== 0) return;
      scrubbingRef.current = true;
      setScrubbing(true);
      e.currentTarget.setPointerCapture(e.pointerId);
      preview(e.clientX);
    },
    [durationRef, preview]
  );

  const onPointerMove = useCallback(
    (e: React.PointerEvent<HTMLDivElement>) => {
      if (scrubbingRef.current) preview(e.clientX);
      else onHover?.(timeAt(e.clientX));
    },
    [preview, timeAt, onHover]
  );
  const onPointerLeave = useCallback(() => {
    if (!scrubbingRef.current) onHover?.(null);
  }, [onHover]);

  const release = (e: React.PointerEvent<HTMLDivElement>) => {
    if (e.currentTarget.hasPointerCapture(e.pointerId))
      e.currentTarget.releasePointerCapture(e.pointerId);
  };
  const onPointerUp = (e: React.PointerEvent<HTMLDivElement>) => {
    release(e);
    finish(true);
  };
  const onPointerCancel = (e: React.PointerEvent<HTMLDivElement>) => {
    release(e);
    finish(false);
  };

  useEffect(() => {
    const up = () => finishRef.current(true);
    const cancel = () => finishRef.current(false);
    window.addEventListener('pointerup', up);
    window.addEventListener('pointercancel', cancel);
    return () => {
      window.removeEventListener('pointerup', up);
      window.removeEventListener('pointercancel', cancel);
    };
  }, [finishRef]);

  return {
    trackRef,
    scrubbing,
    onPointerDown,
    onPointerMove,
    onPointerUp,
    onPointerCancel,
    onPointerLeave,
  };
}
