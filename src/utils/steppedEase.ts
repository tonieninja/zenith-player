const STEPS_PER_S = 60;
// cubic-bezier(0.22, 1, 0.36, 1) to w przybliżeniu ease-out piątego stopnia, tak samo liczy go mini-player
const easeOut = (t: number) => 1 - (1 - t) ** 5;

// kompozytor rysuje okno tylko przy zmianie wartości, więc schodki co ~16 ms to 60 klatek zamiast 200 przy 200 Hz
export function steppedEase(ms: number): string {
  const n = Math.max(1, Math.floor((ms * STEPS_PER_S) / 1000));
  const v = (k: number) => +easeOut(k / n).toFixed(4);
  const points = ['0 0%'];
  // skok w połowie kroku: przy 60 Hz klatka trafia w środek schodka, a nie w granicę, na której drżenie gubi krok
  for (let k = 1; k <= n; k++) {
    const at = `${+(((k - 0.5) / n) * 100).toFixed(3)}%`;
    points.push(`${v(k - 1)} ${at}`, `${v(k)} ${at}`);
  }
  points.push('1 100%');
  return `linear(${points.join(', ')})`;
}

// starszy WebKitGTK nie zna linear(), a nieznana krzywa w element.animate() rzuca wyjątek
export function slideEase(ms: number): string | undefined {
  const ok =
    typeof CSS !== 'undefined' && CSS.supports?.('transition-timing-function', 'linear(0, 1)');
  return ok ? steppedEase(ms) : undefined;
}
