// „ł” nie rozkłada się w NFD na literę i znak, a „lodz” ma znaleźć „Łódź”
export const fold = (s: string) =>
  s.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase().replaceAll('ł', 'l');

function bigrams(s: string): Map<string, number> {
  const m = new Map<string, number>();
  const t = ` ${s} `;
  for (let i = 0; i < t.length - 1; i += 1) {
    const g = t.slice(i, i + 2);
    m.set(g, (m.get(g) || 0) + 1);
  }
  return m;
}

export function similarity(a: string, b: string): number {
  if (!a || !b) return 0;
  if (a === b) return 1;
  const A = bigrams(a);
  const B = bigrams(b);
  let hit = 0;
  let total = 0;
  for (const [g, n] of A) {
    hit += Math.min(n, B.get(g) || 0);
    total += n;
  }
  for (const n of B.values()) total += n;
  return (2 * hit) / total;
}

/** Za mało słów zapytania widać w pierwszych wynikach: to opis albo zapis ze słuchu, nie tytuł z literówką. */
export function missesQuery(query: string, results: { title: string; artist: string }[]): boolean {
  const words = (s: string) => fold(s).match(/[\p{L}\p{N}]+/gu) ?? [];
  const found = results.slice(0, 3).flatMap((r) => words(`${r.title} ${r.artist}`));
  const asked = words(query).filter((w) => w.length > 2);
  const hit = asked.filter((w) => found.some((f) => f.includes(w) || similarity(w, f) >= 0.5));
  return hit.length < asked.length * 0.6;
}
