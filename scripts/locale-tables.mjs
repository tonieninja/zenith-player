import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const root = join(import.meta.dirname, '..');
const regions = readFileSync(join(root, 'src-tauri/src/region.rs'), 'utf8').split('];')[0];
const codes = [...regions.matchAll(/"([A-Z]{2})"/g)].map((m) => m[1]);
const langs =
  'ar cs da de el en es fi fr hi hu id it ja ko nb nl pl pt-BR ro ru sv th tr uk vi zh-CN zh-TW'.split(
    ' '
  );
const rows = langs.map((l) => {
  const names = new Intl.DisplayNames([l], { type: 'region' });
  return codes.map((c) => c + names.of(c));
});
const dates = langs.map((l) => {
  const f = new Intl.DateTimeFormat(l, { dateStyle: 'medium', timeZone: 'UTC' });
  const slot = {
    day: (v) => (v === '05' ? '{0}' : '{d}'),
    year: (v) => (v === '2023' ? '{y}' : '{b}'),
  };
  return Array.from({ length: 12 }, (_, m) =>
    f
      .formatToParts(Date.UTC(2023, m, 5))
      .map((p) => slot[p.type]?.(p.value) ?? p.value)
      .join('')
  );
});

const PLURALS = ['zero', 'one', 'two', 'few', 'many', 'other'];
const words = langs.map((l) => {
  const auto = new Intl.RelativeTimeFormat(l, { style: 'short', numeric: 'auto' });
  const always = new Intl.RelativeTimeFormat(l, { style: 'short', numeric: 'always' });
  const rules = new Intl.PluralRules(l);
  const samples = PLURALS.map((p) =>
    Array.from({ length: 201 }, (_, n) => n).find((n) => rules.select(n) === p)
  );
  const units = ['minute', 'hour', 'day', 'week', 'month', 'year'].map((unit) => {
    const special = [2, 1, 0]
      .filter((n) => auto.format(-n, unit) !== always.format(-n, unit))
      .map((n) => `${n}=${auto.format(-n, unit)}`);
    const forms = samples.map((n) =>
      n === undefined
        ? ''
        : always
            .formatToParts(-n, unit)
            .map((p) => (p.type === 'literal' ? p.value : '{0}'))
            .join('')
    );
    return `${special.join(';')}~${forms.join('|')}`;
  });
  const parts = (month, options) =>
    new Intl.DateTimeFormat(l, { timeZone: 'UTC', ...options }).formatToParts(
      Date.UTC(2023, month, 9)
    );
  const pattern = (options) =>
    parts(4, options)
      .map((p) => ({ day: '{d}', month: '{m}', year: '{y}' })[p.type] ?? p.value)
      .join('');
  const months = (options) =>
    Array.from({ length: 12 }, (_, m) => parts(m, options).find((p) => p.type === 'month').value);
  const day = { day: 'numeric', month: 'long', year: 'numeric' };
  const month = { month: 'long', year: 'numeric' };
  const week = new Intl.DateTimeFormat(l, { weekday: 'long', timeZone: 'UTC' });
  const days = Array.from({ length: 7 }, (_, d) => week.format(Date.UTC(2023, 0, 1 + d)));
  const row = [...units, pattern(day), pattern(month)];
  const all = [...row, ...[months(day), months(month), days].map((x) => x.join('|'))];
  if (l === 'ar') return all.map((text) => text.replace('خلال {0}', 'قبل {0}'));
  return l === 'sv' ? all.map((text) => text.replaceAll('\u00a0', ' ')) : all;
});

const save = (file, about, rows) =>
  writeFileSync(
    join(root, 'app/src/locale', file),
    `# ${about}; dane: node scripts/locale-tables.mjs\n${rows.join('\n')}\n`
  );
const line = (rows) => rows.map((r, i) => [langs[i], ...r].join('\t'));
save(
  'countries_and_dates.tsv',
  'dwa wiersze na język: kraje (kod i nazwa), potem zapis daty dla 12 miesięcy',
  [...line(rows), ...line(dates)]
);
save(
  'date_words.tsv',
  'minuta, godzina, dzień, tydzień, miesiąc i rok jako „słowa~zero|one|two|few|many|other”, data, miesiąc z rokiem, miesiące w dacie i same, dni od niedzieli',
  line(words)
);
