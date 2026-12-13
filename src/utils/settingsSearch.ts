const words = (value: string): string[] =>
  value
    .toLowerCase()
    .replace(/ł/g, 'l')
    .normalize('NFKD')
    .replace(/\p{M}+/gu, '')
    .split(/[^a-z0-9]+/)
    .filter(Boolean);

export type SearchText = { words: string[]; joined: string };

export function searchText(texts: string[]): SearchText {
  const all = texts.map(words);
  return { words: all.flat(), joined: all.map((w) => w.join('')).join(' ') };
}

export const queryWords = words;

export function textMatches(text: SearchText, query: string[]): boolean {
  const whole = query.join('');
  if (whole.length > 3 && text.joined.includes(whole)) return true;
  return query.every(
    (q) => text.words.some((w) => w.startsWith(q)) || (q.length > 3 && text.joined.includes(q))
  );
}
