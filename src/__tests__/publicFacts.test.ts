import { describe, expect, it } from 'vitest';
import readme from '../../README.md?raw';
import pluginsDoc from '../../docs/PLUGINS.md?raw';
import metainfo from '../../src-tauri/linux/zenith.metainfo.xml?raw';
import pluginsCard from '../../assets/card-plugins.svg?raw';
import site from '../../site/_src/facts.json';
import { pluginOf, SETTINGS } from '../components/settings/registry';
import { LANGUAGES } from '../i18n';
import { DEFAULT_SOURCE_ORDER } from '../lyrics/prefs';

// szacunki z pomiaru zmienia się w facts.json strony; test pokaże każde miejsce w README do poprawy
const [RAM_BOTH, RAM_WINDOW, RAM_MINI, TRAY_RAM_MB] = site.ramMb;
const siteLanguages = import.meta.glob<{ name: string }>('../../site/_src/text/*.json', {
  eager: true,
});
// instalator x64 z wydania 4.10.2, 12.2 MB w zapisie GitHuba; strona bierze liczbę z wydania przy wdrożeniu
const INSTALLER_MB = 12;
// wiersze ustawień z jednym przełącznikiem; funkcje zawsze włączone się nie liczą
const FEATURES = SETTINGS.filter((e) => {
  const p = pluginOf(e.id);
  // kanał wydań to sposób aktualizacji, nie funkcja
  return (e.flag && e.id !== 'beta-updates') || (p && !p.always);
}).length;

const FILES: Record<string, string> = {
  'README.md': readme,
  'docs/PLUGINS.md': pluginsDoc,
  'zenith.metainfo.xml': metainfo,
  'card-plugins.svg': pluginsCard,
};

const FACTS: [string, RegExp, number][] = [
  ['README.md', /(\d+) optional features/g, FEATURES],
  ['docs/PLUGINS.md', /(\d+) optional features/g, FEATURES],
  ['zenith.metainfo.xml', /(\d+) optional features/g, FEATURES],
  ['card-plugins.svg', /(\d+) optional features/g, FEATURES],
  ['README.md', /(\d+) MB of RAM/g, TRAY_RAM_MB],
  ['README.md', /RAM, window open[^|]*\|\s*\*\*(\d+) MB/g, RAM_WINDOW],
  ['README.md', /RAM, playing from the tray\s*\|\s*\*\*(\d+) MB/g, TRAY_RAM_MB],
  ['README.md', /With the mini player open Zenith takes about (\d+) MB/g, RAM_BOTH],
  ['README.md', /about (\d+) MB when only the mini player is left/g, RAM_MINI],
  ['README.md', /Windows download\s*\|\s*\*\*(\d+) MB/g, INSTALLER_MB],
  ['README.md', /(\d+) MB installer/g, INSTALLER_MB],
];

describe('numbers in the README, docs and website', () => {
  it('docs/PLUGINS.md describes every feature that has a switch or always runs', () => {
    for (const e of SETTINGS)
      if (pluginOf(e.id)) expect(pluginsDoc, e.id).toContain(`| \`${e.id}\``);
  });

  it('the website counts the same features, lyrics sources and languages as the app', () => {
    expect(site.features).toBe(FEATURES);
    const names = site.sources.map((x) => x.toLowerCase());
    expect(names).toHaveLength(DEFAULT_SOURCE_ORDER.length);
    for (const id of DEFAULT_SOURCE_ORDER)
      expect(
        names.filter((n) => id.toLowerCase().includes(n)),
        id
      ).toHaveLength(1);
    const texts = Object.entries(siteLanguages).map(([p, t]) => [p.split('/').at(-1), t.name]);
    expect(texts.sort()).toEqual(LANGUAGES.map((l) => [`${l.code}.json`, l.name]).sort());
  });

  it.each(FACTS)('%s: %s', (file, re, expected) => {
    const found = [...FILES[file].matchAll(re)].map((m) => Number(m[1]));
    expect(found.length).toBeGreaterThan(0);
    expect(found).toEqual(found.map(() => expected));
  });
});
