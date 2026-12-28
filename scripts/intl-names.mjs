// app/src/regions-table.txt: nazwy krajów i daty z CLDR dla Linuksa i macOS (Windows ma je w icu.dll)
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
// {d} dzień, {0} dzień z zerem, {y} rok, {b} rok buddyjski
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
const line = (rows) => rows.map((r, i) => [langs[i], ...r].join('\t'));
writeFileSync(
  join(root, 'app/src/regions-table.txt'),
  `${[...line(rows), ...line(dates)].join('\n')}\n`
);
