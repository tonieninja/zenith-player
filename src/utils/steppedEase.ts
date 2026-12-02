const STEPS_PER_S = 60;
const easeOut = (t: number) => 1 - (1 - t) ** 5;

export function steppedEase(ms: number): string {
  const n = Math.max(1, Math.floor((ms * STEPS_PER_S) / 1000));
  const v = (k: number) => +easeOut(k / n).toFixed(4);
  const points = ['0 0%'];
  for (let k = 1; k <= n; k++) {
    const at = `${+(((k - 0.5) / n) * 100).toFixed(3)}%`;
    points.push(`${v(k - 1)} ${at}`, `${v(k)} ${at}`);
  }
  points.push('1 100%');
  return `linear(${points.join(', ')})`;
}

export function slideEase(ms: number): string | undefined {
  const ok =
    typeof CSS !== 'undefined' && CSS.supports?.('transition-timing-function', 'linear(0, 1)');
  return ok ? steppedEase(ms) : undefined;
}
