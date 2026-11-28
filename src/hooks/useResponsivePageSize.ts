import { useEffect, useRef, useState } from 'react';

// z samym limitem karty na ekranie 2,5K i 4K rosłyby do 260-400 px, więc szerokość ponad max kart dokłada kolejne
export function pageSizeFor(
  width: number,
  cardWidth: number,
  max: number,
  min = 2,
  idealWidth = 0
) {
  const fit = Math.floor(width / cardWidth);
  const cap = idealWidth ? Math.max(max, Math.floor(width / idealWidth)) : max;
  return Math.max(min, Math.min(cap, fit || min));
}

export function useResponsivePageSize<T extends HTMLElement = HTMLElement>(
  cardWidth: number,
  max: number,
  min = 2,
  idealWidth = 0
) {
  const ref = useRef<T | null>(null);
  const [pageSize, setPageSize] = useState(max);

  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    let raf = 0;
    const measure = (width: number) =>
      setPageSize(pageSizeFor(width, cardWidth, max, min, idealWidth));
    const ro = new ResizeObserver((entries) => {
      const width = entries[0]?.contentRect?.width ?? 0;
      if (width < 48) return;
      if (raf) cancelAnimationFrame(raf);
      raf = requestAnimationFrame(() => {
        raf = 0;
        measure(width);
      });
    });
    ro.observe(el);
    measure(el.getBoundingClientRect().width);
    return () => {
      ro.disconnect();
      if (raf) cancelAnimationFrame(raf);
    };
  }, [cardWidth, max, min, idealWidth]);

  return { ref, pageSize };
}
