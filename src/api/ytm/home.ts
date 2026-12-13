import { Language, LANGUAGES, translations } from '../../i18n';
import { moodLabel } from '../../i18n/plugins';
import { pickForYou } from '../../utils/feed';
import { isLoggedIn } from './auth';
import { browsePage, dedupeSections, fetchBrowse } from './browse';
import { homeChips, homeMore, homeNext, homePending, homeQuick } from './cache';
import { BROWSE_PARAMS_SEP } from './ids';
import { getLibrary } from './library';
import { MOODS_AND_MOMENTS } from './moodList';
import type { Section, Track } from './types';

export interface HomeChip {
  id: string;
  title: string;
  browseId: string;
}

export interface HomeFeed {
  key: string;
  sections: Section[];
  quickPicks: Track[];
  chips: HomeChip[];
  more: boolean;
}

export interface HomePage {
  key: string;
  sections: Section[];
  quickPicks: Track[];
  more: boolean;
}

// YTM zmienia nazwę tej półki; samo „składanki” złapałoby też „Składanki dla Ciebie”
const QUICK_PICK_TITLES = [
  'quick picks',
  'song mixes',
  'szybki wybór',
  'szybkie wybory',
  'składanki na bazie utworu',
  'song-mixe',
  'mixes de canciones',
  'selecciones rápidas',
  'mix de titres',
  'mix brani',
  'scelte rapide',
  'mixes de músicas',
  'escolhas rápidas',
];

export async function homeFeedKey(lang: Language): Promise<string> {
  return `FEmusic_home:${lang}:${(await isLoggedIn()) ? '1' : '0'}`;
}

function splitQuickPicks(sections: Section[]): { sections: Section[]; quickPicks: Track[] } {
  const at = sections.findIndex(
    (s) =>
      QUICK_PICK_TITLES.some((k) => s.title.toLowerCase().includes(k)) &&
      s.items.some((i) => i.type === 'track')
  );
  if (at < 0) return { sections, quickPicks: [] };
  return {
    sections: sections.filter((_, i) => i !== at),
    quickPicks: sections[at].items.filter((i) => i.type === 'track'),
  };
}

// nazwy chipów YTM różnią się od nazw kategorii o tych samych params; chipy mają tę samą kolejność w każdym języku
const CHIP_ALIASES: Record<string, string> = {
  relax: 'chill',
  relaks: 'chill',
  'na drogę': 'commute',
  koncentracja: 'focus',
  smutna: 'sad',
  romans: 'romance',
  power: 'energize',
  entspannung: 'chill',
  arbeitsweg: 'commute',
  einschlafen: 'sleep',
  'desplazamientos diarios': 'commute',
  'sentirse bien': 'feelgood',
  amor: 'romance',
  détente: 'chill',
  'pour la route': 'commute',
  'energia pura': 'energize',
  'attività fisica': 'workout',
  'tragitto giornaliero': 'commute',
  benessere: 'feelgood',
  romantico: 'romance',
  malinconico: 'sad',
  riposo: 'sleep',
  'para treinar': 'workout',
  'para ouvir no trânsito': 'commute',
  positividade: 'feelgood',
  'para dormir': 'sleep',
};

function guestChipCategory(title: string): string | null {
  const name = title.trim().toLowerCase();
  const alias = CHIP_ALIASES[name];
  const hit = MOODS_AND_MOMENTS.find(
    (c) =>
      c.id === alias ||
      c.title.toLowerCase() === name ||
      LANGUAGES.some(
        ({ code }) => moodLabel(code, c.id, c.title, translations[code]).toLowerCase() === name
      )
  );
  return hit?.browseId ?? null;
}

function homeChipTargets(key: string): HomeChip[] {
  const authed = key.endsWith(':1');
  return (homeChips.get(key) ?? []).map(({ title, params }) => {
    // gość dostaje w kanale chipu półki po 10 pozycji, a strona kategorii ma ich więcej i „Więcej”
    const browseId =
      (!authed && guestChipCategory(title)) || `FEmusic_home${BROWSE_PARAMS_SEP}${params}`;
    return { id: browseId, title, browseId };
  });
}

export async function getHomeFeed(lang: Language): Promise<HomeFeed> {
  const key = await homeFeedKey(lang);
  let sections = await fetchBrowse('FEmusic_home', lang);
  if (sections.length === 0) {
    const landing = await getLibrary('landing', lang);
    if (landing.length) sections = landing;
  }
  const first = splitQuickPicks(sections);
  return {
    key,
    sections: dedupeSections([...first.sections, ...(homeMore.get(key) ?? [])]),
    quickPicks: first.quickPicks.length ? first.quickPicks : (homeQuick.get(key) ?? []),
    chips: homeChipTargets(key),
    more: Boolean(homeNext.get(key)?.token),
  };
}

/** Kolejna strona Głównej; równoległe wywołania dostają to samo zapytanie, bo token jest jednorazowy. */
export async function getHomeNextPage(lang: Language): Promise<HomePage> {
  const key = await homeFeedKey(lang);
  let run = homePending.get(key);
  if (!run) {
    run = fetchHomePage(key, lang).finally(() => homePending.delete(key));
    homePending.set(key, run);
  }
  return run;
}

async function fetchHomePage(key: string, lang: Language): Promise<HomePage> {
  const next = homeNext.get(key);
  if (!next?.token) return { key, sections: [], quickPicks: [], more: false };
  const cont = await browsePage(lang, { continuation: next.token, visitor: next.visitor });
  // Główna pobrana w międzyczasie od nowa ma własny token, a ta strona należy do poprzedniej
  if (homeNext.get(key) !== next) {
    return { key, sections: [], quickPicks: [], more: Boolean(homeNext.get(key)?.token) };
  }
  next.token = cont.next;
  const page = splitQuickPicks(dedupeSections(cont.sections));
  homeMore.set(key, dedupeSections([...(homeMore.get(key) ?? []), ...page.sections]));
  if (page.quickPicks.length && !homeQuick.has(key)) homeQuick.set(key, page.quickPicks);
  return { key, ...page, more: Boolean(next.token) };
}

/** Półki Głównej zależne od konta zebrane z kolejnych stron; gość dostaje pustą listę. */
export async function getForYou(
  lang: Language,
  onUpdate: (sections: Section[]) => void,
  cancelled: () => boolean
): Promise<Section[]> {
  const feed = await getHomeFeed(lang);
  if (!feed.key.endsWith(':1')) return [];
  let quick = feed.quickPicks;
  const pick = () =>
    pickForYou(
      dedupeSections([...feed.sections, ...(homeMore.get(feed.key) ?? [])]),
      quick.length ? { title: translations[lang].quickPicks, items: quick } : null,
      translations[lang]
    );
  onUpdate(pick());
  // limit, żeby jedno wejście w zakładkę nie pobierało całego kanału Głównej
  for (let i = 0, more = feed.more; more && i < 8 && !cancelled(); i++) {
    const page = await getHomeNextPage(lang).catch(() => null);
    if (!page) break;
    if (!quick.length) quick = page.quickPicks;
    more = page.more;
    if (page.sections.length || page.quickPicks.length) onUpdate(pick());
  }
  return pick();
}
