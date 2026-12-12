import { useEffect, useRef } from 'react';
import type { PlayerAudio } from '../../audio/engine';
import { BANDS, Levels } from '../../audio/spectrum';
import './visualizer.css';

// na monitorach 144 Hz częstsze pytanie silnika o widmo nic nie wnosi
const ASK_MS = 15;
const COLOR_MS = 500;

export function Visualizer({ audio, playing }: { audio: PlayerAudio | null; playing: boolean }) {
  const ref = useRef<HTMLCanvasElement>(null);
  const levels = useRef(new Levels()).current;

  useEffect(() => {
    const el = ref.current;
    const g = el?.getContext('2d');
    if (!audio || !el || !g) return;
    let raw: Uint8Array | null = null;
    let waiting = false;
    let asked = 0;
    let colored = 0;
    let last = performance.now();
    let frame = 0;
    const draw = (now: number) => {
      const dt = Math.min(0.1, Math.max(0, now - last) / 1000);
      last = now;
      if (playing && !waiting && now - asked >= ASK_MS) {
        waiting = true;
        asked = now;
        void audio
          .spectrum()
          .then((r) => (raw = r))
          .catch(() => (raw = null))
          .finally(() => (waiting = false));
      }
      const moving = levels.step(playing ? raw : null, dt);
      const { clientWidth: w, clientHeight: h } = el;
      if (el.width !== w || el.height !== h) {
        el.width = w;
        el.height = h;
        colored = 0;
      }
      // kolor idzie za okładką i motywem, a odczyt stylu w każdej klatce kosztuje
      if (now - colored > COLOR_MS) {
        colored = now;
        g.fillStyle = getComputedStyle(el).color;
      }
      g.clearRect(0, 0, w, h);
      const step = w / BANDS;
      const bar = Math.max(2, step * 0.62);
      g.beginPath();
      for (let i = 0; i < BANDS; i++) {
        const height = levels.bars[i] * h;
        if (height < 1) continue;
        g.roundRect(i * step + (step - bar) / 2, h - height, bar, height + bar, bar / 3);
      }
      g.fill();
      if (playing || moving) frame = requestAnimationFrame(draw);
    };
    frame = requestAnimationFrame(draw);
    return () => cancelAnimationFrame(frame);
  }, [audio, playing, levels]);

  return <canvas ref={ref} className="visualizer" aria-hidden="true" />;
}
