export const scrollerOf = (el: HTMLElement | null) => {
  let box = el;
  while (
    box &&
    !(box.scrollHeight > box.clientHeight && /auto|scroll/.test(getComputedStyle(box).overflowY))
  )
    box = box.parentElement;
  return box;
};

/** Przewija listę, gdy przeciągany element jest tuż przy jej górnej albo dolnej krawędzi. */
export function edgeScroll() {
  let raf = 0;
  const stop = () => {
    if (raf) cancelAnimationFrame(raf);
    raf = 0;
  };
  return {
    stop,
    at(box: HTMLElement | null, y: number) {
      stop();
      if (!box) return;
      const r = box.getBoundingClientRect();
      const speed = y < r.top + 48 ? -10 : y > r.bottom - 48 ? 10 : 0;
      if (!speed) return;
      const step = () => {
        box.scrollTop += speed;
        raf = requestAnimationFrame(step);
      };
      raf = requestAnimationFrame(step);
    },
  };
}
