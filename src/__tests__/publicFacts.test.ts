import { describe, expect, it } from 'vitest';
import readme from '../../README.md?raw';
import pluginsDoc from '../../docs/PLUGINS.md?raw';
import metainfo from '../../src-tauri/linux/zenith.metainfo.xml?raw';
import pluginsCard from '../../assets/card-plugins.svg?raw';
import siteEn from '../../site/index.html?raw';
import sitePl from '../../site/pl/index.html?raw';
import { pluginOf, SETTINGS } from '../components/settings/registry';
import { LANGUAGES } from '../i18n';

// szacunki z pomiaru zmienia się tylko tu; test pokaże każde miejsce w README i na stronie do poprawy
const TRAY_RAM_MB = 15;
// instalator x64 z wydania 4.10.2, 12.2 MB w zapisie GitHuba; strona bierze liczbę z wydania przy wdrożeniu
const INSTALLER_MB = 12;
// wiersze ustawień z jednym przełącznikiem; funkcje zawsze włączone się nie liczą
const FEATURES = SETTINGS.filter((e) => {
  const p = pluginOf(e.id);
  return e.flag || (p && !p.always);
}).length;

const FILES: Record<string, string> = {
  'README.md': readme,
  'docs/PLUGINS.md': pluginsDoc,
  'zenith.metainfo.xml': metainfo,
  'card-plugins.svg': pluginsCard,
  'site/index.html': siteEn,
  'site/pl/index.html': sitePl,
};

const FACTS: [string, RegExp, number][] = [
  ['README.md', /(\d+) optional features/g, FEATURES],
  ['docs/PLUGINS.md', /(\d+) optional features/g, FEATURES],
  ['zenith.metainfo.xml', /(\d+) optional features/g, FEATURES],
  ['card-plugins.svg', /(\d+) optional features/g, FEATURES],
  ['site/index.html', /<h3>Optional features<\/h3>\s*<span class="len">(\d+)</g, FEATURES],
  ['site/pl/index.html', /<h3>Funkcje do wyboru<\/h3>\s*<span class="len">(\d+)</g, FEATURES],
  ['README.md', /(\d+) MB of RAM/g, TRAY_RAM_MB],
  ['README.md', /in the tray alone (\d+) MB/g, TRAY_RAM_MB],
  ['site/index.html', /(\d+) MB (?:of RAM )?in the tray/g, TRAY_RAM_MB],
  ['site/index.html', /tray<\/h3>\s*<span class="len">~(\d+) MB/g, TRAY_RAM_MB],
  ['site/index.html', /just the music<\/td>\s*<td>~(\d+) MB/g, TRAY_RAM_MB],
  ['site/pl/index.html', /(\d+) MB (?:RAM )?w zasobniku/g, TRAY_RAM_MB],
  ['site/pl/index.html', /zasobniku<\/h3>\s*<span class="len">~(\d+) MB/g, TRAY_RAM_MB],
  ['site/pl/index.html', /sama muzyka<\/td>\s*<td>~(\d+) MB/g, TRAY_RAM_MB],
  ['README.md', /(\d+) MB installer/g, INSTALLER_MB],
  ['site/index.html', /(\d+) MB installer/g, INSTALLER_MB],
  ['site/pl/index.html', /Instalator (\d+) MB/g, INSTALLER_MB],
];

describe('numbers in the README, docs and website', () => {
  it('docs/PLUGINS.md describes every feature that has a switch or always runs', () => {
    for (const e of SETTINGS)
      if (pluginOf(e.id)) expect(pluginsDoc, e.id).toContain(`| \`${e.id}\``);
  });

  it.each([
    ['site/index.html', siteEn, 'Languages'],
    ['site/pl/index.html', sitePl, 'Języki'],
  ])('%s lists every language of the app', (_, html, label) => {
    const dd = new RegExp(`<dt>${label}</dt>\\s*<dd>([^<]*)</dd>`).exec(html)?.[1];
    expect(dd).toBe(LANGUAGES.map((l) => l.name).join(', '));
  });

  it.each(FACTS)('%s: %s', (file, re, expected) => {
    const found = [...FILES[file].matchAll(re)].map((m) => Number(m[1]));
    expect(found.length).toBeGreaterThan(0);
    expect(found).toEqual(found.map(() => expected));
  });
});
