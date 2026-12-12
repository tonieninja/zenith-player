import type { HomeChip, Section, Track } from '../api/youtube';

// licznik odsłuchań i czas z kafelka to nie wykonawca, a trafiłyby do MediaSession, Discorda i scrobbli
const STAT_PART =
  /^(?:\d[\d.,\s]*\s*(?:[KMB]|tys\.|mln|mld|mio\.|mrd\.|tsd\.|md|mil|mi|bi)?\s*(?:d[ei]\s+)?(?:plays?|views?|odtworze\p{L}*|wyświetle\p{L}*|wiedergaben|aufrufe|reprodu\p{L}+|riprodu\p{L}+|visuali\p{L}+|lectures?|vues?)|tocou\s+\d[\d.,\s]*\s*(?:mil|mi|bi)?\s*vez(?:es)?|no views|\d{1,2}(?::\d{2}){1,2}|\d+\s*min(?:\s*\d+\s*s(?:ec)?)?|\d+\s*s(?:ec)?)$/iu;

export function tidyByline(artist: string): string {
  if (!artist.includes('•')) return artist;
  const parts = artist
    .replace(/\s*•\s*,\s*•\s*/g, ', ')
    .replace(/\s*•\s*([&/+])\s*•\s*/g, ' $1 ')
    .split(' • ');
  const kept = parts.filter((part) => !STAT_PART.test(part.trim()));
  return (kept.length ? kept : parts).join(' • ');
}

export function stableOrderSections(sections: Section[]): Section[] {
  const seen = new Set<string>();
  return sections.filter((section) => {
    const key = section.title.toLowerCase().trim();
    if (seen.has(key)) return false;
    seen.add(key);
    return true;
  });
}

const COMMUNITY_SHELF = /community|społeczności|comunidad|communauté|comunidade/i;

// YTM podaje tytuły półek w języku interfejsu; „dla Ciebie” w de/es/fr/it/pt-BR wzięte z odpowiedzi YTM, nazwy półek
// osobistych bez „dla Ciebie” tylko tam, gdzie są potwierdzone
const FOR_YOU_GROUPS: RegExp[] = [
  /mixed for you|mixes for you|dla ciebie: składanki|składanki dla ciebie|miksy dla ciebie|supermix|replay|recap|podsumowani/i,
  /albums for you|albumy dla ciebie/i,
  /music videos for you|recommended music videos|teledyski dla ciebie|polecane teledyski/i,
  COMMUNITY_SHELF,
  /listen again|posłuchaj ponownie|ascolta di nuovo|ouvir novamente|speed dial|forgotten favou?rites|zapomniane|favoritos olvidados|similar to|podobne do|\bsimile a\b|more from|for you|dla ciebie|für dich|\bpara ti\b|pour vous|\bper te\b|para você|^(?:your|twoje|twój|twoja|deine?|tus?|vos|votre|i tuoi|le tue|il tuo|la tua|seus?|suas?) /i,
];

type ForYouKind =
  | 'mixesForYou'
  | 'libAlbums'
  | 'forYouVideos'
  | 'forYouCommunity'
  | 'libSongs'
  | 'libPlaylists'
  | 'libArtists'
  | 'podcasts';

// rodzaj to od razu klucz tytułu sekcji w i18n; szybki wybór staje zaraz po składankach
const FOR_YOU_ORDER: ForYouKind[] = [
  'mixesForYou',
  'libAlbums',
  'forYouVideos',
  'forYouCommunity',
  'libSongs',
  'libPlaylists',
  'libArtists',
  'podcasts',
];

function forYouKind(t: Track, community: boolean): ForYouKind {
  // RDCLAK to playlisty redakcji YTM, reszta RD… to składanki i radia
  if (t.type === 'playlist')
    return /^(VL)?RD(?!CLAK)/.test(t.id)
      ? 'mixesForYou'
      : community
        ? 'forYouCommunity'
        : 'libPlaylists';
  if (t.type === 'album') return 'libAlbums';
  if (t.type === 'artist' || t.type === 'profile') return 'libArtists';
  if (t.type === 'podcast') return 'podcasts';
  // teledysk ma miniaturę z filmu, a utwór okładkę albumu, tak jak rozróżnia je FeedCarousel
  return t.cover.includes('i.ytimg.com/vi/') ? 'forYouVideos' : 'libSongs';
}

/** Po jednej sekcji na rodzaj z półek zależnych od konta; w sekcji zostaje kolejność pozycji z YTM. */
export function pickForYou(
  sections: Section[],
  quick: Section | null,
  t: Record<ForYouKind, string>
): Section[] {
  const ranked = sections
    .map((section, index) => ({
      section,
      index,
      group: section.items.some((i) => /^(VL)?RDTMAK/.test(i.id))
        ? 0
        : FOR_YOU_GROUPS.findIndex((re) => re.test(section.title)),
    }))
    .filter((e) => e.group >= 0 && e.section.items.length > 0)
    .sort((a, b) => a.group - b.group || a.index - b.index);
  const seen = new Set(quick?.items.map((i) => i.id));
  const byKind = new Map<ForYouKind, Track[]>(FOR_YOU_ORDER.map((k) => [k, []]));
  for (const { section } of ranked) {
    const community = COMMUNITY_SHELF.test(section.title);
    for (const item of section.items) {
      if (seen.has(item.id)) continue;
      seen.add(item.id);
      byKind.get(forYouKind(item, community))!.push(item);
    }
  }
  const out: Section[] = [];
  for (const kind of FOR_YOU_ORDER) {
    const items = byKind.get(kind)!;
    if (items.length) out.push({ title: t[kind], items });
    if (kind === 'mixesForYou' && quick?.items.length) out.push(quick);
  }
  return out;
}

