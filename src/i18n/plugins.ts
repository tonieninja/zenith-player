import { translations, type Language } from '.';

type PluginText = { name: string; desc: string };

// teksty wtyczek leżą w plikach języków, żeby tłumaczyło się je w Weblate razem z resztą
export function pluginText(lang: Language, id: string, fallback: PluginText): PluginText {
  const t: Record<string, string | undefined> = translations[lang];
  return {
    name: t[`pluginName_${id}`] ?? fallback.name,
    desc: t[`pluginDesc_${id}`] ?? fallback.desc,
  };
}

const GENRE_PL: Record<string, string> = {
  african: 'Afrykańska',
  arabic: 'Arabska',
  autumn: 'Jesień',
  blues: 'Blues',
  bollywood: 'Bollywood i Indie',
  classical: 'Klasyczna',
  country: 'Country i Americana',
  dance: 'Dance i elektroniczna',
  decades: 'Dekady',
  family: 'Dla rodziny',
  folk: 'Folk i akustyczna',
  hiphop: 'Hip-hop',
  indie: 'Indie i alternatywa',
  jpop: 'J-Pop',
  jazz: 'Jazz',
  kpop: 'K-Pop',
  latin: 'Latynoska',
  mandopop: 'Mandopop i cantopop',
  metal: 'Metal',
  pop: 'Pop',
  rnb: 'R&B i soul',
  reggae: 'Reggae i karaibska',
  rock: 'Rock',
  soundtracks: 'Ścieżki dźwiękowe i musicale',
};

export function moodLabel(
  lang: Language,
  id: string,
  fallback: string,
  t: Record<string, string>
): string {
  const keyMap: Record<string, string> = {
    chill: 'chill',
    christmas: 'christmas',
    commute: 'commute',
    energize: 'energize',
    feelgood: 'feelGood',
    focus: 'focus',
    gaming: 'gaming',
    party: 'party',
    romance: 'romance',
    sad: 'sad',
    sleep: 'sleep',
    workout: 'workout',
  };
  const key = keyMap[id];
  if (key && t[key]) return t[key];
  if (lang === 'pl' && GENRE_PL[id]) return GENRE_PL[id];
  return fallback;
}

// tytuły półek przychodzą w języku interfejsu, więc szukamy rdzeni słów we wszystkich wspieranych językach
const TRENDING =
  'trending|trendy|chart|top|na czasie|przeboj|tendenc|tendanc|tendenz|angesagt|em alta|classific|classement|paradas';
const VIDEOS = 'video|vídeo|vidéo|teledysk|clip|wideo';
const ALBUMS =
  'album|álbum|alben|single|release|nowo|neuerscheinung|nouveaut|lanzamiento|lançamento|novità|uscite';

export function getExploreLayout(title: string): 'trending' | 'videos' | 'albums' | 'carousel' {
  const tl = title.toLowerCase();
  const has = (words: string) => words.split('|').some((k) => tl.includes(k));
  if (has(TRENDING)) return 'trending';
  if (has(VIDEOS)) return 'videos';
  if (has(ALBUMS)) return 'albums';
  return 'carousel';
}
