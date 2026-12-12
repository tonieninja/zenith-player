import { localeOf, translations, type Language } from '../i18n';

export interface SmartRule {
  pick: 'most' | 'forgotten' | 'added';
  /** Ile dni wstecz; 0 to bez ograniczenia. */
  days: number;
  /** Od (włącznie) i do (bez) uderzeń na minutę. */
  bpm: [number, number] | null;
  /** Nazwa gatunku z Deezera, bo stamtąd jest gatunek utworu. */
  genre: string | null;
  limit: number;
}

export const DEFAULT_RULE: SmartRule = {
  pick: 'most',
  days: 30,
  bpm: null,
  genre: null,
  limit: 50,
};

export const LIMITS = [25, 50, 100, 200];
export const daysFor = (pick: SmartRule['pick']) =>
  pick === 'forgotten' ? [30, 90, 180, 365] : [7, 30, 90, 365, 0];

// 1000 zamiast nieskończoności, której JSON nie zapisze
export const TEMPOS: [number, number][] = [
  [0, 90],
  [90, 120],
  [120, 150],
  [150, 1000],
];

/** Główne gatunki Deezera w kolejności, w jakiej każdy język ma je w `smartGenres`. */
export const GENRES = [
  'Pop',
  'Rap/Hip Hop',
  'Rock',
  'Dance',
  'Electro',
  'Alternative',
  'R&B',
  'Soul & Funk',
  'Metal',
  'Jazz',
  'Blues',
  'Reggae',
  'Folk',
  'Classical',
  'Films/Games',
  'Latin Music',
  'Brazilian Music',
  'African Music',
  'Asian Music',
  'Indian Music',
  'Kids',
];

/** „7 dni”, „3 miesiące” albo „1 rok” w języku aplikacji. */
export function periodLabel(days: number, lang: Language): string {
  if (!days) return translations[lang].recapAll;
  const unit = days % 365 === 0 ? 'year' : days % 30 === 0 ? 'month' : 'day';
  return new Intl.NumberFormat(localeOf(lang), {
    style: 'unit',
    unit,
    unitDisplay: 'long',
  }).format(days / { year: 365, month: 30, day: 1 }[unit]);
}

export const tempoWords = (lang: Language) => translations[lang].smartTempos.split('|');

export function tempoLabel(i: number, lang: Language): string {
  const [from, to] = TEMPOS[i];
  const range = from === 0 ? `< ${to}` : to === 1000 ? `> ${from}` : `${from}–${to}`;
  return `${tempoWords(lang)[i]} (${range} BPM)`;
}

export const genreLabels = (lang: Language) => translations[lang].smartGenres.split('|');

export const pickLabel = (pick: SmartRule['pick'], lang: Language) => {
  const t = translations[lang];
  return { most: t.libSortPlays, forgotten: t.smartForgotten, added: t.libSortAdded }[pick];
};

/** Nazwa listy z samej reguły, gdy użytkownik nie wpisze własnej. */
export function ruleName(rule: SmartRule, lang: Language): string {
  const tempo = TEMPOS.findIndex(([from]) => from === rule.bpm?.[0]);
  const genre = rule.genre ? genreLabels(lang)[GENRES.indexOf(rule.genre)] : null;
  return [
    pickLabel(rule.pick, lang),
    rule.days ? periodLabel(rule.days, lang) : null,
    tempo >= 0 ? tempoWords(lang)[tempo] : null,
    genre,
  ]
    .filter(Boolean)
    .join(' · ');
}