/** Półki o tym samym tytule podmienia w miejscu, nowe dokleja na końcu; bez zmian zwraca tę samą tablicę. */
export function upsertSections(cur: Section[], incoming: Section[]): Section[] {
  const at = new Map(cur.map((s, i) => [s.title, i]));
  const next = [...cur];
  let changed = false;
  for (const s of incoming) {
    const i = at.get(s.title);
    if (i === undefined) {
      at.set(s.title, next.length);
      next.push(s);
      changed = true;
    } else if (next[i] !== s) {
      next[i] = s;
      changed = true;
    }
  }
  return changed ? next : cur;
}

export const QUICK_PICKS_SHELF = 'quick-picks';

// półka bez „Więcej” ma klucz z tytułu, bo shelfId YTM jest losowy; po zmianie języka poznaje ją isShelfHidden
export const shelfKey = (s: Section) =>
  s.id ??
  // params odróżniają półki z jednym celem, np. kategorie nastrojów
  (s.more
    ? `${s.more.browseId}${s.more.params ? `::${s.more.params}` : ''}`
    : s.title.toLowerCase().trim());

export type HiddenShelf = { title: string; ids?: string[] };

const SHELF_IDS = 6;

/** Wpis ukrytej półki; ta z kluczem z tytułu zapamiętuje też pierwsze utwory, które nie zależą od języka. */
export const hiddenShelfEntry = (s: Section): HiddenShelf =>
  s.id || s.more
    ? { title: s.title }
    : { title: s.title, ids: s.items.slice(0, SHELF_IDS).map((t) => t.id) };

// shortcut: półkę o tytule w innym języku poznajemy po utworach, więc wraca, gdy YTM wymieni ich większość;
// zmienić, gdy YTM da stały identyfikator półki
export function isShelfHidden(hidden: Record<string, HiddenShelf>, s: Section): boolean {
  if (hidden[shelfKey(s)]) return true;
  if (s.id || s.more) return false;
  const ids = new Set(s.items.map((t) => t.id));
  return Object.values(hidden).some(
    (h) => !!h.ids?.length && h.ids.filter((id) => ids.has(id)).length * 2 > h.ids.length
  );
}

const HIDDEN_SHELVES_KEY = 'zenith_home_hidden';
// Szybki wybór miał kiedyś klucz z przetłumaczonego tytułu
const OLD_QUICK_PICKS_KEYS = ['quick picks', 'szybki wybór'];

export function loadHiddenShelves(): Record<string, HiddenShelf> {
  try {
    const v = JSON.parse(localStorage.getItem(HIDDEN_SHELVES_KEY) || '{}');
    if (!v || typeof v !== 'object' || Array.isArray(v)) return {};
    const out: Record<string, HiddenShelf> = {};
    for (const [key, raw] of Object.entries(v)) {
      // dawniej wartością był sam tytuł
      const h = (typeof raw === 'string' ? { title: raw } : raw) as HiddenShelf | null;
      if (typeof h?.title !== 'string') continue;
      const ids = Array.isArray(h.ids) ? h.ids.filter((id) => typeof id === 'string') : undefined;
      out[OLD_QUICK_PICKS_KEYS.includes(key) ? QUICK_PICKS_SHELF : key] = ids
        ? { title: h.title, ids }
        : { title: h.title };
    }
    return out;
  } catch {
    return {};
  }
}

export function saveHiddenShelves(hidden: Record<string, HiddenShelf>) {
  try {
    if (Object.keys(hidden).length)
      localStorage.setItem(HIDDEN_SHELVES_KEY, JSON.stringify(hidden));
    else localStorage.removeItem(HIDDEN_SHELVES_KEY);
  } catch {
    /* bez zapisu ukrycie działa do końca sesji */
  }
}

export interface HomeSnapshot {
  key: string;
  sections: Section[];
  quickPicks: Track[];
  chips: HomeChip[];
}

const HOME_SNAPSHOT_KEY = 'zenith_home_cache_v1';

export function saveHomeSnapshot(snap: HomeSnapshot) {
  try {
    const sections = snap.sections.slice(0, 8).map((s) => ({ ...s, items: s.items.slice(0, 12) }));
    localStorage.setItem(HOME_SNAPSHOT_KEY, JSON.stringify({ ...snap, sections }));
  } catch {
    /* pełny localStorage: start pokaże splash do odpowiedzi sieci, jak bez migawki */
  }
}

export const clearHomeSnapshot = () => localStorage.removeItem(HOME_SNAPSHOT_KEY);

/** Ostatnia Główna dla tego języka i stanu logowania, żeby start nie czekał na sieć. */
export function loadHomeSnapshot(key: string): HomeSnapshot | null {
  try {
    const v = JSON.parse(localStorage.getItem(HOME_SNAPSHOT_KEY) || 'null');
    const ok =
      v?.key === key &&
      Array.isArray(v.sections) &&
      Array.isArray(v.quickPicks) &&
      Array.isArray(v.chips);
    return ok ? v : null;
  } catch {
    return null;
  }
}
