import { Language, translations } from '../../i18n';
import { fetchBrowse } from './browse';
import { homeChips, lastMoodGroups, moodGroupsCache } from './cache';
import { homeFeedKey } from './home';
import { BROWSE_PARAMS_SEP } from './ids';
import { invokeWithTimeout } from './labels';
import type { Section, Track } from './types';

export async function getMoodPlaylist(browseId: string, lang: Language): Promise<Section[]> {
  try {
    return await fetchBrowse(browseId, lang);
  } catch {
    return [];
  }
}

const isPersonalMix = (t: Track) => /^(VL)?RDTMAK/.test(t.id);

// Supermix i miksy nastroju zalogowany dostaje tylko w kanale Głównej z chipem o tej samej nazwie
async function getMoodMixes(name: string, lang: Language): Promise<Track[]> {
  const key = await homeFeedKey(lang);
  if (!key.endsWith(':1')) return [];
  if (!homeChips.has(key)) await fetchBrowse('FEmusic_home', lang);
  const want = name.trim().toLowerCase();
  const chip = homeChips.get(key)?.find((c) => c.title.trim().toLowerCase() === want);
  if (!chip) return [];
  const feed = await fetchBrowse(`FEmusic_home${BROWSE_PARAMS_SEP}${chip.params}`, lang);
  return feed.find((s) => s.items.some(isPersonalMix))?.items.filter(isPersonalMix) ?? [];
}

/** Strona nastroju; bez własnej półki miksów dostaje na górze miksy z chipu Głównej. */
export async function getMoodPage(
  browseId: string,
  name: string | undefined,
  lang: Language
): Promise<Section[]> {
  const withMixes = Boolean(name) && !browseId.startsWith('FEmusic_home');
  const [page, mixes] = await Promise.all([
    getMoodPlaylist(browseId, lang),
    withMixes ? getMoodMixes(name!, lang).catch(() => []) : Promise.resolve([]),
  ]);
  if (!mixes.length || page.some((s) => s.items.some(isPersonalMix))) return page;
  return [{ title: translations[lang].mixesForYou, items: mixes }, ...page];
}

export interface MoodCategory {
  id: string;
  title: string;
  browseId: string;
  color: string;
}

export interface MoodGroup {
  title: string;
  items: MoodCategory[];
}

export function peekMoodGroups(lang: Language): MoodGroup[] | null {
  return lastMoodGroups.get(lang) ?? null;
}

/** Nastroje i gatunki z YTM w języku interfejsu, z grupą „Dla Ciebie” po zalogowaniu; null przy błędzie. */
export async function getMoodGroups(lang: Language): Promise<MoodGroup[] | null> {
  const key = await homeFeedKey(lang);
  const hit = moodGroupsCache.get(key);
  if (hit && Date.now() - hit.at < 30 * 60_000) return hit.groups;
  const groups = await invokeWithTimeout<MoodGroup[]>('ytm_mood_groups', { lang }, 12000).catch(
    () => []
  );
  if (!groups.length) return null;
  moodGroupsCache.set(key, { at: Date.now(), groups });
  lastMoodGroups.set(lang, groups);
  return groups;
}
