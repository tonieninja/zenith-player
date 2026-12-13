import type { Language } from '../../i18n';
import { getExploreLayout } from '../../i18n/plugins';
import { browsePage, dedupeSections, fetchBrowse } from './browse';
import { loadPlaylistItems } from './playlist';
import type { Section, Track } from './types';

const EXPLORE_ORDER = ['albums', 'trending', 'videos', 'carousel'] as const;

function orderExploreSectionsData(sections: Section[]): Section[] {
  return [...sections]
    .map((section, index) => {
      const priority = EXPLORE_ORDER.indexOf(getExploreLayout(section.title));
      return { section, index, priority };
    })
    .sort((a, b) => a.priority - b.priority || a.index - b.index)
    .map((e) => e.section);
}

export interface ChartsPage {
  sections: Section[];
  countries: string[];
  /** Kraj, dla którego YouTube dał listy; bez własnych list kraj dostaje światowe. */
  country: string;
}

/** Listy przebojów kraju, z pierwszą rozłożoną od razu na utwory. */
export async function getCharts(lang: Language, country: string): Promise<ChartsPage> {
  const page = await browsePage(lang, { browseId: 'FEmusic_charts', params: country || null });
  const lists = page.sections.flatMap((s) => s.items).filter((i) => i.type === 'playlist');
  const top = lists.find(isTrending20) ?? lists[0];
  const songs = top ? (await loadPlaylistItems(top.id, lang).catch(() => null))?.items : null;
  return {
    sections: [...(songs?.length ? [{ title: top.title, items: songs }] : []), ...page.sections],
    countries: page.countries,
    country: page.country ?? '',
  };
}

// „Trending 20 Germany”, „20 utworów na czasie – Niemcy”: w każdym języku zgadza się tylko liczba
const isTrending20 = (i: Track) => /\b20\b/.test(i.title);

export const getNewReleases = (lang: Language) => fetchBrowse('FEmusic_new_releases', lang);

// „Na czasie” w Odkrywaj idzie za krajem łącza, więc wybrany kraj ma swoją listę ze strony przebojów
async function chosenCountryTop(lang: Language): Promise<Track[]> {
  if (!localStorage.getItem('zenith_region')) return [];
  const charts = await fetchBrowse('FEmusic_charts', lang);
  const top = charts.flatMap((s) => s.items).find(isTrending20);
  return top ? (await loadPlaylistItems(top.id, lang)).items : [];
}

export async function getExplore(lang: Language): Promise<Section[]> {
  const [page, top] = await Promise.all([
    fetchBrowse('FEmusic_explore', lang),
    chosenCountryTop(lang).catch(() => []),
  ]);
  let explore = top.length
    ? page.map((s) =>
        getExploreLayout(s.title) === 'trending' ? { title: s.title, items: top } : s
      )
    : page;
  if (explore.length === 0) {
    explore = await fetchBrowse('FEmusic_new_releases', lang);
  }
  const merged = dedupeSections(explore);
  return orderExploreSectionsData(merged.filter((s) => s.items.length > 0));
}
