import { median } from './summary.mjs';

/** Prawdopodobieństwo, że tak wolne wyniki wyszłyby przypadkiem (test Manna-Whitneya, przybliżenie normalne). */
export function chance(base, head) {
  const all = [...base.map((v) => [v, 0]), ...head.map((v) => [v, 1])].sort((a, b) => a[0] - b[0]);
  let ranks = 0;
  for (let i = 0; i < all.length;) {
    let j = i;
    while (j < all.length && all[j][0] === all[i][0]) j++;
    // równe wyniki dostają wspólną, średnią rangę
    for (let k = i; k < j; k++) if (all[k][1]) ranks += (i + j + 1) / 2;
    i = j;
  }
  const [n, m] = [base.length, head.length];
  const u = ranks - (m * (m + 1)) / 2;
  const z = (u - (n * m) / 2) / Math.sqrt((n * m * (n + m + 1)) / 12);
  // dystrybuanta normalna, wzór Abramowitza i Steguna 26.2.17
  const t = 1 / (1 + 0.2316419 * Math.abs(z));
  const poly =
    t *
    (0.31938153 + t * (-0.356563782 + t * (1.781477937 + t * (-1.821255978 + t * 1.330274429))));
  const tail = (Math.exp((-z * z) / 2) / Math.sqrt(2 * Math.PI)) * poly;
  return z > 0 ? tail : 1 - tail;
}

/**
 * Porównuje dwa pomiary { nazwa: [ms, …] }. Wolniejsze jest to, co ma medianę gorszą o ponad 10% i 5 ms,
 * a różnica nie wygląda na przypadek; sama mediana na wspólnym komputerze skacze za mocno.
 */
export function compare(base, head, { limit = 0.1, floor = 5, risk = 0.01 } = {}) {
  return Object.keys(head).map((name) => {
    const after = median(head[name]);
    if (!base?.[name]?.length) return { name, after, slower: false };
    const before = median(base[name]);
    const diff = after - before;
    const slower = diff > before * limit && diff > floor && chance(base[name], head[name]) < risk;
    return { name, before, after, change: diff / before, slower };
  });
}

export function table(rows) {
  const ms = (v) => (v === undefined ? '-' : `${v.toFixed(v < 100 ? 1 : 0)} ms`);
  const lines = rows.map((r) => [
    r.name,
    ms(r.before),
    ms(r.after),
    r.change === undefined ? '' : `${r.change > 0 ? '+' : ''}${(r.change * 100).toFixed(1)}%`,
    r.slower ? 'SLOWER' : '',
  ]);
  const all = [['', 'before', 'after', 'change', ''], ...lines];
  const widths = all[0].map((_, i) => Math.max(...all.map((l) => l[i].length)));
  return all
    .map((l) => l.map((c, i) => (i ? c.padStart(widths[i]) : c.padEnd(widths[i]))).join('  '))
    .join('\n');
}
